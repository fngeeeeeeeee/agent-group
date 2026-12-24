use std::collections::VecDeque;
use std::fs::OpenOptions;
use crate::run_log::RunLog;
use std::io::Write;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio::time::{Instant, sleep, timeout, timeout_at};
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};
use uuid::Uuid;

use crate::agent::{AgentRequest, merge_system};
use crate::config::AgentKind;
use crate::process::{self, CommandSpec};

use super::{Client, Control, Phase, Reply, Terminal, View};

const TOKEN_ENV: &str = "AGENT_GROUP_CODEX_TOKEN";
type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct TokenFile(PathBuf);

impl TokenFile {
    fn create() -> Result<(Self, String)> {
        let dir = crate::config::config_path().with_file_name("native");
        std::fs::create_dir_all(&dir)?;
        let file = Self(dir.join(format!("codex-{}.token", Uuid::new_v4())));
        let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&file.0)?
            .write_all(token.as_bytes())?;
        Ok((file, token))
    }
}

impl Drop for TokenFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

struct Connection {
    socket: Socket,
    log: RunLog,
    next_id: u64,
    pending: VecDeque<Value>,
}

impl Connection {
    async fn connect(address: &str, token: &str, log: RunLog) -> Result<Self> {
        let deadline = Instant::now() + Duration::from_secs(12);
        let socket = loop {
            let mut request = address.into_client_request()?;
            request
                .headers_mut()
                .insert("Authorization", format!("Bearer {token}").parse()?);
            match timeout(Duration::from_millis(800), connect_async(request)).await {
                Ok(Ok((socket, _))) => break socket,
                result if Instant::now() >= deadline => match result {
                    Ok(Err(error)) => return Err(error).context("无法连接 Codex App Server"),
                    _ => bail!("连接 Codex App Server 超时"),
                },
                _ => sleep(Duration::from_millis(100)).await,
            }
        };
        let mut client = Self {
            socket,
            log,
            next_id: 0,
            pending: VecDeque::new(),
        };
        client.request("initialize", json!({
            "clientInfo": { "name": "agent_group", "title": "Agent 群聊", "version": env!("CARGO_PKG_VERSION") },
        })).await?;
        client
            .send(json!({"method":"initialized", "params":{}}))
            .await?;
        Ok(client)
    }

    async fn send(&mut self, value: Value) -> Result<()> {
        self.socket
            .send(Message::Text(value.to_string().into()))
            .await?;
        Ok(())
    }

    async fn read(&mut self) -> Result<Value> {
        loop {
            match self.socket.next().await.transpose()? {
                Some(Message::Text(text)) => {
                    let _ = writeln!(self.log, "{text}");
                    return Ok(serde_json::from_str(&text)?);
                }
                Some(Message::Close(_)) | None => bail!("Codex 原生会话连接已断开"),
                Some(Message::Ping(_)) => self.socket.flush().await?,
                _ => {}
            }
        }
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(json!({ "id":id, "method":method, "params":params }))
            .await?;
        timeout(Duration::from_secs(15), async {
            loop {
                let message = self.read().await?;
                if message.get("method").is_none() && message["id"] == id {
                    if let Some(error) = message.pointer("/error/message").and_then(Value::as_str) {
                        bail!("{method}：{error}");
                    }
                    return Ok(message["result"].clone());
                }
                self.pending.push_back(message);
            }
        })
        .await
        .with_context(|| format!("{method} 超时"))?
    }
}

// Subscribe to the original thread only. Never start a second turn to recover a reply.
fn resume_snapshot(result: &Value, session: &str, turn: &str) -> Result<Option<Value>> {
    if result.pointer("/thread/id").and_then(Value::as_str) != Some(session) {
        bail!("Codex 重连会话不匹配")
    }
    let current = result
        .pointer("/thread/turns")
        .and_then(Value::as_array)
        .and_then(|items| items.last())
        .context("无法确认 Codex 原回合")?;
    if current["id"] != turn {
        bail!("Codex 原回合已经切换，请先核对客户端")
    }
    match current["status"].as_str() {
        Some("inProgress") => Ok(None),
        Some("completed" | "interrupted" | "failed") => Ok(Some(
            json!({"method":"turn/completed","params":{"threadId":session,"turn":current}}),
        )),
        _ => bail!("Codex 原回合状态未知"),
    }
}

fn terminal(program: &Path, cwd: &Path, address: &str, token: String, session: &str) -> Terminal {
    Terminal {
        command: CommandSpec {
            program: program.to_owned(),
            args: vec![
                "resume".into(),
                "--remote".into(),
                address.into(),
                "--remote-auth-token-env".into(),
                TOKEN_ENV.into(),
                session.into(),
            ],
            cwd: cwd.to_owned(),
            stdin_data: None,
        },
        secret: Some((TOKEN_ENV, token)),
    }
}

fn identifier<'a>(value: &'a Value, pointer: &str) -> Result<&'a str> {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("Codex App Server 未返回 {pointer}"))
}

pub(crate) async fn run(
    program: &Path,
    req: &AgentRequest,
    log_path: &Path,
    control: &Control,
    call: u32,
    cancel: &AtomicBool,
    mut announce: impl FnMut(Option<View>),
    submitted: &mut bool,
) -> Result<Reply> {
    let started = Instant::now();
    let expires = started + req.timeout;
    let log = RunLog::create(log_path)?;
    let stderr_path = log_path.with_extension("server.log");
    let (token_file, token) = TokenFile::create()?;
    let address = {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        format!("ws://127.0.0.1:{}", listener.local_addr()?.port())
    };
    let spec = CommandSpec {
        program: program.to_owned(),
        args: vec![
            "app-server".into(),
            "--listen".into(),
            address.clone().into(),
            "--ws-auth".into(),
            "capability-token".into(),
            "--ws-token-file".into(),
            token_file.0.clone().into_os_string(),
        ],
        cwd: req.cwd.clone(),
        stdin_data: None,
    };
    let mut command = process::build_command(&spec);
    let mut diagnostics = RunLog::create(&stderr_path)?;
    diagnostics.write_all(crate::run_log::SERVER_HEADER)?;
    command.stdout(Stdio::null()).stderr(Stdio::piped());
    let mut server = process::spawn_managed(command)
        .context("无法启动 Codex App Server，需使用支持本机远程终端的 Codex CLI")?;
    let stderr = server.child.stderr.take().context("无法读取 Codex 服务日志")?;
    tokio::spawn(diagnostics.drain(stderr));

    let mut connection = timeout_at(expires, Connection::connect(&address, &token, log)).await??;
    drop(token_file);
    if cancel.load(Ordering::Acquire) {
        bail!("群聊已终止");
    }
    let mut params = json!({
        "cwd": req.cwd,
        "approvalPolicy": if req.bypass { "never" } else { "on-request" },
        "sandbox": if req.bypass { "danger-full-access" } else { "workspace-write" },
    });
    if let Some(model) = &req.model {
        params["model"] = json!(model);
    }
    let created = timeout_at(expires, connection.request("thread/start", params)).await??;
    let session = identifier(&created, "/thread/id")?.to_owned();
    if cancel.load(Ordering::Acquire) {
        bail!("群聊已终止");
    }
    *submitted = true;
    let began = timeout_at(
        expires,
        connection.request(
            "turn/start",
            json!({
                "threadId": session,
                "input": [{ "type": "text", "text": merge_system(req) }],
            }),
        ),
    )
    .await??;
    let mut turn = identifier(&began, "/turn/id")?.to_owned();
    control.start(
        View {
            agent: AgentKind::Codex,
            session_id: session.clone(),
            turn_id: turn.clone(),
            call,
            phase: Phase::Running,
            label: None,
        },
        Client::Terminal(terminal(
            program,
            &req.cwd,
            &address,
            token.clone(),
            &session,
        )),
    )?;
    let mut last_view = control.view();
    announce(last_view.clone());

    let mut reconnects = 0;
    let mut answer: Option<String> = None;
    let mut finished = false;
    let mut next_tick = tokio::time::interval(Duration::from_millis(80));

    loop {
        let event = if let Some(event) = connection.pending.pop_front() {
            Some(event)
        } else {
            tokio::select! {
                biased;
                _ = tokio::time::sleep_until(expires), if !finished => bail!("Codex 原生回合超过单次调用时限"),
                _ = next_tick.tick() => None,
                event = connection.read() => match event {
                    Ok(event)=>Some(event),
                    Err(_) if reconnects<2 && !cancel.load(Ordering::Acquire)=>{
                        reconnects+=1;
                        if let Some(mut v)=control.view(){v.label=Some("Codex · 正在重连原会话".into());announce(Some(v));}
                        let log=connection.log.clone();
                        connection=timeout(Duration::from_secs(8),async {
                            let mut client=Connection::connect(&address,&token,log).await?;
                            let result=client.request("thread/resume",json!({"threadId":session,"excludeTurns":false})).await?;
                            if let Some(completed)=resume_snapshot(&result,&session,&turn)?{
                                client.pending.push_back(completed);
                            }
                            anyhow::Ok(client)
                        }).await.context("Codex 原生会话重连超时")??;
                        announce(control.view());
                        continue;
                    }
                    Err(error)=>return Err(error).context("Codex 原生会话连接已断开"),
                },
            }
        };
        if cancel.load(Ordering::Acquire) {
            let _ = timeout(
                Duration::from_millis(800),
                connection.send(json!({
                    "id": connection.next_id + 1, "method":"turn/interrupt",
                    "params": {"threadId":session,"turnId":turn}
                })),
            )
            .await;
            bail!("群聊已终止");
        }
        if let Some(event) = event {
            let params = &event["params"];
            if params["threadId"] != session {
                continue;
            }
            match event["method"].as_str() {
                Some("turn/started") => {
                    let id = identifier(params, "/turn/id")?;
                    if turn != id {
                        turn = id.to_owned();
                        control.active_turn(id);
                        answer = None;
                        finished = false;
                    }
                }
                Some("item/completed") if params["turnId"] == turn && !finished => {
                    if let Some(text) = agent_text(&params["item"]) {
                        answer = Some(text.to_owned());
                    }
                }
                Some("turn/completed") if params["turn"]["id"] == turn && !finished => {
                    let result = &params["turn"];
                    if result["status"] != "completed" {
                        let reason = result
                            .pointer("/error/message")
                            .and_then(Value::as_str)
                            .unwrap_or("原生客户端停止了回合，请重试或结束群聊");
                        bail!("{reason}");
                    }
                    if let Some(text) = result["items"]
                        .as_array()
                        .and_then(|items| items.iter().rev().find_map(agent_text))
                    {
                        answer = Some(text.to_owned());
                    }
                    let reply = answer
                        .as_deref()
                        .context("Codex 回合已结束，但没有最终答复")?;
                    finished = true;
                    control.completed(reply);
                }
                _ => {}
            }
        }
        let view = control.view();
        if view != last_view {
            announce(view.clone());
            last_view = view;
        }
        if finished && control.take_reply() {
            return Ok(Reply {
                text: answer.take().context("缺少最终答复")?,
                duration: started.elapsed(),
            });
        }
    }
}

fn agent_text(item: &Value) -> Option<&str> {
    if item["type"] == "agentMessage" && item["phase"] != "commentary" {
        return item["text"].as_str().filter(|text| !text.trim().is_empty());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reconnect_requires_matching_thread_and_latest_turn() {
        let mut result = json!({"thread":{"id":"s","turns":[{"id":"t","status":"inProgress"}]}});
        assert!(resume_snapshot(&result, "other", "t").is_err());
        assert!(resume_snapshot(&result, "s", "older").is_err());
        assert!(resume_snapshot(&result, "s", "t").unwrap().is_none());
        result["thread"]["turns"][0]["status"] = json!("completed");
        assert_eq!(
            resume_snapshot(&result, "s", "t").unwrap().unwrap()["method"],
            "turn/completed"
        );
    }
}

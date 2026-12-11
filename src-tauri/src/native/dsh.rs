use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use reqwest::{Client as Http, Url, header, redirect};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::time::{Instant, sleep, timeout};
use uuid::Uuid;

use crate::agent::{AgentRequest, merge_system};
use crate::config::AgentKind;
use crate::process::{self, CommandSpec};

use super::{Client, Control, Phase, Reply, View};

struct WebSession {
    http: Http,
    launch: Url,
    root: Url,
    cookie: String,
}

fn launch_url(line: &str) -> Option<Url> {
    let url = Url::parse(line.strip_prefix("dsh web: ")?.trim()).ok()?;
    (url.scheme() == "http"
        && url.host_str() == Some("127.0.0.1")
        && url.port().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url
            .query_pairs()
            .any(|(key, value)| key == "token" && !value.is_empty()))
    .then_some(url)
}

impl WebSession {
    async fn connect(launch: Url) -> Result<Self> {
        let http = Http::builder()
            .no_proxy()
            .redirect(redirect::Policy::none())
            .timeout(Duration::from_secs(5))
            .build()?;
        let response = http
            .get(launch.clone())
            .send()
            .await
            .map_err(reqwest::Error::without_url)?;
        if !response.status().is_success() && !response.status().is_redirection() {
            bail!("DeepSeek Harness Web 认证失败");
        }
        let cookie = response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok()?.split(';').next())
            .collect::<Vec<_>>()
            .join("; ");
        if cookie.is_empty() {
            bail!("DeepSeek Harness Web 未返回会话 Cookie");
        }
        let mut root = launch.clone();
        root.set_query(None);
        Ok(Self {
            http,
            launch,
            root,
            cookie,
        })
    }

    async fn rpc(&self, method: &str, args: Value) -> Result<Value> {
        let id = Uuid::new_v4().to_string();
        let response = self.http.post(self.root.join(&format!("api/{method}"))?)
            .header(header::COOKIE, &self.cookie)
            .json(&json!({"type":"client-request","rpcId":id,"method":method,"payload":{"args":args}}))
            .send().await?;
        if !response.status().is_success() {
            bail!(
                "DeepSeek Harness Web 接口 {method} 返回 HTTP {}",
                response.status()
            );
        }
        let message: Value = response.json().await?;
        if message["rpcId"] != id {
            bail!("DeepSeek Harness Web 回执与请求不匹配");
        }
        let result = &message["result"];
        if result["ok"] != true {
            let details = result
                .pointer("/error/message")
                .or_else(|| result.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("请求不受支持");
            bail!("DeepSeek Harness Web {method}：{details}");
        }
        Ok(result["value"].clone())
    }
}

pub(crate) async fn run(
    headless: &CommandSpec,
    req: &AgentRequest,
    log_path: &Path,
    control: &Control,
    call: u32,
    cancel: &AtomicBool,
    mut announce: impl FnMut(Option<View>),
    submitted: &mut bool,
) -> Result<Reply> {
    if req.model.is_some() {
        bail!(
            "DeepSeek Harness Web 使用已配置的默认模型。此成员设置了模型覆盖，可在群成员设置中清除覆盖或关闭原生模式后重试"
        );
    }
    let prefix = headless
        .args
        .iter()
        .position(|arg| arg == "headless")
        .context("无法定位 DeepSeek Harness 启动入口")?;
    let spec = CommandSpec {
        program: headless.program.clone(),
        cwd: req.cwd.clone(),
        stdin_data: None,
        args: headless.args[..prefix]
            .iter()
            .cloned()
            .chain(["web", "--host", "127.0.0.1", "--port", "0", "--no-open"].map(Into::into))
            .collect(),
    };
    let mut command = process::build_command(&spec);
    command.stderr(Stdio::null());
    let started = Instant::now();
    let mut host = process::spawn_managed(command)
        .context("无法启动 DeepSeek Harness Web，需安装支持 Web 的版本")?;
    let mut stdout = BufReader::new(
        host.child
            .stdout
            .take()
            .context("DeepSeek Harness 缺少 Web 启动输出")?,
    )
    .lines();
    let ready = async {
        while let Some(line) = stdout.next_line().await? {
            if let Some(url) = launch_url(&line) {
                return Ok(url);
            }
        }
        bail!("DeepSeek Harness 未返回支持认证的本机 Web 地址");
    };
    let cancelled = async {
        while !cancel.load(Ordering::Acquire) {
            sleep(Duration::from_millis(80)).await;
        }
    };
    let url = tokio::select! {
        _ = cancelled => bail!("群聊已终止"),
        result = timeout(req.timeout, ready) => result.context("DeepSeek Harness Web 启动超时")??,
    };
    let _read_stdout =
        tokio::spawn(async move { while let Ok(Some(_)) = stdout.next_line().await {} });
    let web = WebSession::connect(url).await?;
    let created = web
        .rpc("session/create", json!({"request":{"cwd":req.cwd}}))
        .await?;
    let session = created["sessionId"]
        .as_str()
        .context("DeepSeek Harness 未返回会话 ID")?;
    let suffix = session.get(..8).context("DeepSeek Harness 会话 ID 无效")?;
    let title = format!("Agent 群聊 · {suffix}");
    web.rpc(
        "session/rename",
        json!({"request":{"sessionId":session,"title":title}}),
    )
    .await?;
    let preset = if req.bypass {
        "danger-full-access"
    } else {
        "workspace-write"
    };
    let permissions = web.rpc("commands/execute", json!({
        "agentId":session, "line":format!("/permission {preset}"), "submittedAttachments":[],
    })).await?;
    if permissions.pointer("/result/kind").and_then(Value::as_str) != Some("success") {
        bail!("DeepSeek Harness 未确认本次会话的权限预设");
    }
    if cancel.load(Ordering::Acquire) {
        bail!("群聊已终止");
    }
    let request_id = Uuid::new_v4().to_string();
    // Mark the attempt before sending. An ambiguous transport failure never
    // falls back to headless or posts the same prompt again.
    *submitted = true;
    let receipt = web
        .rpc(
            "session/prompt",
            json!({"request":{
                "sessionId":session, "mode":"queue", "requestId":request_id,
                "content":[{"type":"text","text":merge_system(req)}],
            }}),
        )
        .await?;
    if receipt["accepted"] != true {
        bail!("DeepSeek Harness 未接受群聊任务");
    }
    control.start(
        View {
            agent: AgentKind::Dsh,
            session_id: session.into(),
            turn_id: request_id,
            call,
            phase: Phase::Running,
            label: Some(title),
        },
        Client::Browser(web.launch.to_string()),
    )?;
    let mut last_view = control.view();
    announce(last_view.clone());

    let mut log = File::create(log_path)?;
    let mut cursor = None;
    let mut last_seq = None;
    let mut latest_turn = None;
    let mut answer = None;
    let mut finished = false;
    loop {
        if cancel.load(Ordering::Acquire) || (!finished && started.elapsed() >= req.timeout) {
            let _ = web
                .rpc("session/cancel", json!({"request":{"sessionId":session}}))
                .await;
            bail!("DeepSeek Harness 原生回合已终止或超时");
        }
        let state = web
            .rpc("session/state", json!({"request":{"sessionId":session}}))
            .await?;
        if cursor != state["cursor"].as_u64() || cursor.is_none() {
            let page = web
                .rpc(
                    "session/events",
                    json!({"request":{
                        "address":{"kind":"session","sessionId":session},
                        "maxMessages":50,"turnWindow":{"minMessages":4,"minTurns":2},
                    }}),
                )
                .await?;
            cursor = page["cursor"].as_u64();
            let records = page["records"]
                .as_array()
                .context("DeepSeek Harness 未返回会话事件")?;
            for entry in records {
                let event = &entry["event"];
                let Some(seq) = event["seq"].as_u64() else {
                    continue;
                };
                if last_seq.is_some_and(|previous| seq <= previous) {
                    continue;
                }
                last_seq = Some(seq);
                let data = &event["data"];
                let turn = data["turn"].as_u64();
                match event["type"].as_str() {
                    Some("turn/start") => {
                        latest_turn = turn;
                        control.active_turn(
                            &turn.context("DeepSeek Harness 未返回回合 ID")?.to_string(),
                        );
                        answer = None;
                        finished = false;
                    }
                    Some("assistant/message")
                        if turn.is_some() && turn == latest_turn && data["interrupted"] != true =>
                    {
                        if let Some(parts) =
                            data.pointer("/message/content").and_then(Value::as_array)
                        {
                            let text: String = parts
                                .iter()
                                .filter(|part| part["type"] == "text")
                                .filter_map(|part| part["text"].as_str())
                                .collect();
                            if !text.trim().is_empty() {
                                answer = Some(text);
                            }
                        }
                    }
                    Some("turn/end") if turn.is_some() && turn == latest_turn => {
                        let reason = data.pointer("/reason/kind").and_then(Value::as_str);
                        writeln!(log, "turn {turn:?}: {reason:?}")?;
                        if reason != Some("completed") {
                            let detail = data
                                .pointer("/reason/error/message")
                                .and_then(Value::as_str)
                                .or(reason);
                            bail!(
                                "DeepSeek Harness 回合停止：{}",
                                detail.unwrap_or("原因未知")
                            );
                        }
                        if answer.is_none() {
                            bail!("DeepSeek Harness 回合完成，但没有最终答复");
                        }
                        finished = true;
                    }
                    _ => {}
                }
            }
        }
        let idle = state["running"] == false && state["queue"].as_array().is_none_or(Vec::is_empty);
        if finished && idle && let Some(reply) = answer.as_deref()
        {
            control.completed(reply);
        }
        let view = control.view();
        if view != last_view {
            announce(view.clone());
            last_view = view;
        }
        if finished && idle && control.take_reply() {
            return Ok(Reply {
                text: answer.context("DeepSeek Harness 未返回可交还的回复")?,
                duration: started.elapsed(),
            });
        }
        sleep(Duration::from_millis(220)).await;
    }
}

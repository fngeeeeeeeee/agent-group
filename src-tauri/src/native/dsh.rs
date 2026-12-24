//! Opt-in, single-use dispatch to the signed-in DeepSeek Harness desktop host.
use super::{Client, Control, Phase, View};
use crate::agent::{self, AgentRequest};
use crate::config::AgentKind;
use crate::run_log::RunLog;
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
};
use uuid::Uuid;

#[derive(Deserialize)]
struct Endpoint {
    #[serde(default)]
    protocol: u8,
    #[serde(default)]
    resume: bool,
    port: u16,
    greeting: String,
    token: String,
}

fn record(file: &mut RunLog, value: Value) -> Result<()> {
    writeln!(file, "{value}")?;
    file.sync_data()?;
    Ok(())
}

type Reader = tokio::io::Lines<BufReader<tokio::io::Take<tokio::net::tcp::OwnedReadHalf>>>;
type Writer = tokio::net::tcp::OwnedWriteHalf;
async fn connect(endpoint: &Endpoint) -> Result<(Reader, Writer)> {
    let stream = TcpStream::connect(("127.0.0.1", endpoint.port))
        .await
        .context("请打开 DeepSeek Harness 并检查桌面插件")?;
    let (reader, writer) = stream.into_split();
    let mut lines = BufReader::new(reader.take(8 * 1024 * 1024)).lines();
    ensure!(
        Uuid::parse_str(&endpoint.greeting).is_ok()
            && lines.next_line().await?.as_deref() == Some(endpoint.greeting.as_str()),
        "桌面插件身份不匹配"
    );

    Ok((lines, writer))
}
fn endpoint() -> Result<Endpoint> {
    let path = PathBuf::from(std::env::var_os("LOCALAPPDATA").context("无法定位本机配置")?)
        .join("agent-group/harness.json");
    let endpoint: Endpoint = serde_json::from_slice(
        &std::fs::read(path).context("请打开 DeepSeek Harness 并启用桌面插件")?,
    )?;
    ensure!(endpoint.protocol == 2, "请更新 Harness 桌面插件");
    Ok(endpoint)
}
pub(crate) async fn capability() -> &'static str {
    let Ok(endpoint) = endpoint() else {
        return "Harness 桌面插件未连接";
    };
    if !tokio::time::timeout(Duration::from_secs(2), connect(&endpoint))
        .await
        .is_ok_and(|r| r.is_ok())
    {
        return "Harness 桌面插件未连接";
    }
    if endpoint.resume {
        "Harness 插件握手成功，支持断线重连"
    } else {
        "Harness 插件握手成功，更新插件快照后可重连"
    }
}
async fn exchange(lines: &mut Reader, writer: &mut Writer, command: &Value) -> Result<Value> {
    writer.write_all(format!("{command}\n").as_bytes()).await?;
    let line = tokio::time::timeout(Duration::from_secs(5), lines.next_line())
        .await
        .context("桌面插件响应超时")??
        .context("桌面插件连接已断开")?;
    Ok(serde_json::from_str(&line)?)
}

async fn dispatch(
    req: &AgentRequest,
    log: &mut RunLog,
    submitted: &mut bool,
    endpoint: Endpoint,
    cancel: &AtomicBool,
    control: &Control,
    call: u32,
    announce: impl Fn(Option<View>),
) -> Result<String> {
    let (mut lines, mut writer) = connect(&endpoint).await?;
    let id = Uuid::new_v4().to_string();
    let request = json!({"protocol":2,"taskId":id,"cwd":req.cwd,"prompt":agent::merge_system(req),"token":endpoint.token});
    writer.write_all(format!("{request}\n").as_bytes()).await?;
    let mut session = String::new();
    let mut binding = String::new();
    loop {
        let line = tokio::time::timeout(Duration::from_secs(15), lines.next_line())
            .await
            .context("等待桌面插件确认超时")??
            .context("桌面插件连接已断开")?;
        let event: Value = serde_json::from_str(&line)?;

        match event["status"].as_str() {
            Some("prepared") if !*submitted && event["taskId"] == id => {
                let request_id = event["requestId"].as_str().context("缺少请求编号")?;
                Uuid::parse_str(request_id)?;
                binding = request_id.into();
                ensure!(
                    event["sessionId"].as_str().is_some_and(|s| !s.is_empty()),
                    "缺少桌面会话编号"
                );
                record(
                    log,
                    json!({"taskId":id,"sessionId":event["sessionId"],"requestId":request_id,"status":"prepared"}),
                )?;
                ensure!(
                    event["protocol"] == 2,
                    "请更新 Harness 群聊插件并重新启动 Harness"
                );
                session = event["sessionId"].as_str().unwrap().to_owned();
                ensure!(!cancel.load(Ordering::Relaxed), "已取消提交");
                *submitted = true;
                writer
                    .write_all(format!("{request_id}\n").as_bytes())
                    .await?;
            }
            Some("accepted") if *submitted => {
                record(log, json!({"status":"accepted"}))?;
                break;
            }
            Some("error") if event["phase"] == "account" => {
                bail!("桌面账号模型不可用，请检查 Harness 登录及插件版本")
            }
            Some("error") => bail!("桌面插件未能完成操作，阶段 {}", event["phase"]),
            _ => bail!("桌面插件返回了未预期的事件"),
        }
    }
    let title = format!("Harness · Agent Group · {}", &id[..8]);
    control.start(
        View {
            agent: AgentKind::Dsh,
            session_id: session.clone(),
            turn_id: id.clone(),
            call,
            phase: Phase::Running,
            label: Some(title.clone()),
        },
        Client::Harness,
    )?;
    let mut last = control.view();
    announce(last.clone());
    let mut turn = None;
    let mut previous = None;
    let mut held = false;
    let mut release = false;
    let mut reconnects = 0;
    loop {
        let taken = control
            .view()
            .is_some_and(|view| view.phase != Phase::Running);
        let stopping = cancel.load(Ordering::Relaxed);
        let action = if stopping {
            "stop"
        } else if release {
            "release"
        } else {
            "poll"
        };
        let command = json!({"action":action, "turn":turn, "taken":taken});
        let event = match exchange(&mut lines, &mut writer, &command).await {
            Ok(event) => event,
            Err(error) if !stopping && reconnects < 2 => {
                reconnects += 1;
                record(log, json!({"status":"reconnecting","attempt":reconnects}))?;
                if let Some(mut v) = control.view() {
                    v.label = Some("Harness · 正在重连原会话".into());
                    announce(Some(v));
                }
                tokio::time::sleep(Duration::from_millis(350)).await;
                let (mut read, mut write) = connect(&endpoint).await.context(error)?;
                let reply=exchange(&mut read,&mut write,&json!({"resume":true,"protocol":2,"token":endpoint.token,"cwd":req.cwd,"taskId":id,"requestId":binding,"sessionId":session})).await?;
                ensure!(
                    reply["status"] == "resumed"
                        && reply["taskId"] == id
                        && reply["requestId"] == binding
                        && reply["sessionId"] == session,
                    "桌面插件无法确认原会话，未重新派发"
                );
                lines = read;
                writer = write;
                last = None;
                continue;
            }
            Err(err) => return Err(err),
        };
        let status = event["status"].as_str().context("缺少桌面状态")?;
        if stopping {
            record(log, json!({"status":status,"turn":turn}))?;
            if status == "cancel_requested" {
                bail!("Harness 已接收停止请求，请在原会话核对结果。")
            }
            bail!("无法确认桌面任务是否已停止，请核对 Harness 原会话。")
        }
        if status != "pending" {
            let next = event["turn"].as_u64().context("桌面插件未返回有效回合")?;
            ensure!(
                turn.is_none_or(|old| next == old || (taken && next > old)),
                "桌面回合编号发生变化"
            );
            if turn != Some(next) {
                turn = Some(next);
                control.active_turn(&next.to_string());
                held = false;
            }
            let note = match status {
                "approval" => "请在原会话审批",
                "question" => "请在原会话回答",
                "running" if taken => "可在原会话补充指令",
                "running" => "运行中",
                "ready" | "held" => "可补充指令或交还",
                "done" => "已交还",
                "failed" => "回合已停止或失败",
                _ => bail!("未知桌面状态"),
            };
            let key = (next, note);
            if previous != Some(key) && status != "done" {
                record(log, json!({"turn":next,"status":status}))?;
                previous = Some(key);
            }
            if status == "failed" {
                bail!("Harness 回合已停止或失败，请核对原会话")
            }
            let running = !matches!(status, "ready" | "held" | "done");
            release = control.harness_status(format!("{title} · {note}"), running);
            if running {
                held = false;
            }
            if matches!(status, "ready" | "done") {
                let text = event["text"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .context("缺少最终答复")?;
                control.completed(text);
                held = true;
                if control.take_reply() {
                    record(log, json!({"turn":next,"status":"done"}))?;
                    return Ok(text.to_owned());
                }
            }
            if status == "held" {
                ensure!(held, "未收到待交还答复");
            }
        }
        let view = control.view();
        if view != last {
            announce(view.clone());
            last = view;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

pub async fn run(
    req: &AgentRequest,
    path: &Path,
    cancel: &AtomicBool,
    submitted: &mut bool,
    control: &Control,
    call: u32,
    announce: impl Fn(Option<View>),
) -> Result<String> {
    ensure!(
        matches!(
            req.model.as_deref().unwrap_or("").trim(),
            "" | "deepseek-flash"
        ),
        "桌面模式仅支持 deepseek-flash，请清除模型覆盖"
    );
    let mut log = RunLog::create(path)?;
    let endpoint = endpoint()?;

    // A completed reply waiting for the user must not expire. A subsequent
    // running turn still observes the original budget.
    let deadline = tokio::time::Instant::now() + req.timeout;
    let result = {
        let operation = dispatch(
            req, &mut log, submitted, endpoint, cancel, control, call, announce,
        );
        tokio::pin!(operation);
        tokio::select! {
            result = &mut operation => result,
            _ = async {
                tokio::time::sleep_until(deadline).await;
                while control.view().is_some_and(|v|v.phase == Phase::Ready) {
                    tokio::time::sleep(Duration::from_millis(150)).await;
                }
            } => Err(anyhow::anyhow!("等待桌面回复超时，请核对原会话")),
        }
    };
    if *submitted && !cancel.load(Ordering::Relaxed) {
        result.context("请先在 Harness 核对原会话，确认未重复执行后再决定是否重试")
    } else {
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;
    use tokio::process::Command;

    async fn roundtrip(mode: &str) {
        let mut child = Command::new("node")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../scripts/deepseek-desktop-fixture.mjs"
            ))
            .arg(mode)
            .kill_on_drop(true)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap()).lines();
        let line = stdout.next_line().await.unwrap().unwrap();
        let endpoint = serde_json::from_str(&line).unwrap();
        let cwd = std::env::temp_dir();
        let path = cwd.join(format!("ag-desktop-{}.log", Uuid::new_v4()));
        let mut log = RunLog::create(&path).unwrap();
        let req = AgentRequest {
            prompt: "test".into(),
            cwd,
            system: None,
            model: None,
            timeout: Duration::from_secs(10),
            bypass: false,
        };
        let control = Control::default();
        let cancel = AtomicBool::new(false);
        let mut submitted = false;
        let announce = |v: Option<View>| {
            let v = v.unwrap();
            if v.label.unwrap().contains("审批") {
                if mode == "stop" {
                    cancel.store(true, Ordering::Relaxed);
                } else {
                    control.open(&v.session_id, true).unwrap();
                }
            }
            if v.phase == Phase::Ready {
                assert_eq!(mode, "takeover");
                if v.turn_id == "2" {
                    assert!(control.handback(&v.session_id, "1").is_err());
                    assert_eq!(control.pending_reply().as_deref(), Some("updated"));
                }
                control.handback(&v.session_id, &v.turn_id).unwrap();
            }
        };
        let result = tokio::time::timeout(
            req.timeout,
            dispatch(
                &req,
                &mut log,
                &mut submitted,
                endpoint,
                &cancel,
                &control,
                1,
                announce,
            ),
        )
        .await
        .unwrap();
        assert!(submitted);
        drop(log);
        let trace = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        match mode {
            "stop" => {
                assert!(result.unwrap_err().to_string().contains("已接收停止请求"));
                assert!(trace.contains("cancel_requested"));
            }
            "takeover" => {
                assert_eq!(result.unwrap(), "updated");
                assert!(trace.contains("approval"));
                assert_eq!(trace.matches("\"status\":\"ready\"").count(), 2);
                assert!(!control.take_reply());
            }
            _ => assert_eq!(result.unwrap(), "first"),
        }
    }

    #[tokio::test]
    async fn desktop_handoff_rechecks_turn_before_releasing() {
        roundtrip("takeover").await;
    }
    #[tokio::test]
    async fn desktop_cancel_targets_session_awaiting_approval() {
        roundtrip("stop").await;
    }
    #[tokio::test]
    async fn desktop_reconnect_does_not_submit_again() {
        roundtrip("disconnect").await;
    }
    #[tokio::test]
    async fn desktop_auto_returns_without_takeover() {
        roundtrip("auto").await;
    }
}

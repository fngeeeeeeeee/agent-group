//! Opt-in, single-use dispatch to the signed-in DeepSeek Harness desktop host.
use crate::agent::{self, AgentRequest};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs::File,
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
    port: u16,
    greeting: String,
    token: String,
}

fn record(file: &mut File, value: Value) -> Result<()> {
    writeln!(file, "{value}")?;
    file.sync_data()?;
    Ok(())
}

async fn dispatch(
    req: &AgentRequest,
    log: &mut File,
    submitted: &mut bool,
    endpoint: Endpoint,
) -> Result<String> {
    let stream = TcpStream::connect(("127.0.0.1", endpoint.port))
        .await
        .context("请打开 DeepSeek Harness 并检查桌面插件")?;
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader.take(8 * 1024 * 1024)).lines();
    ensure!(
        Uuid::parse_str(&endpoint.greeting).is_ok()
            && lines.next_line().await?.as_deref() == Some(endpoint.greeting.as_str()),
        "桌面插件身份不匹配"
    );
    let id = Uuid::new_v4().to_string();
    let request =
        json!({"taskId":id,"cwd":req.cwd,"prompt":agent::merge_system(req),"token":endpoint.token});
    writer.write_all(format!("{request}\n").as_bytes()).await?;
    let mut accepted = false;
    let mut running = None;
    while let Some(line) = lines.next_line().await? {
        let event: Value = serde_json::from_str(&line)?;
        let turn = event["turn"].as_u64();
        match event["status"].as_str() {
            Some("prepared") if !*submitted && event["taskId"] == id => {
                let request_id = event["requestId"].as_str().context("缺少请求编号")?;
                Uuid::parse_str(request_id)?;
                ensure!(
                    event["sessionId"].as_str().is_some_and(|s| !s.is_empty()),
                    "缺少桌面会话编号"
                );
                record(
                    log,
                    json!({"taskId":id,"sessionId":event["sessionId"],"requestId":request_id,"status":"prepared"}),
                )?;
                *submitted = true;
                writer
                    .write_all(format!("{request_id}\n").as_bytes())
                    .await?;
            }
            Some("accepted") if *submitted && !accepted => {
                accepted = true;
                record(log, json!({"status":"accepted"}))?;
            }
            Some("running" | "done" | "failed") if accepted && turn.is_some() => {
                ensure!(running.is_none() || running == turn, "桌面回合编号发生变化");
                running = turn;
                record(log, json!({"turn":turn,"status":event["status"]}))?;
                if event["status"] == "failed" {
                    bail!("桌面回合未正常完成或缺少最终文本")
                }
                if event["status"] == "done" {
                    return Ok(event["text"]
                        .as_str()
                        .filter(|s| !s.trim().is_empty())
                        .context("桌面回合未返回文本")?
                        .to_owned());
                }
            }
            Some("error") if event["phase"] == "account" => {
                bail!("桌面账号模型不可用，请检查 Harness 登录及插件版本")
            }
            Some("error") => bail!("桌面插件未能完成操作，阶段 {}", event["phase"]),
            _ => bail!("桌面插件返回了未预期的事件"),
        }
    }
    bail!("桌面插件连接已断开")
}

pub async fn run(
    req: &AgentRequest,
    path: &Path,
    cancel: &AtomicBool,
    submitted: &mut bool,
) -> Result<String> {
    ensure!(
        matches!(
            req.model.as_deref().unwrap_or("").trim(),
            "" | "deepseek-flash"
        ),
        "桌面模式仅支持 deepseek-flash，请清除模型覆盖"
    );
    let mut log = File::create_new(path)?;
    let path = PathBuf::from(std::env::var_os("LOCALAPPDATA").context("无法定位本机配置")?)
        .join("agent-group/harness.json");
    let endpoint = serde_json::from_slice(&std::fs::read(path).context(
        "请打开 DeepSeek Harness 并启用 Agent Group 桌面插件，或关闭原生客户端接管后使用 CLI",
    )?)?;
    let result = tokio::select! {
        biased;
        _ = async { while !cancel.load(Ordering::Relaxed) { tokio::time::sleep(Duration::from_millis(100)).await; } } => Err(anyhow::anyhow!("已停止等待")),
        _ = tokio::time::sleep(req.timeout) => Err(anyhow::anyhow!("等待桌面回复超时")),
        result = dispatch(req, &mut log, submitted, endpoint) => result,
    };
    if *submitted {
        result.context("请先在 Harness 核对原会话，确认未重复执行后再决定是否重试")
    } else {
        result
    }
}

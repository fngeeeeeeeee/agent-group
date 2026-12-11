use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use tokio::time::{Instant, sleep};
use uuid::Uuid;

use crate::agent::{AgentRequest, merge_system};
use crate::config::AgentKind;
use crate::process::{self, CommandSpec};

use super::{Client, Control, Phase, Reply, View, bridge::EventBridge};

const PLUGIN_NAME: &str = "agent-group-native-events";
static INSTALL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn plugin_command(
    program: &Path,
    cwd: &Path,
    args: Vec<std::ffi::OsString>,
) -> Result<std::process::Output> {
    let spec = CommandSpec {
        program: program.to_owned(),
        cwd: cwd.to_owned(),
        args,
        stdin_data: None,
    };
    let result = tokio::time::timeout(
        Duration::from_secs(15),
        process::build_command(&spec).kill_on_drop(true).output(),
    )
    .await
    .context("Antigravity 插件命令超时")??;
    if !result.status.success() {
        bail!(
            "Antigravity 插件命令失败：{}",
            String::from_utf8_lossy(&result.stderr).trim()
        );
    }
    Ok(result)
}

async fn ensure_plugin(program: &Path, workspace: &Path, bridge: &EventBridge) -> Result<()> {
    let _lock = INSTALL.lock().await;
    let listed = plugin_command(
        program,
        workspace,
        ["plugin", "list", "--json"].map(Into::into).into(),
    )
    .await?;
    let installed: Vec<Value> =
        serde_json::from_slice(&listed.stdout).context("Antigravity 未返回插件列表")?;
    if let Some(plugin) = installed
        .iter()
        .find(|plugin| plugin["name"] == PLUGIN_NAME)
    {
        if plugin["enabled"] != true {
            bail!("请在 Antigravity 中启用 Agent 群聊事件插件");
        }
        return Ok(());
    }

    let path = bridge.dir.join(PLUGIN_NAME);
    fs::create_dir(&path)?;
    fs::write(
        path.join("plugin.json"),
        serde_json::to_vec(&json!({
            "name": PLUGIN_NAME,
            "displayName": "Agent 群聊",
            "version": "1.0.0",
            "description": "仅在 Agent 群聊发起的 Antigravity 终端里转发回合状态",
        }))?,
    )?;
    let hook = json!([{
        "type": "command", "command": super::bridge::hook_command("agy")?, "timeout": 5
    }]);
    fs::write(
        path.join("hooks.json"),
        serde_json::to_vec(&json!({
            "agent-group": { "SessionStart": hook, "PreInvocation": hook, "Stop": hook }
        }))?,
    )?;
    plugin_command(
        program,
        workspace,
        vec!["plugin".into(), "install".into(), path.into_os_string()],
    )
    .await?;
    Ok(())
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
    if !program
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        bail!("Antigravity 原生模式需要官方 agy.exe");
    }
    let bridge = EventBridge::new()?;
    ensure_plugin(program, &req.cwd, &bridge).await?;
    let mut log = File::create(log_path)?;
    let mut args = vec![
        "--log-file".into(),
        log_path.with_extension("terminal.log").into_os_string(),
    ];
    if req.bypass {
        args.push("--dangerously-skip-permissions".into());
    }
    if let Some(model) = &req.model {
        args.extend(["--model".into(), model.into()]);
    }
    args.extend(["-i".into(), merge_system(req).into()]);
    let spec = CommandSpec {
        program: program.to_owned(),
        cwd: req.cwd.clone(),
        args,
        stdin_data: None,
    };
    let mut command = process::console_command(&spec);
    command.env("AGENT_GROUP_AGY_RUN_ID", bridge.id.to_string());
    let started = Instant::now();
    let mut terminal = process::spawn_managed(command).context("无法启动 Antigravity 官方终端")?;
    *submitted = true;
    let pid = terminal.child.id().context("Antigravity 终端未启动")?;
    let mut session = None;
    let mut turn_id = Uuid::new_v4().to_string();
    let mut answer = None;
    let mut last_view = None;
    loop {
        if cancel.load(Ordering::Acquire) {
            bail!("群聊已终止");
        }
        for event in bridge.drain(&mut log)? {
            let Some(id) = event["conversationId"]
                .as_str()
                .filter(|id| Uuid::parse_str(id).is_ok())
            else {
                continue;
            };
            if session.is_none() {
                session = Some(id.to_owned());
                control.start(
                    View {
                        agent: AgentKind::Agy,
                        session_id: id.to_owned(),
                        turn_id: turn_id.clone(),
                        call,
                        phase: Phase::Running,
                        label: None,
                    },
                    Client::Console(pid),
                )?;
                last_view = control.view();
                announce(last_view.clone());
            }
            if session.as_deref() != Some(id) {
                continue;
            }
            match event["hookEventName"].as_str() {
                Some("PreInvocation") if answer.is_some() && event["invocationNum"] == 0 => {
                    turn_id = Uuid::new_v4().to_string();
                    control.active_turn(&turn_id);
                    answer = None;
                }
                Some("Stop") => {
                    let reason = event["terminationReason"].as_str();
                    if matches!(reason, Some("USER_CANCELED" | "ERROR")) {
                        bail!(
                            "Antigravity 原生客户端已停止：{}",
                            event["error"].as_str().unwrap_or("用户取消")
                        );
                    }
                    if event["fullyIdle"] == true {
                        if reason != Some("NO_TOOL_CALL") {
                            bail!(
                                "Antigravity 原生回合提前停止：{}",
                                reason.unwrap_or("原因未知")
                            );
                        }
                        let path = event["transcriptPath"]
                            .as_str()
                            .context("Antigravity 未提供对话日志")?;
                        let reply = final_text(Path::new(path), id)?;
                        control.completed(&reply);
                        answer = Some(reply);
                    }
                }
                _ => {}
            }
        }
        if terminal.child.try_wait()?.is_some() {
            bail!("Antigravity 官方终端已关闭");
        }
        if answer.is_none() && started.elapsed() >= req.timeout {
            if session.is_none() {
                bail!(
                    "Antigravity 未发出原生会话事件，请确认工作区允许加载事件插件并且 CLI 已登录"
                );
            }
            bail!("Antigravity 原生回合超过单次调用时限");
        }
        let view = control.view();
        if view != last_view {
            announce(view.clone());
            last_view = view;
        }
        if control.take_reply() {
            return Ok(Reply {
                text: answer.context("Antigravity 未返回可交还的回复")?,
                duration: started.elapsed(),
            });
        }
        sleep(Duration::from_millis(80)).await;
    }
}

fn final_text(path: &Path, id: &str) -> Result<String> {
    if !path.is_absolute()
        || path
            .file_name()
            .is_none_or(|name| name != "transcript.jsonl")
        || !path.components().any(|piece| piece.as_os_str() == id)
    {
        bail!("无法验证 Antigravity 对话日志路径");
    }
    let mut file = File::open(path)?;
    const LIMIT: u64 = 2 * 1024 * 1024;
    let offset = file.metadata()?.len().saturating_sub(LIMIT);
    file.seek(SeekFrom::Start(offset))?;
    let mut data = Vec::new();
    file.take(LIMIT).read_to_end(&mut data)?;
    let tail = String::from_utf8_lossy(&data);
    for line in tail.lines().rev() {
        let Ok(step) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if step["type"] == "USER_INPUT" {
            break;
        }
        if step["type"] == "PLANNER_RESPONSE"
            && step["source"] == "MODEL"
            && let Some(text) = step["content"]
                .as_str()
                .filter(|text| !text.trim().is_empty())
        {
            return Ok(text.to_owned());
        }
    }
    bail!("Antigravity 对话日志中没有本回合的最终答复")
}

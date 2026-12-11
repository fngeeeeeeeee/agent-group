use std::fs::{File, write};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use tokio::time::{Instant, sleep, timeout};
use uuid::Uuid;

use crate::agent::{AgentRequest, merge_system};
use crate::config::AgentKind;
use crate::process::{self, CommandSpec};

use super::{ClaudeResume, Client, Control, Phase, Reply, Terminal, View, bridge::EventBridge};

fn command(program: &Path, cwd: &Path, args: Vec<std::ffi::OsString>) -> CommandSpec {
    CommandSpec {
        program: program.to_owned(),
        cwd: cwd.to_owned(),
        args,
        stdin_data: None,
    }
}

fn background_id(stdout: &str) -> Option<String> {
    stdout.lines().find_map(|line| {
        let mut fields = line.split('·').map(str::trim);
        if fields.next()? != "backgrounded" {
            return None;
        }
        let id = fields.next()?;
        (id.len() >= 8 && id.len() <= 36 && id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-'))
            .then(|| id.to_owned())
    })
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
        bail!("Claude 原生模式需要官方 claude.exe。请在成员设置中选择本机的原生可执行文件");
    }
    let bridge = EventBridge::new()?;
    let settings = bridge.dir.join("settings.json");
    let hook =
        json!([{ "hooks": [{ "type": "command", "command": bridge.command()?, "timeout": 5 }] }]);
    write(
        &settings,
        serde_json::to_vec(&json!({
            "worktree": { "bgIsolation": "none" },
            "hooks": {
                "SessionStart": hook, "UserPromptSubmit": hook, "Stop": hook, "StopFailure": hook, "SessionEnd": hook
            },
        }))?,
    )?;

    let start = Instant::now();
    let mut args = vec![
        "--bg".into(),
        "--settings".into(),
        settings.into_os_string(),
        "--name".into(),
        format!("agent-group-{}", bridge.id.simple()).into(),
    ];
    if req.bypass {
        args.push("--dangerously-skip-permissions".into());
    }
    if let Some(model) = &req.model {
        args.extend(["--model".into(), model.into()]);
    }
    args.extend(["--".into(), merge_system(req).into()]);
    let initial = command(program, &req.cwd, args);
    // The official supervisor belongs to Claude, so its process tree must not
    // be made a child of the per-command Job Object.
    let output = timeout(
        req.timeout.min(Duration::from_secs(35)),
        process::build_command(&initial).kill_on_drop(true).output(),
    )
    .await??;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    write(
        log_path.with_extension("launch.log"),
        format!("{stdout}\n{stderr}"),
    )?;
    let Some(id) = background_id(&stdout) else {
        bail!(
            "Claude 后台会话未返回 ID，请确认 CLI 支持 --bg、当前目录已在 Claude 信任列表中并且已登录。{}",
            stderr.trim()
        );
    };
    *submitted = true;
    let run = ClaudeSession {
        id,
        program: program.to_owned(),
        cwd: req.cwd.clone(),
    };
    let result = observe(
        &run,
        &bridge,
        req,
        log_path,
        control,
        call,
        cancel,
        &mut announce,
        start,
        false,
    )
    .await;
    if result.is_err() {
        // Only stop the supervisor's specific background session. The vendor owns its other jobs.
        let spec = command(program, &req.cwd, vec!["stop".into(), run.id.into()]);
        let _ = timeout(
            Duration::from_secs(4),
            process::build_command(&spec).output(),
        )
        .await;
    }
    result
}

pub(crate) async fn resume(
    program: &Path,
    source: ClaudeResume,
    req: &AgentRequest,
    log_path: &Path,
    control: &Control,
    call: u32,
    cancel: &AtomicBool,
    mut announce: impl FnMut(Option<View>),
) -> Result<Reply> {
    let bridge = EventBridge::reopen(&source.bridge_id)?;
    let run = ClaudeSession {
        id: source.session_id,
        program: program.to_owned(),
        cwd: req.cwd.clone(),
    };
    if !matches!(
        run.state().await.as_deref(),
        Some("working" | "blocked" | "done")
    ) {
        bail!("Claude 后台会话已结束或无法连接，可以手动重试");
    }
    let result = observe(
        &run,
        &bridge,
        req,
        log_path,
        control,
        call,
        cancel,
        &mut announce,
        Instant::now(),
        true,
    )
    .await;
    if result.is_err() {
        let spec = command(program, &req.cwd, vec!["stop".into(), run.id.into()]);
        let _ = timeout(
            Duration::from_secs(4),
            process::build_command(&spec).output(),
        )
        .await;
    }
    result
}

struct ClaudeSession {
    id: String,
    program: PathBuf,
    cwd: PathBuf,
}

impl ClaudeSession {
    async fn state(&self) -> Option<String> {
        let spec = command(
            &self.program,
            &self.cwd,
            vec!["agents".into(), "--all".into(), "--json".into()],
        );
        let output = timeout(
            Duration::from_secs(2),
            process::build_command(&spec).kill_on_drop(true).output(),
        )
        .await
        .ok()?
        .ok()?;
        let jobs: Vec<Value> = serde_json::from_slice(&output.stdout).ok()?;
        let job = jobs.iter().find(|job| job["id"] == self.id)?;
        job["state"].as_str().map(str::to_owned)
    }
}

async fn observe(
    run: &ClaudeSession,
    bridge: &EventBridge,
    req: &AgentRequest,
    log_path: &Path,
    control: &Control,
    call: u32,
    cancel: &AtomicBool,
    announce: &mut impl FnMut(Option<View>),
    started: Instant,
    reconnecting: bool,
) -> Result<Reply> {
    let mut turn_id = Uuid::new_v4().to_string();
    control.start(
        View {
            agent: AgentKind::Claude,
            session_id: run.id.clone(),
            turn_id: turn_id.clone(),
            call,
            phase: if reconnecting {
                Phase::TakenOver
            } else {
                Phase::Running
            },
            label: None,
        },
        Client::Terminal(Terminal {
            command: command(
                &run.program,
                &run.cwd,
                vec!["attach".into(), run.id.clone().into()],
            ),
            secret: None,
        }),
    )?;
    control.remember_claude(ClaudeResume {
        session_id: run.id.clone(),
        bridge_id: bridge.id.to_string(),
    });
    if reconnecting {
        control.open(&run.id, false)?;
    }
    let mut log = File::create(log_path)?;
    let mut view = control.view();
    announce(view.clone());
    let mut answer = None;
    let mut native_session: Option<String> = None;
    let mut state_at = Instant::now();

    loop {
        if cancel.load(Ordering::Acquire) {
            bail!("群聊已终止");
        }
        for event in bridge.drain(&mut log)? {
            let Some(session) = event["session_id"].as_str() else {
                continue;
            };
            if native_session.get_or_insert_with(|| session.to_owned()) != session {
                continue;
            }
            match event["hook_event_name"].as_str() {
                Some("UserPromptSubmit") => {
                    turn_id = Uuid::new_v4().to_string();
                    control.active_turn(&turn_id);
                    answer = None;
                }
                Some("StopFailure") | Some("SessionEnd") => {
                    bail!("Claude 原生客户端已停止当前任务")
                }
                Some("Stop") => {
                    if let Some(text) = event["last_assistant_message"]
                        .as_str()
                        .filter(|text| !text.trim().is_empty())
                    {
                        answer = Some(text.to_owned());
                        control.completed(text);
                    }
                }
                _ => {}
            }
        }
        if answer.is_none() && started.elapsed() >= req.timeout {
            bail!("Claude 原生回合超过单次调用时限");
        }
        if state_at.elapsed() >= Duration::from_secs(2) {
            if matches!(run.state().await.as_deref(), Some("stopped" | "failed")) {
                writeln!(log, "[supervisor] 会话已停止或失败")?;
                bail!("Claude 原生客户端已停止当前任务");
            }
            state_at = Instant::now();
        }
        let next = control.view();
        if next != view {
            announce(next.clone());
            view = next;
        }
        if control.take_reply() {
            return Ok(Reply {
                text: answer.context("Claude 未返回可交还的回复")?,
                duration: started.elapsed(),
            });
        }
        sleep(Duration::from_millis(80)).await;
    }
}

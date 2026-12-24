//! 群聊编排：Leader 派活，成员执行，回复首行的 @ 决定下一位。
//! 会话句柄放在 `Sessions` 里，暂停 / 继续 / 终止由命令操作。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::agent::{self, AgentRequest};
use crate::config::{AgentKind, Limits};
use crate::history::{Recorder, SessionState};
use crate::mention::{self, RouteReason};
use crate::native;
use crate::process;
use crate::prompt;
use crate::workspace::Workspace;

mod delivery;
mod parallel;
pub(crate) mod recovery;
pub(crate) use delivery::management;
pub use parallel::{ParallelState, ParallelTask};

pub const EVENT_NAME: &str = "agent-group:event";

pub use crate::config::MemberConfig as MemberSpec;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatStart {
    pub group_id: String,
    pub workspace: String,
    pub task: String,
    pub members: Vec<MemberSpec>,
    pub max_rounds: u32,
    pub max_calls: u32,
    pub per_call_timeout_secs: u64,
    pub max_duration_secs: u64,
    #[serde(default)]
    pub bypass: bool,
    #[serde(default)]
    pub native_clients: bool,
}

#[derive(Debug, Deserialize)]
pub struct ChatRetry {
    pub group_id: String,
    pub workspace: String,
    pub members: Vec<MemberSpec>,
    #[serde(flatten)]
    pub limits: Limits,
    pub bypass: bool,
    #[serde(default)]
    pub native_clients: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetryCheckpoint {
    job: ChatStart,
    call: RetryCall,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RetryCall {
    #[serde(default)]
    pending_dispatch: bool,
    #[serde(default)]
    instance_id: String,
    agent: AgentKind,
    sender: String,
    message: String,
    rounds: u32,
    calls: u32,
    elapsed: Duration,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    completed_reply: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    claude_resume: Option<native::ClaudeResume>,
}

mod events;
mod executor;
mod retry;
mod router;
mod session;

pub use events::GroupEvent;
use events::{Sink, emit, emit_board, say, set_state};
use executor::{read_headless_reply, run};
use retry::set_retryable_failure;
pub use retry::{recover_native, resume_batch, retry};
use router::{resolve_name, route_reply};

#[derive(Clone)]
struct Handle {
    cancel: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    native: Arc<native::Control>,
    parallel_retry: Arc<Mutex<parallel::RetryChoice>>,
}

/// 正在跑的群会话。一个群同时只允许一次会话。
#[derive(Clone, Default)]
pub struct Sessions {
    inner: Arc<Mutex<HashMap<String, Handle>>>,
}

pub fn start(app: AppHandle, sessions: Sessions, job: ChatStart) -> Result<(), String> {
    validate(&job)?;
    if let Some(token) = mention::extract_target(&job.task) {
        resolve_name(&job, &token)?;
    }
    let ws = Workspace::for_group(&job.workspace, &job.group_id)
        .map_err(|e| format!("无法确定群工作目录：{e}"))?;
    let handle = sessions.begin(&job.group_id)?;
    let gid = job.group_id.clone();
    let recorder = match Recorder::start(&gid, &ws, &job) {
        Ok(recorder) => recorder,
        Err(error) => {
            sessions.end(&gid);
            return Err(format!("无法保存会话：{error:#}"));
        }
    };
    launch(app, sessions, job, handle, recorder, None);
    Ok(())
}

fn launch(
    app: AppHandle,
    sessions: Sessions,
    job: ChatStart,
    handle: Handle,
    recorder: Recorder,
    retry: Option<RetryCall>,
) {
    let gid = job.group_id.clone();
    tauri::async_runtime::spawn(async move {
        run(
            Sink::App {
                app,
                recorder: Arc::new(Mutex::new(recorder)),
            },
            job,
            handle,
            retry,
        )
        .await;
        sessions.end(&gid);
    });
}

fn validate(job: &ChatStart) -> Result<(), String> {
    if !PathBuf::from(&job.workspace).is_dir() {
        return Err(format!("工作文件夹不存在：{}", job.workspace));
    }
    if job.members.is_empty() {
        return Err("这个群还没有成员".into());
    }
    let leaders = job.members.iter().filter(|m| m.is_leader).count();
    if leaders != 1 {
        return Err(format!("群里必须且只能有 1 个 Leader，当前有 {leaders} 个"));
    }
    crate::config::validate_instances(&job.members).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests;

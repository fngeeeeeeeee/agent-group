//! 每个群单独保存桌面会话。工作区的 Markdown 仍供 agent 阅读。

use std::fs::{self, File, OpenOptions};
use std::io;
#[cfg(test)]
mod sqlite_tests;
mod store;
mod recovery;
mod legacy;
mod transition;
mod view;
use legacy::read_legacy;
pub use view::load;
#[cfg(test)]
use legacy::parse_legacy;
#[cfg(test)]
use view::load_at;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use chrono::{Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use serde::{Deserialize, Serialize};

use crate::config::{self, AgentKind};
use crate::orchestrator::{ChatStart, GroupEvent, ParallelState, ParallelTask, RetryCheckpoint};
use crate::workspace::{ARCHIVE_MARKER, Workspace};

const VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    #[default]
    Idle,
    Running,
    Paused,
    Done,
    Stopped,
    Error,
    Interrupted,
    WaitingDecision,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum MessageKind {
    User,
    Agent,
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Message {
    kind: MessageKind,
    ts: i64,
    from: String,
    agent_id: Option<AgentKind>,
    #[serde(default)]
    instance_id: Option<String>,
    role: Option<String>,
    text: String,
    meta: Option<String>,
    error: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Usage {
    rounds: u32,
    calls: u32,
    elapsed_secs: u64,
}

#[derive(Debug, Serialize, Deserialize)]
struct Turn {
    from: AgentKind,
    to: Option<AgentKind>,
    round: u32,
    call: u32,
    reason: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct History {
    version: u32,
    group_id: String,
    state: SessionState,
    #[serde(default, skip_serializing)]
    messages: Vec<Message>,
    #[serde(default)]
    run_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    job: Option<ChatStart>,
    #[serde(default)]
    serial: Option<ParallelTask>,
    #[serde(skip)]
    tasks: Vec<ParallelTask>,
    #[serde(default)]
    batch_pending: bool,
    usage: Usage,
    turn: Option<Turn>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_native: Option<crate::native::View>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    native_continuation: Option<Box<RetryCheckpoint>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    retry: Option<Box<RetryCheckpoint>>,
}

#[derive(Debug, Serialize)]
pub struct HistoryView {
    state: SessionState,
    messages: Vec<Message>,
    usage: Usage,
    turn: Option<Turn>,
    can_retry: bool,
    parallel_tasks: Vec<ParallelTask>,
    archived_batch: bool,
    pending_dispatch: bool,
    pending_native: Option<crate::native::View>,
}

impl History {
    fn empty(group_id: &str) -> Self {
        Self {
            version: VERSION,
            group_id: group_id.into(),
            state: SessionState::Idle,
            messages: Vec::new(),
            job: None,
            serial: None,
            run_id: String::new(),
            tasks: vec![],
            batch_pending: false,
            usage: Usage::default(),
            turn: None,
            last_native: None,
            native_continuation: None,
            retry: None,
        }
    }
}

fn archive_dir() -> PathBuf {
    config::config_path().with_file_name("sessions")
}

fn archive_path(dir: &Path, group_id: &str) -> PathBuf {
    dir.join(crate::workspace::group_key(group_id) + ".json")
}

fn read_json(path: &Path, group_id: &str) -> Result<Option<History>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("无法读取会话存档 {}", path.display())),
    };
    let history: History = serde_json::from_slice(&bytes)
        .with_context(|| format!("无法解析会话存档 {}", path.display()))?;
    if history.version != VERSION || history.group_id != group_id {
        bail!("会话存档的版本或群 ID 不匹配：{}", path.display());
    }
    Ok(Some(history))
}

impl History {
    fn has_batch(&self) -> bool {
        self.batch_pending
            && self.job.is_some()
            && !self.tasks.is_empty()
            && matches!(
                self.state,
                SessionState::WaitingDecision | SessionState::Paused | SessionState::Running
            )
    }

    fn mark_uncertain(&mut self) {
        for t in &mut self.tasks {
            if matches!(t.state, ParallelState::Running | ParallelState::Queued) {
                t.state = ParallelState::Unconfirmed;
                t.detail = Some(if t.attempt == 0 {
                    "尚未派发，请手动选择是否执行。".into()
                } else {
                    "上次执行状态不明。请先检查工作目录和日志，再决定是否执行。".into()
                });
            }
        }
    }

    fn has_interrupted_retry(&self) -> bool {
        (matches!(self.state, SessionState::Running | SessionState::Paused)
            || (self.state == SessionState::WaitingDecision
                && (self.serial.as_ref().is_some_and(|t| t.state == ParallelState::Unconfirmed)
                    || self.retry.as_deref().is_some_and(RetryCheckpoint::pending_dispatch))))
            && self.retry.is_some()
            && self.native_continuation.is_none()
    }
}

pub struct Recorder {
    db: rusqlite::Connection,
    saved: usize,
    history: History,
    _lock: File,
    warned: bool,
}

impl Recorder {
    pub(crate) fn cleanup_guard(group_id: &str) -> Result<Self> {
        let recorder = Self::open(&archive_dir(), group_id)?;
        let h = &recorder.history;
        anyhow::ensure!(!h.has_batch() && h.retry.is_none() && h.native_continuation.is_none()
            && !matches!(h.state, SessionState::Running | SessionState::Paused | SessionState::WaitingDecision),
            "有运行中或待恢复的会话，请先完成或结束任务");
        Ok(recorder)
    }

    pub fn start(group_id: &str, workspace: &Workspace, job: &ChatStart) -> Result<Self> {
        let mut recorder = Self::open(&archive_dir(), group_id)?;
        let history = &mut recorder.history;
        anyhow::ensure!(
            !history.has_batch()
                && history.state != SessionState::WaitingDecision
                && !history.has_interrupted_retry()
                && history.native_continuation.is_none(),
            "此群有未处理的存档，请先核对、交还或结束任务"
        );
        if history.state == SessionState::Idle && history.messages.is_empty() {
            history.messages = read_legacy(workspace)?;
        }
        history.run_id = uuid::Uuid::new_v4().to_string();
        history.job = Some(job.clone());
        history.serial = None;
        history.tasks.clear();
        history.batch_pending = false;
        history.state = SessionState::Running;
        history.usage = Usage::default();
        history.turn = None;
        history.last_native = None;
        history.native_continuation = None;
        history.retry = None;
        history.messages.push(Message {
            kind: MessageKind::User,
            ts: Local::now().timestamp_millis(),
            from: "你".into(),
            agent_id: None,
            instance_id: None,
            role: None,
            text: job.task.clone(),
            meta: None,
            error: false,
        });
        recorder.save()?;
        Ok(recorder)
    }

    pub fn open_batch(
        group_id: &str,
    ) -> Result<(Self, ChatStart, Vec<ParallelTask>, u32, u32, u64)> {
        let mut recorder = Self::open(&archive_dir(), group_id)?;
        let h = &mut recorder.history;
        anyhow::ensure!(h.has_batch(), "没有待恢复的并行任务");
        h.mark_uncertain();
        let job = h.job.clone().context("缺少批次上下文")?;
        let tasks = h.tasks.clone();
        let Usage {
            rounds,
            calls,
            elapsed_secs,
        } = h.usage;
        Ok((recorder, job, tasks, rounds, calls, elapsed_secs))
    }

    pub fn open_retry(group_id: &str) -> Result<(Self, RetryCheckpoint)> {
        let recorder = Self::open(&archive_dir(), group_id)?;
        if !matches!(
            recorder.history.state,
            SessionState::Error | SessionState::WaitingDecision
        ) && !recorder.history.has_interrupted_retry()
        {
            bail!("当前会话没有可重试的失败调用");
        }
        let checkpoint = recorder
            .history
            .retry
            .clone()
            .context("找不到失败调用的重试存档")?;
        Ok((recorder, *checkpoint))
    }

    pub fn begin_retry(&mut self) -> Result<()> {
        self.history.state = SessionState::Running;
        self.save()
    }

    pub fn end_native_failure(group_id: &str) -> Result<()> {
        let mut recorder = Self::open(&archive_dir(), group_id)?;
        if recorder.history.state != SessionState::WaitingDecision
            && !recorder.history.has_interrupted_retry()
            && !recorder.history.has_batch()
        {
            bail!("会话已经切换");
        }
        recorder.history.state = SessionState::Stopped;
        recorder.history.batch_pending = false;
        recorder.history.job = None;
        recorder.history.retry = None;
        recorder.save()
    }

    pub fn open_native_continuation(
        group_id: &str,
        session_id: &str,
        turn_id: &str,
    ) -> Result<(Self, RetryCheckpoint)> {
        let recorder = Self::open(&archive_dir(), group_id)?;
        if !matches!(
            recorder.history.state,
            SessionState::Running | SessionState::Paused
        ) || recorder
            .history
            .last_native
            .as_ref()
            .is_none_or(|session| session.session_id != session_id || session.turn_id != turn_id)
        {
            bail!("没有可交还的原生会话存档");
        }
        let checkpoint = recorder
            .history
            .native_continuation
            .clone()
            .context("存档里没有待交还答复")?;
        Ok((recorder, *checkpoint))
    }

    pub fn begin_native_continuation(&mut self) -> Result<()> {
        self.history.state = SessionState::Running;
        self.save()
    }

    fn open(dir: &Path, group_id: &str) -> Result<Self> {
        fs::create_dir_all(dir).context("无法创建会话存档目录")?;
        let path = archive_path(dir, group_id);
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("lock"))
            .context("无法打开会话存档锁")?;
        lock.try_lock()
            .context("无法锁定会话存档，可能有另一个窗口正在运行这个群")?;

        let mut db = crate::storage::open(dir)?;
        let history =
            store::read(&mut db, &path, group_id)?.unwrap_or_else(|| History::empty(group_id));
        Ok(Self {
            db,
            saved: history.messages.len(),
            history,
            _lock: lock,
            warned: false,
        })
    }

    pub fn record(&mut self, event: &GroupEvent) -> Option<String> {
        if !self.history.apply(event) {
            return None;
        }
        if let Err(e) = self.save() {
            if !self.warned {
                self.warned = true;
                return Some(format!("会话存档写入失败，重启后可能缺少最新进度：{e:#}"));
            }
        }
        None
    }

    pub fn group_id(&self) -> &str {
        &self.history.group_id
    }

    /// The newest user message starts this job, even after a restart or workspace change.
    pub fn recent_replies(&self) -> impl Iterator<Item = (&str, &str)> {
        self.history.messages.iter().rev()
            .take_while(|m| !matches!(m.kind, MessageKind::User))
            .filter(|m| matches!(m.kind, MessageKind::Agent) && !m.error)
            .map(|m| (m.from.as_str(), m.text.as_str()))
    }

    pub fn saved_latest(&self) -> bool {
        !self.warned
    }

    fn save(&mut self) -> Result<()> {
        store::save(&mut self.db, &self.history, self.saved)?;
        self.saved = self.history.messages.len();
        self.warned = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests;

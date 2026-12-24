//! 每个群单独保存桌面会话。工作区的 Markdown 仍供 agent 阅读。

use std::fs::{self, File, OpenOptions};
use std::io;
#[cfg(test)]
mod sqlite_tests;
mod store;
mod recovery;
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

pub fn load(group_id: &str, workspace: &str) -> Result<HistoryView> {
    load_at(&archive_dir(), group_id, workspace)
}

fn load_at(dir: &Path, group_id: &str, workspace: &str) -> Result<HistoryView> {
    let mut db = crate::storage::open(dir)?;
    let mut history = match store::read(&mut db, &archive_path(dir, group_id), group_id)? {
        Some(history) => history,
        None => {
            let mut history = History::empty(group_id);
            if !workspace.is_empty() {
                history.messages = read_legacy(&Workspace::for_group(workspace, group_id)?)?;
                if !history.messages.is_empty() {
                    let mut recorder = Recorder::open(dir, group_id)?;
                    if recorder.history.state == SessionState::Idle
                        && recorder.history.messages.is_empty()
                    {
                        recorder.history.messages = history.messages;
                        recorder.save()?;
                    }
                    history = recorder.history;
                }
            }
            history
        }
    };
    if matches!(history.state, SessionState::Running | SessionState::Paused) {
        // Re-read under the writer lock. A live window may have advanced since our first read.
        match Recorder::open(dir, group_id) {
            Ok(mut recorder) => {
                if recorder.history.recover_interruption() {
                    recorder.save()?;
                }
                history = recorder.history;
            }
            Err(e) if matches!(e.downcast_ref::<fs::TryLockError>(), Some(fs::TryLockError::WouldBlock)) => {}
            Err(e) => return Err(e),
        }
    }
    let pending_dispatch = history.retry.as_deref().is_some_and(RetryCheckpoint::pending_dispatch);
    let archived_batch = history.has_batch();
    history.mark_uncertain();
    let interrupted_retry = history.has_interrupted_retry();
    if matches!(history.state, SessionState::Running | SessionState::Paused)
        || (history.state == SessionState::WaitingDecision && history.retry.is_none())
    {
        history.state = if interrupted_retry || archived_batch {
            SessionState::WaitingDecision
        } else {
            SessionState::Interrupted
        };
    }
    if archived_batch {
        history.messages.push(Message{kind:MessageKind::System,ts:Local::now().timestamp_millis(),
            from:"系统".into(),agent_id:None,instance_id:None,role:None,meta:None,error:true,
            text:"上次并行任务尚未汇总。已完成的结果已保留，请在运行记录中核对未完成项，再手动继续或结束。".into()});
    } else if pending_dispatch {
        let target = history.retry.as_deref().and_then(RetryCheckpoint::member)
            .map(|m| m.name.as_str()).unwrap_or("下一位成员");
        history.messages.push(Message {
            kind: MessageKind::System, ts: Local::now().timestamp_millis(),
            from:"系统".into(), agent_id:None, instance_id:None, role:None, meta:None, error:false,
            text: format!("任务在派发前中断。「{target}」尚未收到这次调用。点击「继续派发」从这里继续，已保存的回复不会重跑。"),
        });
    } else if interrupted_retry {
        history.messages.push(Message {
            kind: MessageKind::System,
            ts: Local::now().timestamp_millis(),
            from: "系统".into(),
            agent_id: None,
            instance_id: None,
            role: None,
            text: "上次调用被中断，执行结果待确认。请先检查工作目录和运行日志，再决定重试或结束。"
                .into(),
            meta: None,
            error: true,
        });
    }
    let pending_native =
        if history.state == SessionState::Interrupted && history.native_continuation.is_some() {
            history.last_native
        } else {
            None
        };
    Ok(HistoryView {
        state: history.state,
        messages: history.messages,
        usage: history.usage,
        turn: history.turn,
        can_retry: matches!(
            history.state,
            SessionState::Error | SessionState::WaitingDecision
        ) && history.retry.is_some(),
        pending_native,
        parallel_tasks: history.tasks,
        archived_batch,
        pending_dispatch,
    })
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
        match event {
            GroupEvent::State { state, retry, .. } => {
                self.history.state = *state;
                if matches!(state, SessionState::Done | SessionState::Stopped) {
                    self.history.batch_pending = false;
                    self.history.job = None;
                }
                if let Some(task) = &mut self.history.serial
                    && task.state == ParallelState::Running
                    && matches!(
                        state,
                        SessionState::Error | SessionState::WaitingDecision | SessionState::Stopped
                    )
                {
                    task.elapsed_ms = task.started_ms.map(|ms| (Local::now().timestamp_millis() - ms).max(0));
                    task.state = if *state == SessionState::Stopped {
                        ParallelState::Cancelled
                    } else {
                        ParallelState::Failed
                    };
                    task.detail = self
                        .history
                        .messages
                        .last()
                        .filter(|m| m.error)
                        .map(|m| m.text.clone());
                }
                if !matches!(state, SessionState::Running | SessionState::Paused) {
                    self.history.retry = retry.clone();
                    self.history.native_continuation = None;
                }
            }
            GroupEvent::Message {
                from,
                agent,
                role,
                text,
                meta,
                error,
                ..
            } => {
                // Commit the reply, task result and checkpoint retirement in one transaction.
                if agent.is_some() {
                    let task = if self.history.batch_pending {
                        self.history
                            .tasks
                            .iter_mut()
                            .find(|t| t.member == *from && t.state == ParallelState::Running)
                    } else {
                        self.history.serial.as_mut()
                    };
                    if let Some(task) = task {
                        if task.elapsed_ms.is_none() {
                            task.elapsed_ms = task.started_ms.map(|ms| (Local::now().timestamp_millis() - ms).max(0));
                        }
                        task.state = ParallelState::Succeeded;
                        task.output_seq = Some(self.history.messages.len());
                        if self.history.batch_pending {
                            task.reply = Some(text.clone());
                        }
                    }
                    self.history.retry = None;
                    self.history.native_continuation = None;
                }
                self.history.messages.push(Message {
                    kind: if agent.is_some() {
                        MessageKind::Agent
                    } else {
                        MessageKind::System
                    },
                    ts: Local::now().timestamp_millis(),
                    from: from.clone(),
                    agent_id: *agent,
                    instance_id: self.history.job.as_ref().and_then(|j|j.members.iter().find(|m|m.name==*from && Some(m.cli)==*agent)).map(|m|m.instance_id.clone()),
                    role: role.map(str::to_owned),
                    text: text.clone(),
                    meta: meta.clone(),
                    error: *error,
                });
            }
            GroupEvent::Usage {
                rounds,
                calls,
                elapsed_secs,
                ..
            } => {
                self.history.usage = Usage {
                    rounds: *rounds,
                    calls: *calls,
                    elapsed_secs: *elapsed_secs,
                };
            }
            GroupEvent::Turn {
                from,
                to,
                round,
                call,
                reason,
                attempt,
                ..
            } => {
                if let Some((checkpoint, log, retry)) = attempt {
                    self.history.batch_pending = false;
                    self.history.retry = Some(checkpoint.clone());
                    let previous = self
                        .history
                        .serial
                        .take()
                        .filter(|t| *retry && t.state != ParallelState::Succeeded);
                    let id = previous
                        .as_ref()
                        .map(|t| t.id.clone())
                        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
                    self.history.serial = Some(ParallelTask {
                        delivery: None,
                        started_ms: Some(Local::now().timestamp_millis()),
                        elapsed_ms: None,
                        previous_dirs: vec![],
                        id,
                        member: checkpoint.member().map(|m|m.name.clone()).unwrap_or_else(||from.label().into()),
                        instance_id: checkpoint.member().map(|m|m.instance_id.clone()).unwrap_or_default(),
                        native: None,
                        task: checkpoint.assignment().to_owned(),
                        state: ParallelState::Running,
                        detail: None,
                        attempt: previous.map_or(1, |t| t.attempt + 1),
                        log: Some(log.clone()),
                        reply: None,
                        output_seq: None,
                    });
                }
                if *reason == "thinking"
                    && let Some(retry) = &mut self.history.retry
                {
                    retry.reserve_attempt(*call);
                }
                self.history.turn = Some(Turn {
                    from: *from,
                    to: *to,
                    round: *round,
                    call: *call,
                    reason: (*reason).into(),
                });
            }
            GroupEvent::Native {
                session,
                continuation,
                ..
            } => {
                if let Some(session) = session {
                    self.history.last_native = Some(session.clone());
                    self.history.native_continuation = continuation.clone();
                }
            }
            GroupEvent::Parallel { tasks, calls, .. } => {
                self.history.usage.calls = *calls;
                let previous = std::mem::replace(&mut self.history.tasks, tasks.clone());
                for task in &mut self.history.tasks {
                    task.output_seq = previous
                        .iter()
                        .find(|t| t.id == task.id)
                        .and_then(|t| t.output_seq);
                }
                self.history.batch_pending = true;
            }
            GroupEvent::Agent { .. } | GroupEvent::Board { .. } => return None,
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

fn read_legacy(workspace: &Workspace) -> Result<Vec<Message>> {
    match fs::read_to_string(workspace.chat_path()) {
        Ok(md) => Ok(parse_legacy(&md)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e).context("无法读取旧版群聊记录 chat.md"),
    }
}

fn parse_legacy(md: &str) -> Vec<Message> {
    let mut messages = Vec::<Message>::new();
    let mut date = md
        .lines()
        .nth(1)
        .and_then(|line| line.strip_prefix("- session: "))
        .and_then(|line| line.split_once(" | task: "))
        .and_then(|(stamp, _)| NaiveDateTime::parse_from_str(stamp, "%Y-%m-%dT%H:%M:%S").ok())
        .map(|stamp| stamp.date())
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(1970, 1, 1).unwrap());
    let mut previous_time = None;
    for line in md.lines().take_while(|line| *line != ARCHIVE_MARKER) {
        let header = line.strip_prefix("## ").and_then(|line| {
            let (stamp, author) = line.split_once(' ')?;
            let time = NaiveTime::parse_from_str(stamp, "%H:%M:%S").ok()?;
            (!author.is_empty()).then_some((time, author))
        });
        if let Some((time, author)) = header {
            if previous_time.is_some_and(|previous| time < previous) {
                date = date.succ_opt().unwrap_or(date);
            }
            previous_time = Some(time);
            let ts = Local
                .from_local_datetime(&date.and_time(time))
                .earliest()
                .map(|time| time.timestamp_millis())
                .unwrap_or_else(|| date.and_time(time).and_utc().timestamp_millis());
            let (kind, agent_id) = match author {
                "你" | "用户" => (MessageKind::User, None),
                "系统" => (MessageKind::System, None),
                name => {
                    let agent_id = match name {
                        "Claude" | "Claude Code" => Some(AgentKind::Claude),
                        "Codex" => Some(AgentKind::Codex),
                        "Antigravity" => Some(AgentKind::Agy),
                        "DeepSeek" | "DeepSeek Harness" => Some(AgentKind::Dsh),
                        _ => None,
                    };
                    (MessageKind::Agent, agent_id)
                }
            };
            messages.push(Message {
                kind,
                ts,
                from: author.into(),
                instance_id: None,
                agent_id,
                role: None,
                text: String::new(),
                meta: None,
                error: false,
            });
        } else if let Some(message) = messages.last_mut() {
            message.text.push_str(line);
            message.text.push('\n');
        }
    }
    for message in &mut messages {
        message.text = message.text.trim_matches('\n').to_owned();
    }
    messages
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_stops_at_latest_request_and_omits_failures() {
        let dir = tempfile::tempdir().unwrap();
        let mut recorder = Recorder::open(dir.path(), "summary").unwrap();
        for (kind, text, error) in [
            ("agent", "old workspace", false), ("user", "current", false),
            ("agent", "part one", false), ("system", "diagnostic", false),
            ("agent", "failed log", true), ("agent", "part two", false),
        ] {
            recorder.history.messages.push(serde_json::from_value(serde_json::json!({
                "kind":kind, "text":text, "ts":1, "from":"A", "error":error
            })).unwrap());
        }
        recorder.save().unwrap();
        drop(recorder); // 模拟退出后重新打开，释放当前群的独占锁。
        let loaded = Recorder::open(dir.path(), "summary").unwrap();
        assert_eq!(loaded.recent_replies().collect::<Vec<_>>(), [("A","part two"), ("A","part one")]);
    }

    #[test]
    fn interrupted_recovery_keeps_checkpoint_until_reply_is_saved() {
        let dir = std::env::temp_dir().join(format!("group-test-{}", uuid::Uuid::new_v4()));
        let mut recorder = Recorder::open(&dir, "g").unwrap();
        let mut data = serde_json::json!({
            "job": {"group_id":"g", "workspace":"ws", "task":"test", "members":[],
                "max_rounds":3, "max_calls":5, "per_call_timeout_secs":60, "max_duration_secs":90},
            "call": {"agent":"codex", "sender":"user", "message":"test", "rounds":1,
                "calls":1, "elapsed":{"secs":2,"nanos":0}}
        });
        recorder.history.retry = Some(serde_json::from_value(data.clone()).unwrap());
        recorder.begin_retry().unwrap();
        recorder.record(&GroupEvent::State {
            group_id: "g".into(),
            state: SessionState::Running,
            can_retry: false,
            retry: None,
        });
        let reload = || {
            store::read(
                &mut crate::storage::open(&dir).unwrap(),
                &archive_path(&dir, "g"),
                "g",
            )
            .unwrap()
            .unwrap()
        };
        assert!(reload().has_interrupted_retry());
        data["call"]["completed_reply"] = serde_json::json!("@done OK");
        recorder.history.native_continuation = Some(serde_json::from_value(data).unwrap());
        recorder.begin_native_continuation().unwrap();
        recorder.record(&GroupEvent::Native {
            group_id: "g".into(),
            session: None,
            continuation: None,
        });
        assert!(reload().native_continuation.is_some());
        assert!(!reload().has_interrupted_retry());
        recorder.record(&GroupEvent::Message {
            group_id: "g".into(),
            from: "Codex".into(),
            agent: Some(AgentKind::Codex),
            role: Some("leader"),
            text: "@done OK".into(),
            meta: None,
            error: false,
        });
        let saved = reload();
        assert!(saved.retry.is_none() && saved.native_continuation.is_none());
        assert_eq!(saved.messages.len(), 1);
        drop(recorder);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn legacy_history_stops_before_the_first_archived_task() {
        let md = format!(
            "# 群聊记录\n- session: 2026-12-10T23:59:50 | task: 测试\n\
             \n## 23:59:55 你\n\n旧目标\n\n## 00:00:03 Claude\n\n第一行\n## Markdown 标题\n\
             \n{ARCHIVE_MARKER}\n\n## 00:00:07 Codex\n\n已另行存档\n"
        );
        let messages = parse_legacy(&md);
        assert_eq!(messages.len(), 2);
        assert!(matches!(messages[0].kind, MessageKind::User));
        assert_eq!(messages[1].agent_id, Some(AgentKind::Claude));
        assert_eq!(messages[1].text, "第一行\n## Markdown 标题");
        assert_eq!(messages[1].ts - messages[0].ts, 8_000);
    }

    #[test]
    fn agent_ids_match_existing_config_values() {
        for (kind, id) in [
            (AgentKind::Claude, "claude"),
            (AgentKind::Codex, "codex"),
            (AgentKind::Agy, "agy"),
            (AgentKind::Dsh, "dsh"),
        ] {
            let value = serde_json::to_value(kind).unwrap();
            assert_eq!(value, id);
            assert_eq!(serde_json::from_value::<AgentKind>(value).unwrap(), kind);
        }
    }
}

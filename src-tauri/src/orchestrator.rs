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

mod parallel;
pub(crate) mod recovery;
mod delivery;
pub(crate) use delivery::management;
pub use parallel::{ParallelTask,ParallelState};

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

impl RetryCall {
    fn matches(&self, member:&MemberSpec) -> bool {
        self.agent==member.cli && (self.instance_id.is_empty() || member.instance_id==self.instance_id)
    }
}

impl RetryCheckpoint {
    pub(crate) fn member(&self) -> Option<&MemberSpec> {
        self.job.members.iter().find(|m|self.call.matches(m))
    }

    pub(crate) fn assignment(&self) -> &str {
        &self.call.message
    }

    pub(crate) fn reserve_attempt(&mut self, call: u32) {
        self.call.calls = self.call.calls.max(call);
    }

    fn prepare(mut self, request: ChatRetry) -> Result<Self, String> {
        if self.job.group_id != request.group_id || self.job.workspace != request.workspace {
            return Err("请切回这次会话原来的工作文件夹后重试".into());
        }
        // 保留原来的路由和任务，允许用户先修正 CLI 路径和限额。
        for member in &mut self.job.members {
            let Some(updated) = request.members.iter().find(|m| m.cli == member.cli && (if member.instance_id.is_empty() {
                request.members.iter().filter(|other| other.cli==m.cli).count()==1
            }else{ m.instance_id==member.instance_id })) else {
                return Err(format!("请先把本次会话的成员「{}」加回群聊", member.name));
            };
            member.cli_path = updated.cli_path.clone();
            member.model = updated.model.clone();
        }
        self.job.max_rounds = request.limits.max_rounds;
        self.job.max_calls = request.limits.max_calls;
        self.job.per_call_timeout_secs = request.limits.per_call_timeout_secs;
        self.job.max_duration_secs = request.limits.max_duration_secs;
        self.job.bypass = request.bypass;
        self.job.native_clients = request.native_clients;
        validate(&self.job)?;
        if !self.job.members.iter().any(|m| self.call.matches(m)) {
            return Err("存档里找不到需要重试的成员".into());
        }
        if self.call.completed_reply.is_none() && self.call.claude_resume.is_none() && (self.call.calls >= self.job.max_calls
            || self.call.rounds > self.job.max_rounds
            || self.call.elapsed >= Duration::from_secs(self.job.max_duration_secs))
        {
            return Err("重试需要剩余的调用、轮次和时间额度，可在「限额与权限」中调整".into());
        }
        Ok(self)
    }
}

/// 推给前端的事件。字段名保持 snake_case，和 `run_once` 的返回一致。
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum GroupEvent {
    State {
        group_id: String,
        state: SessionState,
        can_retry: bool,
        #[serde(skip)]
        retry: Option<Box<RetryCheckpoint>>,
    },
    Message {
        group_id: String,
        from: String,
        agent: Option<AgentKind>,
        role: Option<&'static str>,
        text: String,
        meta: Option<String>,
        error: bool,
    },
    Turn {
        member: String,
        target: Option<String>,
        #[serde(skip)]
        attempt: Option<(Box<RetryCheckpoint>,String,bool)>,
        group_id: String,
        from: AgentKind,
        to: Option<AgentKind>,
        round: u32,
        call: u32,
        reason: &'static str,
    },
    Usage {
        group_id: String,
        rounds: u32,
        calls: u32,
        elapsed_secs: u64,
    },
    Agent {
        group_id: String,
        agent: AgentKind,
        state: &'static str,
    },
    Parallel {
        group_id: String,
        tasks: Vec<ParallelTask>,
        calls:u32,
    },
    Board {
        group_id: String,
        board: crate::board::TaskBoard,
    },
    Native {
        group_id: String,
        session: Option<native::View>,
        #[serde(skip)]
        continuation: Option<Box<RetryCheckpoint>>,
    },
}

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

impl Sessions {
    fn begin(&self, group_id: &str) -> Result<Handle, String> {
        let mut map = self.inner.lock().map_err(|_| "会话表锁定失败".to_string())?;
        if map.contains_key(group_id) {
            return Err("这个群还有一次会话在跑，先等它结束或点终止".into());
        }
        let h = Handle {
            cancel: Arc::new(AtomicBool::new(false)),
            paused: Arc::new(AtomicBool::new(false)),
            native: Arc::default(),
            parallel_retry: Arc::default(),
        };
        map.insert(group_id.to_string(), h.clone());
        Ok(h)
    }

    fn end(&self, group_id: &str) {
        if let Ok(mut map) = self.inner.lock() {
            map.remove(group_id);
        }
    }

    pub fn pause(&self, group_id: &str) -> Result<(), String> {
        self.set_paused(group_id, true)
    }

    pub fn resume(&self, group_id: &str) -> Result<(), String> {
        self.set_paused(group_id, false)
    }

    pub fn stop(&self, group_id: &str) {
        if let Ok(map) = self.inner.lock() {
            if let Some(h) = map.get(group_id) {
                h.cancel.store(true, Ordering::Relaxed);
                if let Ok(tasks) = h.parallel_retry.lock() { tasks.cancel_all(); }
            }
        }
    }

    pub fn stop_task(&self, group_id: &str, task_id: &str) -> Result<(), String> {
        let handle = self.inner.lock().map_err(|_| "会话表不可用")?
            .get(group_id).cloned().ok_or("该群没有运行中任务")?;
        handle.parallel_retry.lock().map_err(|_| "任务状态不可用")?.cancel_one(task_id)
    }

    pub fn retry_parallel(&self, group_id: &str, task_id: &str) -> Result<(), String> {
        let handle = self.inner.lock().map_err(|_| "会话表锁定失败")?
            .get(group_id).cloned().ok_or("这个群没有正在运行的并行任务")?;
        let mut retry = handle.parallel_retry.lock().map_err(|_| "并行任务状态不可用")?;
        retry.choose(task_id)
    }

    fn native_control(&self, group_id: &str) -> Result<Arc<native::Control>, String> {
        let map = self.inner.lock().map_err(|_| "会话表锁定失败".to_string())?;
        map.get(group_id).map(|h| h.native.clone()).ok_or_else(|| "这个群的原生会话未在运行".into())
    }

    pub fn open_native(&self, group_id: &str, session_id: &str, takeover: bool) -> Result<(), String> {
        self.native_control(group_id)?.open(session_id, takeover).map_err(|error| format!("{error:#}"))
    }

    pub fn handback_native(&self, group_id: &str, session_id: &str, turn_id: &str) -> Result<(), String> {
        self.native_control(group_id)?.handback(session_id, turn_id).map_err(|error| format!("{error:#}"))
    }

    fn set_paused(&self, group_id: &str, value: bool) -> Result<(), String> {
        let map = self.inner.lock().map_err(|_| "会话表锁定失败".to_string())?;
        if let Some(h) = map.get(group_id) {
            h.paused.store(value, Ordering::Relaxed);
        }
        Ok(())
    }
}

pub fn start(app: AppHandle, sessions: Sessions, job: ChatStart) -> Result<(), String> {
    validate(&job)?;
    if let Some(token)=mention::extract_target(&job.task){resolve_name(&job,&token)?;}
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

pub fn retry(app: AppHandle, sessions: Sessions, request: ChatRetry) -> Result<(), String> {
    let gid = request.group_id.clone();
    let handle = sessions.begin(&gid)?;
    let prepared = (|| {
        let (mut recorder, checkpoint) = Recorder::open_retry(&gid).map_err(|e| format!("{e:#}"))?;
        let checkpoint = checkpoint.prepare(request)?;
        recorder.begin_retry().map_err(|e| format!("无法保存重试状态：{e:#}"))?;
        Ok::<_, String>((recorder, checkpoint))
    })();
    let (recorder, checkpoint) = match prepared {
        Ok(prepared) => prepared,
        Err(error) => {
            sessions.end(&gid);
            return Err(error);
        }
    };
    launch(app, sessions, checkpoint.job, handle, recorder, Some(checkpoint.call));
    Ok(())
}

pub fn recover_native(app: AppHandle, sessions: Sessions, request: ChatRetry, session_id: &str, turn_id: &str) -> Result<(), String> {
    let gid = request.group_id.clone();
    let handle = sessions.begin(&gid)?;
    let prepared = (|| {
        let (mut recorder, checkpoint) = Recorder::open_native_continuation(&gid, session_id, turn_id)
            .map_err(|error| format!("{error:#}"))?;
        let checkpoint = checkpoint.prepare(request)?;
        recorder.begin_native_continuation().map_err(|error| format!("{error:#}"))?;
        Ok::<_, String>((recorder, checkpoint))
    })();
    match prepared {
        Ok((recorder, checkpoint)) => {
            launch(app, sessions, checkpoint.job, handle, recorder, Some(checkpoint.call));
            Ok(())
        }
        Err(error) => {
            sessions.end(&gid);
            Err(error)
        }
    }
}

pub fn resume_batch(
    app: AppHandle,
    sessions: Sessions,
    request: ChatRetry,
    task_id: String,
) -> Result<(), String> {
    let gid = request.group_id.clone();
    let (mut recorder, job, tasks, rounds, mut calls, seconds) =
        Recorder::open_batch(&gid).map_err(|e| format!("{e:#}"))?;
    let leader = job
        .members
        .iter()
        .find(|m| m.is_leader)
        .ok_or("批次缺少 Leader")?
        .cli;
    if request.native_clients != job.native_clients {return Err("恢复批次需保持原生接管设置与原任务一致".into())}
    let leader_id = job.members.iter().find(|m|m.is_leader).unwrap().instance_id.clone();
    let mut checkpoint = RetryCheckpoint {
        job,
        call: RetryCall {
            pending_dispatch: false,
            instance_id: leader_id,
            agent: leader,
            sender: "并行任务结果".into(),
            message: String::new(),
            rounds: rounds + 1,
            calls,
            elapsed: Duration::from_secs(seconds),
            completed_reply: None,
            claude_resume: None,
        },
    }
    .prepare(request)?;
    let job = checkpoint.job;
    if job.max_calls.saturating_sub(calls)
            < 1 + tasks.iter().filter(|t| t.reply.is_none()).count() as u32
    {
        return Err("恢复并行批次需预留未完成项和 Leader 汇总的调用额度".into());
    }
    parallel::restore(&job, tasks.clone(), &task_id)?;
    let ws = Workspace::for_group(&job.workspace, &gid).map_err(|e| e.to_string())?;
    ws.ensure_layout(&job.task).map_err(|e| e.to_string())?;
    let handle = sessions.begin(&gid)?;
    if let Err(e) = recorder.begin_retry() {
        sessions.end(&gid);
        return Err(e.to_string());
    }
    tauri::async_runtime::spawn(async move {
        let sink = Sink::App {
            app,
            recorder: Arc::new(Mutex::new(recorder)),
        };
        set_state(&sink, &gid, SessionState::Running);
        let started = Instant::now();
        let elapsed = || Duration::from_secs(seconds) + started.elapsed();
        let summary = match parallel::restore(&job, tasks, &task_id) {
            Ok(work) => {
                parallel::run(
                    &sink, &job, &handle, &ws, work, rounds, &mut calls, &elapsed,
                )
                .await
            }
            Err(error) => {
                say(&sink, &gid, error, true);
                None
            }
        };
        if let Some(summary) = summary {
            checkpoint.call.message = summary;
            checkpoint.call.calls = calls;
            checkpoint.call.elapsed = elapsed();
            run(sink, job, handle, Some(checkpoint.call)).await;
        } else {
            set_state(&sink, &gid, SessionState::Stopped);
        }
        sessions.end(&gid);
    });
    Ok(())
}

fn launch(
    app: AppHandle, sessions: Sessions, job: ChatStart, handle: Handle, recorder: Recorder,
    retry: Option<RetryCall>,
) {
    let gid = job.group_id.clone();
    tauri::async_runtime::spawn(async move {
        run(Sink::App { app, recorder: Arc::new(Mutex::new(recorder)) }, job, handle, retry).await;
        sessions.end(&gid);
    });
}

fn resolve_name(job:&ChatStart,name:&str)->Result<String,String>{
    if let Some(m)=job.members.iter().find(|m|m.name.eq_ignore_ascii_case(name)){return Ok(m.name.clone())}
    let matches:Vec<_>=job.members.iter().filter(|m|crate::config::alias(m.cli).eq_ignore_ascii_case(name)).map(|m|m.name.clone()).collect();
    match matches.len(){
        0=>Ok(name.into()),
        1=>Ok(matches[0].clone()),
        _=>Err(format!("@{name} 对应多个成员，请指定 @{}",matches.join("、@"))),
    }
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

/// 事件出口：桌面应用走 AppHandle，测试里收进内存向量。
#[derive(Clone)]
enum Sink {
    App { app: AppHandle, recorder: Arc<Mutex<Recorder>> },
    /// 测试里把事件收进内存，不构造 AppHandle
    #[cfg_attr(not(test), allow(dead_code))]
    Test(Arc<Mutex<Vec<GroupEvent>>>),
}

impl Sink {
    fn context(&self, board: Option<&crate::board::TaskBoard>, task: &str, incoming: &prompt::Incoming<'_>) -> String {
        if let Self::App { recorder, .. } = self {
            if let Ok(r) = recorder.lock() {
                return prompt::context(r.recent_replies(), board, task, incoming);
            }
        }
        prompt::context(std::iter::empty(), board, task, incoming)
    }

    fn saved_latest(&self) -> bool {
        match self {
            Self::App { recorder, .. } => recorder.lock().is_ok_and(|r|r.saved_latest()),
            Self::Test(_) => true,
        }
    }

    fn emit(&self, ev: GroupEvent) {
        match self {
            Sink::App { app, recorder } => {
                if let Ok(mut recorder) = recorder.lock() {
                    if let Some(text) = recorder.record(&ev) {
                        let _ = app.emit(EVENT_NAME, system_message(recorder.group_id(), text, true));
                    }
                }
                let _ = app.emit(EVENT_NAME, ev);
            }
            Sink::Test(items) => {
                if let Ok(mut v) = items.lock() {
                    v.push(ev);
                }
            }
        }
    }
}

fn emit(sink: &Sink, ev: GroupEvent) {
    sink.emit(ev);
}

fn say(sink: &Sink, gid: &str, text: impl Into<String>, error: bool) {
    sink.emit(system_message(gid, text.into(), error));
}

fn system_message(gid: &str, text: String, error: bool) -> GroupEvent {
    GroupEvent::Message {
        group_id: gid.to_string(),
        from: "系统".into(),
        agent: None,
        role: None,
        text,
        meta: None,
        error,
    }
}

fn set_state(sink: &Sink, gid: &str, state: SessionState) {
    sink.emit(GroupEvent::State {
        group_id: gid.to_string(),
        state,
        can_retry: false,
        retry: None,
    });
}

fn set_retryable_failure(sink: &Sink, job: &ChatStart, call: RetryCall, native_stopped: bool) {
    sink.emit(GroupEvent::State {
        group_id: job.group_id.clone(),
        state: if native_stopped { SessionState::WaitingDecision } else { SessionState::Error },
        can_retry: true,
        retry: Some(Box::new(RetryCheckpoint { job: job.clone(), call })),
    });
}

/// 读磁盘上的任务板推给前端；内容没变就不重复发。
fn emit_board(sink: &Sink, gid: &str, ws: &Workspace, last: &mut Option<crate::board::TaskBoard>) {
    let Ok(Some(md)) = ws.read_taskboard() else { return };
    let board = crate::board::parse(&md);
    if last.as_ref() == Some(&board) {
        return;
    }
    *last = Some(board.clone());
    sink.emit(GroupEvent::Board {
        group_id: gid.to_string(),
        board,
    });
}

async fn run(sink: Sink, job: ChatStart, handle: Handle, retry: Option<RetryCall>) {
    let gid = job.group_id.clone();
    let workspace = Workspace::for_group(&job.workspace, &gid).and_then(|ws| {
        ws.ensure_layout(&job.task)?;
        Ok(ws)
    });
    let ws = match workspace {
        Ok(ws) => ws,
        Err(e) => {
            say(&sink, &gid, format!("无法准备工作区 .group 目录：{e}"), true);
            match retry {
                Some(call) => set_retryable_failure(&sink, &job, call, false),
                None => set_state(&sink, &gid, SessionState::Error),
            }
            return;
        }
    };
    if retry.is_none() {
        if let Err(e) = ws.append_task(&job.task) {
            say(&sink, &gid, format!("写入群聊记录失败：{e}"), true);
        }
    }

    let members: Vec<mention::Member> = job
        .members
        .iter()
        .map(|m| mention::Member {
            name: m.name.clone(),
            is_leader: m.is_leader,
        })
        .collect();
    let leader = members
        .iter()
        .find(|m| m.is_leader)
        .map(|m| m.name.clone())
        .unwrap_or_default();
    let by_name: HashMap<&str, &MemberSpec> =
        job.members.iter().map(|m| (m.name.as_str(), m)).collect();

    let t0 = Instant::now();
    let mut retrying = retry.is_some();
    let mut recovered_reply = None;
    let mut recovered_claude = None;
    let (mut rounds, mut calls, mut sender, mut message, mut current, previously_elapsed) =
        match retry {
            Some(call) => {
                let Some(member) = job.members.iter().find(|m| call.matches(m)) else {
                    say(&sink, &gid, "存档里找不到需要重试的成员。", true);
                    set_state(&sink, &gid, SessionState::Error);
                    return;
                };
                let name = member.name.clone();
                recovered_reply = call.completed_reply;
                recovered_claude = call.claude_resume;
                if call.pending_dispatch {
                    say(&sink, &gid, format!("继续派发给「{name}」。"), false);
                } else if recovered_reply.is_some() {
                    say(&sink, &gid, format!("接收「{name}」上次原生会话的答复。"), false);
                } else if recovered_claude.is_some() {
                    say(&sink, &gid, "正在连接上次的 Claude 后台会话。", false);
                } else {
                    say(&sink, &gid, format!("正在重试「{name}」的调用。"), false);
                }
                (call.rounds, call.calls, call.sender, call.message, name, call.elapsed)
            }
            None => {
                let target=mention::extract_target(&job.task)
                    .and_then(|token|resolve_name(&job,&token).ok())
                    .filter(|name|by_name.contains_key(name.as_str())).unwrap_or_else(||leader.clone());
                (0,0,"你".into(),job.task.clone(),target,Duration::ZERO)
            },
        };
    let elapsed = || previously_elapsed.saturating_add(t0.elapsed());
    let mut pause_announced = false;
    let mut last_board: Option<crate::board::TaskBoard> = None;

    emit_board(&sink, &gid, &ws, &mut last_board);
    set_state(&sink, &gid, SessionState::Running);

    loop {
        // 暂停只在两次调用之间生效：当前这次调用跑完再停
        if handle.paused.load(Ordering::Relaxed) && elapsed() < Duration::from_secs(job.max_duration_secs) {
            if !pause_announced {
                pause_announced = true;
                set_state(&sink, &gid, SessionState::Paused);
            }
            if handle.cancel.load(Ordering::Relaxed) {
                say(&sink, &gid, "会话已终止，已经写进工作区的文件都保留着。", false);
                set_state(&sink, &gid, SessionState::Stopped);
                return;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        }
        if pause_announced {
            pause_announced = false;
            set_state(&sink, &gid, SessionState::Running);
        }
        if handle.cancel.load(Ordering::Relaxed) {
            say(&sink, &gid, "会话已终止，已经写进工作区的文件都保留着。", false);
            set_state(&sink, &gid, SessionState::Stopped);
            return;
        }
        let resuming = recovered_reply.is_some() || recovered_claude.is_some();
        if !resuming && calls >= job.max_calls {
            say(
                &sink,
                &gid,
                format!("已达到调用上限 {} 次，会话停在这里；可以再发一句接着推进。", job.max_calls),
                false,
            );
            set_state(&sink, &gid, SessionState::Stopped);
            return;
        }
        if !resuming && elapsed() >= Duration::from_secs(job.max_duration_secs) {
            say(
                &sink,
                &gid,
                format!("已达到时长上限 {} 秒，会话停在这里。", job.max_duration_secs),
                false,
            );
            set_state(&sink, &gid, SessionState::Stopped);
            return;
        }

        let is_leader = current == leader;
        let retry_this_call = std::mem::take(&mut retrying);
        if is_leader && !retry_this_call {
            if rounds >= job.max_rounds {
                say(
                    &sink,
                    &gid,
                    format!("已达到轮次上限 {} 轮，会话停在这里。", job.max_rounds),
                    false,
                );
                set_state(&sink, &gid, SessionState::Stopped);
                return;
            }
            rounds += 1;
        }

        let Some(spec) = by_name.get(current.as_str()).copied() else {
            say(&sink, &gid, format!("找不到成员「{current}」的配置，会话中止。"), true);
            set_state(&sink, &gid, SessionState::Error);
            return;
        };
        let kind = spec.cli;
        let fail = |text: String, calls, native_stopped| {
            say(&sink, &gid, agent::diagnosis::describe(&text), true);
            set_retryable_failure(&sink, &job, RetryCall {
                pending_dispatch: false,
                instance_id: spec.instance_id.clone(),
                agent: kind,
                sender: sender.clone(),
                message: message.clone(),
                rounds,
                calls,
                elapsed: elapsed(),
                completed_reply: None,
                claude_resume: None,
            }, native_stopped);
        };

        let call_number = calls + u32::from(!resuming);
        let log = ws.new_run_log(&current);
        emit(
            &sink,
            GroupEvent::Turn {
                member: current.clone(), target: None,
                group_id: gid.clone(),
                from: kind,
                to: None,
                round: rounds,
                call: call_number,
                reason: "thinking",
                attempt: (!resuming).then(|| {
                    (
                        Box::new(RetryCheckpoint {
                            job: job.clone(),
                            call: RetryCall {
                                pending_dispatch: false,
                                instance_id: spec.instance_id.clone(),
                                agent: kind,
                                sender: sender.clone(),
                                message: message.clone(),
                                rounds,
                                calls: call_number,
                                elapsed: elapsed(),
                                completed_reply: None,
                                claude_resume: None,
                            },
                        }),
                        log.display().to_string(),
                        retry_this_call,
                    )
                }),
            },
        );

        if !sink.saved_latest() {
            fail(
                "无法保存调用恢复点，本次未派发。请检查存储空间。".into(),
                calls,
                false,
            );
            return;
        }
        let incoming = prompt::Incoming {
            from: &sender,
            text: &message,
        };
        let mut body = if is_leader {
            let mut body = prompt::leader_prompt(&job.task, &incoming, calls + 1, job.max_calls);
            let available = job.members.iter().filter(|m| !m.is_leader && (!job.native_clients ||
                matches!(m.cli,AgentKind::Codex | AgentKind::Dsh))).count();
            if available >= 2 && job.max_calls.saturating_sub(call_number) >= 3 && rounds < job.max_rounds {
                body.push_str(prompt::parallel_leader_rules());
                if job.native_clients { body.push_str("\n原生并行只派给 Codex 和 DeepSeek 的实例，使用完整实例名。"); }
            }
            body
        } else {
            prompt::member_prompt(&job.task, &current, &leader, &incoming)
        };
        let context = sink.context(last_board.as_ref(), &job.task, &incoming);
        body.insert_str(0, &context);
        let mut system = prompt::protocol_system(&ws, &members, &current, &leader);
        system.push_str(&prompt::role_context(spec, &job.members));
        let req = AgentRequest {
            prompt: body,
            system: Some(system),
            cwd: ws.root().to_path_buf(),
            model: spec.model.clone(),
            timeout: Duration::from_secs(job.per_call_timeout_secs)
                .min(Duration::from_secs(job.max_duration_secs).saturating_sub(elapsed())),
            bypass: job.bypass,
        };

        let native_call = job.native_clients || recovered_claude.is_some();
        let mut submitted = false;
        let announce = |session: Option<native::View>| {
            let reply = handle.native.pending_reply();
            let claude_resume = if reply.is_none() { handle.native.claude_resume() } else { None };
            let continuation = (reply.is_some() || claude_resume.is_some()).then(|| Box::new(RetryCheckpoint {
                job: job.clone(),
                call: RetryCall {
                    pending_dispatch: false,
                    instance_id: spec.instance_id.clone(),
                    agent: kind, sender: sender.clone(), message: message.clone(), rounds,
                    calls: call_number, elapsed: elapsed(), completed_reply: reply, claude_resume,
                },
            }));
            sink.emit(GroupEvent::Native { group_id: gid.clone(), session, continuation });
        };
        let result = if let Some(reply) = recovered_reply.take() {
            Ok((reply, "原生客户端 · 重启后交还".into()))
        } else if native_call && kind == AgentKind::Dsh {
            if let Err(e) = std::fs::create_dir_all(ws.runs_dir()) {
                fail(format!("无法创建运行日志目录：{e}"), calls, false);
                return;
            }
            emit(&sink, GroupEvent::Agent { group_id: gid.clone(), agent: kind, state: "running" });
            let started = Instant::now();
            let result = native::dsh::run(&req, &log, &handle.cancel, &mut submitted,
                &handle.native, call_number, announce).await;
            handle.native.clear();
            sink.emit(GroupEvent::Native { group_id: gid.clone(), session: None, continuation: None });
            result.map(|text| (text, format!("{:.1}s · DeepSeek Harness 桌面端", started.elapsed().as_secs_f64())))
        } else {
            let adapter = match agent::resolve_adapter(kind, spec.cli_path.as_deref()) {
                Ok(a) => a,
                Err(e) => {
                    fail(format!("{current} 不可用：{e}"), calls, false);
                    return;
                }
            };
            let cmd = match adapter.build(&req) {
                Ok(c) => c,
                Err(e) => {
                    fail(format!("{current} 的命令拼装失败：{e}"), calls, false);
                    return;
                }
            };
            if let Err(e) = std::fs::create_dir_all(ws.runs_dir()) {
                fail(format!("无法创建运行日志目录：{e}"), calls, false);
                return;
            }
            emit(
                &sink,
                GroupEvent::Agent {
                    group_id: gid.clone(),
                    agent: kind,
                    state: "running",
                },
            );
            if native_call {
                let result = if let Some(source) = recovered_claude.take() {
                    native::claude::resume(&cmd.program, source, &req, &log, &handle.native, call_number,
                        &handle.cancel, announce).await
                } else { match kind {
                    AgentKind::Codex => native::codex::run(&cmd.program, &req, &log, &handle.native, calls + 1,
                        &handle.cancel, announce, &mut submitted).await,
                    AgentKind::Claude => native::claude::run(&cmd.program, &req, &log, &handle.native, calls + 1,
                        &handle.cancel, announce, &mut submitted).await,
                    AgentKind::Agy => native::agy::run(&cmd.program, &req, &log, &handle.native, calls + 1,
                        &handle.cancel, announce, &mut submitted).await,
                    AgentKind::Dsh => unreachable!("desktop dispatch does not use a CLI adapter"),
                }};
                handle.native.clear();
                sink.emit(GroupEvent::Native { group_id: gid.clone(), session: None, continuation: None });
                result.map(|reply| (reply.text, format!("{:.1}s · 原生客户端", reply.duration.as_secs_f64())))
            } else {
                match process::run_with_cancel(&cmd, req.timeout, &log, Some(handle.cancel.clone())).await {
                    Ok(out) => {
                        submitted = true;
                        read_headless_reply(&*adapter, &out, &req)
                    }
                    Err(error) => Err(error),
                }
            }
        };
        emit(
            &sink,
            GroupEvent::Agent {
                group_id: gid.clone(),
                agent: kind,
                state: "idle",
            },
        );

        calls += u32::from(submitted);
        emit(
            &sink,
            GroupEvent::Usage {
                group_id: gid.clone(),
                rounds,
                calls,
                elapsed_secs: elapsed().as_secs(),
            },
        );

        if handle.cancel.load(Ordering::Relaxed) {
            if kind == AgentKind::Dsh && native_call && submitted {
                if let Err(err) = &result {
                    say(&sink, &gid, format!("群聊已终止。{err:#}"), false);
                } else {
                    say(&sink, &gid, "群聊已终止，桌面回合已结束。", false);
                }
            } else {
                say(&sink, &gid, "会话已终止，已经写进工作区的文件都保留着。", false);
            }
            set_state(&sink, &gid, SessionState::Stopped);
            return;
        }
        let (answer, meta) = match result {
            Ok(reply) => reply,
            Err(error) => {
                fail(format!("{current} 运行失败：{error:#}\n\n日志：{}", log.display()), calls, (native_call && submitted) || resuming);
                return;
            }
        };

        if let Err(e) = ws.append_message(&current, &answer) {
            say(&sink, &gid, format!("写入群聊记录失败：{e}"), true);
        }
        emit_board(&sink, &gid, &ws, &mut last_board);

        emit(
            &sink,
            GroupEvent::Message {
                group_id: gid.clone(),
                from: current.clone(),
                agent: Some(kind),
                role: Some(if is_leader { "leader" } else { "member" }),
                text: answer.clone(),
                meta: Some(meta),
                error: false,
            },
        );

        if is_leader && mention::first_nonempty_line(&answer) == "@并行" {
            let plan = parallel::parse_plan(&answer, &job, calls, rounds);
            let tasks = match plan {
                Ok(tasks) => tasks,
                Err(error) => {
                    say(&sink, &gid, format!("并行派活无效：{error}"), true);
                    sender = "系统".into();
                    message = format!("并行派活无效：{error}。请修正任务清单，或者使用单成员 @ 派发。");
                    continue;
                }
            };
            let Some(summary) = parallel::run(&sink, &job, &handle, &ws, tasks, rounds, &mut calls, &elapsed).await else {
                set_state(&sink, &gid, SessionState::Stopped);
                return;
            };
            emit_board(&sink, &gid, &ws, &mut last_board);
            sender = "并行任务结果".into();
            message = summary;
            current = leader.clone();
            continue;
        }

        let routing = match recovery::route_reply(&job, &current, &answer, &members) {
            Ok(routing) => routing,
            Err(note) => {
                say(&sink, &gid, note, true);
                set_state(&sink, &gid, SessionState::Stopped);
                return;
            }
        };
        if let Some(note) = routing.note {
            say(&sink, &gid, note, false);
        }

        let Some(target) = routing.target else {
            emit(
                &sink,
                GroupEvent::Turn {
                    member: current.clone(), target: None,
                    group_id: gid.clone(),
                    from: kind,
                    to: None,
                    round: rounds,
                    call: calls,
                    reason: "done",
                    attempt: None,
                },
            );
            set_state(&sink, &gid, SessionState::Done);
            return;
        };

        let target_kind = by_name.get(target.as_str()).map(|m| m.cli).unwrap_or(kind);
        let reason = if routing.reason == RouteReason::Mention {
            "mention"
        } else {
            "fallback"
        };
        emit(
            &sink,
            GroupEvent::Turn {
                member: current.clone(), target: Some(target.clone()),
                group_id: gid.clone(),
                from: kind,
                to: Some(target_kind),
                attempt: None,
                round: rounds,
                call: calls,
                reason,
            },
        );

        sender = current;
        message = answer;
        current = target;
    }
}

fn read_headless_reply(adapter: &dyn agent::AgentAdapter, out: &process::RunOutput, req: &AgentRequest) -> anyhow::Result<(String, String)> {
    if out.timed_out {
        anyhow::bail!("已用完本次可用时间（{:.1} 秒），已终止进程树。", req.timeout.as_secs_f64());
    }
    let extracted = adapter.extract_final(out);
    if (out.exit != Some(0) || extracted.is_err()) && let Some(hint)=extracted.as_ref().err().and_then(|e|agent::diagnosis::hint(&e.to_string())).or_else(||agent::diagnosis::hint(&out.stderr)) {
        anyhow::bail!("【诊断】{hint}");
    }
    let answer = extracted?;
    if out.exit != Some(0) {
        anyhow::bail!("退出码 {:?}", out.exit);
    }
    Ok((answer, format!("{:.1}s · 退出码 0", out.duration.as_secs_f64())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(name: &str, cli: AgentKind, leader: bool) -> MemberSpec {
        MemberSpec {
            instance_id: name.into(),
            name: name.into(),
            cli,
            is_leader: leader,
            model: None,
            duty: String::new(),
            instructions: String::new(),
            cli_path: None,
        }
    }

    fn job(members: Vec<MemberSpec>) -> ChatStart {
        ChatStart {
            group_id: "g1".into(),
            workspace: std::env::temp_dir().display().to_string(),
            task: "做点事".into(),
            members,
            max_rounds: 4,
            max_calls: 12,
            per_call_timeout_secs: 60,
            max_duration_secs: 600,
            bypass: false,
            native_clients: false,
        }
    }

    #[test]
    fn accepts_one_leader() {
        let j = job(vec![spec("Claude", AgentKind::Claude, true)]);
        assert!(validate(&j).is_ok());
    }

    #[test]
    fn rejects_missing_or_duplicate_leader() {
        let j = job(vec![spec("Claude", AgentKind::Claude, false)]);
        assert!(validate(&j).is_err());

        let j = job(vec![
            spec("Claude", AgentKind::Claude, true),
            spec("Codex", AgentKind::Codex, true),
        ]);
        assert!(validate(&j).is_err());
    }

    #[test]
    fn rejects_duplicate_names_and_clis() {
        let j = job(vec![
            spec("Claude", AgentKind::Claude, true),
            spec("Claude", AgentKind::Codex, false),
        ]);
        assert!(validate(&j).is_err());

        let j = job(vec![
            spec("A", AgentKind::Claude, true),
            spec("B", AgentKind::Claude, false),
        ]);
        assert!(validate(&j).is_err());
    }

    #[test]
    fn rejects_missing_workspace() {
        let mut j = job(vec![spec("Claude", AgentKind::Claude, true)]);
        j.workspace = "Z:/definitely/not/here".into();
        assert!(validate(&j).is_err());
    }

    #[test]
    fn session_registry_blocks_second_run_and_reopens() {
        let s = Sessions::default();
        let h = s.begin("g1").unwrap();
        assert!(s.begin("g1").is_err());
        drop(h);
        s.end("g1");
        assert!(s.begin("g1").is_ok());
    }

    // ---- 用假 CLI 跑整个循环：不联网，也不碰真实的 agent ----

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("agent-group-orch-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(windows)]
    fn fake_cli(dir: &std::path::Path, name: &str, line: &str) -> String {
        let path = dir.join(name);
        std::fs::write(&path, format!("@echo off\r\necho {line}\r\n")).unwrap();
        path.display().to_string()
    }

    fn test_sink() -> Sink {
        Sink::Test(Arc::new(Mutex::new(Vec::new())))
    }

    fn events_of(sink: &Sink) -> Vec<GroupEvent> {
        match sink {
            Sink::Test(items) => items.lock().unwrap().clone(),
            Sink::App { .. } => Vec::new(),
        }
    }

    fn states_of(evs: &[GroupEvent]) -> Vec<SessionState> {
        evs.iter()
            .filter_map(|e| match e {
                GroupEvent::State { state, .. } => Some(*state),
                _ => None,
            })
            .collect()
    }

    fn answers_of(evs: &[GroupEvent]) -> Vec<(String, String)> {
        evs.iter()
            .filter_map(|e| match e {
                GroupEvent::Message {
                    agent: Some(_),
                    from,
                    text,
                    ..
                } => Some((from.clone(), text.clone())),
                _ => None,
            })
            .collect()
    }

    fn boards_of(evs: &[GroupEvent]) -> Vec<crate::board::TaskBoard> {
        evs.iter()
            .filter_map(|e| match e {
                GroupEvent::Board { board, .. } => Some(board.clone()),
                _ => None,
            })
            .collect()
    }

    fn handle(cancelled: bool, paused: bool) -> Handle {
        Handle {
            cancel: Arc::new(AtomicBool::new(cancelled)),
            paused: Arc::new(AtomicBool::new(paused)),
            native: Arc::default(),
            parallel_retry: Arc::default(),
        }
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn deepseek_uses_the_local_cli_when_desktop_is_disabled() {
        let root = scratch("local-dsh");
        let program = root.join("dsh.cmd");
        std::fs::write(&program, concat!(
            "@echo off\r\nif not \"%~1\"==\"--profile\" exit /b 7\r\nif not \"%~2\"==\"headless\" exit /b 7\r\nif not \"%~3\"==\"--patch\" exit /b 7\r\nif not exist \"%~4\" exit /b 8\r\n",
            r#"echo {"type":"final","text":"@done DSH_LOCAL_OK","reason":{"kind":"completed"}}"#, "\r\n",
        )).unwrap();
        let mut member = spec("DeepSeek", AgentKind::Dsh, true);
        member.cli_path = Some(program.to_string_lossy().into_owned());
        let mut job = job(vec![member]);
        job.workspace = root.to_string_lossy().into_owned();
        {
            job.native_clients = false;
            let sink = test_sink();
            run(sink.clone(), job.clone(), handle(false, false), None).await;
            let events = events_of(&sink);
            assert_eq!(states_of(&events).last(), Some(&SessionState::Done));
            assert_eq!(answers_of(&events), vec![("DeepSeek".into(), "@done DSH_LOCAL_OK".into())]);
            assert!(!events.iter().any(|event| matches!(event, GroupEvent::Native { .. })));
        }
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires a running Harness desktop plugin and consumes one account call"]
    async fn deepseek_desktop_live_roundtrip() {
        let root = std::env::temp_dir().join(format!("ag-live-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let mut job = job(vec![spec("DeepSeek", AgentKind::Dsh, true)]);
        job.workspace = root.to_string_lossy().into_owned();
        job.native_clients = true;
        job.max_calls = 1;
        job.task = "纯文字测试，禁止调用工具或操作文件。回复两行，第一行 @done，第二行 AG_LIVE_OK。".into();
        let ws = Workspace::for_group(&root, &job.group_id).unwrap();
        println!("Test workspace: {}", root.display());
        let sink = test_sink();
        run(sink.clone(), job, handle(false, false), None).await;
        let events = events_of(&sink);
        for event in &events {
            if let GroupEvent::Message { text, error: true, .. } = event {
                eprintln!("{text}");
            }
        }
        assert_eq!(states_of(&events).last(), Some(&SessionState::Done));
        let replies = answers_of(&events);
        assert_eq!(replies.len(), 1);
        assert_eq!(replies[0].0, "DeepSeek");
        assert!(replies[0].1.contains("AG_LIVE_OK"), "{replies:?}");
        let logs = std::fs::read_dir(ws.runs_dir()).unwrap().collect::<Vec<_>>();
        assert_eq!(logs.len(), 1);
        let log = std::fs::read_to_string(logs[0].as_ref().unwrap().path()).unwrap();
        let rows: Vec<serde_json::Value> = log.lines().map(|s| serde_json::from_str(s).unwrap()).collect();
        assert!(rows[0]["sessionId"].is_string() && rows[0]["requestId"].is_string());
        assert_eq!(rows[1]["status"], "accepted");
        let last = rows.last().unwrap();
        assert_eq!(last["status"], "done");
        assert!(last["turn"].is_u64());
        println!("{log}{replies:?}");
    }

    #[test]
    fn instance_routing_and_legacy_names() {
        let mut j=job(vec![spec("Codex",AgentKind::Codex,true),spec("DeepSeek-1",AgentKind::Dsh,false),spec("DeepSeek-2",AgentKind::Dsh,false)]);
        assert!(validate(&j).is_ok());
        assert!(resolve_name(&j,"DeepSeek").is_err());
        assert_eq!(resolve_name(&j,"deepseek-2").unwrap(),"DeepSeek-2");
        j.members.pop();
        assert_eq!(resolve_name(&j,"DeepSeek").unwrap(),"DeepSeek-1");
        j.members[1].cli=AgentKind::Codex;
        j.members[0].name="Codex-1".into();
        j.members[1].name="Codex-2".into();
        assert!(validate(&j).is_ok());
        assert!(resolve_name(&j,"Codex").is_err());
        j.members[1].instance_id=j.members[0].instance_id.clone();
        assert!(validate(&j).is_err());
    }

    #[test]
    fn validates_parallel_members_and_reserves_the_summary_call() {
        let job = job(vec![
            spec("Leader", AgentKind::Claude, true),
            spec("Left", AgentKind::Codex, false),
            spec("Right", AgentKind::Dsh, false),
        ]);
        let plan = "@并行\n[{\"member\":\"Left\",\"task\":\"A\"},{\"member\":\"Right\",\"task\":\"B\"}]";
        assert!(parallel::parse_plan(plan, &job, job.max_calls - 3, 1).is_ok());
        assert!(parallel::parse_plan(plan, &job, job.max_calls - 2, 1).is_err());
        assert!(parallel::parse_plan(plan, &job, 1, job.max_rounds).is_err());
        assert!(parallel::parse_plan(&plan.replace("Right", "Left"), &job, 1, 1).is_err());
        assert!(parallel::parse_plan(&plan.replace("Right", "Leader"), &job, 1, 1).is_err());
    }

    mod instances;

    #[cfg(windows)]
    #[tokio::test]
    async fn sqlite_restarts_batch_without_rerunning_successful_members() {
        // Run both halves in separate processes so APPDATA never points at the user's profile.
        const PHASE: &str = "AG_TEST_BATCH_PHASE";
        let Ok(phase) = std::env::var(PHASE) else {
            let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
            std::fs::create_dir(&root).unwrap();
            for stage in ["before", "after"] {
                let result = std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", "orchestrator::tests::sqlite_restarts_batch_without_rerunning_successful_members", "--nocapture"])
                    .env(PHASE, stage).env("APPDATA", &root).output().unwrap();
                assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
            }
            assert_eq!(std::fs::read_to_string(root.join("work/right.txt")).unwrap().lines().count(), 1);
            assert!(!root.join("work/left.txt").exists());
            std::fs::remove_dir_all(root).unwrap();
            return;
        };
        let root = PathBuf::from(std::env::var_os("APPDATA").unwrap()).join("work");
        let ws = Workspace::for_group(&root, "g1").unwrap();
        if phase == "before" {
            ws.ensure_layout("test").unwrap();
            let mut members = vec![spec("Leader", AgentKind::Claude, true),
                spec("Left", AgentKind::Dsh, false), spec("Right", AgentKind::Dsh, false)];
            for (i, name) in [(1, "left"), (2, "right")] {
                let path = root.join(format!("{name}.cmd"));
                std::fs::write(&path, format!("@echo off\r\necho once>>{name}.txt\r\necho {{\"type\":\"final\",\"text\":\"new-result\"}}\r\n")).unwrap();
                members[i].cli_path = Some(path.display().to_string());
            }
            let mut chat = job(members);
            chat.workspace = root.display().to_string();
            let mut recorder = Recorder::start("g1", &ws, &chat).unwrap();
            let tasks = ["Left", "Right"].into_iter().map(|name| ParallelTask {
                instance_id: name.into(), native: None, delivery: None, started_ms: None, elapsed_ms: None, previous_dirs: vec![],
                id: name.into(), member: name.into(), task: name.into(), state: ParallelState::Running,
                attempt: 1, log: None, detail: None, reply: None, output_seq: None,
            }).collect();
            assert!(recorder.record(&GroupEvent::Parallel {group_id:"g1".into(),tasks,calls:3}).is_none());
            assert!(recorder.record(&GroupEvent::Message {group_id:"g1".into(),from:"Left".into(),
                agent:Some(AgentKind::Dsh),role:Some("member"),text:"saved-result".into(),meta:None,error:false}).is_none());
            return;
        }
        let (mut recorder,chat,tasks,_,mut calls,_) = Recorder::open_batch("g1").unwrap();
        assert_eq!(calls,3);
        assert_eq!(tasks[1].state,ParallelState::Unconfirmed);
        assert!(parallel::restore(&chat,tasks.clone(),"Left").is_err());
        assert!(parallel::restore(&chat,tasks.clone(),"").is_err());
        let work = parallel::restore(&chat,tasks,"Right").unwrap();
        let sink = test_sink();
        let summary = tokio::time::timeout(Duration::from_secs(10),
            parallel::run(&sink,&chat,&handle(false,false),&ws,work,1,&mut calls,&|| Duration::ZERO)
        ).await.unwrap().unwrap();
        assert_eq!(calls,4);
        assert!(summary.contains("saved-result") && summary.contains("new-result"));
        for event in events_of(&sink) { assert!(recorder.record(&event).is_none()); }
        drop(recorder);
        let (_,chat,tasks,_,_,_) = Recorder::open_batch("g1").unwrap();
        assert!(tasks.iter().all(|t| t.output_seq.is_some()));
        assert!(parallel::restore(&chat,tasks,"").is_ok());
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn parallel_tasks_overlap_and_only_failed_task_retries_before_summary() {
        parallel_round(false).await;
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn stop_one_parallel_task_then_retry_only_that_attempt() {
        parallel_round(true).await;
    }

    #[cfg(windows)]
    async fn parallel_round(stop_right: bool) {
        let root = scratch(if stop_right { "parallel-stop" } else { "parallel" });
        std::fs::write(root.join("shared.txt"), "original").unwrap();
        let mut members = vec![
            spec("Leader", AgentKind::Claude, true),
            spec("Left", AgentKind::Codex, false),
            spec("Right", AgentKind::Dsh, false),
        ];
        // Encode the marker in the fixture so cmd.exe keeps its default code page.
        std::fs::write(root.join("plan.jsonl"), concat!(
            r#"{"result":"@\u5e76\u884c\n[{\"member\":\"Left\",\"task\":\"review-a\"},{\"member\":\"Right\",\"task\":\"review-b\"}]","is_error":false}"#,
            "\r\n"
        )).unwrap();
        let scripts = [
            ("leader.cmd", concat!(
                "@echo off\r\nif exist leader.started goto summary\r\n",
                "type nul >leader.started\r\ntype plan.jsonl\r\nexit /b 0\r\n:summary\r\n",
                "powershell.exe -NoProfile -NonInteractive -Command \"[IO.StreamReader]::new([Console]::OpenStandardInput(), [Text.Encoding]::UTF8).ReadToEnd() | Set-Content -Encoding UTF8 summary-input.txt\"\r\n",
                "echo summary>>leader-runs.txt\r\n",
                r#"echo {"result":"@done Summary","is_error":false}"#, "\r\n",
            )),
            ("left.cmd", concat!(
                "@echo off\r\necho left>shared.txt\r\necho left>>\"%~dp0left-runs.txt\"\r\ntype nul >\"%~dp0left.started\"\r\n",
                "powershell.exe -NoProfile -NonInteractive -Command \"[IO.StreamReader]::new([Console]::OpenStandardInput(), [Text.Encoding]::UTF8).ReadToEnd() | Set-Content -Encoding UTF8 left-input.txt; for ($i=0; $i -lt 50; $i++) { if (Test-Path -LiteralPath '%~dp0right.started') { exit 0 }; Start-Sleep -Milliseconds 100 }; exit 4\"\r\n",
                "if errorlevel 1 exit /b 4\r\n",
                r#"echo {"type":"item.completed","item":{"type":"agent_message","text":"left-result"}}"#, "\r\n",
            )),
            ("right.cmd", concat!(
                "@echo off\r\necho right>>\"%~dp0right-runs.txt\"\r\nif exist \"%~dp0right.started\" goto success\r\n",
                "type nul >\"%~dp0right.started\"\r\n",
                "powershell.exe -NoProfile -NonInteractive -Command \"[IO.StreamReader]::new([Console]::OpenStandardInput(), [Text.Encoding]::UTF8).ReadToEnd() | Set-Content -Encoding UTF8 '%~dp0right-input.txt'; for ($i=0; $i -lt 50; $i++) { if (Test-Path -LiteralPath '%~dp0left.started') { exit 0 }; Start-Sleep -Milliseconds 100 }; exit 4\"\r\n",
                "if errorlevel 1 exit /b 4\r\necho failed>failed-only.txt\r\nexit /b 7\r\n:success\r\necho right>shared.txt\r\necho ok>delivered.txt\r\n",
                r#"echo {"type":"final","text":"right-result"}"#, "\r\n",
            )),
        ];
        for (member, (name, script)) in members.iter_mut().zip(scripts) {
            let path = root.join(name);
            let script = if stop_right && name == "right.cmd" {
                script.replace("exit /b 7", "powershell.exe -NoProfile -NonInteractive -Command \"Start-Sleep 12\"\r\nexit /b 7")
            } else { script.to_owned() };
            std::fs::write(&path, script).unwrap();
            member.cli_path = Some(path.to_string_lossy().into_owned());
        }

        let mut job = job(members);
        job.workspace = root.to_string_lossy().into_owned();
        job.max_duration_secs = 20;
        job.max_calls = 5;
        let sink = test_sink();
        let sessions = Sessions::default();
        let handle = sessions.begin(&job.group_id).unwrap();
        let click_retry = async {
            if stop_right {
                tokio::time::timeout(Duration::from_secs(8), async {
                    while !root.join("right-input.txt").exists() {
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                }).await.unwrap();
                let id = events_of(&sink).iter().rev().find_map(|event| match event {
                    GroupEvent::Parallel { tasks, .. } => tasks.iter().find(|t| t.member=="Right").map(|t|t.id.clone()),
                    _ => None,
                }).unwrap();
                assert!(sessions.stop_task(&job.group_id, &format!("{id}:2")).is_err());
                sessions.stop_task(&job.group_id, &format!("{id}:1")).unwrap();
            }
            let id = tokio::time::timeout(Duration::from_secs(12), async {
                loop {
                    if let Some(id) = handle.parallel_retry.lock().unwrap().allowed_for_test() {
                        break id;
                    }
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            }).await.expect("the failed task must be available to retry");
            assert!(std::fs::read_to_string(root.join("left-runs.txt")).unwrap().contains("left"));
            assert!(sessions.retry_parallel(&job.group_id, &id).is_ok());
            assert!(sessions.retry_parallel(&job.group_id, &id).is_err());
            let review = tokio::time::timeout(Duration::from_secs(6), async {
                loop {
                    if let Some(key) = handle.parallel_retry.lock().unwrap().allowed_for_test() {
                        break key;
                    }
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            }).await.expect("conflict must wait for a decision");
            assert!(review.starts_with("review:"));
            assert!(!root.join("summary-input.txt").exists());
            assert!(root.join("delivered.txt").exists());
            assert_eq!(std::fs::read_to_string(root.join("shared.txt")).unwrap(), "original");
            let saved = events_of(&sink).iter().rev().find_map(|event| match event {
                GroupEvent::Parallel { tasks, .. } => Some(serde_json::to_string(tasks).unwrap()),
                _ => None,
            }).unwrap();
            assert!(parallel::restore(&job, serde_json::from_str(&saved).unwrap(), "").is_err());
            assert!(parallel::restore(&job, serde_json::from_str(&saved).unwrap(), &review).is_ok());
            std::fs::write(root.join("shared.txt"), "manual").unwrap();
            sessions.retry_parallel(&job.group_id, &review).unwrap();
            assert!(sessions.retry_parallel(&job.group_id, &review).is_err());
        };
        tokio::join!(run(sink.clone(), job.clone(), handle.clone(), None), click_retry);

        assert_eq!(states_of(&events_of(&sink)).last(), Some(&SessionState::Done));
        for (file, attempts) in [("left-runs.txt", 1), ("right-runs.txt", 2), ("leader-runs.txt", 1)] {
            assert_eq!(std::fs::read_to_string(root.join(file)).unwrap().lines().count(), attempts, "{file}");
        }
        assert_eq!(std::fs::read_to_string(root.join("shared.txt")).unwrap(), "manual");
        assert!(!root.join("failed-only.txt").exists());
        assert!(root.join("delivered.txt").is_file());
        let left = std::fs::read_to_string(root.join("left-input.txt")).unwrap();
        let right = std::fs::read_to_string(root.join("right-input.txt")).unwrap();
        assert!(left.contains("review-a") && !left.contains("review-b"));
        assert!(right.contains("review-b") && !right.contains("review-a"));
        if stop_right {
            assert!(events_of(&sink).iter().any(|event| matches!(event,
                GroupEvent::Parallel { tasks, .. } if tasks.iter().any(|t|t.member=="Right" && t.state==ParallelState::Cancelled)
                    && tasks.iter().any(|t| t.member=="Left" && t.state==ParallelState::Succeeded))));
        } else {
        assert!(std::fs::read_dir(Workspace::for_group(&root, "g1").unwrap().runs_dir()).unwrap().any(|entry| {
            entry.ok().and_then(|entry| std::fs::read_to_string(entry.path()).ok())
                .is_some_and(|log| log.contains("exit: Some(7)"))
        }));
        }
        let summary = std::fs::read_to_string(root.join("summary-input.txt")).unwrap();
        assert!(summary.find("left-result").unwrap() < summary.find("right-result").unwrap());
        assert!(events_of(&sink).iter().any(|event| matches!(event, GroupEvent::Usage { calls: 5, .. })));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn routes_mentions_between_agents_until_round_limit() {
        let root = scratch("loop");
        let mut members = vec![
            spec("Claude", AgentKind::Claude, true),
            spec("Codex", AgentKind::Codex, false),
        ];
        members[0].cli_path = Some(fake_cli(
            &root,
            "claude.cmd",
            r#"{"result":"@Codex go","is_error":false}"#,
        ));
        members[1].cli_path = Some(fake_cli(
            &root,
            "codex.cmd",
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"@Claude ok"}}"#,
        ));

        let mut j = job(members);
        j.workspace = root.join("ws").display().to_string();
        std::fs::create_dir_all(&j.workspace).unwrap();
        j.max_rounds = 2;
        let ws = j.workspace.clone();

        let sink = test_sink();
        run(sink.clone(), j, handle(false, false), None).await;

        let evs = events_of(&sink);
        assert_eq!(
            answers_of(&evs),
            vec![
                ("Claude".to_string(), "@Codex go".to_string()),
                ("Codex".to_string(), "@Claude ok".to_string()),
                ("Claude".to_string(), "@Codex go".to_string()),
                ("Codex".to_string(), "@Claude ok".to_string()),
            ]
        );

        let reasons: Vec<&str> = evs
            .iter()
            .filter_map(|e| match e {
                GroupEvent::Turn { reason, to: Some(_), .. } => Some(*reason),
                _ => None,
            })
            .collect();
        assert_eq!(reasons, vec!["mention"; 4]);

        assert_eq!(states_of(&evs).last(), Some(&SessionState::Stopped));
        assert!(evs.iter().any(|e| matches!(
            e,
            GroupEvent::Message { text, .. } if text.contains("轮次上限 2 轮")
        )));

        // 群聊记录落在工作区里，两种 CLI 的答复都写进去了
        let chat = std::fs::read_to_string(Workspace::for_group(&ws, "g1").unwrap().chat_path()).unwrap();
        assert!(chat.contains("@Codex go"));
        assert!(chat.contains("@Claude ok"));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn stops_at_call_limit() {
        let root = scratch("calls");
        let mut members = vec![spec("Claude", AgentKind::Claude, true)];
        members[0].cli_path = Some(fake_cli(
            &root,
            "claude.cmd",
            r#"{"result":"@Codex 继续","is_error":false}"#,
        ));

        let mut j = job(members);
        j.workspace = root.display().to_string();
        j.max_calls = 1;

        let sink = test_sink();
        run(sink.clone(), j, handle(false, false), None).await;

        let evs = events_of(&sink);
        assert_eq!(answers_of(&evs).len(), 1);
        let last_calls = evs
            .iter()
            .filter_map(|e| match e {
                GroupEvent::Usage { calls, .. } => Some(*calls),
                _ => None,
            })
            .last();
        assert_eq!(last_calls, Some(1));
        assert_eq!(states_of(&evs).last(), Some(&SessionState::Stopped));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn total_budget_caps_an_individual_cli_call() {
        let root = scratch("duration");
        let script = root.join("slow.cmd");
        std::fs::write(&script, "@echo off\r\nping.exe -n 10 127.0.0.1 >nul\r\n").unwrap();
        let mut member = spec("Claude", AgentKind::Claude, true);
        member.cli_path = Some(script.display().to_string());
        let mut job = job(vec![member]);
        job.workspace = root.display().to_string();
        job.max_duration_secs = 1;
        let sink = test_sink();
        tokio::time::timeout(Duration::from_secs(5), run(
            sink.clone(), job, handle(false, false), None,
        )).await.expect("the total budget must cut off the slow CLI");
        assert!(events_of(&sink).iter().any(|event| matches!(event,
            GroupEvent::Message { text, error: true, .. } if text.contains("可用时间")
        )));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn retries_a_failed_call_in_the_same_round_with_an_updated_path() {
        let root = scratch("retry");
        let failing = root.join("failed.cmd");
        std::fs::write(
            &failing,
            "@echo off\r\necho {\"result\":\"@done invalid success\",\"is_error\":false}\r\nexit /b 1\r\n",
        )
        .unwrap();
        let mut member = spec("Claude", AgentKind::Claude, true);
        member.cli_path = Some(failing.display().to_string());
        let mut j = job(vec![member.clone()]);
        j.workspace = root.display().to_string();
        j.max_rounds = 1;
        j.max_calls = 1;

        let sink = test_sink();
        run(sink.clone(), j.clone(), handle(false, false), None).await;
        let events = events_of(&sink);
        assert!(answers_of(&events).is_empty());
        let Some(GroupEvent::State {
            state: SessionState::Error, can_retry: true, retry: Some(checkpoint), ..
        }) = events.last() else {
            panic!("the failed call must be available for manual retry");
        };
        assert_eq!(checkpoint.call.calls, 1);
        assert_eq!(checkpoint.call.rounds, 1);

        member.cli_path = Some(fake_cli(
            &root,
            "repaired.cmd",
            r#"{"result":"@done repaired","is_error":false}"#,
        ));
        let request = |max_calls| ChatRetry {
            group_id: j.group_id.clone(),
            workspace: j.workspace.clone(),
            members: vec![member.clone()],
            limits: Limits { max_calls, max_rounds: 1, ..Limits::default() },
            bypass: false,
            native_clients: false,
        };
        assert!(checkpoint.as_ref().clone().prepare(request(1)).is_err());
        let retry = checkpoint.as_ref().clone().prepare(request(2)).unwrap();
        let sink = test_sink();
        run(sink.clone(), retry.job, handle(false, false), Some(retry.call)).await;
        let events = events_of(&sink);
        assert!(events.iter().any(|event| matches!(event, GroupEvent::Usage {
            rounds: 1, calls: 2, ..
        })));
        assert_eq!(states_of(&events).last(), Some(&SessionState::Done));
        assert_eq!(answers_of(&events), vec![("Claude".into(), "@done repaired".into())]);
        let chat = std::fs::read_to_string(Workspace::for_group(root, "g1").unwrap().chat_path()).unwrap();
        assert_eq!(chat.matches(crate::workspace::ARCHIVE_MARKER).count(), 1);
    }

    #[test]
    fn board_is_emitted_once_and_only_when_changed() {
        let root = scratch("board");
        let ws = Workspace::new(root.clone());
        ws.ensure_layout("做点事").unwrap();

        let sink = test_sink();
        let mut last = None;
        emit_board(&sink, "g1", &ws, &mut last);
        emit_board(&sink, "g1", &ws, &mut last);
        std::fs::write(
            ws.taskboard_path(),
            "# 任务板\n\n## 目标\n做点事\n\n## 待办\n- 先跑起来\n",
        )
        .unwrap();
        emit_board(&sink, "g1", &ws, &mut last);

        let boards = boards_of(&events_of(&sink));
        assert_eq!(boards.len(), 2, "内容没变时不重复发");
        assert_eq!(boards[0].goal, "做点事");
        assert_eq!(boards[1].todo, vec!["先跑起来"]);
    }

    #[tokio::test]
    async fn restored_native_reply_does_not_repeat_the_provider_call() {
        let root = scratch("native-handback");
        let mut member = spec("Codex", AgentKind::Codex, true);
        member.cli_path = Some(root.join("not-installed.exe").display().to_string());
        let mut job = job(vec![member]);
        job.workspace = root.display().to_string();
        job.native_clients = true;
        job.max_calls = 1;
        let result = RetryCall {
            pending_dispatch: false,
            instance_id: String::new(),
            agent: AgentKind::Codex,
            sender: "你".into(),
            message: job.task.clone(),
            rounds: 1,
            calls: 1,
            elapsed: Duration::from_secs(1),
            completed_reply: Some("@done 已完成原生任务".into()),
            claude_resume: None,
        };
        let sink = test_sink();
        run(sink.clone(), job, handle(false, false), Some(result)).await;
        let events = events_of(&sink);
        assert_eq!(states_of(&events).last(), Some(&SessionState::Done));
        assert_eq!(answers_of(&events), vec![("Codex".into(), "@done 已完成原生任务".into())]);
        assert!(events.iter().any(|event| matches!(event, GroupEvent::Usage { calls: 1, .. })));
    }

    #[test]
    fn board_event_keeps_the_frontend_contract() {
        let ev = GroupEvent::Board {
            group_id: "g1".into(),
            board: crate::board::TaskBoard {
                goal: "做点事".into(),
                ..Default::default()
            },
        };
        let json = serde_json::to_string(&ev).unwrap();
        assert!(json.contains(r#""kind":"board""#));
        assert!(json.contains(r#""group_id":"g1""#));
        assert!(json.contains(r#""goal":"做点事""#));
    }

    #[tokio::test]
    async fn pause_then_cancel_stops_without_calling_any_agent() {
        let root = scratch("pause");
        let mut j = job(vec![spec("Claude", AgentKind::Claude, true)]);
        j.workspace = root.display().to_string();

        let sink = test_sink();
        run(sink.clone(), j, handle(true, true), None).await;

        let evs = events_of(&sink);
        assert_eq!(states_of(&evs), vec![SessionState::Running, SessionState::Paused, SessionState::Stopped]);
        let boards = boards_of(&evs);
        assert_eq!(boards.len(), 1, "开局先推一次任务板");
        assert_eq!(boards[0].goal, "做点事");
        assert!(answers_of(&evs).is_empty());
        assert!(evs.iter().any(|e| matches!(
            e,
            GroupEvent::Message { text, .. } if text.contains("会话已终止")
        )));
    }
}

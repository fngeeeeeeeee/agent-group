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
use crate::config::AgentKind;
use crate::history::{Recorder, SessionState};
use crate::mention::{self, RouteReason};
use crate::process;
use crate::prompt;
use crate::workspace::Workspace;

pub const EVENT_NAME: &str = "agent-group:event";

#[derive(Debug, Clone, Deserialize)]
pub struct MemberSpec {
    pub name: String,
    pub cli: AgentKind,
    pub is_leader: bool,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub cli_path: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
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
}

/// 推给前端的事件。字段名保持 snake_case，和 `run_once` 的返回一致。
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum GroupEvent {
    State {
        group_id: String,
        state: SessionState,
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
    Board {
        group_id: String,
        board: crate::board::TaskBoard,
    },
}

#[derive(Clone)]
struct Handle {
    cancel: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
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
            }
        }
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
    let handle = sessions.begin(&job.group_id)?;
    let gid = job.group_id.clone();
    let ws = Workspace::new(&job.workspace);
    let recorder = match Recorder::start(&gid, &ws, &job.task) {
        Ok(recorder) => recorder,
        Err(error) => {
            sessions.end(&gid);
            return Err(format!("无法保存会话：{error:#}"));
        }
    };
    tauri::async_runtime::spawn(async move {
        run(Sink::App { app, recorder: Arc::new(Mutex::new(recorder)) }, job, handle).await;
        sessions.end(&gid);
    });
    Ok(())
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
    for (i, m) in job.members.iter().enumerate() {
        if job.members[..i].iter().any(|o| o.name == m.name) {
            return Err(format!("成员名字「{}」重复了", m.name));
        }
        if job.members[..i].iter().any(|o| o.cli == m.cli) {
            return Err(format!("群里 {} 重复了", m.cli.label()));
        }
    }
    Ok(())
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

async fn run(sink: Sink, job: ChatStart, handle: Handle) {
    let gid = job.group_id.clone();
    let ws = Workspace::new(PathBuf::from(&job.workspace));

    if let Err(e) = ws.ensure_layout(&job.task) {
        say(&sink, &gid, format!("无法准备工作区 .group 目录：{e}"), true);
        set_state(&sink, &gid, SessionState::Error);
        return;
    }
    if let Err(e) = ws.append_task(&job.task) {
        say(&sink, &gid, format!("写入群聊记录失败：{e}"), true);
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
    let mut rounds: u32 = 0;
    let mut calls: u32 = 0;
    let mut sender = "你".to_string();
    let mut message = job.task.clone();
    let mut current = leader.clone();
    let mut pause_announced = false;
    let mut last_board: Option<crate::board::TaskBoard> = None;

    emit_board(&sink, &gid, &ws, &mut last_board);
    set_state(&sink, &gid, SessionState::Running);

    loop {
        // 暂停只在两次调用之间生效：当前这次调用跑完再停
        if handle.paused.load(Ordering::Relaxed) {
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
        if calls >= job.max_calls {
            say(
                &sink,
                &gid,
                format!("已达到调用上限 {} 次，会话停在这里；可以再发一句接着推进。", job.max_calls),
                false,
            );
            set_state(&sink, &gid, SessionState::Stopped);
            return;
        }
        if t0.elapsed() >= Duration::from_secs(job.max_duration_secs) {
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
        if is_leader {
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

        emit(
            &sink,
            GroupEvent::Turn {
                group_id: gid.clone(),
                from: kind,
                to: None,
                round: rounds,
                call: calls + 1,
                reason: "thinking",
            },
        );

        let incoming = prompt::Incoming {
            from: &sender,
            text: &message,
        };
        let body = if is_leader {
            prompt::leader_prompt(&job.task, &incoming, calls + 1, job.max_calls)
        } else {
            prompt::member_prompt(&job.task, &current, &leader, &incoming)
        };
        let system = prompt::protocol_system(&ws, &members, &current, &leader);
        let req = AgentRequest {
            prompt: body,
            system: Some(system),
            cwd: ws.root().to_path_buf(),
            model: spec.model.clone(),
            timeout: Duration::from_secs(job.per_call_timeout_secs),
            bypass: job.bypass,
        };

        let adapter = match agent::resolve_adapter(kind, spec.cli_path.as_deref()) {
            Ok(a) => a,
            Err(e) => {
                say(&sink, &gid, format!("{current} 不可用：{e}"), true);
                set_state(&sink, &gid, SessionState::Error);
                return;
            }
        };
        let cmd = match adapter.build(&req) {
            Ok(c) => c,
            Err(e) => {
                say(&sink, &gid, format!("{current} 的命令拼装失败：{e}"), true);
                set_state(&sink, &gid, SessionState::Error);
                return;
            }
        };
        if let Err(e) = std::fs::create_dir_all(ws.runs_dir()) {
            say(&sink, &gid, format!("无法创建运行日志目录：{e}"), true);
            set_state(&sink, &gid, SessionState::Error);
            return;
        }
        let log = ws.new_run_log(&current);

        emit(
            &sink,
            GroupEvent::Agent {
                group_id: gid.clone(),
                agent: kind,
                state: "running",
            },
        );
        let out = process::run_with_cancel(&cmd, req.timeout, &log, Some(handle.cancel.clone())).await;
        emit(
            &sink,
            GroupEvent::Agent {
                group_id: gid.clone(),
                agent: kind,
                state: "idle",
            },
        );

        let out = match out {
            Ok(o) => o,
            Err(e) => {
                say(
                    &sink,
                    &gid,
                    format!("{current} 运行失败：{e}\n\n日志：{}", log.display()),
                    true,
                );
                set_state(&sink, &gid, SessionState::Error);
                return;
            }
        };

        calls += 1;
        emit(
            &sink,
            GroupEvent::Usage {
                group_id: gid.clone(),
                rounds,
                calls,
                elapsed_secs: t0.elapsed().as_secs(),
            },
        );

        if out.cancelled {
            say(&sink, &gid, "会话已终止，已经写进工作区的文件都保留着。", false);
            set_state(&sink, &gid, SessionState::Stopped);
            return;
        }
        if out.timed_out {
            say(
                &sink,
                &gid,
                format!("{current} 这次调用超过 {} 秒，已终止进程树。", job.per_call_timeout_secs),
                true,
            );
            set_state(&sink, &gid, SessionState::Error);
            return;
        }

        let answer = match adapter.extract_final(&out) {
            Ok(t) => t,
            Err(e) => {
                say(
                    &sink,
                    &gid,
                    format!("{current} 的输出读不出来：{e}\n\n日志：{}", log.display()),
                    true,
                );
                set_state(&sink, &gid, SessionState::Error);
                return;
            }
        };

        if let Err(e) = ws.append_message(&current, &answer) {
            say(&sink, &gid, format!("写入群聊记录失败：{e}"), true);
        }
        emit_board(&sink, &gid, &ws, &mut last_board);

        let meta = format!(
            "{:.1}s · 退出码 {}",
            out.duration.as_secs_f64(),
            out.exit.map(|c| c.to_string()).unwrap_or_else(|| "无".into())
        );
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

        let routing = mention::route(&current, &answer, &members);
        if let Some(note) = routing.note {
            say(&sink, &gid, note, false);
        }

        let Some(target) = routing.target else {
            emit(
                &sink,
                GroupEvent::Turn {
                    group_id: gid.clone(),
                    from: kind,
                    to: None,
                    round: rounds,
                    call: calls,
                    reason: "done",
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
                group_id: gid.clone(),
                from: kind,
                to: Some(target_kind),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(name: &str, cli: AgentKind, leader: bool) -> MemberSpec {
        MemberSpec {
            name: name.into(),
            cli,
            is_leader: leader,
            model: None,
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
        }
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
        run(sink.clone(), j, handle(false, false)).await;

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
        let chat = std::fs::read_to_string(PathBuf::from(&ws).join(".group").join("chat.md")).unwrap();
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
        run(sink.clone(), j, handle(false, false)).await;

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
        run(sink.clone(), j, handle(true, true)).await;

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

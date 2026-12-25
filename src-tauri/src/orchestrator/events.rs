use super::*;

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
        attempt: Option<(Box<RetryCheckpoint>, String, bool)>,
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
        calls: u32,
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

/// 事件出口：桌面应用走 AppHandle，测试里收进内存向量。
#[derive(Clone)]
pub(super) enum Sink {
    App {
        app: AppHandle,
        recorder: Arc<Mutex<Recorder>>,
    },
    /// 测试里把事件收进内存，不构造 AppHandle
    #[cfg_attr(not(test), allow(dead_code))]
    Test(Arc<Mutex<Vec<GroupEvent>>>),
    #[cfg(test)]
    RecordedTest {
        recorder: Arc<Mutex<Recorder>>,
        items: Arc<Mutex<Vec<GroupEvent>>>,
        exit_after_reply: Option<String>,
    },
}

impl Sink {
    pub(super) fn context(
        &self,
        board: Option<&crate::board::TaskBoard>,
        task: &str,
        incoming: &prompt::Incoming<'_>,
    ) -> String {
        let recorder = match self {
            Self::App { recorder, .. } => Some(recorder),
            #[cfg(test)]
            Self::RecordedTest { recorder, .. } => Some(recorder),
            Self::Test(_) => None,
        };
        if let Some(recorder) = recorder {
            if let Ok(r) = recorder.lock() {
                return prompt::context(r.recent_replies(), board, task, incoming);
            }
        }
        prompt::context(std::iter::empty(), board, task, incoming)
    }

    pub(super) fn saved_latest(&self) -> bool {
        match self {
            Self::App { recorder, .. } => recorder.lock().is_ok_and(|r| r.saved_latest()),
            Self::Test(_) => true,
            #[cfg(test)]
            Self::RecordedTest { recorder, .. } => recorder.lock().is_ok_and(|r| r.saved_latest()),
        }
    }

    pub(super) fn emit(&self, ev: GroupEvent) {
        match self {
            Sink::App { app, recorder } => {
                if let Ok(mut recorder) = recorder.lock() {
                    if let Some(text) = recorder.record(&ev) {
                        let _ =
                            app.emit(EVENT_NAME, system_message(recorder.group_id(), text, true));
                    }
                }
                let _ = app.emit(EVENT_NAME, ev);
            }
            #[cfg(test)]
            Sink::RecordedTest {
                recorder,
                items,
                exit_after_reply,
            } => {
                let mut recorder = recorder.lock().unwrap();
                assert!(recorder.record(&ev).is_none() && recorder.saved_latest());
                if matches!(&ev, GroupEvent::Message { agent: Some(_), text, error: false, .. } if exit_after_reply.as_ref() == Some(text))
                {
                    // Only configured by the dedicated subprocess fixture.
                    std::process::exit(42);
                }
                items.lock().unwrap().push(ev);
            }
            Sink::Test(items) => {
                if let Ok(mut v) = items.lock() {
                    v.push(ev);
                }
            }
        }
    }
}

pub(super) fn emit(sink: &Sink, ev: GroupEvent) {
    sink.emit(ev);
}

pub(super) fn say(sink: &Sink, gid: &str, text: impl Into<String>, error: bool) {
    sink.emit(system_message(gid, text.into(), error));
}

pub(super) fn system_message(gid: &str, text: String, error: bool) -> GroupEvent {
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

pub(super) fn set_state(sink: &Sink, gid: &str, state: SessionState) {
    sink.emit(GroupEvent::State {
        group_id: gid.to_string(),
        state,
        can_retry: false,
        retry: None,
    });
}

/// 读磁盘上的任务板推给前端；内容没变就不重复发。
pub(super) fn emit_board(
    sink: &Sink,
    gid: &str,
    ws: &Workspace,
    last: &mut Option<crate::board::TaskBoard>,
) {
    let Ok(Some(md)) = ws.read_taskboard() else {
        return;
    };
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

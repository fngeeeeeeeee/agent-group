use super::*;

pub fn load(group_id: &str, workspace: &str) -> Result<HistoryView> {
    load_at(&archive_dir(), group_id, workspace)
}

pub(super) fn load_at(dir: &Path, group_id: &str, workspace: &str) -> Result<HistoryView> {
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
            Err(e)
                if matches!(
                    e.downcast_ref::<fs::TryLockError>(),
                    Some(fs::TryLockError::WouldBlock)
                ) => {}
            Err(e) => return Err(e),
        }
    }
    let pending_dispatch = history
        .retry
        .as_deref()
        .is_some_and(RetryCheckpoint::pending_dispatch);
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
        let target = history
            .retry
            .as_deref()
            .and_then(RetryCheckpoint::member)
            .map(|m| m.name.as_str())
            .unwrap_or("下一位成员");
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

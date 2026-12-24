use super::*;

impl RetryCall {
    pub(super) fn matches(&self, member: &MemberSpec) -> bool {
        self.agent == member.cli
            && (self.instance_id.is_empty() || member.instance_id == self.instance_id)
    }
}

impl RetryCheckpoint {
    pub(crate) fn member(&self) -> Option<&MemberSpec> {
        self.job.members.iter().find(|m| self.call.matches(m))
    }

    pub(crate) fn assignment(&self) -> &str {
        &self.call.message
    }

    pub(crate) fn reserve_attempt(&mut self, call: u32) {
        self.call.calls = self.call.calls.max(call);
    }

    pub(super) fn prepare(mut self, request: ChatRetry) -> Result<Self, String> {
        if self.job.group_id != request.group_id || self.job.workspace != request.workspace {
            return Err("请切回这次会话原来的工作文件夹后重试".into());
        }
        // 保留原来的路由和任务，允许用户先修正 CLI 路径和限额。
        for member in &mut self.job.members {
            let Some(updated) = request.members.iter().find(|m| {
                m.cli == member.cli
                    && (if member.instance_id.is_empty() {
                        request
                            .members
                            .iter()
                            .filter(|other| other.cli == m.cli)
                            .count()
                            == 1
                    } else {
                        m.instance_id == member.instance_id
                    })
            }) else {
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
        if self.call.completed_reply.is_none()
            && self.call.claude_resume.is_none()
            && (self.call.calls >= self.job.max_calls
                || self.call.rounds > self.job.max_rounds
                || self.call.elapsed >= Duration::from_secs(self.job.max_duration_secs))
        {
            return Err("重试需要剩余的调用、轮次和时间额度，可在「限额与权限」中调整".into());
        }
        Ok(self)
    }
}

pub fn retry(app: AppHandle, sessions: Sessions, request: ChatRetry) -> Result<(), String> {
    let gid = request.group_id.clone();
    let handle = sessions.begin(&gid)?;
    let prepared = (|| {
        let (mut recorder, checkpoint) =
            Recorder::open_retry(&gid).map_err(|e| format!("{e:#}"))?;
        let checkpoint = checkpoint.prepare(request)?;
        recorder
            .begin_retry()
            .map_err(|e| format!("无法保存重试状态：{e:#}"))?;
        Ok::<_, String>((recorder, checkpoint))
    })();
    let (recorder, checkpoint) = match prepared {
        Ok(prepared) => prepared,
        Err(error) => {
            sessions.end(&gid);
            return Err(error);
        }
    };
    launch(
        app,
        sessions,
        checkpoint.job,
        handle,
        recorder,
        Some(checkpoint.call),
    );
    Ok(())
}

pub fn recover_native(
    app: AppHandle,
    sessions: Sessions,
    request: ChatRetry,
    session_id: &str,
    turn_id: &str,
) -> Result<(), String> {
    let gid = request.group_id.clone();
    let handle = sessions.begin(&gid)?;
    let prepared = (|| {
        let (mut recorder, checkpoint) =
            Recorder::open_native_continuation(&gid, session_id, turn_id)
                .map_err(|error| format!("{error:#}"))?;
        let checkpoint = checkpoint.prepare(request)?;
        recorder
            .begin_native_continuation()
            .map_err(|error| format!("{error:#}"))?;
        Ok::<_, String>((recorder, checkpoint))
    })();
    match prepared {
        Ok((recorder, checkpoint)) => {
            launch(
                app,
                sessions,
                checkpoint.job,
                handle,
                recorder,
                Some(checkpoint.call),
            );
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
    if request.native_clients != job.native_clients {
        return Err("恢复批次需保持原生接管设置与原任务一致".into());
    }
    let leader_id = job
        .members
        .iter()
        .find(|m| m.is_leader)
        .unwrap()
        .instance_id
        .clone();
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

pub(super) fn set_retryable_failure(
    sink: &Sink,
    job: &ChatStart,
    call: RetryCall,
    native_stopped: bool,
) {
    sink.emit(GroupEvent::State {
        group_id: job.group_id.clone(),
        state: if native_stopped {
            SessionState::WaitingDecision
        } else {
            SessionState::Error
        },
        can_retry: true,
        retry: Some(Box::new(RetryCheckpoint {
            job: job.clone(),
            call,
        })),
    });
}

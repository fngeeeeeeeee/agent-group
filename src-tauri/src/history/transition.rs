use super::*;

impl History {
    // Return false for transient UI events. The recorder owns transaction boundaries.
    pub(super) fn apply(&mut self, event: &GroupEvent) -> bool {
        match event {
            GroupEvent::State { state, retry, .. } => {
                self.state = *state;
                if matches!(state, SessionState::Done | SessionState::Stopped) {
                    self.batch_pending = false;
                    self.job = None;
                }
                if let Some(task) = &mut self.serial
                    && task.state == ParallelState::Running
                    && matches!(
                        state,
                        SessionState::Error | SessionState::WaitingDecision | SessionState::Stopped
                    )
                {
                    task.elapsed_ms = task
                        .started_ms
                        .map(|ms| (Local::now().timestamp_millis() - ms).max(0));
                    task.state = if *state == SessionState::Stopped {
                        ParallelState::Cancelled
                    } else {
                        ParallelState::Failed
                    };
                    task.detail = self
                        .messages
                        .last()
                        .filter(|m| m.error)
                        .map(|m| m.text.clone());
                }
                if !matches!(state, SessionState::Running | SessionState::Paused) {
                    self.retry = retry.clone();
                    self.native_continuation = None;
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
                    let task = if self.batch_pending {
                        self.tasks
                            .iter_mut()
                            .find(|t| t.member == *from && t.state == ParallelState::Running)
                    } else {
                        self.serial.as_mut()
                    };
                    if let Some(task) = task {
                        if task.elapsed_ms.is_none() {
                            task.elapsed_ms = task
                                .started_ms
                                .map(|ms| (Local::now().timestamp_millis() - ms).max(0));
                        }
                        task.state = ParallelState::Succeeded;
                        task.output_seq = Some(self.messages.len());
                        if self.batch_pending {
                            task.reply = Some(text.clone());
                        }
                    }
                    self.retry = None;
                    self.native_continuation = None;
                }
                self.messages.push(Message {
                    kind: if agent.is_some() {
                        MessageKind::Agent
                    } else {
                        MessageKind::System
                    },
                    ts: Local::now().timestamp_millis(),
                    from: from.clone(),
                    agent_id: *agent,
                    instance_id: self
                        .job
                        .as_ref()
                        .and_then(|j| {
                            j.members
                                .iter()
                                .find(|m| m.name == *from && Some(m.cli) == *agent)
                        })
                        .map(|m| m.instance_id.clone()),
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
                self.usage = Usage {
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
                    self.batch_pending = false;
                    self.retry = Some(checkpoint.clone());
                    let previous = self
                        .serial
                        .take()
                        .filter(|t| *retry && t.state != ParallelState::Succeeded);
                    let id = previous
                        .as_ref()
                        .map(|t| t.id.clone())
                        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
                    self.serial = Some(ParallelTask {
                        delivery: None,
                        started_ms: Some(Local::now().timestamp_millis()),
                        elapsed_ms: None,
                        previous_dirs: vec![],
                        id,
                        member: checkpoint
                            .member()
                            .map(|m| m.name.clone())
                            .unwrap_or_else(|| from.label().into()),
                        instance_id: checkpoint
                            .member()
                            .map(|m| m.instance_id.clone())
                            .unwrap_or_default(),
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
                    && let Some(retry) = &mut self.retry
                {
                    retry.reserve_attempt(*call);
                }
                self.turn = Some(Turn {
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
                    self.last_native = Some(session.clone());
                    self.native_continuation = continuation.clone();
                }
            }
            GroupEvent::Parallel { tasks, calls, .. } => {
                self.usage.calls = *calls;
                let previous = std::mem::replace(&mut self.tasks, tasks.clone());
                for task in &mut self.tasks {
                    task.output_seq = previous
                        .iter()
                        .find(|t| t.id == task.id)
                        .and_then(|t| t.output_seq);
                }
                self.batch_pending = true;
            }
            GroupEvent::Agent { .. } | GroupEvent::Board { .. } => return false,
        }
        true
    }
}

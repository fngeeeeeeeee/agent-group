use super::*;

pub(super) async fn run(sink: Sink, job: ChatStart, handle: Handle, retry: Option<RetryCall>) {
    let gid = job.group_id.clone();
    let workspace = Workspace::for_group(&job.workspace, &gid).and_then(|ws| {
        ws.ensure_layout(&job.task)?;
        Ok(ws)
    });
    let ws = match workspace {
        Ok(ws) => ws,
        Err(e) => {
            say(
                &sink,
                &gid,
                format!("无法准备工作区 .group 目录：{e}"),
                true,
            );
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
                    say(
                        &sink,
                        &gid,
                        format!("接收「{name}」上次原生会话的答复。"),
                        false,
                    );
                } else if recovered_claude.is_some() {
                    say(&sink, &gid, "正在连接上次的 Claude 后台会话。", false);
                } else {
                    say(&sink, &gid, format!("正在重试「{name}」的调用。"), false);
                }
                (
                    call.rounds,
                    call.calls,
                    call.sender,
                    call.message,
                    name,
                    call.elapsed,
                )
            }
            None => {
                let target = mention::extract_target(&job.task)
                    .and_then(|token| resolve_name(&job, &token).ok())
                    .filter(|name| by_name.contains_key(name.as_str()))
                    .unwrap_or_else(|| leader.clone());
                (0, 0, "你".into(), job.task.clone(), target, Duration::ZERO)
            }
        };
    let elapsed = || previously_elapsed.saturating_add(t0.elapsed());
    let mut pause_announced = false;
    let mut last_board: Option<crate::board::TaskBoard> = None;

    emit_board(&sink, &gid, &ws, &mut last_board);
    set_state(&sink, &gid, SessionState::Running);

    loop {
        // 暂停只在两次调用之间生效：当前这次调用跑完再停
        if handle.paused.load(Ordering::Relaxed)
            && elapsed() < Duration::from_secs(job.max_duration_secs)
        {
            if !pause_announced {
                pause_announced = true;
                set_state(&sink, &gid, SessionState::Paused);
            }
            if handle.cancel.load(Ordering::Relaxed) {
                say(
                    &sink,
                    &gid,
                    "会话已终止，已经写进工作区的文件都保留着。",
                    false,
                );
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
            say(
                &sink,
                &gid,
                "会话已终止，已经写进工作区的文件都保留着。",
                false,
            );
            set_state(&sink, &gid, SessionState::Stopped);
            return;
        }
        let resuming = recovered_reply.is_some() || recovered_claude.is_some();
        if !resuming && calls >= job.max_calls {
            say(
                &sink,
                &gid,
                format!(
                    "已达到调用上限 {} 次，会话停在这里；可以再发一句接着推进。",
                    job.max_calls
                ),
                false,
            );
            set_state(&sink, &gid, SessionState::Stopped);
            return;
        }
        if !resuming && elapsed() >= Duration::from_secs(job.max_duration_secs) {
            say(
                &sink,
                &gid,
                format!(
                    "已达到时长上限 {} 秒，会话停在这里。",
                    job.max_duration_secs
                ),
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
            say(
                &sink,
                &gid,
                format!("找不到成员「{current}」的配置，会话中止。"),
                true,
            );
            set_state(&sink, &gid, SessionState::Error);
            return;
        };
        let kind = spec.cli;
        let fail = |text: String, calls, native_stopped| {
            say(&sink, &gid, agent::diagnosis::describe(&text), true);
            set_retryable_failure(
                &sink,
                &job,
                RetryCall {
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
                },
                native_stopped,
            );
        };

        let call_number = calls + u32::from(!resuming);
        let log = ws.new_run_log(&current);
        emit(
            &sink,
            GroupEvent::Turn {
                member: current.clone(),
                target: None,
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
            let available = job
                .members
                .iter()
                .filter(|m| {
                    !m.is_leader
                        && (!job.native_clients
                            || matches!(m.cli, AgentKind::Codex | AgentKind::Dsh))
                })
                .count();
            if available >= 2
                && job.max_calls.saturating_sub(call_number) >= 3
                && rounds < job.max_rounds
            {
                body.push_str(prompt::parallel_leader_rules());
                if job.native_clients {
                    body.push_str("\n原生并行只派给 Codex 和 DeepSeek 的实例，使用完整实例名。");
                }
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
            let claude_resume = if reply.is_none() {
                handle.native.claude_resume()
            } else {
                None
            };
            let continuation = (reply.is_some() || claude_resume.is_some()).then(|| {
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
                        completed_reply: reply,
                        claude_resume,
                    },
                })
            });
            sink.emit(GroupEvent::Native {
                group_id: gid.clone(),
                session,
                continuation,
            });
        };
        let result = if let Some(reply) = recovered_reply.take() {
            Ok((reply, "原生客户端 · 重启后交还".into()))
        } else if native_call && kind == AgentKind::Dsh {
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
            let started = Instant::now();
            let result = native::dsh::run(
                &req,
                &log,
                &handle.cancel,
                &mut submitted,
                &handle.native,
                call_number,
                announce,
            )
            .await;
            handle.native.clear();
            sink.emit(GroupEvent::Native {
                group_id: gid.clone(),
                session: None,
                continuation: None,
            });
            result.map(|text| {
                (
                    text,
                    format!(
                        "{:.1}s · DeepSeek Harness 桌面端",
                        started.elapsed().as_secs_f64()
                    ),
                )
            })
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
                    native::claude::resume(
                        &cmd.program,
                        source,
                        &req,
                        &log,
                        &handle.native,
                        call_number,
                        &handle.cancel,
                        announce,
                    )
                    .await
                } else {
                    match kind {
                        AgentKind::Codex => {
                            native::codex::run(
                                &cmd.program,
                                &req,
                                &log,
                                &handle.native,
                                calls + 1,
                                &handle.cancel,
                                announce,
                                &mut submitted,
                            )
                            .await
                        }
                        AgentKind::Claude => {
                            native::claude::run(
                                &cmd.program,
                                &req,
                                &log,
                                &handle.native,
                                calls + 1,
                                &handle.cancel,
                                announce,
                                &mut submitted,
                            )
                            .await
                        }
                        AgentKind::Agy => {
                            native::agy::run(
                                &cmd.program,
                                &req,
                                &log,
                                &handle.native,
                                calls + 1,
                                &handle.cancel,
                                announce,
                                &mut submitted,
                            )
                            .await
                        }
                        AgentKind::Dsh => {
                            unreachable!("desktop dispatch does not use a CLI adapter")
                        }
                    }
                };
                handle.native.clear();
                sink.emit(GroupEvent::Native {
                    group_id: gid.clone(),
                    session: None,
                    continuation: None,
                });
                result.map(|reply| {
                    (
                        reply.text,
                        format!("{:.1}s · 原生客户端", reply.duration.as_secs_f64()),
                    )
                })
            } else {
                match process::run_with_cancel(&cmd, req.timeout, &log, Some(handle.cancel.clone()))
                    .await
                {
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
                say(
                    &sink,
                    &gid,
                    "会话已终止，已经写进工作区的文件都保留着。",
                    false,
                );
            }
            set_state(&sink, &gid, SessionState::Stopped);
            return;
        }
        let (answer, meta) = match result {
            Ok(reply) => reply,
            Err(error) => {
                fail(
                    format!("{current} 运行失败：{error:#}\n\n日志：{}", log.display()),
                    calls,
                    (native_call && submitted) || resuming,
                );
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
                    message =
                        format!("并行派活无效：{error}。请修正任务清单，或者使用单成员 @ 派发。");
                    continue;
                }
            };
            let Some(summary) = parallel::run(
                &sink, &job, &handle, &ws, tasks, rounds, &mut calls, &elapsed,
            )
            .await
            else {
                set_state(&sink, &gid, SessionState::Stopped);
                return;
            };
            emit_board(&sink, &gid, &ws, &mut last_board);
            sender = "并行任务结果".into();
            message = summary;
            current = leader.clone();
            continue;
        }

        let routing = match route_reply(&job, &current, &answer, &members) {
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
                    member: current.clone(),
                    target: None,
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
                member: current.clone(),
                target: Some(target.clone()),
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

pub(super) fn read_headless_reply(
    adapter: &dyn agent::AgentAdapter,
    out: &process::RunOutput,
    req: &AgentRequest,
) -> anyhow::Result<(String, String)> {
    if out.timed_out {
        anyhow::bail!(
            "已用完本次可用时间（{:.1} 秒），已终止进程树。",
            req.timeout.as_secs_f64()
        );
    }
    let extracted = adapter.extract_final(out);
    if (out.exit != Some(0) || extracted.is_err())
        && let Some(hint) = extracted
            .as_ref()
            .err()
            .and_then(|e| agent::diagnosis::hint(&e.to_string()))
            .or_else(|| agent::diagnosis::hint(&out.stderr))
    {
        anyhow::bail!("【诊断】{hint}");
    }
    let answer = extracted?;
    if out.exit != Some(0) {
        anyhow::bail!("退出码 {:?}", out.exit);
    }
    Ok((
        answer,
        format!("{:.1}s · 退出码 0", out.duration.as_secs_f64()),
    ))
}

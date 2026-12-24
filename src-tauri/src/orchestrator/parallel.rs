use std::sync::atomic::Ordering;
use std::time::Duration;

use futures_util::{StreamExt, stream::FuturesUnordered};

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParallelState {
    Queued,
    Unconfirmed,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParallelTask {
    #[serde(default)]
    pub(crate) instance_id: String,
    #[serde(default)]
    pub(crate) native: Option<native::View>,
    #[serde(default)]
    pub(crate) delivery: Option<delivery::Delivery>,
    #[serde(default)]
    pub(crate) started_ms: Option<i64>,
    #[serde(default)]
    pub(crate) elapsed_ms: Option<i64>,
    #[serde(default)]
    pub(crate) previous_dirs: Vec<PathBuf>,
    pub(crate) id: String,
    pub(crate) member: String,
    pub(crate) task: String,
    pub(crate) state: ParallelState,
    pub(crate) detail: Option<String>,
    pub(crate) attempt: u32,
    pub(crate) log: Option<String>,
    pub(crate) reply: Option<String>,
    pub(crate) output_seq: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Assignment {
    member: String,
    task: String,
}

pub(super) struct Work<'a> {
    member: &'a MemberSpec,
    pub(super) task: ParallelTask,
}

#[derive(Default)]
pub(super) struct RetryChoice {
    pub(crate) controls: HashMap<String, Arc<native::Control>>,
    running: HashMap<String, Arc<AtomicBool>>,
    allowed: Vec<String>,
    selected: Option<String>,
}

impl RetryChoice {
    pub(super) fn reviewing(&self, key: &str) -> bool {
        self.allowed
            .iter()
            .any(|a| a == key && a.starts_with("review:"))
    }
    pub(super) fn cancel_all(&self) {
        for token in self.running.values() {
            token.store(true, Ordering::Relaxed);
        }
    }
    pub(super) fn cancel_one(&self, id: &str) -> Result<(), String> {
        let token = self.running.get(id).ok_or("该任务已结束或尚未开始")?;
        if token.swap(true, Ordering::Relaxed) {
            return Err("正在停止该任务".into());
        }
        Ok(())
    }

    pub(super) fn choose(&mut self, id: &str) -> Result<(), String> {
        if !self.allowed.iter().any(|allowed| allowed == id) {
            return Err("这个任务当前无法重试".into());
        }
        self.allowed.clear();
        self.selected = Some(id.into());
        Ok(())
    }

    #[cfg(all(test, windows))]
    pub(super) fn allowed_for_test(&self) -> Option<String> {
        self.allowed.first().cloned()
    }
}

pub(super) fn parse_plan<'a>(
    answer: &str,
    job: &'a ChatStart,
    calls: u32,
    rounds: u32,
) -> Result<Vec<Work<'a>>, String> {
    let payload = answer
        .trim_start()
        .split_once('\n')
        .map_or("", |(_, payload)| payload);
    let list: Vec<Assignment> =
        serde_json::from_str(payload).map_err(|_| "请在 @并行 下方提供任务 JSON 数组")?;
    if list.len() < 2 || list.len() >= job.members.len() {
        return Err("任务清单须包含至少两位不同成员，Leader 负责汇总".into());
    }
    if job.max_calls.saturating_sub(calls) <= list.len() as u32 || rounds >= job.max_rounds {
        return Err("剩余额度须覆盖本批调用和 Leader 汇总".into());
    }

    let mut work: Vec<Work<'_>> = Vec::with_capacity(list.len());
    for item in list {
        let name = resolve_name(job, item.member.trim())?;
        let member = job
            .members
            .iter()
            .find(|member| member.name == name && !member.is_leader)
            .ok_or_else(|| format!("找不到可接手的成员「{name}」"))?;
        if item.task.trim().is_empty() || work.iter().any(|item| item.member.name == member.name) {
            return Err("每位成员须有一项独立且非空的任务".into());
        }
        if job.native_clients && !matches!(member.cli, AgentKind::Codex | AgentKind::Dsh) {
            return Err("原生并行仅支持 Codex 和 DeepSeek 成员".into());
        }
        work.push(Work {
            member,
            task: ParallelTask {
                instance_id: member.instance_id.clone(),
                native: None,
                delivery: None,
                started_ms: None,
                elapsed_ms: None,
                previous_dirs: vec![],
                id: uuid::Uuid::new_v4().to_string(),
                member: member.name.clone(),
                task: item.task.trim().into(),
                state: ParallelState::Queued,
                detail: None,
                attempt: 0,
                log: None,
                reply: None,
                output_seq: None,
            },
        });
    }
    Ok(work)
}

fn publish(sink: &Sink, group_id: &str, work: &[Work<'_>], calls: u32) {
    sink.emit(GroupEvent::Parallel {
        group_id: group_id.into(),
        calls,
        tasks: work.iter().map(|item| item.task.clone()).collect(),
    });
}

async fn run_member(
    job: &ChatStart,
    cancel: Arc<AtomicBool>,
    cwd: PathBuf,
    member: &MemberSpec,
    control: &native::Control,
    call: u32,
    submitted: &mut bool,
    announce: impl Fn(Option<native::View>),
    assignment: &str,
    timeout: Duration,
    log: &std::path::Path,
) -> anyhow::Result<(String, String)> {
    let req = AgentRequest {
        prompt: prompt::parallel_member_prompt(&job.task, assignment),
        system: Some(prompt::role_context(member, &job.members)).filter(|s| !s.is_empty()),
        cwd,
        model: member.model.clone(),
        timeout,
        bypass: false,
    };
    if job.native_clients {
        let started = Instant::now();
        let answer = match member.cli {
            AgentKind::Dsh => {
                native::dsh::run(&req, log, &cancel, submitted, control, call, announce).await?
            }
            AgentKind::Codex => {
                let adapter = agent::resolve_adapter(member.cli, member.cli_path.as_deref())?;
                let cmd = adapter.build(&req)?;
                native::codex::run(
                    &cmd.program,
                    &req,
                    log,
                    control,
                    call,
                    &cancel,
                    announce,
                    submitted,
                )
                .await?
                .text
            }
            _ => anyhow::bail!("该成员不支持原生并行"),
        };
        return Ok((
            answer,
            format!("{:.1}s · 原生客户端", started.elapsed().as_secs_f64()),
        ));
    }
    let adapter = agent::resolve_adapter(member.cli, member.cli_path.as_deref())?;
    let cmd = adapter.build(&req)?;
    let out = process::run_with_cancel(&cmd, timeout, log, Some(cancel)).await?;
    read_headless_reply(&*adapter, &out, &req)
}

pub(super) fn restore<'a>(
    job: &'a ChatStart,
    tasks: Vec<ParallelTask>,
    selected: &str,
) -> Result<Vec<Work<'a>>, String> {
    let summary = tasks
        .iter()
        .all(|t| t.state == ParallelState::Succeeded && t.reply.is_some());
    let review = tasks
        .iter()
        .find(|t| {
            t.delivery
                .as_ref()
                .is_some_and(|d| !d.reviewed && !d.conflicts.is_empty())
        })
        .map(|t| format!("review:{}", t.id));
    let confirmed = summary && review.as_deref() == Some(selected);
    if tasks.is_empty()
        || (selected.is_empty() && (!summary || review.is_some()))
        || (!confirmed
            && !selected.is_empty()
            && !tasks.iter().any(|t| {
                t.id == selected
                    && matches!(
                        t.state,
                        ParallelState::Failed
                            | ParallelState::Unconfirmed
                            | ParallelState::Cancelled
                    )
            }))
    {
        return Err("只能手动执行未完成的任务，或在全部成功后继续汇总".into());
    }
    tasks
        .into_iter()
        .map(|mut task| {
            if confirmed && let Some(d) = task.delivery.as_mut() {
                d.reviewed = true;
            }
            let member = job
                .members
                .iter()
                .find(|m| {
                    !m.is_leader
                        && m.name == task.member
                        && (task.instance_id.is_empty() || task.instance_id == m.instance_id)
                })
                .ok_or("找不到原批次成员")?;
            if task.id == selected {
                task.state = ParallelState::Queued;
                task.reply = None;
            }
            Ok(Work { member, task })
        })
        .collect()
}

async fn collect_deliveries(
    sink: &Sink,
    job: &ChatStart,
    handle: &Handle,
    ws: &Workspace,
    work: &mut [Work<'_>],
    calls: u32,
    elapsed: &impl Fn() -> Duration,
) -> Option<()> {
    let gid = &job.group_id;
    if !sink.saved_latest() || handle.cancel.load(Ordering::Relaxed) {
        say(
            sink,
            gid,
            "交付记录尚未保存或任务已停止，未合入文件。",
            true,
        );
        return None;
    }
    let root = ws.root().to_owned();
    let group = ws.group_dir();
    let items: Vec<_> = work
        .iter()
        .filter_map(|item| {
            Some((
                item.task.id.clone(),
                item.task.member.clone(),
                item.task.delivery.clone()?,
            ))
        })
        .collect();
    let merged = tokio::task::spawn_blocking(move || {
        for (id, _, d) in &items {
            if !d.reviewed {
                management::cache_originals(&root, &group, id, d);
            }
        }
        delivery::merge_named(
            &root,
            &group,
            items.into_iter().map(|(_, name, d)| (name, d)).collect(),
        )
    })
    .await;
    let mut results = match merged {
        Ok(Ok(deliveries)) => deliveries.into_iter(),
        error => {
            say(
                sink,
                gid,
                format!("合入文件失败，请检查成员目录：{error:?}"),
                true,
            );
            return None;
        }
    };
    for item in work.iter_mut().filter(|w| w.task.delivery.is_some()) {
        item.task.delivery = results.next();
    }
    publish(sink, gid, work, calls);
    let conflict = work
        .iter()
        .find(|w| w.task.delivery.as_ref().is_some_and(|d| !d.reviewed));
    if let Some(item) = conflict {
        let key = format!("review:{}", item.task.id);
        if let Ok(mut choice) = handle.parallel_retry.lock() {
            choice.allowed = vec![key.clone()];
        }
        say(
            sink,
            gid,
            "有文件需你决定，冲突文件未覆盖。请在任务中心查看差异，按需采用成员版本或手动合并，再按主目录现状汇总。",
            false,
        );
        set_state(sink, gid, SessionState::WaitingDecision);
        loop {
            if handle.cancel.load(Ordering::Relaxed)
                || elapsed() >= Duration::from_secs(job.max_duration_secs)
            {
                return None;
            }
            if handle
                .parallel_retry
                .lock()
                .ok()
                .and_then(|mut c| c.selected.take())
                .as_deref()
                == Some(&key)
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        for item in work.iter_mut() {
            if let Some(d) = &mut item.task.delivery {
                d.reviewed = true;
            }
        }
        publish(sink, gid, work, calls);
        set_state(sink, gid, SessionState::Running);
    }
    Some(())
}

pub(super) async fn run(
    sink: &Sink,
    job: &ChatStart,
    handle: &Handle,
    ws: &Workspace,
    mut work: Vec<Work<'_>>,
    rounds: u32,
    calls: &mut u32,
    elapsed: &impl Fn() -> Duration,
) -> Option<String> {
    let gid = &job.group_id;
    let duration = Duration::from_secs(job.max_duration_secs);
    publish(sink, gid, &work, *calls);
    let mut next: Vec<_> = work
        .iter()
        .enumerate()
        .filter_map(|(i, w)| (w.task.state == ParallelState::Queued).then_some(i))
        .collect();
    loop {
        if handle.paused.load(Ordering::Relaxed) {
            set_state(sink, gid, SessionState::Paused);
            while handle.paused.load(Ordering::Relaxed)
                && !handle.cancel.load(Ordering::Relaxed)
                && elapsed() < duration
            {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            set_state(sink, gid, SessionState::Running);
        }
        if handle.cancel.load(Ordering::Relaxed) || elapsed() >= duration {
            for item in &mut work {
                if item.task.state == ParallelState::Queued {
                    item.task.state = ParallelState::Cancelled;
                }
            }
            publish(sink, gid, &work, *calls);
            say(sink, gid, "并行派活已停止。", false);
            return None;
        }

        let mut pending = FuturesUnordered::new();
        let (updates, mut changes) =
            tokio::sync::mpsc::unbounded_channel::<(usize, native::View)>();
        for index in next.drain(..) {
            let item = &mut work[index];
            item.task.state = ParallelState::Running;
            item.task.detail = None;
            item.task.native = None;
            let member = item.member;
            let assignment = item.task.task.clone();
            let log = ws.new_run_log(&member.name);
            item.task.attempt += 1;
            item.task.log = Some(log.display().to_string());
            if let Some(old) = item.task.delivery.take() {
                item.task.previous_dirs.push(old.directory);
            }
            item.task.started_ms = None;
            item.task.elapsed_ms = None;
            let root = ws.root().to_owned();
            let group = ws.group_dir();
            let prepared =
                match tokio::task::spawn_blocking(move || delivery::prepare(&root, &group)).await {
                    Ok(Ok(p)) => p,
                    failure => {
                        item.task.state = ParallelState::Failed;
                        item.task.detail = Some(match failure {
                            Ok(Err(e)) => format!("准备独立目录失败：{e:#}"),
                            Err(e) => e.to_string(),
                            _ => unreachable!(),
                        });
                        continue;
                    }
                };
            item.task.delivery = Some(prepared.delivery.clone());
            let token = Arc::new(AtomicBool::new(false));
            handle.parallel_retry.lock().ok()?.running.insert(
                format!("{}:{}", item.task.id, item.task.attempt),
                token.clone(),
            );

            let control = Arc::new(native::Control::default());
            let call = *calls + 1;
            if job.native_clients {
                handle.parallel_retry.lock().ok()?.controls.insert(
                    format!("{}:{}", item.task.id, item.task.attempt),
                    control.clone(),
                );
            }
            sink.emit(GroupEvent::Agent {
                group_id: gid.clone(),
                agent: member.cli,
                state: "running",
            });
            let notify = updates.clone();
            pending.push(async move {
                let latest = Mutex::new(None);
                let announce = |view: Option<native::View>| {
                    if let Some(view) = view {
                        if let Ok(mut v) = latest.lock() {
                            *v = Some(view.clone());
                        }
                        let _ = notify.send((index, view));
                    }
                };
                let started = Instant::now();
                let mut submitted = false;
                let result = async {
                    let timeout = Duration::from_secs(job.per_call_timeout_secs)
                        .min(duration.saturating_sub(elapsed()));
                    anyhow::ensure!(
                        !timeout.is_zero()
                            && !handle.cancel.load(Ordering::Relaxed)
                            && !token.load(Ordering::Relaxed),
                        "任务已超时或停止"
                    );
                    let (answer, meta) = run_member(
                        job,
                        token.clone(),
                        prepared.delivery.directory.clone(),
                        member,
                        &control,
                        call,
                        &mut submitted,
                        announce,
                        &assignment,
                        timeout,
                        &log,
                    )
                    .await?;
                    let delivery = tokio::task::spawn_blocking(move || prepared.finish()).await??;
                    anyhow::Ok((answer, meta, delivery))
                }
                .await;
                (
                    index,
                    log,
                    result,
                    token,
                    started.elapsed(),
                    latest.into_inner().ok().flatten(),
                    submitted,
                )
            });
            *calls += 1;
        }
        for item in &mut work {
            if item.task.state == ParallelState::Running {
                item.task.started_ms = Some(chrono::Utc::now().timestamp_millis());
            }
        }
        publish(sink, gid, &work, *calls);
        // FuturesUnordered has not yet been polled, so no CLI has launched.
        if !sink.saved_latest() {
            for item in &work {
                if item.task.state == ParallelState::Running {
                    sink.emit(GroupEvent::Agent {
                        group_id: gid.clone(),
                        agent: item.member.cli,
                        state: "idle",
                    });
                }
            }
            say(sink, gid, "保存并行调用记录失败，本批未派发。", true);
            return None;
        }
        sink.emit(GroupEvent::Usage {
            group_id: gid.clone(),
            rounds,
            calls: *calls,
            elapsed_secs: elapsed().as_secs(),
        });

        while !pending.is_empty() {
            let (index, log, result, token, spent, view, submitted) = tokio::select! {
                ready=pending.next()=>ready?,
                Some((index,view))=changes.recv(),if job.native_clients=>{
                    if work[index].task.state==ParallelState::Running {
                        work[index].task.native=Some(view);
                        publish(sink,gid,&work,*calls);
                    }
                    continue;
                }
            };
            work[index].task.native = view;
            if result.is_ok()
                && let Some(v) = &mut work[index].task.native
            {
                v.label = Some("已返回群聊".into());
            }
            handle.parallel_retry.lock().ok()?.controls.remove(&format!(
                "{}:{}",
                work[index].task.id, work[index].task.attempt
            ));
            let item = &mut work[index];
            handle
                .parallel_retry
                .lock()
                .ok()?
                .running
                .remove(&format!("{}:{}", item.task.id, item.task.attempt));
            item.task.elapsed_ms = Some(spent.as_millis() as i64);
            sink.emit(GroupEvent::Agent {
                group_id: gid.clone(),
                agent: item.member.cli,
                state: "idle",
            });
            if handle.cancel.load(Ordering::Relaxed) || token.load(Ordering::Relaxed) {
                item.task.detail = Some(
                    if submitted {
                        "已请求停止，请核对原生客户端，产物未合入。"
                    } else {
                        "任务已停止，产物未合入。"
                    }
                    .into(),
                );
                item.task.state = ParallelState::Cancelled;
            } else {
                match result {
                    Ok((answer, meta, delivery)) => {
                        item.task.delivery = Some(delivery);
                        // Persist the manifest before Message atomically records success.
                        publish(sink, gid, &work, *calls);
                        let item = &mut work[index];
                        item.task.state = ParallelState::Succeeded;
                        item.task.reply = Some(answer.clone());
                        if let Err(error) = ws.append_message(&item.member.name, &answer) {
                            say(sink, gid, format!("写入群聊记录失败：{error}"), true);
                        }
                        sink.emit(GroupEvent::Message {
                            group_id: gid.clone(),
                            from: item.member.name.clone(),
                            agent: Some(item.member.cli),
                            role: Some("member"),
                            text: answer,
                            meta: Some(meta),
                            error: false,
                        });
                    }
                    Err(error) => {
                        item.task.state = if submitted {
                            ParallelState::Unconfirmed
                        } else {
                            ParallelState::Failed
                        };
                        item.task.detail = Some(agent::diagnosis::describe(&format!(
                            "{error:#}\n日志：{}",
                            log.display()
                        )));
                    }
                }
            }
            publish(sink, gid, &work, *calls);
        }

        sink.emit(GroupEvent::Usage {
            group_id: gid.clone(),
            rounds,
            calls: *calls,
            elapsed_secs: elapsed().as_secs(),
        });
        if handle.cancel.load(Ordering::Relaxed) {
            say(sink, gid, "并行派活已终止。", false);
            return None;
        }
        if work.iter().all(|item| item.task.reply.is_some()) {
            collect_deliveries(sink, job, handle, ws, &mut work, *calls, elapsed).await?;
            return Some(
                work.iter()
                    .filter_map(|item| {
                        let reply = item.task.reply.as_deref()?;
                        let report = item
                            .task
                            .delivery
                            .as_ref()
                            .map(|d| {
                                format!(
                                    "\n已合入：{}。人工处理（以主目录为准，请勿覆盖）：{}",
                                    d.applied.join("、"),
                                    d.conflicts.join("、")
                                )
                            })
                            .unwrap_or_default();
                        Some(format!(
                            "【{}】{}\n{}{}",
                            item.task.member, item.task.task, reply, report
                        ))
                    })
                    .collect::<Vec<_>>()
                    .join("\n\n"),
            );
        }
        if job.max_calls.saturating_sub(*calls) < 2 || elapsed() >= duration {
            say(sink, gid, "剩余额度不足以重试并交给 Leader 汇总。", true);
            return None;
        }

        if let Ok(mut retry) = handle.parallel_retry.lock() {
            retry.allowed = work
                .iter()
                .filter(|item| {
                    matches!(
                        item.task.state,
                        ParallelState::Failed
                            | ParallelState::Unconfirmed
                            | ParallelState::Cancelled
                    )
                })
                .map(|item| item.task.id.clone())
                .collect();
        }
        set_state(sink, gid, SessionState::WaitingDecision);
        while !handle.cancel.load(Ordering::Relaxed) && elapsed() < duration {
            let selected = handle
                .parallel_retry
                .lock()
                .ok()
                .and_then(|mut retry| retry.selected.take());
            if let Some(index) =
                selected.and_then(|id| work.iter().position(|item| item.task.id == id))
            {
                next.push(index);
                set_state(sink, gid, SessionState::Running);
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        if let Ok(mut retry) = handle.parallel_retry.lock() {
            *retry = RetryChoice::default();
        }
    }
}

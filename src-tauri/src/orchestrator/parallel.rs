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

mod member;
mod plan;
mod retry;
mod summary;

use member::run_member;
pub(super) use plan::parse_plan;
pub(super) use retry::restore;
use summary::collect_deliveries;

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

fn publish(sink: &Sink, group_id: &str, work: &[Work<'_>], calls: u32) {
    sink.emit(GroupEvent::Parallel {
        group_id: group_id.into(),
        calls,
        tasks: work.iter().map(|item| item.task.clone()).collect(),
    });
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
            return Some(summary::summarize(&work));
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

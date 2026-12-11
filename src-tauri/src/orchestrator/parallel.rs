use std::sync::atomic::Ordering;
use std::time::Duration;

use futures_util::{StreamExt, stream::FuturesUnordered};

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ParallelState {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize)]
pub struct ParallelTask {
    id: String,
    member: String,
    task: String,
    state: ParallelState,
    detail: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Assignment {
    member: String,
    task: String,
}

pub(super) struct Work<'a> {
    member: &'a MemberSpec,
    task: ParallelTask,
    reply: Option<String>,
}

#[derive(Default)]
pub(super) struct RetryChoice {
    allowed: Vec<String>,
    selected: Option<String>,
}

impl RetryChoice {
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
    if job.native_clients {
        return Err("当前原生客户端模式支持逐个派发".into());
    }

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
        let name = item.member.trim();
        let member = job
            .members
            .iter()
            .find(|member| member.name == name && !member.is_leader)
            .ok_or_else(|| format!("找不到可接手的成员「{name}」"))?;
        if item.task.trim().is_empty() || work.iter().any(|item| item.member.cli == member.cli) {
            return Err("每位成员须有一项独立且非空的任务".into());
        }
        work.push(Work {
            member,
            task: ParallelTask {
                id: uuid::Uuid::new_v4().to_string(),
                member: member.name.clone(),
                task: item.task.trim().into(),
                state: ParallelState::Queued,
                detail: None,
            },
            reply: None,
        });
    }
    Ok(work)
}

fn publish(sink: &Sink, group_id: &str, work: &[Work<'_>]) {
    sink.emit(GroupEvent::Parallel {
        group_id: group_id.into(),
        tasks: work.iter().map(|item| item.task.clone()).collect(),
    });
}

async fn run_member(
    job: &ChatStart,
    handle: &Handle,
    ws: &Workspace,
    member: &MemberSpec,
    assignment: &str,
    timeout: Duration,
    log: &std::path::Path,
) -> anyhow::Result<(String, String)> {
    let req = AgentRequest {
        prompt: prompt::parallel_member_prompt(&job.task, assignment),
        system: None,
        cwd: ws.root().into(),
        model: member.model.clone(),
        timeout,
        bypass: false,
    };
    let adapter = agent::resolve_adapter(member.cli, member.cli_path.as_deref())?;
    let cmd = adapter.build(&req)?;
    let out = process::run_with_cancel(&cmd, timeout, log, Some(handle.cancel.clone())).await?;
    read_headless_reply(&*adapter, &out, &req)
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
    publish(sink, gid, &work);
    let mut next: Vec<_> = (0..work.len()).collect();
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
            publish(sink, gid, &work);
            say(sink, gid, "并行派活已停止。", false);
            return None;
        }

        let mut pending = FuturesUnordered::new();
        let timeout =
            Duration::from_secs(job.per_call_timeout_secs).min(duration.saturating_sub(elapsed()));
        for index in next.drain(..) {
            let item = &mut work[index];
            item.task.state = ParallelState::Running;
            item.task.detail = None;
            let member = item.member;
            let assignment = item.task.task.clone();
            let log = ws.new_run_log(&member.name);
            sink.emit(GroupEvent::Agent {
                group_id: gid.clone(),
                agent: member.cli,
                state: "running",
            });
            pending.push(async move {
                let result = run_member(job, handle, ws, member, &assignment, timeout, &log).await;
                (index, log, result)
            });
            *calls += 1;
        }
        publish(sink, gid, &work);
        sink.emit(GroupEvent::Usage {
            group_id: gid.clone(),
            rounds,
            calls: *calls,
            elapsed_secs: elapsed().as_secs(),
        });

        while let Some((index, log, result)) = pending.next().await {
            let item = &mut work[index];
            sink.emit(GroupEvent::Agent {
                group_id: gid.clone(),
                agent: item.member.cli,
                state: "idle",
            });
            if handle.cancel.load(Ordering::Relaxed) {
                item.task.state = ParallelState::Cancelled;
            } else {
                match result {
                    Ok((answer, meta)) => {
                        item.task.state = ParallelState::Succeeded;
                        item.reply = Some(answer.clone());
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
                        item.task.state = ParallelState::Failed;
                        item.task.detail = Some(format!("{error:#}\n日志：{}", log.display()));
                    }
                }
            }
            publish(sink, gid, &work);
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
        if work.iter().all(|item| item.reply.is_some()) {
            return Some(
                work.iter()
                    .filter_map(|item| {
                        let reply = item.reply.as_deref()?;
                        Some(format!(
                            "【{}】{}\n{}",
                            item.task.member, item.task.task, reply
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
                .filter(|item| item.task.state == ParallelState::Failed)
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

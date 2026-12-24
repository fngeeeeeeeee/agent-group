//! Reconstruct the gap between a committed reply and the next dispatch.
//! This module only builds checkpoints. It never starts a process.
use super::*;

pub(crate) enum Next {
    Dispatch(Box<RetryCheckpoint>),
    Batch(Vec<ParallelTask>),
    Done,
}

pub(super) fn route_reply(
    job: &ChatStart,
    sender: &str,
    answer: &str,
    members: &[mention::Member],
) -> Result<mention::Routing, String> {
    let routed = match mention::extract_target(answer) {
        Some(name) => format!("@{}", resolve_name(job, &name)?),
        None => answer.to_owned(),
    };
    Ok(mention::route(sender, &routed, members))
}

impl RetryCheckpoint {
    pub(crate) fn pending_dispatch(&self) -> bool {
        self.call.pending_dispatch
    }
}

pub(crate) fn next(
    job: &ChatStart,
    reply: Option<(&str, &str)>,
    rounds: u32,
    calls: u32,
    seconds: u64,
) -> Option<Next> {
    let leader = job.members.iter().find(|m| m.is_leader)?;
    let (sender, message, target) = if let Some((sender, text)) = reply {
        if sender == leader.name && mention::first_nonempty_line(text) == "@并行" {
            let plan = parallel::parse_plan(text, job, calls, rounds).ok()?;
            return Some(Next::Batch(plan.into_iter().map(|w| w.task).collect()));
        }
        let members = job
            .members
            .iter()
            .map(|m| mention::Member {
                name: m.name.clone(),
                is_leader: m.is_leader,
            })
            .collect::<Vec<_>>();
        let route = route_reply(job, sender, text, &members).ok()?;
        let Some(name) = route.target else {
            return Some(Next::Done);
        };
        (sender, text, job.members.iter().find(|m| m.name == name)?)
    } else {
        let target = match mention::extract_target(&job.task) {
            Some(token) => {
                let name = resolve_name(job, &token).ok()?;
                job.members
                    .iter()
                    .find(|m| m.name == name)
                    .unwrap_or(leader)
            }
            None => leader,
        };
        ("你", job.task.as_str(), target)
    };
    // Old archives cannot distinguish two instances without an instance ID.
    if target.instance_id.is_empty()
        && job.members.iter().filter(|m| m.cli == target.cli).count() > 1
    {
        return None;
    }
    Some(Next::Dispatch(Box::new(RetryCheckpoint {
        job: job.clone(),
        call: RetryCall {
            pending_dispatch: true,
            instance_id: target.instance_id.clone(),
            agent: target.cli,
            sender: sender.into(),
            message: message.into(),
            rounds: rounds.checked_add(u32::from(target.is_leader))?,
            calls,
            elapsed: Duration::from_secs(seconds),
            completed_reply: None,
            claude_resume: None,
        },
    })))
}

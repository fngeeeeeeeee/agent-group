use super::*;
use crate::orchestrator::recovery::{self, Next};

impl History {
    // Only called with exclusive ownership of this group's archive.
    pub(super) fn recover_interruption(&mut self) -> bool {
        if !matches!(self.state, SessionState::Running | SessionState::Paused)
            || self.native_continuation.is_some()
        {
            return false;
        }
        if self.has_batch() {
            self.mark_uncertain();
            self.state = SessionState::WaitingDecision;
            return true;
        }
        if let Some(task) = self.serial.as_mut()
            && task.state == ParallelState::Running
        {
            task.state = ParallelState::Unconfirmed;
            task.detail = Some("调用被中断，请核对工作目录和日志后再决定是否重试。".into());
            if let Some(turn) = &self.turn {
                self.usage.calls = self.usage.calls.max(turn.call);
                self.usage.rounds = self.usage.rounds.max(turn.round);
            }
        }
        if self.retry.is_some() {
            self.state = SessionState::WaitingDecision;
            return true;
        }
        self.state = SessionState::Interrupted;
        let Some(job) = &self.job else { return true };
        let reply = match &self.serial {
            Some(task) if task.state == ParallelState::Succeeded => {
                let Some(msg) = task.output_seq.and_then(|n| self.messages.get(n)) else {
                    return true;
                };
                if msg.error || !matches!(msg.kind, MessageKind::Agent) || msg.from != task.member {
                    return true;
                }
                Some((msg.from.as_str(), msg.text.as_str()))
            }
            None if self.usage.calls == 0
                && self.turn.is_none()
                && self
                    .messages
                    .last()
                    .is_some_and(|m| matches!(m.kind, MessageKind::User) && m.text == job.task) =>
            {
                None
            }
            _ => return true,
        };
        match recovery::next(
            job,
            reply,
            self.usage.rounds,
            self.usage.calls,
            self.usage.elapsed_secs,
        ) {
            Some(Next::Done) => {
                self.state = SessionState::Done;
                self.job = None;
            }
            Some(Next::Dispatch(checkpoint)) => {
                self.retry = Some(checkpoint);
                self.state = SessionState::WaitingDecision;
            }
            Some(Next::Batch(tasks)) => {
                self.tasks = tasks;
                self.batch_pending = true;
                self.mark_uncertain();
                self.state = SessionState::WaitingDecision;
            }
            None => {}
        }
        true
    }
}

#[cfg(test)]
mod tests;

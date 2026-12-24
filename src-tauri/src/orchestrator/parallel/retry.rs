use super::*;

impl RetryChoice {
    pub(in crate::orchestrator) fn reviewing(&self, key: &str) -> bool {
        self.allowed
            .iter()
            .any(|a| a == key && a.starts_with("review:"))
    }
    pub(in crate::orchestrator) fn cancel_all(&self) {
        for token in self.running.values() {
            token.store(true, Ordering::Relaxed);
        }
    }
    pub(in crate::orchestrator) fn cancel_one(&self, id: &str) -> Result<(), String> {
        let token = self.running.get(id).ok_or("该任务已结束或尚未开始")?;
        if token.swap(true, Ordering::Relaxed) {
            return Err("正在停止该任务".into());
        }
        Ok(())
    }

    pub(in crate::orchestrator) fn choose(&mut self, id: &str) -> Result<(), String> {
        if !self.allowed.iter().any(|allowed| allowed == id) {
            return Err("这个任务当前无法重试".into());
        }
        self.allowed.clear();
        self.selected = Some(id.into());
        Ok(())
    }

    #[cfg(all(test, windows))]
    pub(in crate::orchestrator) fn allowed_for_test(&self) -> Option<String> {
        self.allowed.first().cloned()
    }
}

pub(in crate::orchestrator) fn restore<'a>(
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

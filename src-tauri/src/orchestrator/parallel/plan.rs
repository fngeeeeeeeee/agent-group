use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Assignment {
    member: String,
    task: String,
}

pub(in crate::orchestrator) fn parse_plan<'a>(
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

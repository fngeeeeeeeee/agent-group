use super::*;

pub(super) async fn collect_deliveries(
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

pub(super) fn summarize(work: &[Work<'_>]) -> String {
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
        .join("\n\n")
}

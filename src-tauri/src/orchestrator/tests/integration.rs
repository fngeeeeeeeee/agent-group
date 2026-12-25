use super::*;
use std::{fs, path::Path};

fn script(root: &Path, name: &str, body: &str) -> String {
    let path = root.join(name);
    fs::write(
        &path,
        format!("@echo off\r\n{}\r\n", body.replace('\n', "\r\n")),
    )
    .unwrap();
    path.display().to_string()
}

#[tokio::test]
async fn mixed_serial_failure_retries_only_worker_then_finishes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let work = root.join("work");
    fs::create_dir(&work).unwrap();
    let mut lead = spec("Leader", AgentKind::Codex, true);
    lead.cli_path = Some(script(
        root,
        "leader.cmd",
        r#"echo run>>"%~dp0leader-count"
if exist "%~dp0leader-started" goto finish
type nul >"%~dp0leader-started"
echo {"type":"item.completed","item":{"type":"agent_message","text":"@Worker do task"}}
exit /b 0
:finish
echo {"type":"item.completed","item":{"type":"agent_message","text":"@done serial recovered"}}"#,
    ));
    let mut worker = spec("Worker", AgentKind::Dsh, false);
    worker.cli_path = Some(script(
        root,
        "worker.cmd",
        r#"echo run>>"%~dp0worker-count"
echo {"type":"final","text":"invalid success","reason":{"kind":"failed"}}"#,
    ));
    let mut j = job(vec![lead, worker]);
    j.workspace = work.display().to_string();
    j.max_calls = 4;
    let sink = test_sink();
    run(sink.clone(), j.clone(), handle(false, false), None).await;
    let events = events_of(&sink);
    assert_eq!(
        answers_of(&events),
        vec![("Leader".into(), "@Worker do task".into())]
    );
    let Some(GroupEvent::State {
        state: SessionState::Error,
        can_retry: true,
        retry: Some(checkpoint),
        ..
    }) = events.last()
    else {
        panic!("failed worker must be available for manual retry");
    };
    assert_eq!(checkpoint.call.instance_id, "Worker");
    assert_eq!(checkpoint.call.calls, 2);
    assert_eq!(
        fs::read_to_string(root.join("worker-count"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    j.members[1].cli_path = Some(script(
        root,
        "repaired.cmd",
        r#"echo run>>"%~dp0worker-count"
echo {"type":"final","text":"@Leader recovered","reason":{"kind":"completed"}}"#,
    ));
    let retry = checkpoint
        .as_ref()
        .clone()
        .prepare(ChatRetry {
            group_id: j.group_id.clone(),
            workspace: j.workspace.clone(),
            members: j.members.clone(),
            limits: Limits {
                max_calls: 4,
                ..Limits::default()
            },
            bypass: false,
            native_clients: false,
        })
        .unwrap();
    let sink = test_sink();
    run(
        sink.clone(),
        retry.job,
        handle(false, false),
        Some(retry.call),
    )
    .await;
    let events = events_of(&sink);
    assert_eq!(states_of(&events).last(), Some(&SessionState::Done));
    assert_eq!(
        answers_of(&events),
        vec![
            ("Worker".into(), "@Leader recovered".into()),
            ("Leader".into(), "@done serial recovered".into()),
        ]
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, GroupEvent::Usage { calls: 4, .. }))
    );
    for name in ["leader-count", "worker-count"] {
        assert_eq!(
            fs::read_to_string(root.join(name)).unwrap().lines().count(),
            2
        );
    }
}

#[tokio::test]
async fn stopping_group_cancels_both_mixed_workers_without_merging() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let work = root.join("work");
    fs::create_dir(&work).unwrap();
    fs::write(root.join("plan.jsonl"), r#"{"result":"@\u5e76\u884c\n[{\"member\":\"Left\",\"task\":\"work-left\"},{\"member\":\"Right\",\"task\":\"work-right\"}]","is_error":false}"#).unwrap();
    let mut members = vec![
        spec("Leader", AgentKind::Claude, true),
        spec("Left", AgentKind::Codex, false),
        spec("Right", AgentKind::Dsh, false),
    ];
    members[0].cli_path = Some(script(
        root,
        "leader.cmd",
        r#"echo run>>"%~dp0leader-count"
type "%~dp0plan.jsonl"
echo."#,
    ));
    for (i, member) in members.iter_mut().enumerate().skip(1) {
        let body = format!(
            "echo partial>partial-{i}.txt\n echo run>>\"%~dp0count-{i}\"\n type nul >\"%~dp0started-{i}\"\n ping.exe -n 25 127.0.0.1 >nul\n echo unexpected>\"%~dp0finished-{i}\""
        );
        member.cli_path = Some(script(root, &format!("worker-{i}.cmd"), &body));
    }
    let mut j = job(members);
    j.workspace = work.display().to_string();
    j.max_calls = 5;
    let sessions = Sessions::default();
    let handle = sessions.begin(&j.group_id).unwrap();
    let sink = test_sink();
    let stop = async {
        tokio::time::timeout(Duration::from_secs(10), async {
            while !root.join("started-1").exists() || !root.join("started-2").exists() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("both fake workers must actually start");
        sessions.stop(&j.group_id);
    };
    tokio::time::timeout(Duration::from_secs(16), async {
        tokio::join!(run(sink.clone(), j.clone(), handle, None), stop)
    })
    .await
    .expect("the group must stop rather than wait for the workers");
    let events = events_of(&sink);
    assert_eq!(states_of(&events).last(), Some(&SessionState::Stopped));
    assert_eq!(answers_of(&events).len(), 1);
    let tasks = events
        .iter()
        .rev()
        .find_map(|e| match e {
            GroupEvent::Parallel { tasks, .. } => Some(tasks),
            _ => None,
        })
        .unwrap();
    assert_eq!(tasks.len(), 2);
    assert!(
        tasks
            .iter()
            .all(|t| t.state == ParallelState::Cancelled && t.reply.is_none())
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, GroupEvent::Usage { calls: 3, .. }))
    );
    assert_eq!(
        fs::read_to_string(root.join("leader-count"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    for i in 1..=2 {
        assert_eq!(
            fs::read_to_string(root.join(format!("count-{i}")))
                .unwrap()
                .lines()
                .count(),
            1
        );
        assert!(!root.join(format!("finished-{i}")).exists());
        assert!(!work.join(format!("partial-{i}.txt")).exists());
    }
}

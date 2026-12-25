use super::*;

fn spec(name: &str, cli: AgentKind, leader: bool) -> MemberSpec {
    MemberSpec {
        instance_id: name.into(),
        name: name.into(),
        cli,
        is_leader: leader,
        model: None,
        duty: String::new(),
        instructions: String::new(),
        cli_path: None,
    }
}

fn job(members: Vec<MemberSpec>) -> ChatStart {
    ChatStart {
        group_id: "g1".into(),
        workspace: std::env::temp_dir().display().to_string(),
        task: "做点事".into(),
        members,
        max_rounds: 4,
        max_calls: 12,
        per_call_timeout_secs: 60,
        max_duration_secs: 600,
        bypass: false,
        native_clients: false,
    }
}

#[test]
fn accepts_one_leader() {
    let j = job(vec![spec("Claude", AgentKind::Claude, true)]);
    assert!(validate(&j).is_ok());
}

#[test]
fn rejects_missing_or_duplicate_leader() {
    let j = job(vec![spec("Claude", AgentKind::Claude, false)]);
    assert!(validate(&j).is_err());

    let j = job(vec![
        spec("Claude", AgentKind::Claude, true),
        spec("Codex", AgentKind::Codex, true),
    ]);
    assert!(validate(&j).is_err());
}

#[test]
fn rejects_duplicate_names_and_clis() {
    let j = job(vec![
        spec("Claude", AgentKind::Claude, true),
        spec("Claude", AgentKind::Codex, false),
    ]);
    assert!(validate(&j).is_err());

    let j = job(vec![
        spec("A", AgentKind::Claude, true),
        spec("B", AgentKind::Claude, false),
    ]);
    assert!(validate(&j).is_err());
}

#[test]
fn rejects_missing_workspace() {
    let mut j = job(vec![spec("Claude", AgentKind::Claude, true)]);
    j.workspace = "Z:/definitely/not/here".into();
    assert!(validate(&j).is_err());
}

#[test]
fn session_registry_blocks_second_run_and_reopens() {
    let s = Sessions::default();
    let h = s.begin("g1").unwrap();
    assert!(s.begin("g1").is_err());
    drop(h);
    s.end("g1");
    assert!(s.begin("g1").is_ok());
}

// ---- 用假 CLI 跑整个循环：不联网，也不碰真实的 agent ----

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("agent-group-orch-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[cfg(windows)]
fn fake_cli(dir: &std::path::Path, name: &str, line: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, format!("@echo off\r\necho {line}\r\n")).unwrap();
    path.display().to_string()
}

fn test_sink() -> Sink {
    Sink::Test(Arc::new(Mutex::new(Vec::new())))
}

fn events_of(sink: &Sink) -> Vec<GroupEvent> {
    match sink {
        Sink::Test(items) => items.lock().unwrap().clone(),
        Sink::App { .. } => Vec::new(),
        Sink::RecordedTest { items, .. } => items.lock().unwrap().clone(),
    }
}

fn states_of(evs: &[GroupEvent]) -> Vec<SessionState> {
    evs.iter()
        .filter_map(|e| match e {
            GroupEvent::State { state, .. } => Some(*state),
            _ => None,
        })
        .collect()
}

fn answers_of(evs: &[GroupEvent]) -> Vec<(String, String)> {
    evs.iter()
        .filter_map(|e| match e {
            GroupEvent::Message {
                agent: Some(_),
                from,
                text,
                ..
            } => Some((from.clone(), text.clone())),
            _ => None,
        })
        .collect()
}

fn boards_of(evs: &[GroupEvent]) -> Vec<crate::board::TaskBoard> {
    evs.iter()
        .filter_map(|e| match e {
            GroupEvent::Board { board, .. } => Some(board.clone()),
            _ => None,
        })
        .collect()
}

fn handle(cancelled: bool, paused: bool) -> Handle {
    Handle {
        cancel: Arc::new(AtomicBool::new(cancelled)),
        paused: Arc::new(AtomicBool::new(paused)),
        native: Arc::default(),
        parallel_retry: Arc::default(),
    }
}

#[cfg(windows)]
#[tokio::test]
async fn deepseek_uses_the_local_cli_when_desktop_is_disabled() {
    let root = scratch("local-dsh");
    let program = root.join("dsh.cmd");
    std::fs::write(&program, concat!(
        "@echo off\r\nif not \"%~1\"==\"--profile\" exit /b 7\r\nif not \"%~2\"==\"headless\" exit /b 7\r\nif not \"%~3\"==\"--patch\" exit /b 7\r\nif not exist \"%~4\" exit /b 8\r\n",
        r#"echo {"type":"final","text":"@done DSH_LOCAL_OK","reason":{"kind":"completed"}}"#, "\r\n",
    )).unwrap();
    let mut member = spec("DeepSeek", AgentKind::Dsh, true);
    member.cli_path = Some(program.to_string_lossy().into_owned());
    let mut job = job(vec![member]);
    job.workspace = root.to_string_lossy().into_owned();
    {
        job.native_clients = false;
        let sink = test_sink();
        run(sink.clone(), job.clone(), handle(false, false), None).await;
        let events = events_of(&sink);
        assert_eq!(states_of(&events).last(), Some(&SessionState::Done));
        assert_eq!(
            answers_of(&events),
            vec![("DeepSeek".into(), "@done DSH_LOCAL_OK".into())]
        );
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, GroupEvent::Native { .. }))
        );
    }
}

#[cfg(windows)]
#[tokio::test]
#[ignore = "requires a running Harness desktop plugin and consumes one account call"]
async fn deepseek_desktop_live_roundtrip() {
    let root = std::env::temp_dir().join(format!("ag-live-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    let mut job = job(vec![spec("DeepSeek", AgentKind::Dsh, true)]);
    job.workspace = root.to_string_lossy().into_owned();
    job.native_clients = true;
    job.max_calls = 1;
    job.task =
        "纯文字测试，禁止调用工具或操作文件。回复两行，第一行 @done，第二行 AG_LIVE_OK。".into();
    let ws = Workspace::for_group(&root, &job.group_id).unwrap();
    println!("Test workspace: {}", root.display());
    let sink = test_sink();
    run(sink.clone(), job, handle(false, false), None).await;
    let events = events_of(&sink);
    for event in &events {
        if let GroupEvent::Message {
            text, error: true, ..
        } = event
        {
            eprintln!("{text}");
        }
    }
    assert_eq!(states_of(&events).last(), Some(&SessionState::Done));
    let replies = answers_of(&events);
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0].0, "DeepSeek");
    assert!(replies[0].1.contains("AG_LIVE_OK"), "{replies:?}");
    let logs = std::fs::read_dir(ws.runs_dir())
        .unwrap()
        .collect::<Vec<_>>();
    assert_eq!(logs.len(), 1);
    let log = std::fs::read_to_string(logs[0].as_ref().unwrap().path()).unwrap();
    let rows: Vec<serde_json::Value> = log
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert!(rows[0]["sessionId"].is_string() && rows[0]["requestId"].is_string());
    assert_eq!(rows[1]["status"], "accepted");
    let last = rows.last().unwrap();
    assert_eq!(last["status"], "done");
    assert!(last["turn"].is_u64());
    println!("{log}{replies:?}");
}

#[test]
fn instance_routing_and_legacy_names() {
    let mut j = job(vec![
        spec("Codex", AgentKind::Codex, true),
        spec("DeepSeek-1", AgentKind::Dsh, false),
        spec("DeepSeek-2", AgentKind::Dsh, false),
    ]);
    assert!(validate(&j).is_ok());
    assert!(resolve_name(&j, "DeepSeek").is_err());
    assert_eq!(resolve_name(&j, "deepseek-2").unwrap(), "DeepSeek-2");
    j.members.pop();
    assert_eq!(resolve_name(&j, "DeepSeek").unwrap(), "DeepSeek-1");
    j.members[1].cli = AgentKind::Codex;
    j.members[0].name = "Codex-1".into();
    j.members[1].name = "Codex-2".into();
    assert!(validate(&j).is_ok());
    assert!(resolve_name(&j, "Codex").is_err());
    j.members[1].instance_id = j.members[0].instance_id.clone();
    assert!(validate(&j).is_err());
}

#[test]
fn validates_parallel_members_and_reserves_the_summary_call() {
    let job = job(vec![
        spec("Leader", AgentKind::Claude, true),
        spec("Left", AgentKind::Codex, false),
        spec("Right", AgentKind::Dsh, false),
    ]);
    let plan =
        "@并行\n[{\"member\":\"Left\",\"task\":\"A\"},{\"member\":\"Right\",\"task\":\"B\"}]";
    assert!(parallel::parse_plan(plan, &job, job.max_calls - 3, 1).is_ok());
    assert!(parallel::parse_plan(plan, &job, job.max_calls - 2, 1).is_err());
    assert!(parallel::parse_plan(plan, &job, 1, job.max_rounds).is_err());
    assert!(parallel::parse_plan(&plan.replace("Right", "Left"), &job, 1, 1).is_err());
    assert!(parallel::parse_plan(&plan.replace("Right", "Leader"), &job, 1, 1).is_err());
}

mod instances;

#[cfg(windows)]
#[tokio::test]
async fn sqlite_restarts_batch_without_rerunning_successful_members() {
    // Run both halves in separate processes so APPDATA never points at the user's profile.
    const PHASE: &str = "AG_TEST_BATCH_PHASE";
    let Ok(phase) = std::env::var(PHASE) else {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&root).unwrap();
        for stage in ["before", "after"] {
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "orchestrator::tests::sqlite_restarts_batch_without_rerunning_successful_members", "--nocapture"])
                .env(PHASE, stage).env("APPDATA", &root).output().unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
        }
        assert_eq!(
            std::fs::read_to_string(root.join("work/right.txt"))
                .unwrap()
                .lines()
                .count(),
            1
        );
        assert!(!root.join("work/left.txt").exists());
        std::fs::remove_dir_all(root).unwrap();
        return;
    };
    let root = PathBuf::from(std::env::var_os("APPDATA").unwrap()).join("work");
    let ws = Workspace::for_group(&root, "g1").unwrap();
    if phase == "before" {
        ws.ensure_layout("test").unwrap();
        let mut members = vec![
            spec("Leader", AgentKind::Claude, true),
            spec("Left", AgentKind::Dsh, false),
            spec("Right", AgentKind::Dsh, false),
        ];
        for (i, name) in [(1, "left"), (2, "right")] {
            let path = root.join(format!("{name}.cmd"));
            std::fs::write(&path, format!("@echo off\r\necho once>>{name}.txt\r\necho {{\"type\":\"final\",\"text\":\"new-result\"}}\r\n")).unwrap();
            members[i].cli_path = Some(path.display().to_string());
        }
        let mut chat = job(members);
        chat.workspace = root.display().to_string();
        let mut recorder = Recorder::start("g1", &ws, &chat).unwrap();
        let tasks = ["Left", "Right"]
            .into_iter()
            .map(|name| ParallelTask {
                instance_id: name.into(),
                native: None,
                delivery: None,
                started_ms: None,
                elapsed_ms: None,
                previous_dirs: vec![],
                id: name.into(),
                member: name.into(),
                task: name.into(),
                state: ParallelState::Running,
                attempt: 1,
                log: None,
                detail: None,
                reply: None,
                output_seq: None,
            })
            .collect();
        assert!(
            recorder
                .record(&GroupEvent::Parallel {
                    group_id: "g1".into(),
                    tasks,
                    calls: 3
                })
                .is_none()
        );
        assert!(
            recorder
                .record(&GroupEvent::Message {
                    group_id: "g1".into(),
                    from: "Left".into(),
                    agent: Some(AgentKind::Dsh),
                    role: Some("member"),
                    text: "saved-result".into(),
                    meta: None,
                    error: false
                })
                .is_none()
        );
        return;
    }
    let (mut recorder, chat, tasks, _, mut calls, _) = Recorder::open_batch("g1").unwrap();
    assert_eq!(calls, 3);
    assert_eq!(tasks[1].state, ParallelState::Unconfirmed);
    assert!(parallel::restore(&chat, tasks.clone(), "Left").is_err());
    assert!(parallel::restore(&chat, tasks.clone(), "").is_err());
    let work = parallel::restore(&chat, tasks, "Right").unwrap();
    let sink = test_sink();
    let summary = tokio::time::timeout(
        Duration::from_secs(10),
        parallel::run(
            &sink,
            &chat,
            &handle(false, false),
            &ws,
            work,
            1,
            &mut calls,
            &|| Duration::ZERO,
        ),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(calls, 4);
    assert!(summary.contains("saved-result") && summary.contains("new-result"));
    for event in events_of(&sink) {
        assert!(recorder.record(&event).is_none());
    }
    drop(recorder);
    let (_, chat, tasks, _, _, _) = Recorder::open_batch("g1").unwrap();
    assert!(tasks.iter().all(|t| t.output_seq.is_some()));
    assert!(parallel::restore(&chat, tasks, "").is_ok());
}

#[cfg(windows)]
#[tokio::test]
async fn parallel_tasks_overlap_and_only_failed_task_retries_before_summary() {
    parallel_round(false).await;
}

#[cfg(windows)]
#[tokio::test]
async fn stop_one_parallel_task_then_retry_only_that_attempt() {
    parallel_round(true).await;
}

#[cfg(windows)]
async fn parallel_round(stop_right: bool) {
    let root = scratch(if stop_right {
        "parallel-stop"
    } else {
        "parallel"
    });
    std::fs::write(root.join("shared.txt"), "original").unwrap();
    let mut members = vec![
        spec("Leader", AgentKind::Claude, true),
        spec("Left", AgentKind::Codex, false),
        spec("Right", AgentKind::Dsh, false),
    ];
    // Encode the marker in the fixture so cmd.exe keeps its default code page.
    std::fs::write(root.join("plan.jsonl"), concat!(
        r#"{"result":"@\u5e76\u884c\n[{\"member\":\"Left\",\"task\":\"review-a\"},{\"member\":\"Right\",\"task\":\"review-b\"}]","is_error":false}"#,
        "\r\n"
    )).unwrap();
    let scripts = [
        (
            "leader.cmd",
            concat!(
                "@echo off\r\nif exist leader.started goto summary\r\n",
                "type nul >leader.started\r\ntype plan.jsonl\r\nexit /b 0\r\n:summary\r\n",
                "powershell.exe -NoProfile -NonInteractive -Command \"[IO.StreamReader]::new([Console]::OpenStandardInput(), [Text.Encoding]::UTF8).ReadToEnd() | Set-Content -Encoding UTF8 summary-input.txt\"\r\n",
                "echo summary>>leader-runs.txt\r\n",
                r#"echo {"result":"@done Summary","is_error":false}"#,
                "\r\n",
            ),
        ),
        (
            "left.cmd",
            concat!(
                "@echo off\r\necho left>shared.txt\r\necho left>>\"%~dp0left-runs.txt\"\r\ntype nul >\"%~dp0left.started\"\r\n",
                "powershell.exe -NoProfile -NonInteractive -Command \"[IO.StreamReader]::new([Console]::OpenStandardInput(), [Text.Encoding]::UTF8).ReadToEnd() | Set-Content -Encoding UTF8 left-input.txt; for ($i=0; $i -lt 50; $i++) { if (Test-Path -LiteralPath '%~dp0right.started') { exit 0 }; Start-Sleep -Milliseconds 100 }; exit 4\"\r\n",
                "if errorlevel 1 exit /b 4\r\n",
                r#"echo {"type":"item.completed","item":{"type":"agent_message","text":"left-result"}}"#,
                "\r\n",
            ),
        ),
        (
            "right.cmd",
            concat!(
                "@echo off\r\necho right>>\"%~dp0right-runs.txt\"\r\nif exist \"%~dp0right.started\" goto success\r\n",
                "type nul >\"%~dp0right.started\"\r\n",
                "powershell.exe -NoProfile -NonInteractive -Command \"[IO.StreamReader]::new([Console]::OpenStandardInput(), [Text.Encoding]::UTF8).ReadToEnd() | Set-Content -Encoding UTF8 '%~dp0right-input.txt'; for ($i=0; $i -lt 50; $i++) { if (Test-Path -LiteralPath '%~dp0left.started') { exit 0 }; Start-Sleep -Milliseconds 100 }; exit 4\"\r\n",
                "if errorlevel 1 exit /b 4\r\necho failed>failed-only.txt\r\nexit /b 7\r\n:success\r\necho right>shared.txt\r\necho ok>delivered.txt\r\n",
                r#"echo {"type":"final","text":"right-result"}"#,
                "\r\n",
            ),
        ),
    ];
    for (member, (name, script)) in members.iter_mut().zip(scripts) {
        let path = root.join(name);
        let script = if stop_right && name == "right.cmd" {
            script.replace("exit /b 7", "powershell.exe -NoProfile -NonInteractive -Command \"Start-Sleep 12\"\r\nexit /b 7")
        } else {
            script.to_owned()
        };
        std::fs::write(&path, script).unwrap();
        member.cli_path = Some(path.to_string_lossy().into_owned());
    }

    let mut job = job(members);
    job.workspace = root.to_string_lossy().into_owned();
    job.max_duration_secs = 20;
    job.max_calls = 5;
    let sink = test_sink();
    let sessions = Sessions::default();
    let handle = sessions.begin(&job.group_id).unwrap();
    let click_retry = async {
        if stop_right {
            tokio::time::timeout(Duration::from_secs(8), async {
                while !root.join("right-input.txt").exists() {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .unwrap();
            let id = events_of(&sink)
                .iter()
                .rev()
                .find_map(|event| match event {
                    GroupEvent::Parallel { tasks, .. } => tasks
                        .iter()
                        .find(|t| t.member == "Right")
                        .map(|t| t.id.clone()),
                    _ => None,
                })
                .unwrap();
            assert!(
                sessions
                    .stop_task(&job.group_id, &format!("{id}:2"))
                    .is_err()
            );
            sessions
                .stop_task(&job.group_id, &format!("{id}:1"))
                .unwrap();
        }
        let id = tokio::time::timeout(Duration::from_secs(12), async {
            loop {
                if let Some(id) = handle.parallel_retry.lock().unwrap().allowed_for_test() {
                    break id;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the failed task must be available to retry");
        assert!(
            std::fs::read_to_string(root.join("left-runs.txt"))
                .unwrap()
                .contains("left")
        );
        assert!(sessions.retry_parallel(&job.group_id, &id).is_ok());
        assert!(sessions.retry_parallel(&job.group_id, &id).is_err());
        let review = tokio::time::timeout(Duration::from_secs(6), async {
            loop {
                if let Some(key) = handle.parallel_retry.lock().unwrap().allowed_for_test() {
                    break key;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("conflict must wait for a decision");
        assert!(review.starts_with("review:"));
        assert!(!root.join("summary-input.txt").exists());
        assert!(root.join("delivered.txt").exists());
        assert_eq!(
            std::fs::read_to_string(root.join("shared.txt")).unwrap(),
            "original"
        );
        let saved = events_of(&sink)
            .iter()
            .rev()
            .find_map(|event| match event {
                GroupEvent::Parallel { tasks, .. } => Some(serde_json::to_string(tasks).unwrap()),
                _ => None,
            })
            .unwrap();
        assert!(parallel::restore(&job, serde_json::from_str(&saved).unwrap(), "").is_err());
        assert!(parallel::restore(&job, serde_json::from_str(&saved).unwrap(), &review).is_ok());
        std::fs::write(root.join("shared.txt"), "manual").unwrap();
        sessions.retry_parallel(&job.group_id, &review).unwrap();
        assert!(sessions.retry_parallel(&job.group_id, &review).is_err());
    };
    tokio::join!(
        run(sink.clone(), job.clone(), handle.clone(), None),
        click_retry
    );

    assert_eq!(
        states_of(&events_of(&sink)).last(),
        Some(&SessionState::Done)
    );
    for (file, attempts) in [
        ("left-runs.txt", 1),
        ("right-runs.txt", 2),
        ("leader-runs.txt", 1),
    ] {
        assert_eq!(
            std::fs::read_to_string(root.join(file))
                .unwrap()
                .lines()
                .count(),
            attempts,
            "{file}"
        );
    }
    assert_eq!(
        std::fs::read_to_string(root.join("shared.txt")).unwrap(),
        "manual"
    );
    assert!(!root.join("failed-only.txt").exists());
    assert!(root.join("delivered.txt").is_file());
    let left = std::fs::read_to_string(root.join("left-input.txt")).unwrap();
    let right = std::fs::read_to_string(root.join("right-input.txt")).unwrap();
    assert!(left.contains("review-a") && !left.contains("review-b"));
    assert!(right.contains("review-b") && !right.contains("review-a"));
    if stop_right {
        assert!(events_of(&sink).iter().any(|event| matches!(event,
            GroupEvent::Parallel { tasks, .. } if tasks.iter().any(|t|t.member=="Right" && t.state==ParallelState::Cancelled)
                && tasks.iter().any(|t| t.member=="Left" && t.state==ParallelState::Succeeded))));
    } else {
        assert!(
            std::fs::read_dir(Workspace::for_group(&root, "g1").unwrap().runs_dir())
                .unwrap()
                .any(|entry| {
                    entry
                        .ok()
                        .and_then(|entry| std::fs::read_to_string(entry.path()).ok())
                        .is_some_and(|log| log.contains("exit: Some(7)"))
                })
        );
    }
    let summary = std::fs::read_to_string(root.join("summary-input.txt")).unwrap();
    assert!(summary.find("left-result").unwrap() < summary.find("right-result").unwrap());
    assert!(
        events_of(&sink)
            .iter()
            .any(|event| matches!(event, GroupEvent::Usage { calls: 5, .. }))
    );
}

#[cfg(windows)]
#[tokio::test]
async fn routes_mentions_between_agents_until_round_limit() {
    let root = scratch("loop");
    let mut members = vec![
        spec("Claude", AgentKind::Claude, true),
        spec("Codex", AgentKind::Codex, false),
    ];
    members[0].cli_path = Some(fake_cli(
        &root,
        "claude.cmd",
        r#"{"result":"@Codex go","is_error":false}"#,
    ));
    members[1].cli_path = Some(fake_cli(
        &root,
        "codex.cmd",
        r#"{"type":"item.completed","item":{"type":"agent_message","text":"@Claude ok"}}"#,
    ));

    let mut j = job(members);
    j.workspace = root.join("ws").display().to_string();
    std::fs::create_dir_all(&j.workspace).unwrap();
    j.max_rounds = 2;
    let ws = j.workspace.clone();

    let sink = test_sink();
    run(sink.clone(), j, handle(false, false), None).await;

    let evs = events_of(&sink);
    assert_eq!(
        answers_of(&evs),
        vec![
            ("Claude".to_string(), "@Codex go".to_string()),
            ("Codex".to_string(), "@Claude ok".to_string()),
            ("Claude".to_string(), "@Codex go".to_string()),
            ("Codex".to_string(), "@Claude ok".to_string()),
        ]
    );

    let reasons: Vec<&str> = evs
        .iter()
        .filter_map(|e| match e {
            GroupEvent::Turn {
                reason,
                to: Some(_),
                ..
            } => Some(*reason),
            _ => None,
        })
        .collect();
    assert_eq!(reasons, vec!["mention"; 4]);

    assert_eq!(states_of(&evs).last(), Some(&SessionState::Stopped));
    assert!(evs.iter().any(|e| matches!(
        e,
        GroupEvent::Message { text, .. } if text.contains("轮次上限 2 轮")
    )));

    // 群聊记录落在工作区里，两种 CLI 的答复都写进去了
    let chat =
        std::fs::read_to_string(Workspace::for_group(&ws, "g1").unwrap().chat_path()).unwrap();
    assert!(chat.contains("@Codex go"));
    assert!(chat.contains("@Claude ok"));
}

#[cfg(windows)]
#[tokio::test]
async fn stops_at_call_limit() {
    let root = scratch("calls");
    let mut members = vec![spec("Claude", AgentKind::Claude, true)];
    members[0].cli_path = Some(fake_cli(
        &root,
        "claude.cmd",
        r#"{"result":"@Codex 继续","is_error":false}"#,
    ));

    let mut j = job(members);
    j.workspace = root.display().to_string();
    j.max_calls = 1;

    let sink = test_sink();
    run(sink.clone(), j, handle(false, false), None).await;

    let evs = events_of(&sink);
    assert_eq!(answers_of(&evs).len(), 1);
    let last_calls = evs
        .iter()
        .filter_map(|e| match e {
            GroupEvent::Usage { calls, .. } => Some(*calls),
            _ => None,
        })
        .last();
    assert_eq!(last_calls, Some(1));
    assert_eq!(states_of(&evs).last(), Some(&SessionState::Stopped));
}

#[cfg(windows)]
#[tokio::test]
async fn total_budget_caps_an_individual_cli_call() {
    let root = scratch("duration");
    let script = root.join("slow.cmd");
    std::fs::write(&script, "@echo off\r\nping.exe -n 10 127.0.0.1 >nul\r\n").unwrap();
    let mut member = spec("Claude", AgentKind::Claude, true);
    member.cli_path = Some(script.display().to_string());
    let mut job = job(vec![member]);
    job.workspace = root.display().to_string();
    job.max_duration_secs = 1;
    let sink = test_sink();
    tokio::time::timeout(
        Duration::from_secs(5),
        run(sink.clone(), job, handle(false, false), None),
    )
    .await
    .expect("the total budget must cut off the slow CLI");
    assert!(events_of(&sink).iter().any(|event| matches!(event,
        GroupEvent::Message { text, error: true, .. } if text.contains("可用时间")
    )));
}

#[cfg(windows)]
#[tokio::test]
async fn retries_a_failed_call_in_the_same_round_with_an_updated_path() {
    let root = scratch("retry");
    let failing = root.join("failed.cmd");
    std::fs::write(
        &failing,
        "@echo off\r\necho {\"result\":\"@done invalid success\",\"is_error\":false}\r\nexit /b 1\r\n",
    )
    .unwrap();
    let mut member = spec("Claude", AgentKind::Claude, true);
    member.cli_path = Some(failing.display().to_string());
    let mut j = job(vec![member.clone()]);
    j.workspace = root.display().to_string();
    j.max_rounds = 1;
    j.max_calls = 1;

    let sink = test_sink();
    run(sink.clone(), j.clone(), handle(false, false), None).await;
    let events = events_of(&sink);
    assert!(answers_of(&events).is_empty());
    let Some(GroupEvent::State {
        state: SessionState::Error,
        can_retry: true,
        retry: Some(checkpoint),
        ..
    }) = events.last()
    else {
        panic!("the failed call must be available for manual retry");
    };
    assert_eq!(checkpoint.call.calls, 1);
    assert_eq!(checkpoint.call.rounds, 1);

    member.cli_path = Some(fake_cli(
        &root,
        "repaired.cmd",
        r#"{"result":"@done repaired","is_error":false}"#,
    ));
    let request = |max_calls| ChatRetry {
        group_id: j.group_id.clone(),
        workspace: j.workspace.clone(),
        members: vec![member.clone()],
        limits: Limits {
            max_calls,
            max_rounds: 1,
            ..Limits::default()
        },
        bypass: false,
        native_clients: false,
    };
    assert!(checkpoint.as_ref().clone().prepare(request(1)).is_err());
    let retry = checkpoint.as_ref().clone().prepare(request(2)).unwrap();
    let sink = test_sink();
    run(
        sink.clone(),
        retry.job,
        handle(false, false),
        Some(retry.call),
    )
    .await;
    let events = events_of(&sink);
    assert!(events.iter().any(|event| matches!(
        event,
        GroupEvent::Usage {
            rounds: 1,
            calls: 2,
            ..
        }
    )));
    assert_eq!(states_of(&events).last(), Some(&SessionState::Done));
    assert_eq!(
        answers_of(&events),
        vec![("Claude".into(), "@done repaired".into())]
    );
    let chat =
        std::fs::read_to_string(Workspace::for_group(root, "g1").unwrap().chat_path()).unwrap();
    assert_eq!(chat.matches(crate::workspace::ARCHIVE_MARKER).count(), 1);
}

#[test]
fn board_is_emitted_once_and_only_when_changed() {
    let root = scratch("board");
    let ws = Workspace::new(root.clone());
    ws.ensure_layout("做点事").unwrap();

    let sink = test_sink();
    let mut last = None;
    emit_board(&sink, "g1", &ws, &mut last);
    emit_board(&sink, "g1", &ws, &mut last);
    std::fs::write(
        ws.taskboard_path(),
        "# 任务板\n\n## 目标\n做点事\n\n## 待办\n- 先跑起来\n",
    )
    .unwrap();
    emit_board(&sink, "g1", &ws, &mut last);

    let boards = boards_of(&events_of(&sink));
    assert_eq!(boards.len(), 2, "内容没变时不重复发");
    assert_eq!(boards[0].goal, "做点事");
    assert_eq!(boards[1].todo, vec!["先跑起来"]);
}

#[tokio::test]
async fn restored_native_reply_does_not_repeat_the_provider_call() {
    let root = scratch("native-handback");
    let mut member = spec("Codex", AgentKind::Codex, true);
    member.cli_path = Some(root.join("not-installed.exe").display().to_string());
    let mut job = job(vec![member]);
    job.workspace = root.display().to_string();
    job.native_clients = true;
    job.max_calls = 1;
    let result = RetryCall {
        pending_dispatch: false,
        instance_id: String::new(),
        agent: AgentKind::Codex,
        sender: "你".into(),
        message: job.task.clone(),
        rounds: 1,
        calls: 1,
        elapsed: Duration::from_secs(1),
        completed_reply: Some("@done 已完成原生任务".into()),
        claude_resume: None,
    };
    let sink = test_sink();
    run(sink.clone(), job, handle(false, false), Some(result)).await;
    let events = events_of(&sink);
    assert_eq!(states_of(&events).last(), Some(&SessionState::Done));
    assert_eq!(
        answers_of(&events),
        vec![("Codex".into(), "@done 已完成原生任务".into())]
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, GroupEvent::Usage { calls: 1, .. }))
    );
}

#[test]
fn board_event_keeps_the_frontend_contract() {
    let ev = GroupEvent::Board {
        group_id: "g1".into(),
        board: crate::board::TaskBoard {
            goal: "做点事".into(),
            ..Default::default()
        },
    };
    let json = serde_json::to_string(&ev).unwrap();
    assert!(json.contains(r#""kind":"board""#));
    assert!(json.contains(r#""group_id":"g1""#));
    assert!(json.contains(r#""goal":"做点事""#));
}

#[tokio::test]
async fn pause_then_cancel_stops_without_calling_any_agent() {
    let root = scratch("pause");
    let mut j = job(vec![spec("Claude", AgentKind::Claude, true)]);
    j.workspace = root.display().to_string();

    let sink = test_sink();
    run(sink.clone(), j, handle(true, true), None).await;

    let evs = events_of(&sink);
    assert_eq!(
        states_of(&evs),
        vec![
            SessionState::Running,
            SessionState::Paused,
            SessionState::Stopped
        ]
    );
    let boards = boards_of(&evs);
    assert_eq!(boards.len(), 1, "开局先推一次任务板");
    assert_eq!(boards[0].goal, "做点事");
    assert!(answers_of(&evs).is_empty());
    assert!(evs.iter().any(|e| matches!(
        e,
        GroupEvent::Message { text, .. } if text.contains("会话已终止")
    )));
}

#[test]
fn restored_batch_only_queues_the_selected_worker() {
    let job = job(vec![
        spec("Lead", AgentKind::Codex, true),
        spec("A", AgentKind::Dsh, false),
        spec("B", AgentKind::Dsh, false),
    ]);
    let plan = r#"@并行
[{"member":"A","task":"left"},{"member":"B","task":"right"}]"#;
    let mut tasks: Vec<_> = parallel::parse_plan(plan, &job, 1, 1).unwrap()
        .into_iter().map(|w| w.task).collect();
    for task in &mut tasks {
        task.state = ParallelState::Unconfirmed;
    }
    let id = tasks[1].id.clone();
    let work = parallel::restore(&job, tasks, &id).unwrap();
    assert_eq!(work[0].task.state, ParallelState::Unconfirmed);
    assert_eq!(work[1].task.state, ParallelState::Queued);
    assert_eq!(work[1].task.task, "right");
}

#[cfg(windows)]
mod integration;

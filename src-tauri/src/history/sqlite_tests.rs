use super::*;

fn scratch() -> PathBuf {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&root).unwrap();
    root
}

fn answer(agent: AgentKind, name: &str, body: &str) -> GroupEvent {
    GroupEvent::Message {
        group_id: "g".into(),
        agent: Some(agent),
        role: Some("member"),
        from: name.into(),
        text: body.into(),
        meta: None,
        error: false,
    }
}

#[test]
fn imports_json_once_and_preserves_legacy_files() {
    let root = scratch();
    let path = archive_path(&root, "g");
    let old = r#"{"version":1,"group_id":"g","state":"done","usage":{"rounds":1,"calls":2,"elapsed_secs":8},"turn":null,
    "messages":[{"kind":"agent","ts":12,"from":"成员","role":"member","agent_id":"dsh","text":"消息","meta":null,"error":false}]}"#;
    fs::write(&path, old).unwrap();
    for _ in 0..2 {
        let view = load_at(&root, "g", "").unwrap();
        assert_eq!(view.messages.len(), 1);
        assert_eq!(view.messages[0].text, "消息");
        assert_eq!(view.usage.calls, 2);
    }
    assert_eq!(fs::read_to_string(path).unwrap(), old);
    assert!(load_at(&root, "other", "").unwrap().messages.is_empty());
    fs::write(archive_path(&root, "bad"), old).unwrap();
    assert!(load_at(&root, "bad", "").is_err());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn markdown_import_survives_workspace_changes() {
    let root = scratch();
    let ws = Workspace::for_group(&root, "g").unwrap();
    ws.ensure_layout("旧任务").unwrap();
    fs::write(
        ws.chat_path(),
        "# 群聊记录\n- session: 2026-12-10T23:59:50 | task: 测试\n\n## 23:59:55 你\n\n旧目标\n",
    )
    .unwrap();
    let view = load_at(&root, "g", root.to_str().unwrap()).unwrap();
    assert_eq!(view.messages[0].text, "旧目标");
    assert_eq!(load_at(&root, "g", "").unwrap().messages.len(), 1);
    fs::remove_dir_all(root).unwrap();
}

fn task(id: &str) -> ParallelTask {
    ParallelTask {
        instance_id: String::new(), native: None, delivery: None, started_ms: None, elapsed_ms: None, previous_dirs: vec![],
        id: id.into(),
        member: id.into(),
        task: "审阅".into(),
        state: ParallelState::Running,
        detail: None,
        reply: None,
        attempt: 1,
        log: Some("test.log".into()),
        output_seq: None,
    }
}

#[test]
fn concurrent_groups_keep_messages_separate_and_reject_a_second_writer() {
    let root = scratch();
    let barrier = std::sync::Barrier::new(3);
    std::thread::scope(|scope| {
        for gid in ["g", "other", "第三个群"] {
            let root = &root;
            let barrier = &barrier;
            scope.spawn(move || {
                barrier.wait();
                let mut recorder = Recorder::open(root, gid).unwrap();
                assert!(Recorder::open(root, gid).is_err());
                for i in 0..10 {
                    let mut event = answer(AgentKind::Codex, "Codex", &format!("{gid}-{i}"));
                    if let GroupEvent::Message { group_id, .. } = &mut event {
                        *group_id = gid.into();
                    }
                    assert!(recorder.record(&event).is_none());
                }
            });
        }
    });
    for gid in ["g", "other", "第三个群"] {
        let history = load_at(&root, gid, "").unwrap();
        assert_eq!(history.messages.len(), 10);
        for (i, msg) in history.messages.iter().enumerate() {
            assert_eq!(msg.text, format!("{gid}-{i}"));
        }
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn unsupported_database_version_is_left_untouched() {
    let root = scratch();
    let db = crate::storage::open(&root).unwrap();
    db.execute_batch("PRAGMA user_version=99").unwrap();
    assert!(load_at(&root, "g", "").is_err());
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))
            .unwrap(),
        99
    );
    drop(db);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn atomic_message_and_result_survive_restart_without_replaying_a_peer() {
    let root = scratch();
    let mut r = Recorder::open(&root, "g").unwrap();
    r.history.job = Some(
        serde_json::from_value(serde_json::json!({
            "group_id":"g","workspace":"ws","task":"test","members":[],"max_rounds":3,
            "max_calls":6,"per_call_timeout_secs":90,"max_duration_secs":100
        }))
        .unwrap(),
    );
    r.history.state = SessionState::Running;
    let event = GroupEvent::Parallel {
        group_id: "g".into(),
        tasks: vec![task("a"), task("b")],
        calls: 3,
    };
    assert!(r.record(&event).is_none());
    r.db.execute_batch(
        "CREATE TEMP TRIGGER test_failure BEFORE INSERT ON outputs
        BEGIN SELECT RAISE(ABORT, 'forced rollback'); END;",
    )
    .unwrap();
    assert!(r.record(&answer(AgentKind::Dsh, "a", "result")).is_some());
    let old = load_at(&root, "g", "").unwrap();
    assert!(old.messages.iter().all(|m| m.text != "result"));
    assert!(
        old.parallel_tasks
            .iter()
            .all(|t| t.state == ParallelState::Unconfirmed)
    );
    r.db.execute_batch("DROP TRIGGER test_failure").unwrap();
    r.save().unwrap();
    drop(r);
    let view = load_at(&root, "g", "").unwrap();
    assert!(view.archived_batch);
    assert_eq!(view.state, SessionState::WaitingDecision);
    assert_eq!(view.parallel_tasks[0].reply.as_deref(), Some("result"));
    assert_eq!(view.parallel_tasks[1].state, ParallelState::Unconfirmed);
    assert_eq!(
        view.messages.iter().filter(|m| m.text == "result").count(),
        1
    );
    let mut r = Recorder::open(&root, "g").unwrap();
    let mut tasks = view.parallel_tasks;
    tasks[1].attempt = 2;
    tasks[1].state = ParallelState::Running;
    assert!(
        r.record(&GroupEvent::Parallel {
            group_id: "g".into(),
            tasks,
            calls: 4
        })
        .is_none()
    );
    assert!(r.record(&answer(AgentKind::Codex, "b", "second")).is_none());
    for (table, count) in [
        ("tasks", 2),
        ("attempts", 3),
        ("messages", 2),
        ("outputs", 2),
    ] {
        assert_eq!(
            r.db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                .get::<_, i32>(0))
                .unwrap(),
            count
        );
    }
    assert_eq!(
        r.db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
    drop(r);
    fs::remove_dir_all(root).unwrap();
}

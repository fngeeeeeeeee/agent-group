use super::*;

#[test]
fn context_stops_at_latest_request_and_omits_failures() {
    let dir = tempfile::tempdir().unwrap();
    let mut recorder = Recorder::open(dir.path(), "summary").unwrap();
    for (kind, text, error) in [
        ("agent", "old workspace", false), ("user", "current", false),
        ("agent", "part one", false), ("system", "diagnostic", false),
        ("agent", "failed log", true), ("agent", "part two", false),
    ] {
        recorder.history.messages.push(serde_json::from_value(serde_json::json!({
            "kind":kind, "text":text, "ts":1, "from":"A", "error":error
        })).unwrap());
    }
    recorder.save().unwrap();
    drop(recorder); // 模拟退出后重新打开，释放当前群的独占锁。
    let loaded = Recorder::open(dir.path(), "summary").unwrap();
    assert_eq!(loaded.recent_replies().collect::<Vec<_>>(), [("A","part two"), ("A","part one")]);
}

#[test]
fn interrupted_recovery_keeps_checkpoint_until_reply_is_saved() {
    let dir = std::env::temp_dir().join(format!("group-test-{}", uuid::Uuid::new_v4()));
    let mut recorder = Recorder::open(&dir, "g").unwrap();
    let mut data = serde_json::json!({
        "job": {"group_id":"g", "workspace":"ws", "task":"test", "members":[],
            "max_rounds":3, "max_calls":5, "per_call_timeout_secs":60, "max_duration_secs":90},
        "call": {"agent":"codex", "sender":"user", "message":"test", "rounds":1,
            "calls":1, "elapsed":{"secs":2,"nanos":0}}
    });
    recorder.history.retry = Some(serde_json::from_value(data.clone()).unwrap());
    recorder.begin_retry().unwrap();
    recorder.record(&GroupEvent::State {
        group_id: "g".into(),
        state: SessionState::Running,
        can_retry: false,
        retry: None,
    });
    let reload = || {
        store::read(
            &mut crate::storage::open(&dir).unwrap(),
            &archive_path(&dir, "g"),
            "g",
        )
        .unwrap()
        .unwrap()
    };
    assert!(reload().has_interrupted_retry());
    data["call"]["completed_reply"] = serde_json::json!("@done OK");
    recorder.history.native_continuation = Some(serde_json::from_value(data).unwrap());
    recorder.begin_native_continuation().unwrap();
    recorder.record(&GroupEvent::Native {
        group_id: "g".into(),
        session: None,
        continuation: None,
    });
    assert!(reload().native_continuation.is_some());
    assert!(!reload().has_interrupted_retry());
    recorder.record(&GroupEvent::Message {
        group_id: "g".into(),
        from: "Codex".into(),
        agent: Some(AgentKind::Codex),
        role: Some("leader"),
        text: "@done OK".into(),
        meta: None,
        error: false,
    });
    let saved = reload();
    assert!(saved.retry.is_none() && saved.native_continuation.is_none());
    assert_eq!(saved.messages.len(), 1);
    drop(recorder);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn legacy_history_stops_before_the_first_archived_task() {
    let md = format!(
        "# 群聊记录\n- session: 2026-12-10T23:59:50 | task: 测试\n\
         \n## 23:59:55 你\n\n旧目标\n\n## 00:00:03 Claude\n\n第一行\n## Markdown 标题\n\
         \n{ARCHIVE_MARKER}\n\n## 00:00:07 Codex\n\n已另行存档\n"
    );
    let messages = parse_legacy(&md);
    assert_eq!(messages.len(), 2);
    assert!(matches!(messages[0].kind, MessageKind::User));
    assert_eq!(messages[1].agent_id, Some(AgentKind::Claude));
    assert_eq!(messages[1].text, "第一行\n## Markdown 标题");
    assert_eq!(messages[1].ts - messages[0].ts, 8_000);
}

#[test]
fn agent_ids_match_existing_config_values() {
    for (kind, id) in [
        (AgentKind::Claude, "claude"),
        (AgentKind::Codex, "codex"),
        (AgentKind::Agy, "agy"),
        (AgentKind::Dsh, "dsh"),
    ] {
        let value = serde_json::to_value(kind).unwrap();
        assert_eq!(value, id);
        assert_eq!(serde_json::from_value::<AgentKind>(value).unwrap(), kind);
    }
}

use super::*;
use serde_json::json;

fn setup(dir: &Path) -> Recorder {
    let mut r = Recorder::open(dir, "g").unwrap();
    r.history.job = Some(
        serde_json::from_value(json!({
            "group_id":"g","workspace":"ws","task":"start","members":[
                {"name":"Leader","cli":"codex","is_leader":true,"instance_id":"leader"},
                {"name":"A","cli":"dsh","is_leader":false,"instance_id":"a"},
                {"name":"B","cli":"dsh","is_leader":false,"instance_id":"b"}],
            "max_rounds":4,"max_calls":8,"per_call_timeout_secs":60,"max_duration_secs":90
        }))
        .unwrap(),
    );
    r.history.state = SessionState::Running;
    r.history.messages.push(Message {
        kind: MessageKind::User,
        ts: 1,
        from: "你".into(),
        text: "start".into(),
        agent_id: None,
        instance_id: None,
        role: None,
        meta: None,
        error: false,
    });
    r.save().unwrap();
    r
}

fn launch(r: &mut Recorder) {
    let checkpoint = serde_json::from_value(json!({
        "job":r.history.job, "call":{"agent":"codex","instance_id":"leader",
        "sender":"你","message":"start","rounds":1,"calls":1,"elapsed":{"secs":0,"nanos":0}}
    }))
    .unwrap();
    assert!(
        r.record(&GroupEvent::Turn {
            group_id: "g".into(),
            from: AgentKind::Codex,
            to: None,
            member: "Leader".into(),
            target: None,
            call: 1,
            round: 1,
            reason: "thinking",
            attempt: Some((checkpoint, "run.log".into(), false)),
        })
        .is_none()
    );
}

fn reply(r: &mut Recorder, text: &str) {
    launch(r);
    assert!(
        r.record(&GroupEvent::Usage {
            group_id: "g".into(),
            calls: 1,
            rounds: 1,
            elapsed_secs: 8
        })
        .is_none()
    );
    assert!(
        r.record(&GroupEvent::Message {
            group_id: "g".into(),
            from: "Leader".into(),
            agent: Some(AgentKind::Codex),
            role: Some("leader"),
            text: text.into(),
            meta: None,
            error: false,
        })
        .is_none()
    );
}

#[test]
fn startup_before_first_turn_only_offers_manual_dispatch() {
    let dir = tempfile::tempdir().unwrap();
    drop(setup(dir.path()));
    for _ in 0..2 {
        let view = load_at(dir.path(), "g", "").unwrap();
        assert!(view.pending_dispatch && view.can_retry);
        assert_eq!(view.usage.calls, 0);
        assert_eq!(view.messages.len(), 2);
        assert_eq!(view.state, SessionState::WaitingDecision);
    }
    let r = Recorder::open(dir.path(), "g").unwrap();
    assert_eq!(r.history.retry.unwrap().member().unwrap().name, "Leader");
    assert!(r.history.serial.is_none());
}

#[test]
fn live_writer_is_untouched_then_task_and_attempt_recover_together() {
    let dir = tempfile::tempdir().unwrap();
    let mut r = setup(dir.path());
    launch(&mut r);
    let states = |r: &Recorder| {
        r.db.query_row("SELECT tasks.state,attempts.state FROM tasks JOIN attempts ON tasks.id=attempts.task_id",[],|row| Ok((row.get::<_,String>(0)?, row.get::<_,String>(1)?))).unwrap()
    };
    load_at(dir.path(), "g", "").unwrap();
    assert_eq!(states(&r), ("running".into(), "running".into()));
    drop(r);
    for _ in 0..2 {
        let view = load_at(dir.path(), "g", "").unwrap();
        assert!(!view.pending_dispatch && view.can_retry);
        assert_eq!((view.usage.calls, view.usage.rounds), (1, 1));
        let r = Recorder::open(dir.path(), "g").unwrap();
        assert_eq!(states(&r), ("unconfirmed".into(), "unconfirmed".into()));
        assert_eq!(r.history.serial.unwrap().attempt, 1);
    }
}

#[test]
fn paused_handoff_uses_the_exact_next_instance_not_the_previous_author() {
    let dir = tempfile::tempdir().unwrap();
    let mut r = setup(dir.path());
    reply(&mut r, "@B review");
    r.history.state = SessionState::Paused;
    r.save().unwrap();
    drop(r);
    for _ in 0..2 {
        let view = load_at(dir.path(), "g", "").unwrap();
        assert!(view.pending_dispatch);
        assert_eq!(view.usage.elapsed_secs, 8);
        assert_eq!(
            view.messages
                .iter()
                .filter(|m| m.text == "@B review")
                .count(),
            1
        );
        let r = Recorder::open(dir.path(), "g").unwrap();
        let cp = r.history.retry.unwrap();
        assert_eq!(cp.member().unwrap().instance_id, "b");
        assert_eq!(cp.assignment(), "@B review");
        assert_eq!(r.history.serial.unwrap().state, ParallelState::Succeeded);
    }
}

#[test]
fn committed_parallel_plan_gets_stable_ids_without_launching_any_workers() {
    let dir = tempfile::tempdir().unwrap();
    let mut r = setup(dir.path());
    reply(
        &mut r,
        "@并行\n[{\"member\":\"A\",\"task\":\"left\"},{\"member\":\"B\",\"task\":\"right\"}]",
    );
    drop(r);
    let load = || {
        let view = load_at(dir.path(), "g", "").unwrap();
        assert!(view.archived_batch && !view.can_retry);
        assert_eq!(view.usage.calls, 1);
        assert_eq!(view.parallel_tasks.len(), 2);
        assert!(
            view.parallel_tasks
                .iter()
                .all(|t| t.state == ParallelState::Unconfirmed && t.attempt == 0)
        );
        view.parallel_tasks
            .into_iter()
            .map(|t| t.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(load(), load());
}

#[test]
fn done_is_terminal_and_ambiguous_mentions_do_not_guess() {
    for (text, state) in [
        ("@done 完成", SessionState::Done),
        ("@deepseek review", SessionState::Interrupted),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut r = setup(dir.path());
        reply(&mut r, text);
        drop(r);
        let view = load_at(dir.path(), "g", "").unwrap();
        assert_eq!(view.state, state);
        assert!(!view.can_retry && !view.archived_batch);
    }
}

#[test]
fn abrupt_process_exit_recovers_only_the_next_dispatch() {
    const MARKER: &str = "AG_TEST_INTERRUPTED_HANDOFF";
    if let Some(dir) = std::env::var_os(MARKER) {
        let mut r = setup(Path::new(&dir));
        reply(&mut r, "@B continue from here");
        // Bypass Drop for both the writer lock and the SQLite connection.
        std::process::exit(42);
    }
    let dir = tempfile::tempdir().unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "history::recovery::tests::abrupt_process_exit_recovers_only_the_next_dispatch",
        ])
        .env(MARKER, dir.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(42), "{output:?}");
    let view = load_at(dir.path(), "g", "").unwrap();
    assert!(view.pending_dispatch && view.can_retry);
    let r = Recorder::open(dir.path(), "g").unwrap();
    let cp = r.history.retry.unwrap();
    assert_eq!(cp.member().unwrap().instance_id, "b");
    let data = serde_json::to_value(cp).unwrap();
    assert_eq!(data["call"]["calls"], 1);
    assert_eq!(data["call"]["rounds"], 1);
    assert_eq!(data["call"]["elapsed"]["secs"], 8);
    assert_eq!(
        r.db.query_row("SELECT COUNT(*) FROM attempts", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
}

#[test]
fn interrupted_batch_keeps_success_and_normalizes_only_pending_attempts() {
    let dir = tempfile::tempdir().unwrap();
    let mut r = setup(dir.path());
    reply(
        &mut r,
        "@并行\n[{\"member\":\"A\",\"task\":\"left\"},{\"member\":\"B\",\"task\":\"right\"}]",
    );
    assert!(r.history.recover_interruption());
    let mut tasks = r.history.tasks.clone();
    for task in &mut tasks {
        task.attempt = 1;
        task.state = ParallelState::Running;
    }
    r.history.state = SessionState::Running;
    assert!(
        r.record(&GroupEvent::Parallel {
            group_id: "g".into(),
            tasks,
            calls: 3
        })
        .is_none()
    );
    assert!(
        r.record(&GroupEvent::Message {
            group_id: "g".into(),
            from: "A".into(),
            agent: Some(AgentKind::Dsh),
            role: Some("member"),
            text: "saved".into(),
            meta: None,
            error: false,
        })
        .is_none()
    );
    drop(r);
    let view = load_at(dir.path(), "g", "").unwrap();
    assert!(view.archived_batch);
    assert_eq!(view.usage.calls, 3);
    let r = Recorder::open(dir.path(), "g").unwrap();
    assert_eq!(r.history.tasks[0].reply.as_deref(), Some("saved"));
    assert_eq!(r.history.tasks[0].state, ParallelState::Succeeded);
    assert_eq!(r.history.tasks[1].state, ParallelState::Unconfirmed);
    assert_eq!(
        r.db.query_row(
            "SELECT COUNT(*) FROM attempts WHERE state='running'",
            [],
            |row| row.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
}

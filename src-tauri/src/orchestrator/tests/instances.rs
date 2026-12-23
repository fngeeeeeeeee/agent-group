use super::*;
use std::fs;

fn team() -> ChatStart {
    let mut members = vec![spec("Codex", AgentKind::Codex, true)];
    for i in 1..=3 {
        members.push(spec(&format!("DeepSeek-{i}"), AgentKind::Dsh, false));
    }
    job(members)
}
#[test]
fn roles_follow_instances_and_leader_only_sees_duties() {
    let mut members = team().members;
    assert!(prompt::role_context(&members[0], &members).is_empty());
    members[1].duty = "前端".into();
    members[1].instructions = "检查布局".into();
    members[2].duty = "后端".into();
    members[2].instructions = "检查存储".into();
    let lead = prompt::role_context(&members[0], &members);
    assert!(lead.contains("DeepSeek-1：前端") && lead.contains("DeepSeek-2：后端"));
    assert!(!lead.contains("检查布局") && !lead.contains("检查存储"));
    let worker = prompt::role_context(&members[2], &members);
    assert!(worker.contains("检查存储") && !worker.contains("检查布局"));
    assert!(prompt::role_context(&members[3], &members).is_empty());
}

fn plan() -> String {
    let items: Vec<_> = (1..=3)
        .map(|i| serde_json::json!({"member":format!("DeepSeek-{i}"),"task":format!("unique-{i}")}))
        .collect();
    format!("@并行\n{}", serde_json::json!(items))
}

#[tokio::test]
async fn independent_native_sessions() {
    const KEY: &str = "AG_NATIVE_INSTANCE_FIXTURE";
    if std::env::var_os(KEY).is_none() {
        let dir = tempfile::tempdir().unwrap();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "orchestrator::tests::instances::independent_native_sessions",
                "--nocapture",
            ])
            .env(KEY, "1")
            .env("LOCALAPPDATA", dir.path())
            .env("APPDATA", dir.path())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        return;
    }
    use tokio::io::{AsyncBufReadExt, BufReader};
    let mut child = tokio::process::Command::new("node")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../scripts/deepseek-desktop-fixture.mjs"
        ))
        .arg("multi")
        .stdout(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let line = BufReader::new(child.stdout.take().unwrap())
        .lines()
        .next_line()
        .await
        .unwrap()
        .unwrap();
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
    fs::create_dir_all(dir.join("agent-group")).unwrap();
    fs::write(dir.join("agent-group/harness.json"), line).unwrap();
    let ws = Workspace::for_group(dir.join("work"), "g1").unwrap();
    ws.ensure_layout("test").unwrap();
    let mut j = team();
    j.native_clients = true;
    j.workspace = ws.root().display().to_string();
    let work = parallel::parse_plan(&plan(), &j, 1, 1).unwrap();
    let sink = test_sink();
    let sessions = Sessions::default();
    let h = sessions.begin("g1").unwrap();
    let mut calls = 1;
    let controls = async {
        let mut held = false;
        loop {
            let tasks = events_of(&sink)
                .into_iter()
                .rev()
                .find_map(|e| match e {
                    GroupEvent::Parallel { tasks, .. } => Some(tasks),
                    _ => None,
                })
                .unwrap_or_default();
            if tasks.len() == 3 && tasks.iter().all(|t| t.native.is_some()) {
                let ids: std::collections::HashSet<_> = tasks
                    .iter()
                    .map(|t| &t.native.as_ref().unwrap().session_id)
                    .collect();
                assert_eq!(ids.len(), 3);
                let t = &tasks[1];
                let v = t.native.as_ref().unwrap();
                let act = |session: &str, op: &str| {
                    management::execute(
                        &sessions,
                        "g1",
                        management::Action::Native {
                            id: t.id.clone(),
                            attempt: 1,
                            operation: op.into(),
                            session: session.into(),
                            turn: v.turn_id.clone(),
                        },
                    )
                };
                if !held && v.turn_id == "1" {
                    assert!(
                        act(&tasks[0].native.as_ref().unwrap().session_id, "takeover").is_err()
                    );
                    act(&v.session_id, "takeover").unwrap();
                    held = true;
                } else if held && v.phase == native::Phase::Ready {
                    act(&v.session_id, "handback").unwrap();
                    return;
                }
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let (summary, ()) = tokio::time::timeout(Duration::from_secs(9), async {
        tokio::join!(
            parallel::run(&sink, &j, &h, &ws, work, 1, &mut calls, &|| Duration::ZERO),
            controls
        )
    })
    .await
    .unwrap();
    assert_eq!(calls, 4);
    let summary = summary.unwrap();
    for i in 1..=3 {
        assert!(summary.contains(&format!("DeepSeek-{i}】unique-{i}")));
    }
}

#[cfg(windows)]
#[tokio::test]
async fn three_workers_one_retry_and_one_summary() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut j = team();
    j.workspace = root.display().to_string();
    let text =
        serde_json::json!({"type":"item.completed","item":{"type":"agent_message","text":plan()}})
            .to_string()
            .replace("并行", "\\u5e76\\u884c");
    fs::write(root.join("plan.json"), text).unwrap();
    for (i, m) in j.members.iter_mut().enumerate() {
        let script = root.join(format!("worker{i}.cmd"));
        let code = if i == 0 {
            r#"@echo off
if exist start goto finish
type nul >start
type plan.json
exit /b 0
:finish
echo once>>summaries
echo {"type":"item.completed","item":{"type":"agent_message","text":"@done complete"}}"#
                .into()
        } else {
            format!(
                r#"@echo off
echo attempt>>"%~dp0count{i}"
if exist "%~dp0started{i}" goto success
type nul >"%~dp0started{i}"
powershell.exe -NonInteractive -NoProfile -Command "for ($i=0;$i -lt 60;$i++) {{if ((Get-ChildItem -LiteralPath '%~dp0' -Filter started*).Count -eq 3) {{exit 0}}; Start-Sleep -Milliseconds 80}}; exit 5"
if errorlevel 1 exit /b 5
if {i}==2 exit /b 7
:success
echo worker-{i} >out{i}.txt
echo {{"type":"final","text":"reply-{i}"}}"#
            )
        };
        fs::write(&script, code.replace('\n', "\r\n")).unwrap();
        m.cli_path = Some(script.display().to_string());
    }
    let sessions = Sessions::default();
    let handle = sessions.begin("g1").unwrap();
    let sink = test_sink();
    let retry = async {
        loop {
            let key = handle.parallel_retry.lock().unwrap().allowed_for_test();
            if let Some(key) = key {
                let tasks = events_of(&sink)
                    .into_iter()
                    .rev()
                    .find_map(|e| match e {
                        GroupEvent::Parallel { tasks, .. } => Some(tasks),
                        _ => None,
                    })
                    .unwrap();
                assert_eq!(tasks[1].id, key);
                assert_eq!(
                    tasks
                        .iter()
                        .filter(|t| t.state == ParallelState::Succeeded)
                        .count(),
                    2,
                    "{tasks:?}"
                );
                sessions.retry_parallel("g1", &key).unwrap();
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(15), async {
        tokio::join!(run(sink.clone(), j.clone(), handle.clone(), None), retry)
    })
    .await
    .unwrap();
    for (i, n) in [(1, 1), (2, 2), (3, 1)] {
        assert_eq!(
            fs::read_to_string(root.join(format!("count{i}")))
                .unwrap()
                .lines()
                .count(),
            n
        );
        assert!(root.join(format!("out{i}.txt")).exists());
    }
    assert_eq!(
        fs::read_to_string(root.join("summaries"))
            .unwrap()
            .lines()
            .count(),
        1
    );
}

#[cfg(windows)]
#[tokio::test]
async fn explicit_mention_targets_only_the_named_instance() {
    let dir = tempfile::tempdir().unwrap();
    let mut j = team();
    j.workspace = dir.path().display().to_string();
    j.task = "@DeepSeek-2 verify".into();
    for m in &mut j.members {
        m.cli_path = Some(dir.path().join("must-not-launch.exe").display().to_string());
    }
    j.members[0].cli_path = Some(fake_cli(
        dir.path(),
        "summary.cmd",
        r#"{"type":"item.completed","item":{"type":"agent_message","text":"@done done"}}"#,
    ));
    j.members[2].cli_path = Some(fake_cli(
        dir.path(),
        "second.cmd",
        r#"{"type":"final","text":"@Codex result"}"#,
    ));
    let sink = test_sink();
    run(sink.clone(), j, handle(false, false), None).await;
    let replies = answers_of(&events_of(&sink));
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[0].0, "DeepSeek-2");
    assert_eq!(replies[1].0, "Codex");
}

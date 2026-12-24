use super::*;
use rusqlite::params;

fn task(ws: &Workspace, d: Delivery) -> ParallelTask {
    let log = ws.runs_dir().join("test.log");
    fs::write(&log, "example").unwrap();
    serde_json::from_value(json!({
        "id":Uuid::new_v4().to_string(),"member":"Member","task":"edit","attempt":1,
        "state":"succeeded","delivery":d,"log":log
    }))
    .unwrap()
}

#[test]
fn review_checks_revisions_and_backs_up_replacements_and_deletions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let ws = Workspace::new(root);
    ws.ensure_layout("goal")?;
    for f in ["a", "b", "c"] {
        fs::write(root.join(f), "base")?;
    }
    let p = prepare(root, &ws.group_dir())?;
    let src = p.delivery.directory.clone();
    fs::write(src.join("a"), "new")?;
    fs::write(src.join("b"), "member")?;
    fs::remove_file(src.join("c"))?;
    fs::write(root.join("b"), "mine")?;
    let mut t = task(&ws, p.finish()?);
    cache_originals(root, &ws.group_dir(), &t.id, t.delivery.as_ref().unwrap());
    t.delivery = merge(root, vec![t.delivery.take().unwrap()])?.pop();
    let auto = preview(&ws, &t, 0)?;
    assert_eq!(auto["original"], "base");
    assert_eq!(auto["main"], "new");
    assert!(adopt(&ws, &t, 0, &digest(b"new")).is_err());
    let diff = preview(&ws, &t, 1)?;
    assert_eq!(diff["member"], "member");
    assert_eq!(diff["main"], "mine");
    fs::write(root.join("b"), "later")?;
    assert!(adopt(&ws, &t, 1, diff["revision"].as_str().unwrap()).is_err());
    fs::write(src.join("b"), "edited")?;
    assert!(adopt(&ws, &t, 1, &digest(b"later")).is_err());
    fs::write(src.join("b"), "member")?;
    let a = adopt(&ws, &t, 1, &digest(b"later"))?;
    assert_eq!(fs::read_to_string(a["backup"].as_str().unwrap())?, "later");
    assert_eq!(fs::read_to_string(root.join("b"))?, "member");
    let b = adopt(&ws, &t, 2, &digest(b"base"))?;
    assert_eq!(fs::read_to_string(b["backup"].as_str().unwrap())?, "base");
    assert!(!root.join("c").exists());
    t.delivery.as_mut().unwrap().changes[1].path = "../outside".into();
    assert!(preview(&ws, &t, 1).is_err());
    Ok(())
}

#[test]
fn cleanup_rechecks_selection_and_preserves_workspace() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("space");
    fs::create_dir(&root)?;
    let ws = Workspace::new(&root);
    ws.ensure_layout("goal")?;
    fs::write(root.join("keep"), "original")?;
    let p = prepare(&root, &ws.group_dir())?;
    let copy = p.delivery.directory.clone();
    fs::write(copy.join("keep"), "update")?;
    let t = task(&ws, p.finish()?);
    cache_originals(&root, &ws.group_dir(), &t.id, t.delivery.as_ref().unwrap());
    let db = crate::storage::open(&dir.path().join("db"))?;
    db.execute("INSERT INTO sessions VALUES('g','{}')", [])?;
    db.execute(
        "INSERT INTO tasks VALUES('g',?1,'r','succeeded',?2)",
        params![t.id, serde_json::to_string(&t)?],
    )?;
    db.execute(
        "INSERT INTO attempts VALUES('g',?1,1,'succeeded',NULL,?2)",
        params![t.id, t.log],
    )?;
    let keys = || -> Result<Vec<String>> {
        let list = cleanup::inventory(&db, &ws, "g", None)?;
        Ok(list["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["key"].as_str().unwrap().to_owned())
            .collect())
    };
    let old = keys()?;
    assert_eq!(old.len(), 3);
    db.execute(
        "INSERT INTO groups VALUES('other',0,?1)",
        [json!({"workspace":copy}).to_string()],
    )?;
    assert_eq!(keys()?.len(), 2);
    assert!(cleanup::inventory(&db, &ws, "g", Some(old.clone())).is_err());
    assert!(copy.exists());
    db.execute("DELETE FROM groups WHERE id='other'", [])?;
    fs::write(copy.join("extra"), "edit")?;
    assert!(cleanup::inventory(&db, &ws, "g", Some(old)).is_err());
    assert!(Path::new(t.log.as_ref().unwrap()).exists());
    assert!(validate_log(&ws, &root.join("keep.log")).is_err());
    let report = cleanup::inventory(&db, &ws, "g", Some(keys()?))?;
    assert_eq!(report["failed"], json!([]));
    assert!(keys()?.is_empty());
    assert!(!copy.exists());
    assert_eq!(fs::read_to_string(root.join("keep"))?, "original");
    assert_eq!(lookup(&db, "g", &t.id)?.id, t.id);
    Ok(())
}

#[test]
fn inventory_protects_backups_and_requires_a_registered_marked_server_log() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ws = Workspace::new(dir.path().join("workspace"));
    ws.ensure_layout("goal")?;
    let t = task(&ws, prepare(ws.root(), &ws.group_dir())?.finish()?);
    let log = Path::new(t.log.as_ref().unwrap());
    let sidecar = log.with_extension("server.log");
    let backup = ws.group_dir().join("review-backups/auto-copy/document");
    fs::create_dir_all(backup.parent().unwrap())?;
    fs::write(&backup, b"protected")?;
    let db = crate::storage::open(&dir.path().join("db"))?;
    db.execute("INSERT INTO sessions VALUES('g','{}')", [])?;
    db.execute(
        "INSERT INTO tasks VALUES('g',?1,'r','succeeded',?2)",
        params![t.id, serde_json::to_string(&t)?],
    )?;
    db.execute(
        "INSERT INTO attempts VALUES('g',?1,1,'failed',NULL,?2)",
        params![t.id, t.log],
    )?;
    fs::write(&sidecar, b"user file")?;
    fs::write(
        ws.runs_dir().join("other.server.log"),
        crate::run_log::SERVER_HEADER,
    )?;
    let scan = || cleanup::inventory(&db, &ws, "g", None);
    let first = scan()?;
    assert_eq!(first["backup_bytes"], 9);
    let entries = first["entries"].as_array().unwrap();
    assert!(!entries.iter().any(|e| e["category"] == "server"));
    assert!(
        entries
            .iter()
            .any(|e| e["category"] == "log" && e["warning"] == true)
    );
    fs::write(&sidecar, crate::run_log::SERVER_HEADER)?;
    let list = scan()?;
    let key = list["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["category"] == "server")
        .unwrap()["key"]
        .as_str()
        .unwrap()
        .to_owned();
    cleanup::inventory(&db, &ws, "g", Some(vec![key]))?;
    assert!(!sidecar.exists() && log.exists());
    assert!(ws.runs_dir().join("other.server.log").exists());
    assert_eq!(fs::read(&backup)?, b"protected");
    Ok(())
}

use super::*;

fn put(root: &Path, path: &str, text: &str) {
    let file = root.join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

#[test]
fn isolated_copies_publish_only_unique_unchanged_targets() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let group = root.join(".group");
    for path in [
        "shared",
        "local",
        "remove",
        "ok",
        "node_modules/ignore",
        ".env",
    ] {
        put(root, path, "base");
    }
    let first = prepare(root, &group).unwrap();
    let second = prepare(root, &group).unwrap();
    let a = &first.delivery.directory;
    let b = &second.delivery.directory;
    assert_ne!(a, b);
    for path in [".env", ".group", "node_modules"] {
        assert!(!a.join(path).exists());
    }
    put(a, "shared", "one");
    assert_eq!(fs::read_to_string(b.join("shared")).unwrap(), "base");
    put(b, "shared", "two");
    put(a, "ok", "updated");
    put(b, "new/文档.md", "added");
    put(a, "local", "attempt");
    put(root, "local", "local edits");
    put(a, "file", "one");
    put(b, "file/child", "two");
    fs::remove_file(a.join("remove")).unwrap();
    put(a, ".group/test", "hidden");
    let a = first.finish().unwrap();
    let b = second.finish().unwrap();
    assert!(!root.join("new/文档.md").exists());
    let report = merge(root, vec![a, b]).unwrap();
    assert_eq!(report[0].conflicts.len(), 4);
    assert_eq!(report[1].conflicts.len(), 2);
    assert_eq!(fs::read_to_string(root.join("ok")).unwrap(), "updated");
    assert_eq!(
        fs::read_to_string(root.join("new/文档.md")).unwrap(),
        "added"
    );
    assert_eq!(
        fs::read_to_string(root.join("local")).unwrap(),
        "local edits"
    );
    assert!(!root.join("file").exists());
    assert!(!group.join("test").exists());
    for path in ["remove", "shared"] {
        assert_eq!(fs::read_to_string(root.join(path)).unwrap(), "base");
    }
}

#[test]
fn recovery_checks_manifest_and_refuses_outside_paths() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let p = prepare(root, &root.join(".group")).unwrap();
    put(&p.delivery.directory, "output", "before");
    let mut d = p.finish().unwrap();
    put(&d.directory, "output", "tampered");
    let mut outside = d.changes[0].clone();
    outside.path = PathBuf::from("../outside");
    d.changes.push(outside);
    let result = merge(root, vec![d]).unwrap();
    assert_eq!(result[0].conflicts.len(), 2);
    assert!(!root.join("output").exists());
    assert!(check(root, Path::new(".git/config")).is_err());
}

#[test]
fn detached_tree_preserves_branch_index_and_dirty_files() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("demo project");
    fs::create_dir_all(root.join(".group")).unwrap();
    let command = |args: &[&str]| {
        let out = git(&root)
            .args([
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "user.name=Test",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        out.stdout
    };
    command(&["init", "-q"]);
    for path in ["clean", "dirty", "staged"] {
        put(&root, path, "original");
    }
    put(&root, ".gitignore", "*.ignored\n");
    command(&["add", "."]);
    command(&["commit", "-qm", "initial"]);
    let head = command(&["rev-parse", "HEAD"]);
    put(&root, "dirty", "user edit");
    put(&root, "staged", "index edit");
    command(&["add", "staged"]);
    put(&root, "staged", "original");
    let index = command(&["diff", "--cached"]);
    let p = prepare(&root, &root.join(".group")).unwrap();
    let dir = &p.delivery.directory;
    assert!(dir.join(".git").is_file());
    assert_eq!(fs::read_to_string(dir.join("dirty")).unwrap(), "original");
    for path in ["clean", "dirty", "staged", "new", "build.ignored"] {
        put(dir, path, "changed");
    }
    let report = merge(&root, vec![p.finish().unwrap()]).unwrap();
    assert_eq!(report[0].conflicts.len(), 2, "{report:?}");
    assert_eq!(command(&["rev-parse", "HEAD"]), head);
    assert_eq!(command(&["diff", "--cached"]), index);
    assert_eq!(fs::read_to_string(root.join("dirty")).unwrap(), "user edit");
    assert_eq!(fs::read_to_string(root.join("staged")).unwrap(), "original");
    assert!(!root.join("build.ignored").exists());
    for path in ["clean", "new"] {
        assert_eq!(fs::read_to_string(root.join(path)).unwrap(), "changed");
    }
}

#[test]
fn three_writers_block_aliases_and_back_up_only_unique_replacements() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let group = root.join(".group/group-test");
    put(root, "nested/original", "base");
    let mut items = vec![];
    for i in 1..=3 {
        let p = prepare(root, &group)?;
        let dir = &p.delivery.directory;
        put(
            dir,
            if i == 2 { "SHARED" } else { "shared" },
            &i.to_string(),
        );
        if i == 1 {
            put(dir, "shape", "file");
            put(dir, "nested/original", "changed");
            put(dir, "unique", "new");
        } else {
            put(dir, &format!("shape/{i}"), "child");
        }
        items.push((format!("DeepSeek {i}"), p.finish()?));
    }
    let result = merge_named(root, &group, items.clone())?;
    for d in &result {
        assert!(!d.reviewed);
        assert_eq!(d.conflicts.len(), 2);
        assert!(
            d.conflicts
                .iter()
                .any(|c| c.contains("同一路径（DeepSeek 1、DeepSeek 2、DeepSeek 3）"))
        );
        assert!(d.conflicts.iter().any(|c| c.contains("文件与目录路径重叠")));
    }
    assert!(
        !root.join("shape").exists()
            && !root.join("shared").exists()
            && !root.join("SHARED").exists()
    );
    let backup = result[0].backup_dir.as_ref().unwrap();
    assert_eq!(fs::read(backup.join("nested/original"))?, b"base");
    assert!(!backup.join("unique").exists());
    assert_eq!(fs::read(root.join("nested/original"))?, b"changed");
    assert!(result[1].backup_dir.is_none());
    // Publication completed but the delivery record was lost.
    assert_eq!(
        merge_named(root, &group, items.clone())?[0]
            .backup_dir
            .as_ref(),
        Some(backup)
    );
    // Replay after a crash between backup and publication.
    put(root, "nested/original", "base");
    assert_eq!(
        merge_named(root, &group, items)?[0].backup_dir.as_ref(),
        Some(backup)
    );
    assert_eq!(fs::read(backup.join("nested/original"))?, b"base");
    Ok(())
}

#[test]
fn failed_backup_blocks_replacement_but_not_independent_additions() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let group = root.join(".group");
    put(root, "original", "base");
    let p = prepare(root, &group)?;
    put(&p.delivery.directory, "original", "changed");
    put(&p.delivery.directory, "new", "added");
    put(&group, "review-backups", "occupied");
    let d = merge(root, vec![p.finish()?])?.pop().unwrap();
    assert!(!d.reviewed && d.conflicts[0].contains("原件备份失败"));
    assert_eq!(fs::read(root.join("original"))?, b"base");
    assert_eq!(fs::read(root.join("new"))?, b"added");
    Ok(())
}

#[test]
fn simultaneous_groups_cannot_overwrite_each_others_result() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    put(root, "shared", "base");
    let gate = std::sync::Barrier::new(2);
    let mut inputs = vec![];
    for name in ["alpha", "beta"] {
        let group = root.join(".group").join(name);
        let p = prepare(root, &group)?;
        put(&p.delivery.directory, "shared", name);
        inputs.push((name, group, p.finish()?));
    }
    let results = std::thread::scope(|scope| {
        let mut handles = vec![];
        for (name, group, d) in inputs {
            let start = &gate;
            handles.push(scope.spawn(move || {
                start.wait();
                let mut result = merge_named(root, &group, vec![(name.into(), d)]).unwrap();
                (name, result.pop().unwrap())
            }));
        }
        handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect::<Vec<_>>()
    });
    let winner = fs::read_to_string(root.join("shared"))?;
    assert!(matches!(winner.as_str(), "alpha" | "beta"));
    for (name, d) in results {
        if name == winner {
            assert!(d.reviewed);
            assert_eq!(fs::read(d.backup_dir.unwrap().join("shared"))?, b"base");
        } else {
            assert!(!d.reviewed && d.conflicts[0].contains("主目录已有不同内容"));
            assert!(d.applied.is_empty());
            assert_eq!(fs::read_to_string(d.directory.join("shared"))?, name);
        }
    }
    Ok(())
}

#[test]
fn existing_backup_must_match_before_any_overwrite() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let group = root.join(".group");
    put(root, "original", "base");
    let p = prepare(root, &group)?;
    put(&p.delivery.directory, "original", "changed");
    let d = p.finish()?;
    let folder = backup_folder(&group, &d)?;
    put(&folder, "original", "different");
    let result = merge(root, vec![d])?.pop().unwrap();
    assert!(!result.reviewed && result.conflicts[0].contains("备份与原件不一致"));
    assert_eq!(fs::read(root.join("original"))?, b"base");
    assert_eq!(fs::read(folder.join("original"))?, b"different");
    Ok(())
}

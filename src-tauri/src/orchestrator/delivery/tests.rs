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

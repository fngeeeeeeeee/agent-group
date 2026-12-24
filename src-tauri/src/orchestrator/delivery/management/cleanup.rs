use super::*;

#[derive(Serialize)]
struct Entry {
    key: String,
    path: PathBuf,
    category: &'static str,
    bytes: u64,
    member: String,
    modified: i64,
    warning: bool,
}

// Reject reparse points and nested repositories rather than following them.
fn measure(path: &Path, tree: bool, hasher: &mut Sha256) -> Result<(u64, i64)> {
    let mut pending = vec![path.to_owned()];
    let mut bytes = 0u64;
    let mut latest = std::time::UNIX_EPOCH;
    while let Some(p) = pending.pop() {
        let m = p.symlink_metadata()?;
        ensure!(!linked(&m), "发现链接，已跳过");
        latest = latest.max(m.modified()?);
        hasher.update(p.as_os_str().as_encoded_bytes());
        hasher.update(m.len().to_le_bytes());
        hasher.update(
            m.modified()?
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
                .to_le_bytes(),
        );
        if m.is_file() {
            bytes = bytes.saturating_add(m.len());
        } else {
            ensure!(m.is_dir(), "不是普通文件");
            let mut children = vec![];
            for entry in fs::read_dir(&p)? {
                let child = entry?;
                if child
                    .file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(".git")
                {
                    ensure!(
                        tree && p == path && child.path().is_file(),
                        "发现嵌套仓库，已跳过"
                    );
                }
                children.push(child.path());
            }
            children.sort();
            pending.extend(children);
        }
    }
    Ok((
        bytes,
        chrono::DateTime::<chrono::Utc>::from(latest).timestamp_millis(),
    ))
}

fn verify_tree(ws: &Workspace, path: &Path) -> Result<PathBuf> {
    let repo = ws
        .root()
        .ancestors()
        .find(|p| p.join(".git").exists())
        .context("缺少仓库")?;
    let out = git(repo)
        .args(["worktree", "list", "--porcelain", "-z"])
        .output()?;
    let expected = path.canonicalize()?;
    let mut found = false;
    let mut detached = false;
    for field in String::from_utf8(out.stdout)?.split('\0') {
        if let Some(name) = field.strip_prefix("worktree ") {
            found = fs::canonicalize(name).is_ok_and(|p| p == expected);
        }
        if found && field == "detached" {
            detached = true;
        }
        if found && field.starts_with("locked") {
            bail!("工作树已锁定")
        }
    }
    ensure!(out.status.success() && detached, "工作树未登记或已切换分支");
    safe_chain(path, &path.join(".git"))?;
    ensure!(path.join(".git").is_file(), "工作树缺少登记文件");
    let common = |p: &Path| -> Result<PathBuf> {
        let out = git(p)
            .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
            .output()?;
        ensure!(out.status.success(), "无法确认所属仓库");
        Ok(fs::canonicalize(String::from_utf8(out.stdout)?.trim_end())?)
    };
    ensure!(common(repo)? == common(path)?, "工作树所属仓库已改变");
    let branches = git(path)
        .args([
            "branch",
            "--all",
            "--contains",
            "HEAD",
            "--format=%(refname)",
        ])
        .output()?;
    ensure!(
        branches.status.success()
            && String::from_utf8_lossy(&branches.stdout)
                .lines()
                .any(|s| s.starts_with("refs/")),
        "独立提交尚未保存在分支上"
    );
    Ok(repo.to_owned())
}

fn entry(
    ws: &Workspace,
    path: PathBuf,
    category: &'static str,
    member: &str,
    warning: bool,
) -> Result<Entry> {
    let tree = category == "worktree";
    if tree {
        verify_tree(ws, &path)?;
    }
    let mut stamp = Sha256::new();
    let (bytes, modified) = measure(&path, tree, &mut stamp)?;
    stamp.update(category.as_bytes());
    stamp.update([u8::from(warning)]);
    let key = digest(&stamp.finalize());
    Ok(Entry {
        key,
        path,
        category,
        bytes,
        modified,
        member: member.into(),
        warning,
    })
}

// Only claim sidecars created by this application. A matching name alone is insufficient.
fn owned_server_log(ws: &Workspace, path: &Path) -> bool {
    let marker = crate::run_log::SERVER_HEADER;
    let mut header = vec![0; marker.len()];
    validate_log(ws, path).is_ok()
        && path.is_file()
        && File::open(path)
            .and_then(|mut f| f.read_exact(&mut header))
            .is_ok()
        && header == marker
}

fn remove(ws: &Workspace, item: &Entry) -> Result<()> {
    let path = &item.path;
    let mut stamp = Sha256::new();
    measure(path, item.category == "worktree", &mut stamp)?;
    stamp.update(item.category.as_bytes());
    stamp.update([u8::from(item.warning)]);
    ensure!(
        digest(&stamp.finalize()) == item.key,
        "内容已变化，请重新扫描"
    );
    if item.category == "worktree" {
        let repo = verify_tree(ws, path)?;
        let base = worktree_base(&repo)?;
        safe_chain(
            base.parent().and_then(Path::parent).context("路径错误")?,
            path,
        )?;
        let parent = path.parent().context("路径错误")?;
        ensure!(
            parent.parent() == Some(base.as_path())
                && parent
                    .file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(uuid)
                && path.file_name() == repo.file_name(),
            "工作树目录无效"
        );
        let result = git(&repo)
            .args(["worktree", "remove", "--force", "--"])
            .arg(path)
            .output()?;
        ensure!(
            result.status.success(),
            "Git 拒绝清理工作树：{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let _ = fs::remove_dir(parent);
    } else {
        safe_chain(ws.root(), path)?;
        match item.category {
            "log" | "server" => {
                validate_log(ws, path)?;
                if item.category == "server" {
                    ensure!(owned_server_log(ws, path), "服务日志标记已变化");
                }
                fs::remove_file(path)?;
            }
            "copy" | "cache" => {
                let parent = ws.group_dir().join(if item.category == "copy" {
                    "deliveries"
                } else {
                    "diff-cache"
                });
                ensure!(
                    path.parent() == Some(parent.as_path())
                        && path.file_name().and_then(|s| s.to_str()).is_some_and(uuid),
                    "不支持清理此目录"
                );
                fs::remove_dir_all(path)?;
            }
            _ => bail!("无效的清理类型"),
        }
    }
    Ok(())
}

pub(super) fn inventory(
    db: &Connection,
    ws: &Workspace,
    gid: &str,
    selected: Option<Vec<String>>,
) -> Result<Value> {
    // A user can repurpose a delivery (or a subdirectory) as a group workspace.
    // Exclude it on both scan and confirmation, resolving aliases when possible.
    let mut workspaces = Vec::new();
    let mut groups = db.prepare("SELECT json_extract(data, '$.workspace') FROM groups")?;
    for row in groups.query_map([], |r| r.get::<_, Option<String>>(0))? {
        if let Some(path) = row? {
            let path = PathBuf::from(path);
            if let Ok(real) = path.canonicalize() {
                workspaces.push(real);
            }
            workspaces.push(path);
        }
    }
    let mut candidates = BTreeMap::new();
    let mut skipped = 0;
    let mut record = |p: PathBuf, category, member: &str, warning| {
        if !p.exists() {
            return;
        }
        if category != "log"
            && p.canonicalize().map_or(true, |real| {
                workspaces
                    .iter()
                    .any(|w| w.starts_with(&p) || w.starts_with(&real))
            })
        {
            skipped += 1;
            return;
        }
        match entry(ws, p, category, member, warning) {
            Ok(row) => {
                candidates.insert(row.key.clone(), row);
            }
            Err(_) => skipped += 1,
        }
    };
    let mut logs = db.prepare(
        "SELECT log_path, json_extract(t.data,'$.member'), a.state FROM attempts a
         JOIN tasks t ON t.id=a.task_id AND t.group_id=a.group_id
         WHERE a.group_id=?1 AND log_path IS NOT NULL",
    )?;
    for row in logs.query_map([gid], |r| {
        Ok((
            PathBuf::from(r.get::<_, String>(0)?),
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })? {
        let (p, member, state) = row?;
        if validate_log(ws, &p).is_ok() {
            let server = p.with_extension("server.log");
            if owned_server_log(ws, &server) {
                record(server, "server", &member, state != "succeeded");
            }
            if p.is_file() {
                record(p, "log", &member, state != "succeeded");
            }
        }
    }
    let mut invalid = 0;
    for task in tasks(db, gid, -1)? {
        if !task
            .log
            .as_ref()
            .is_some_and(|p| validate_log(ws, Path::new(p)).is_ok())
        {
            continue;
        }
        if let Ok(folder) = cache(&ws.group_dir(), &task.id)
            && safe_chain(ws.root(), &folder).is_ok()
            && folder.is_dir()
        {
            record(
                folder,
                "cache",
                &task.member,
                task.state != ParallelState::Succeeded
                    || task
                        .delivery
                        .as_ref()
                        .is_none_or(|d| !d.reviewed || !d.conflicts.is_empty()),
            );
        }
        let mut register = |path: &Path, is_git: bool| {
            if !path.exists() {
                return;
            }
            match delivery_root(ws, path, is_git) {
                Ok(folder) if folder.is_dir() => record(
                    folder,
                    if is_git { "worktree" } else { "copy" },
                    &task.member,
                    true,
                ),
                _ => invalid += 1,
            }
        };
        for path in &task.previous_dirs {
            register(path, !path.starts_with(ws.group_dir().join("deliveries")));
        }
        if let Some(d) = task.delivery {
            if !d.reviewed && !d.conflicts.is_empty() {
                invalid += 1;
                continue;
            }
            register(&d.directory, d.git);
        }
    }
    if let Some(keys) = selected {
        let keys: BTreeSet<_> = keys.into_iter().collect();
        ensure!(
            !keys.is_empty() && keys.iter().all(|k| candidates.contains_key(k)),
            "清单已变化，未执行清理，请重新扫描"
        );
        let mut removed = 0u64;
        let mut failed = vec![];
        for k in keys {
            let item = &candidates[&k];
            match remove(ws, item) {
                Ok(()) => removed += item.bytes,
                Err(e) => failed.push(format!("{}：{e}", item.path.display())),
            }
        }
        return Ok(json!({"removed":removed,"failed":failed}));
    }
    let mut entries: Vec<_> = candidates.into_values().collect();
    entries.sort_by_key(|e| std::cmp::Reverse(e.bytes));
    // Recovery copies are read-only here and never receive a deletion key.
    let backup = ws.group_dir().join("review-backups");
    let backup_bytes = safe_chain(ws.root(), &backup).ok().and_then(|_| {
        if !backup.try_exists().ok()? {
            return Some(0);
        }
        measure(&backup, false, &mut Sha256::new())
            .ok()
            .map(|(bytes, _)| bytes)
    });
    Ok(json!({"entries":entries,"skipped":skipped+invalid,"backup_bytes":backup_bytes}))
}

#[test]
fn cleanup_only_removes_registered_detached_worktree() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("sample repo");
    fs::create_dir_all(root.join(".group"))?;
    let ws = Workspace::new(&root);
    assert!(git(&root).args(["init", "-q"]).output()?.status.success());
    assert!(
        git(&root)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "--allow-empty",
                "-qm",
                "initial"
            ])
            .output()?
            .status
            .success()
    );
    let tree = prepare(&root, &ws.group_dir())?.delivery.directory;
    assert!(verify_tree(&ws, &root).is_err());
    fs::write(tree.join("temporary"), "scratch")?;
    let item = entry(&ws, tree.clone(), "worktree", "test", true)?;
    remove(&ws, &item)?;
    assert!(!tree.exists());
    assert!(root.join(".git").is_dir());
    Ok(())
}

#[test]
fn latest_child_edit_and_changed_warning_invalidate_bulk_cleanup() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let ws = Workspace::new(tmp.path());
    let folder = tmp.path().join("cache");
    fs::create_dir(&folder)?;
    let file = File::create(folder.join("original"))?;
    let changed = std::time::SystemTime::now() + std::time::Duration::from_secs(600);
    file.set_modified(changed)?;
    let row = entry(&ws, folder.clone(), "cache", "A", false)?;
    assert!(row.modified > chrono::Utc::now().timestamp_millis());
    assert_ne!(row.key, entry(&ws, folder, "cache", "A", true)?.key);
    Ok(())
}

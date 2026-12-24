//! File operations take task IDs and manifest indices, never paths supplied by the UI.
use super::*;
use crate::{
    config,
    history::Recorder,
    orchestrator::{ParallelState, ParallelTask, Sessions},
    workspace::Workspace,
};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::io::{Seek, SeekFrom, Write};
mod cleanup;
mod report;
pub(crate) use report::save_report;
#[cfg(test)]
mod tests;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    Native {
        id: String,
        attempt: u32,
        session: String,
        turn: String,
        operation: String,
    },
    Stop {
        id: String,
        attempt: u32,
    },
    Tasks,
    Report { id: String, attempt: u32, preview: Option<String> },
    Log {
        id: String,
        attempt: u32,
    },
    Preview {
        id: String,
        index: usize,
    },
    Adopt {
        id: String,
        index: usize,
        revision: String,
    },
    Inventory,
    Clean {
        selected: Vec<String>,
    },
}

fn tasks(db: &Connection, gid: &str, limit: i64) -> Result<Vec<ParallelTask>> {
    let mut stmt =
        db.prepare("SELECT data FROM tasks WHERE group_id=?1 ORDER BY rowid DESC LIMIT ?2")?;
    stmt.query_map(rusqlite::params![gid, limit], |r| r.get::<_, String>(0))?
        .map(|row| Ok(serde_json::from_str(&row?)?))
        .collect()
}

pub fn execute(sessions: &Sessions, gid: &str, action: Action) -> Result<Value> {
    let db = crate::storage::open(&config::config_path().with_file_name("sessions"))?;
    if let Action::Native {
        id,
        attempt,
        session,
        turn,
        operation,
    } = action
    {
        let handle = sessions
            .inner
            .lock()
            .map_err(|_| anyhow::anyhow!("会话表不可用"))?
            .get(gid)
            .cloned()
            .context("任务已结束")?;
        let control = handle
            .parallel_retry
            .lock()
            .map_err(|_| anyhow::anyhow!("任务状态不可用"))?
            .controls
            .get(&format!("{id}:{attempt}"))
            .cloned()
            .context("任务已结束或已切换")?;
        ensure!(
            control
                .view()
                .is_some_and(|v| v.session_id == session && v.turn_id == turn),
            "原生回合已切换"
        );
        match operation.as_str() {
            "view" => control.open(&session, false)?,
            "takeover" => control.open(&session, true)?,
            "handback" => control.handback(&session, &turn)?,
            _ => bail!("未知原生操作"),
        }
        return Ok(Value::Null);
    }
    if let Action::Stop { id, attempt } = action {
        let task = lookup(&db, gid, &id)?;
        ensure!(
            task.attempt == attempt && task.state == ParallelState::Running,
            "任务已切换，请刷新"
        );
        sessions
            .stop_task(gid, &format!("{id}:{attempt}"))
            .map_err(anyhow::Error::msg)?;
        return Ok(Value::Null);
    }
    if matches!(action, Action::Tasks) {
        let mut recent = tasks(&db, gid, 100)?;
        let mut reply = db.prepare("SELECT body FROM messages WHERE group_id=?1 AND seq=?2")?;
        for task in &mut recent {
            if task.reply.is_none()
                && let Some(seq) = task.output_seq
            {
                use rusqlite::OptionalExtension;
                task.reply = reply
                    .query_row(rusqlite::params![gid, seq as i64], |r| r.get(0))
                    .optional()?;
            }
        }
        return Ok(serde_json::to_value(recent)?);
    }
    if let Action::Report { id, attempt, .. } = action {
        return report::build(&db, gid, &id, attempt, current_workspace(gid).ok().as_ref());
    }
    let ws = current_workspace(gid)?;
    match action {
        Action::Log { id, attempt } => {
            let log: String = db
                .query_row(
                    "SELECT log_path FROM attempts WHERE group_id=?1 AND task_id=?2 AND number=?3",
                    rusqlite::params![gid, id, attempt],
                    |r| r.get(0),
                )
                .context("未找到本次日志")?;
            let path = PathBuf::from(log);
            let (text, truncated) = read_log(&ws, &path)?;
            Ok(json!({"text":text,"truncated":truncated}))
        }
        Action::Preview { id, index } => preview(&ws, &lookup(&db, gid, &id)?, index),
        Action::Adopt {
            id,
            index,
            revision,
        } => {
            // Synchronize with both the live review button and recovery after restart.
            let handle = sessions
                .inner
                .lock()
                .map_err(|_| anyhow::anyhow!("会话表不可用"))?
                .get(gid)
                .cloned();
            let _archive;
            let _live;
            if let Some(h) = &handle {
                _live = h
                    .parallel_retry
                    .lock()
                    .map_err(|_| anyhow::anyhow!("任务状态不可用"))?;
                let key = review_key(&db, gid, &id)?;
                ensure!(
                    _live.reviewing(&key) && !h.cancel.load(std::sync::atomic::Ordering::Relaxed),
                    "该批次不在冲突确认阶段"
                );
            } else {
                _archive = Recorder::open_batch(gid)?;
                review_key(&db, gid, &id)?;
            }
            let task = lookup(&db, gid, &id)?;
            adopt(&ws, &task, index, &revision)
        }
        Action::Inventory => cleanup::inventory(&db, &ws, gid, None),
        Action::Clean { selected } => {
            let _guard = Recorder::cleanup_guard(gid)?;
            cleanup::inventory(&db, &ws, gid, Some(selected))
        }
        _ => unreachable!(),
    }
}

fn lookup(db: &Connection, gid: &str, id: &str) -> Result<ParallelTask> {
    let data: String = db.query_row(
        "SELECT data FROM tasks WHERE group_id=?1 AND id=?2",
        [gid, id],
        |r| r.get(0),
    )?;
    let task: ParallelTask = serde_json::from_str(&data)?;
    ensure!(task.id == id, "任务清单不匹配");
    Ok(task)
}

fn review_key(db: &Connection, gid: &str, id: &str) -> Result<String> {
    let meta: String = db.query_row(
        "SELECT metadata FROM sessions WHERE group_id=?1",
        [gid],
        |r| r.get(0),
    )?;
    let data: Value = serde_json::from_str(&meta)?;
    let ids = data["task_ids"].as_array().context("无并行任务")?;
    ensure!(
        data["batch_pending"] == true && ids.iter().any(|v| v == id),
        "该任务不属于当前批次"
    );
    let mut key = None;
    for t in ids {
        let t = lookup(db, gid, t.as_str().context("无效编号")?)?;
        ensure!(t.state == ParallelState::Succeeded, "还有任务尚未完成");
        if key.is_none()
            && t.delivery
                .is_some_and(|d| !d.reviewed && !d.conflicts.is_empty())
        {
            key = Some(format!("review:{}", t.id));
        }
    }
    key.context("没有待核对的冲突")
}

pub(super) fn safe_chain(root: &Path, path: &Path) -> Result<()> {
    ensure!(
        root.is_absolute() && !linked(&root.symlink_metadata()?),
        "根目录不可用或为链接"
    );
    let mut p = root.to_path_buf();
    for part in path.strip_prefix(root)?.components() {
        let Component::Normal(s) = part else {
            bail!("非法路径")
        };
        ensure!(
            !s.to_string_lossy().contains(':') && !s.to_string_lossy().ends_with([' ', '.']),
            "非法路径"
        );
        p.push(s);
        match p.symlink_metadata() {
            Ok(m) => ensure!(!linked(&m), "拒绝访问链接或目录联接"),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
fn validate_log(ws: &Workspace, p: &Path) -> Result<()> {
    ensure!(
        p.parent() == Some(ws.runs_dir().as_path()) && p.extension().is_some_and(|x| x == "log"),
        "日志不属于当前工作目录"
    );
    safe_chain(ws.root(), p)
}
fn uuid(s: &str) -> bool {
    Uuid::parse_str(s).is_ok_and(|v| v.to_string() == s)
}
fn delivery_root(ws: &Workspace, path: &Path, is_git: bool) -> Result<PathBuf> {
    if !is_git {
        ensure!(
            path.parent() == Some(ws.group_dir().join("deliveries").as_path())
                && path.file_name().and_then(|s| s.to_str()).is_some_and(uuid),
            "交付目录不属于此群"
        );
        safe_chain(ws.root(), path)?;
        return Ok(path.to_owned());
    }
    let repo = ws
        .root()
        .ancestors()
        .find(|p| p.join(".git").exists())
        .context("未找到原始仓库")?;
    let base = worktree_base(repo)?;
    let id = path
        .strip_prefix(&base)?
        .iter()
        .next()
        .and_then(|s| s.to_str())
        .filter(|s| uuid(s))
        .context("未识别的工作树路径")?;
    let tree = base.join(id).join(repo.file_name().context("无效仓库")?);
    ensure!(
        path == tree.join(ws.root().strip_prefix(repo)?),
        "工作树不属于当前仓库"
    );
    safe_chain(
        base.parent()
            .and_then(Path::parent)
            .context("工作树根目录无效")?,
        path,
    )?;
    Ok(tree)
}
fn cache(ws_dir: &Path, id: &str) -> Result<PathBuf> {
    ensure!(uuid(id), "无效的任务编号");
    Ok(ws_dir.join("diff-cache").join(id))
}
const MAX_TEXT: u64 = 256 * 1024;
fn text_file(path: &Path) -> Result<String> {
    let mut buf = vec![];
    File::open(path)?.take(MAX_TEXT + 1).read_to_end(&mut buf)?;
    ensure!(
        buf.len() <= MAX_TEXT as usize && !buf.contains(&0),
        "二进制文件或超过 256 KiB"
    );
    Ok(String::from_utf8(buf)?)
}
pub(crate) fn cache_originals(root: &Path, group: &Path, id: &str, d: &Delivery) {
    let Ok(folder) = cache(group, id) else { return };
    if safe_chain(root, &folder).is_err() {
        return;
    }
    let mut remaining = 4 * 1024 * 1024;
    for (index, c) in d.changes.iter().enumerate() {
        let Some(expected) = &c.before else { continue };
        if remaining == 0 {
            break;
        }
        let Ok(src) = check(root, &c.path) else {
            continue;
        };
        let Ok(text) = text_file(&src) else { continue };
        if text.len() > remaining || digest(text.as_bytes()) != *expected {
            continue;
        }
        if fs::create_dir_all(&folder).is_err() {
            return;
        }
        if let Ok(mut file) = File::create_new(folder.join(index.to_string())) {
            remaining -= text.len();
            let _ = file.write_all(text.as_bytes());
        }
    }
}
fn digest(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect()
}
fn files<'a>(
    ws: &Workspace,
    t: &'a ParallelTask,
    index: usize,
) -> Result<(&'a Delivery, &'a Change, PathBuf, PathBuf)> {
    validate_log(ws, Path::new(t.log.as_deref().context("缺少所属工作区")?))?;
    let d = t.delivery.as_ref().context("无交付目录")?;
    ensure!(d.directory.is_dir(), "成员目录已清理或不可用");
    delivery_root(ws, &d.directory, d.git)?;
    let c = d.changes.get(index).context("找不到变更")?;
    let dest = check(ws.root(), &c.path)?;
    let source = check(&d.directory, &c.path)?;
    Ok((d, c, dest, source))
}
fn current(path: &Path) -> Result<Option<String>> {
    if path.try_exists()? {
        Ok(Some(hash(path)?))
    } else {
        Ok(None)
    }
}
fn conflict(d: &Delivery, c: &Change) -> bool {
    !d.reviewed
        && !d.applied.contains(&c.path.display().to_string())
        && d.conflicts
            .iter()
            .any(|s| s.starts_with(&format!("{} · ", c.path.display())))
}
fn preview(ws: &Workspace, t: &ParallelTask, index: usize) -> Result<Value> {
    let (d, c, dest, source) = files(ws, t, index)?;
    let now = current(&dest)?;
    ensure!(current(&source)? == c.after, "成员文件已变化或已被清理");
    let original = if c.before.is_none() {
        Some(String::new())
    } else if c.before == now {
        text_file(&dest)
            .ok()
            .filter(|s| Some(digest(s.as_bytes())) == c.before)
    } else {
        let path = cache(&ws.group_dir(), &t.id)?.join(index.to_string());
        safe_chain(ws.root(), &path)?;
        text_file(&path)
            .ok()
            .filter(|s| Some(digest(s.as_bytes())) == c.before)
    };
    let read = |p: &Path, hash: &Option<String>| {
        if let Some(expected) = hash {
            text_file(p)
                .ok()
                .filter(|s| digest(s.as_bytes()) == *expected)
        } else {
            Some(String::new())
        }
    };
    Ok(
        json!({"original":original,"main":read(&dest,&now),"member":read(&source,&c.after),
        "revision":now.as_deref().unwrap_or("missing"),"matches":now==c.after,
        "conflict":conflict(d,c)}),
    )
}
fn adopt(ws: &Workspace, t: &ParallelTask, index: usize, revision: &str) -> Result<Value> {
    safe_chain(ws.root(), &ws.root().join(".group/merge.lock"))?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(ws.root().join(".group/merge.lock"))?;
    lock.try_lock().context("其他群正在合入文件，请稍后重试")?;
    let (d, c, dest, src) = files(ws, t, index)?;
    ensure!(
        conflict(d, c) && t.state == ParallelState::Succeeded,
        "仅允许处理当前冲突"
    );
    let now = current(&dest)?;
    ensure!(
        now.as_deref().unwrap_or("missing") == revision && current(&src)? == c.after,
        "文件已改变，请重新预览"
    );
    ensure!(now != c.after, "主目录已是选定版本");
    let mut backup = None;
    if let Some(old) = &now {
        let folder = ws
            .group_dir()
            .join("review-backups")
            .join(Uuid::new_v4().to_string());
        safe_chain(ws.root(), &folder)?;
        fs::create_dir_all(&folder)?;
        let path = folder.join(dest.file_name().context("无文件名")?);
        let mut copy = File::create_new(&path)?;
        io::copy(&mut File::open(&dest)?, &mut copy)?;
        copy.sync_all()?;
        ensure!(hash(&path)? == *old, "主目录已变化");
        backup = Some(path);
    }
    check(ws.root(), &c.path)?;
    ensure!(current(&dest)? == now, "备份期间文件发生变化");
    if c.after.is_none() {
        ensure!(backup.is_some(), "缺少备份");
        fs::remove_file(&dest)?;
    } else {
        // The user explicitly chose this version. Keep atomic writes and final hash checks.
        let mut chosen = c.clone();
        chosen.before = now;
        apply_checked(ws.root(), d, &chosen, None)?;
    }
    Ok(json!({"backup":backup}))
}

fn current_workspace(gid: &str) -> Result<Workspace> {
    let root = config::load()?
        .groups
        .into_iter()
        .find(|g| g.id == gid)
        .and_then(|g| g.workspace)
        .context("请先为群选择工作目录")?;
    let root = PathBuf::from(root);
    ensure!(root.is_absolute() && root.is_dir(), "工作目录不可用");
    safe_chain(&root, &root.join(".group"))?;
    let ws = Workspace::for_group(&root, gid)?;
    safe_chain(&root, &ws.group_dir())?;
    Ok(ws)
}

fn read_log(ws: &Workspace, path: &Path) -> Result<(String, bool)> {
    validate_log(ws, path)?;
    let mut f = File::open(path).context("日志已清理或尚未生成")?;
    let start = f.metadata()?.len().saturating_sub(65536);
    f.seek(SeekFrom::Start(start))?;
    let mut buf = vec![];
    f.take(65536).read_to_end(&mut buf)?;
    Ok((String::from_utf8_lossy(&buf).into_owned(), start > 0))
}

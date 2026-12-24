//! Each attempt edits a separate snapshot. Publish only files which still
//! match the recorded input and output, never run a Git merge in the user's tree.
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Read},
    path::{Component, Path, PathBuf},
    process::Command,
};
use uuid::Uuid;

#[cfg(test)]
mod tests;

pub(crate) mod management;

type Index = BTreeMap<PathBuf, String>;
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Change {
    path: PathBuf,
    before: Option<String>,
    after: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Delivery {
    pub directory: PathBuf,
    git: bool,
    pub changes: Vec<Change>,
    pub applied: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_dir: Option<PathBuf>,
    pub conflicts: Vec<String>,
    pub reviewed: bool,
}

pub(super) struct Prepared {
    pub delivery: Delivery,
    before: Index,
}

fn excluded(name: &str) -> bool {
    let key = name.to_ascii_lowercase();
    matches!(
        key.as_str(),
        ".git"
            | ".group"
            | "node_modules"
            | "target"
            | "dist"
            | ".venv"
            | "__pycache__"
            | ".next"
            | ".env"
    ) || key.starts_with(".env.")
}

fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

fn hash(path: &Path) -> Result<String> {
    let mut f = File::open(path)?;
    let mut digest = Sha256::new();
    let mut buf = [0u8; 32768];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        digest.update(&buf[..n]);
    }
    Ok(digest
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

fn scan(root: &Path, copy: Option<&Path>) -> Result<Index> {
    let mut index = Index::new();
    let mut pending = vec![PathBuf::new()];
    let mut bytes = 0u64;
    while let Some(parent) = pending.pop() {
        for entry in fs::read_dir(root.join(&parent))? {
            let entry = entry?;
            let name = entry.file_name();
            if excluded(name.to_str().context("文件名不是有效的 UTF-8")?) {
                continue;
            }
            let rel = parent.join(name);
            let meta = fs::symlink_metadata(entry.path())?;
            if linked(&meta) {
                continue;
            }
            if meta.is_dir() {
                if !entry.path().join(".git").try_exists()? {
                    if let Some(dest) = copy {
                        fs::create_dir(dest.join(&rel))?;
                    }
                    pending.push(rel);
                }
            } else if meta.is_file() {
                let path = if let Some(dest) = copy {
                    bytes = bytes.saturating_add(meta.len());
                    ensure!(
                        bytes <= 256 * 1024 * 1024 && index.len() < 20000,
                        "普通目录副本超过 256 MiB 或 2 万个文件，请缩小工作目录"
                    );
                    let path = dest.join(&rel);
                    fs::copy(entry.path(), &path)?;
                    path
                } else {
                    entry.path()
                };
                index.insert(rel, hash(&path)?);
            }
        }
    }
    Ok(index)
}

fn git(root: &Path) -> Command {
    let mut cmd = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.current_dir(root)
        .env_remove("GIT_DIR")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .env("GIT_TERMINAL_PROMPT", "0");
    cmd
}

fn worktree_base(repo: &Path) -> Result<PathBuf> {
    #[cfg(not(test))]
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .context("无法定位用户目录")?;
    #[cfg(not(test))]
    let _ = repo;
    #[cfg(test)]
    let home = repo.parent().context("缺少测试目录")?.as_os_str();
    Ok(PathBuf::from(home).join(".codex/worktrees"))
}

pub(super) fn prepare(root: &Path, group_dir: &Path) -> Result<Prepared> {
    let git_root = root
        .ancestors()
        .find(|p| p.join(".git").symlink_metadata().is_ok());
    let id = Uuid::new_v4().to_string();
    let (directory, before) = if let Some(repo) = git_root {
        let parent = worktree_base(repo)?.join(&id);
        let tree = parent.join(repo.file_name().context("Git 仓库缺少目录名")?);
        fs::create_dir_all(&parent)?;
        let out = git(repo)
            .arg("-c")
            .arg(format!(
                "core.hooksPath={}",
                parent.join("empty-hooks").display()
            ))
            .args(["worktree", "add", "--detach"])
            .arg(&tree)
            .arg("HEAD")
            .output()
            .context("无法执行 git worktree")?;
        ensure!(
            out.status.success(),
            "创建独立工作树失败，请确认已有提交且 Git 可用：{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let dir = tree.join(root.strip_prefix(repo)?);
        ensure!(dir.is_dir(), "当前工作目录未包含在 Git 提交中");
        let before = scan(&dir, None)?;
        (dir, before)
    } else {
        let dir = group_dir.join("deliveries").join(id);
        fs::create_dir_all(&dir)?;
        let before = scan(root, Some(&dir))?;
        (dir, before)
    };
    Ok(Prepared {
        delivery: Delivery {
            directory,
            git: git_root.is_some(),
            changes: vec![],
            applied: vec![],
            backup_dir: None,
            conflicts: vec![],
            reviewed: false,
        },
        before,
    })
}

impl Prepared {
    pub fn finish(mut self) -> Result<Delivery> {
        let dir = &self.delivery.directory;
        ensure!(!linked(&dir.symlink_metadata()?), "交付目录已被替换");
        let after = scan(dir, None)?;
        let files: BTreeSet<_> = self.before.keys().chain(after.keys()).collect();
        for path in files {
            if self.before.get(path) == after.get(path) {
                continue;
            }
            if self.delivery.git && !self.before.contains_key(path) {
                let ignored = git(dir)
                    .args(["check-ignore", "-q", "--"])
                    .arg(path)
                    .status()?;
                match ignored.code() {
                    Some(0) => continue,
                    Some(1) => {}
                    _ => bail!("无法确认 Git 忽略规则"),
                }
            }
            self.delivery.changes.push(Change {
                path: path.clone(),
                before: self.before.get(path).cloned(),
                after: after.get(path).cloned(),
            });
        }
        Ok(self.delivery)
    }
}

// Validate every component again on recovery. Never follow junctions or
// symlinks, including ones added after the task started.
fn check(root: &Path, rel: &Path) -> Result<PathBuf> {
    ensure!(
        !linked(&root.symlink_metadata()?) && !rel.as_os_str().is_empty(),
        "目录不可用"
    );
    let mut p = root.to_owned();
    for part in rel.components() {
        let Component::Normal(name) = part else {
            bail!("非法相对路径")
        };
        let s = name.to_str().context("路径无效")?;
        ensure!(
            !excluded(s) && !s.contains(':') && !s.ends_with([' ', '.']),
            "受保护路径"
        );
        p.push(name);
        match p.symlink_metadata() {
            Ok(meta) => {
                ensure!(!linked(&meta), "路径包含链接");
                if meta.is_dir() {
                    ensure!(!p.join(".git").try_exists()?, "路径包含嵌套仓库");
                } else {
                    ensure!(meta.is_file() && p == root.join(rel), "目标不是普通文件");
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(p)
}

// Ordinary folders have no Git history. Keep a verified copy before replacement.
// Replaying a saved attempt may reuse a backup only if it still matches the input.
fn backup_folder(group: &Path, d: &Delivery) -> Result<PathBuf> {
    let id = d
        .directory
        .file_name()
        .and_then(|s| s.to_str())
        .context("交付编号无效")?;
    ensure!(
        Uuid::parse_str(id).is_ok() && d.directory == group.join("deliveries").join(id),
        "交付目录不属于当前群"
    );
    Ok(group.join("review-backups").join(format!("auto-{id}")))
}

fn backup_original(
    root: &Path,
    group: &Path,
    d: &Delivery,
    path: &Path,
    old: &str,
) -> Result<PathBuf> {
    let folder = backup_folder(group, d)?;
    let target = folder.join(path);
    management::safe_chain(root, &target)?;
    fs::create_dir_all(target.parent().context("备份路径无效")?)?;
    management::safe_chain(root, &target)?;
    if !target.try_exists()? {
        let mut backup = tempfile::NamedTempFile::new_in(&folder)?;
        io::copy(&mut File::open(check(root, path)?)?, backup.as_file_mut())?;
        backup.as_file().sync_all()?;
        ensure!(hash(backup.path())? == old, "备份期间主文件发生变化");
        backup.persist_noclobber(&target)?;
    }
    ensure!(
        target.is_file() && hash(&target)? == old,
        "备份与原件不一致"
    );
    Ok(folder)
}

fn apply_checked(
    root: &Path,
    d: &Delivery,
    c: &Change,
    auto_group: Option<&Path>,
) -> Result<Option<PathBuf>> {
    let expected = c.after.as_ref().context("删除需人工确认")?;
    let source = check(&d.directory, &c.path)?;
    let dest = check(root, &c.path)?;
    let current = if dest.try_exists()? {
        Some(hash(&dest)?)
    } else {
        None
    };
    if current.as_ref() == Some(expected) {
        // A crash can leave the file published before its delivery was recorded.
        if !d.git
            && let (Some(group), Some(old)) = (auto_group, &c.before)
        {
            let folder = backup_folder(group, d)?;
            let original = folder.join(&c.path);
            management::safe_chain(root, &original)?;
            if original.is_file() && hash(&original)? == *old {
                return Ok(Some(folder));
            }
        }
        return Ok(None);
    }
    ensure!(current == c.before, "主目录已有不同内容");
    if d.git && auto_group.is_some() {
        let status = git(root)
            .args([
                "--literal-pathspecs",
                "status",
                "--porcelain",
                "--ignored",
                "--",
            ])
            .arg(&c.path)
            .output()?;
        ensure!(
            status.status.success() && status.stdout.is_empty(),
            "主目录有 Git 改动或忽略规则"
        );
    }
    let parent = dest.parent().context("目标目录无效")?;
    fs::create_dir_all(parent)?;
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    io::copy(&mut File::open(&source)?, staged.as_file_mut())?;
    staged.as_file().sync_all()?;
    ensure!(hash(staged.path())? == *expected, "成员文件已发生变化");
    let backup = match (auto_group, &current) {
        (Some(group), Some(old)) if !d.git => Some(
            backup_original(root, group, d, &c.path, old)
                .map_err(|e| anyhow::anyhow!("原件备份失败，未覆盖：{e}"))?,
        ),
        _ => None,
    };
    check(root, &c.path)?;
    if let Some(old) = current {
        ensure!(hash(&dest)? == old, "合入期间主文件发生变化");
        fs::set_permissions(staged.path(), dest.metadata()?.permissions())?;
        staged.persist(dest)?;
    } else {
        staged.persist_noclobber(dest)?;
    }
    Ok(backup)
}

#[cfg(test)]
fn merge(root: &Path, deliveries: Vec<Delivery>) -> Result<Vec<Delivery>> {
    let items = deliveries
        .into_iter()
        .enumerate()
        .map(|(i, d)| (format!("成员{}", i + 1), d))
        .collect();
    merge_named(root, &root.join(".group"), items)
}

pub(super) fn merge_named(
    root: &Path,
    group: &Path,
    items: Vec<(String, Delivery)>,
) -> Result<Vec<Delivery>> {
    let (names, mut deliveries): (Vec<_>, Vec<_>) = items.into_iter().unzip();
    management::safe_chain(root, &root.join(".group/merge.lock"))?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join(".group/merge.lock"))?;
    lock.lock()?;
    // Track owners of both leaves and directories so a vs a/b blocks both writers.
    let mut paths = BTreeMap::<PathBuf, Vec<usize>>::new();
    let mut parents = BTreeMap::<PathBuf, BTreeSet<usize>>::new();
    for (i, d) in deliveries.iter().enumerate() {
        for c in &d.changes {
            let key = PathBuf::from(c.path.to_string_lossy().to_lowercase());
            for parent in key.ancestors().skip(1) {
                parents.entry(parent.to_owned()).or_default().insert(i);
            }
            paths.entry(key).or_default().push(i);
        }
    }
    for (i, d) in deliveries.iter_mut().enumerate() {
        if d.reviewed {
            continue;
        }
        d.conflicts.clear();
        d.applied.clear();
        for change in &d.changes {
            let path = &change.path;
            let key = PathBuf::from(path.to_string_lossy().to_lowercase());
            let owners = &paths[&key];
            let mut peers = BTreeSet::new();
            if owners.len() > 1 {
                peers.extend(owners.iter().copied());
            }
            if let Some(children) = parents.get(&key) {
                peers.extend(children);
            }
            for parent in key.ancestors().skip(1) {
                if let Some(files) = paths.get(parent) {
                    peers.extend(files);
                }
            }
            if !peers.is_empty() {
                let reason = if owners.len() > 1 {
                    "同一路径"
                } else {
                    "文件与目录路径重叠"
                };
                peers.insert(i);
                let members = peers
                    .into_iter()
                    .map(|idx| names[idx].as_str())
                    .collect::<Vec<_>>();
                d.conflicts.push(format!(
                    "{} · {reason}（{}）",
                    path.display(),
                    members.join("、")
                ));
                continue;
            }
            match apply_checked(root, d, change, Some(group)) {
                Ok(backup) => {
                    if backup.is_some() {
                        d.backup_dir = backup;
                    }
                    d.applied.push(path.display().to_string());
                }
                Err(e) => d.conflicts.push(format!("{} · {e}", path.display())),
            }
        }
        d.reviewed = d.conflicts.is_empty();
    }
    Ok(deliveries)
}

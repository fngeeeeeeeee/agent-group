//! 工作区 `.group` 目录的读写。应用是 `chat.md` 的唯一写入者。

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub const GROUP_DIR: &str = ".group";
pub const CHAT_MD: &str = "chat.md";
pub const ARCHIVE_MARKER: &str = "<!-- agent-group:history-v1 -->";
pub const TASKBOARD_MD: &str = "任务板.md";
pub const SESSION_JSON: &str = "session.json";
pub const RUNS_DIR: &str = "runs";

pub struct Workspace {
    root: PathBuf,
    relative: String,
}

pub(crate) fn group_key(id: &str) -> String {
    use std::fmt::Write as _;
    let mut key = String::from("group-");
    for byte in id.bytes() {
        let _ = write!(key, "{byte:02x}");
    }
    key
}

impl Workspace {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into(), relative: GROUP_DIR.into() }
    }

    pub fn for_group(root: impl Into<PathBuf>, id: &str) -> io::Result<Self> {
        let mut ws = Self::new(root);
        let key = group_key(id);
        let relative = format!("{GROUP_DIR}/{key}");
        if !ws.root.join(&relative).exists()
            && (ws.chat_path().is_file() || ws.taskboard_path().is_file())
            && ws.owns_legacy_files(&key)?
        {
            return Ok(ws);
        }
        ws.relative = relative;
        Ok(ws)
    }

    // Bind old flat files once. Ambiguous shared histories stay in place for manual review.
    fn owns_legacy_files(&self, key: &str) -> io::Result<bool> {
        use std::io::Read;
        let path = self.group_dir().join("legacy-owner");
        let mut file = fs::OpenOptions::new().read(true).write(true)
            .create(true).truncate(false).open(path)?;
        file.lock()?;
        let mut owner = String::new();
        file.read_to_string(&mut owner)?;
        if owner.is_empty() {
            let config = crate::config::load().map_err(io::Error::other)?;
            let root = self.root.canonicalize()?;
            let mut groups = config.groups.iter().filter(|group| {
                group.workspace.as_ref().and_then(|p| fs::canonicalize(p).ok()).as_ref() == Some(&root)
            });
            owner = match (groups.next(), groups.next()) {
                (Some(group), None) => group_key(&group.id),
                (None, _) => key.to_owned(),
                _ => "shared".into(),
            };
            file.write_all(owner.as_bytes())?;
            file.sync_data()?;
        }
        Ok(owner == key)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn group_dir(&self) -> PathBuf {
        self.root.join(&self.relative)
    }

    pub fn chat_path(&self) -> PathBuf {
        self.group_dir().join(CHAT_MD)
    }

    pub fn taskboard_path(&self) -> PathBuf {
        self.group_dir().join(TASKBOARD_MD)
    }

    pub fn session_path(&self) -> PathBuf {
        self.group_dir().join(SESSION_JSON)
    }

    pub fn runs_dir(&self) -> PathBuf {
        self.group_dir().join(RUNS_DIR)
    }

    /// prompt 里引用的相对路径，统一用正斜杠，四个 CLI 都能识别。
    pub fn rel_chat(&self) -> String {
        format!("{}/{CHAT_MD}", self.relative)
    }

    pub fn rel_taskboard(&self) -> String {
        format!("{}/{TASKBOARD_MD}", self.relative)
    }

    /// 建目录并补上缺失的模板文件；已存在的不覆盖。
    pub fn ensure_layout(&self, task: &str) -> io::Result<()> {
        fs::create_dir_all(self.runs_dir())?;
        if !self.chat_path().exists() {
            self.write_chat_header(task)?;
        }
        if !self.taskboard_path().exists() {
            self.write_taskboard_template(task)?;
        }
        Ok(())
    }

    fn write_chat_header(&self, task: &str) -> io::Result<()> {
        let stamp = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S");
        let body = format!("# 群聊记录\n- session: {stamp} | task: {task}\n");
        fs::write(self.chat_path(), body)
    }

    fn write_taskboard_template(&self, task: &str) -> io::Result<()> {
        let body = format!(
            "# 任务板\n\n## 目标\n{task}\n\n## 状态\n进行中\n\n## 待办\n\n## 进行中\n\n## 已完成\n\n## 阻塞\n\n## 决策\n"
        );
        fs::write(self.taskboard_path(), body)
    }

    /// 新版会话之后的消息由结构化存档恢复，旧版 Markdown 只读到此标记。
    pub fn append_task(&self, task: &str) -> io::Result<()> {
        self.append_entry("你", task, Some(ARCHIVE_MARKER))
    }

    /// 追加一条供群成员读取的消息。
    pub fn append_message(&self, author: &str, text: &str) -> io::Result<()> {
        self.append_entry(author, text, None)
    }

    fn append_entry(&self, author: &str, text: &str, marker: Option<&str>) -> io::Result<()> {
        let stamp = chrono::Local::now().format("%H:%M:%S");
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.chat_path())?;
        let mut entry = String::new();
        if let Some(marker) = marker {
            entry.push_str("\n");
            entry.push_str(marker);
            entry.push('\n');
        }
        entry.push_str(&format!("\n## {stamp} {author}\n\n{}\n", text.trim_end()));
        file.write_all(entry.as_bytes())
    }

    pub fn read_taskboard(&self) -> io::Result<Option<String>> {
        match fs::read_to_string(self.taskboard_path()) {
            Ok(s) => Ok(Some(s)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// 崩溃恢复用：先写临时文件再 rename，避免读到半截 JSON。
    pub fn write_session(&self, json: &str) -> io::Result<()> {
        let target = self.session_path();
        let tmp = target.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, &target)
    }

    pub fn read_session(&self) -> io::Result<Option<String>> {
        match fs::read_to_string(self.session_path()) {
            Ok(s) => Ok(Some(s)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// 每次调用的原始日志路径：runs/<时间>-<序号>-<成员>.log
    /// 加了毫秒和进程内序号：两个群同时调同名 CLI 时不会撞文件名。
    pub fn new_run_log(&self, member: &str) -> PathBuf {
        static RUN_SEQ: AtomicU64 = AtomicU64::new(0);
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S%3f");
        let seq = RUN_SEQ.fetch_add(1, Ordering::Relaxed);
        let safe: String = member
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        self.runs_dir().join(format!("{stamp}-{seq}-{safe}.log"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_ws(tag: &str) -> Workspace {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("tmp-tests")
            .join(format!("{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Workspace::new(dir)
    }

    #[test]
    fn groups_sharing_a_root_keep_separate_context_and_logs() {
        let root = temp_ws("groups");
        let a = Workspace::for_group(root.root(), "../A").unwrap();
        let b = Workspace::for_group(root.root(), "../a").unwrap();
        a.ensure_layout("alpha").unwrap();
        b.ensure_layout("beta").unwrap();
        assert!(a.group_dir().starts_with(root.group_dir()));
        assert_ne!(a.runs_dir(), b.runs_dir());
        assert!(!fs::read_to_string(b.chat_path()).unwrap().contains("alpha"));
        assert!(!a.read_taskboard().unwrap().unwrap().contains("beta"));
        assert_eq!(root.root().join(a.rel_taskboard()), a.taskboard_path());
    }

    #[test]
    fn legacy_files_belong_to_only_one_group() {
        let root = temp_ws("legacy-group");
        root.ensure_layout("old").unwrap();
        fs::write(root.group_dir().join("legacy-owner"), group_key("old")).unwrap();
        let new = Workspace::for_group(root.root(), "new").unwrap();
        assert!(new.read_taskboard().unwrap().is_none());
        new.ensure_layout("new").unwrap();
        let old = Workspace::for_group(root.root(), "old").unwrap();
        assert_eq!(old.chat_path(), root.chat_path());
        assert!(old.read_taskboard().unwrap().unwrap().contains("old"));
    }

    #[test]
    fn creates_layout_once() {
        let ws = temp_ws("layout");
        ws.ensure_layout("实现 todo CLI").unwrap();
        assert!(ws.chat_path().exists());
        assert!(ws.taskboard_path().exists());
        assert!(ws.runs_dir().is_dir());

        let first = fs::read_to_string(ws.chat_path()).unwrap();
        ws.ensure_layout("另一个任务").unwrap();
        let second = fs::read_to_string(ws.chat_path()).unwrap();
        assert_eq!(first, second, "第二次初始化不应覆盖已有 chat.md");
    }

    #[test]
    fn appends_messages_in_order() {
        let ws = temp_ws("append");
        ws.ensure_layout("t").unwrap();
        ws.append_message("用户", "目标：做 X").unwrap();
        ws.append_message("Leader", "@成员A 做 X").unwrap();
        let chat = fs::read_to_string(ws.chat_path()).unwrap();
        let user_at = chat.find("用户").unwrap();
        let leader_at = chat.find("Leader").unwrap();
        assert!(user_at < leader_at);
        assert!(chat.contains("@成员A 做 X"));
    }

    #[test]
    fn session_write_is_visible_after_roundtrip() {
        let ws = temp_ws("session");
        ws.ensure_layout("t").unwrap();
        ws.write_session(r#"{"state":"RunningAgent"}"#).unwrap();
        assert_eq!(ws.read_session().unwrap().unwrap(), r#"{"state":"RunningAgent"}"#);
        assert!(!ws.session_path().with_extension("json.tmp").exists());
    }

    #[test]
    fn run_log_name_is_sanitized() {
        let ws = temp_ws("log");
        ws.ensure_layout("t").unwrap();
        let p = ws.new_run_log("成员/领:导");
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        assert!(!name.contains('/') && !name.contains(':'));
        assert!(name.ends_with(".log"));
    }
}

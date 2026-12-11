use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use serde_json::Value;
use uuid::Uuid;

const RUN_SUBDIR: &str = "native-events";

fn root() -> PathBuf {
    crate::config::config_path().with_file_name(RUN_SUBDIR)
}

pub(crate) struct EventBridge {
    pub id: Uuid,
    pub dir: PathBuf,
}

impl EventBridge {
    pub fn new() -> Result<Self> {
        let id = Uuid::new_v4();
        fs::create_dir_all(root())?;
        let dir = root().join(id.to_string());
        fs::create_dir(&dir)?;
        Ok(Self { id, dir })
    }

    pub fn command(&self) -> Result<String> {
        hook_command(&self.id.to_string())
    }

    pub fn reopen(id: &str) -> Result<Self> {
        let id = Uuid::parse_str(id)?;
        let dir = root().join(id.to_string());
        if !dir.is_dir() {
            bail!("上次的 Claude 事件桥已关闭");
        }
        Ok(Self { id, dir })
    }

    pub fn drain(&self, log: &mut fs::File) -> Result<Vec<Value>> {
        drain(&self.dir, log)
    }
}

pub(crate) fn hook_command(argument: &str) -> Result<String> {
    let program = std::env::current_exe()?;
    let program = program.to_str().context("无法表示事件桥程序路径")?;
    if program.contains(['"', '%', '\r', '\n']) {
        bail!("事件桥程序路径包含不兼容的字符");
    }
    Ok(format!("\"{program}\" --native-hook {argument}"))
}

fn drain(dir: &Path, log: &mut fs::File) -> Result<Vec<Value>> {
    let mut paths = fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "event")
        })
        .collect::<Vec<_>>();
    paths.sort();
    let mut events = Vec::new();
    for path in paths {
        let bytes = fs::read(&path)?;
        let event: Value = serde_json::from_slice(&bytes)?;
        writeln!(log, "{event}")?;
        fs::remove_file(&path)?;
        events.push(event);
    }
    Ok(events)
}

impl Drop for EventBridge {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn persist(dir: &Path, event: &[u8]) -> Result<()> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let file = dir.join(format!("{stamp:020}-{}", Uuid::new_v4()));
    let temporary = file.with_extension("tmp");
    fs::write(&temporary, event)?;
    fs::rename(&temporary, file.with_extension("event"))?;
    Ok(())
}

pub(crate) fn hook(raw_id: &str) -> Result<()> {
    let id = Uuid::parse_str(raw_id).context("无效的本机会话事件桥 ID")?;
    let dir = root().join(id.to_string());
    if !dir.is_dir() {
        return Ok(());
    }
    let mut data = Vec::new();
    io::stdin().take(1024 * 1024).read_to_end(&mut data)?;
    let value: Value = serde_json::from_slice(&data)?;
    if value.get("hook_event_name").is_none() && value.get("hookEventName").is_none() {
        bail!("无效的原生会话事件");
    }
    persist(&dir, &data)
}

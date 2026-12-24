//! 子进程执行：无黑窗、可超时、可整棵进程树终止、限长日志落盘。

use std::ffi::OsString;
use std::io::Write;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::process::Command;

#[derive(Debug, Clone)]
pub struct CommandSpec {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub cwd: PathBuf,
    /// 有值时走 stdin 传给进程。npm 的 .cmd 包装脚本对含换行的参数不可靠，
    /// 长 prompt 一律用 stdin。
    pub stdin_data: Option<String>,
}

#[derive(Debug)]
pub struct RunOutput {
    pub exit: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    /// 被外部取消（用户点了终止），与超时区分开
    pub cancelled: bool,
    pub log_path: PathBuf,
    pub duration: Duration,
}

mod command;
mod console;
mod execute;
/// Windows：把进程挂进 Job Object，句柄关闭即整棵树被杀，避免残留孙进程。
#[cfg(windows)]
mod job;
mod probe;

pub(crate) use command::build_command;
pub(crate) use console::{console_command, focus_console, open_console, open_terminal};
pub use execute::{run, run_with_cancel};
pub use probe::{check_cli_version, version_of, which};
pub(crate) use probe::{probe_output, status_output};
#[cfg(not(windows))]
mod job {
    pub struct Job;
    impl Job {
        pub fn new() -> anyhow::Result<Self> {
            Ok(Self)
        }
        pub fn assign(&self, _pid: u32) -> anyhow::Result<()> {
            Ok(())
        }
        pub fn kill_all(&self) {}
    }
}

pub(crate) struct ManagedChild {
    pub child: tokio::process::Child,
    _job: job::Job,
}

pub(crate) fn spawn_managed(mut command: Command) -> Result<ManagedChild> {
    let job = job::Job::new()?;
    let child = command.kill_on_drop(true).spawn()?;
    let pid = child.id().context("原生客户端进程未启动")?;
    job.assign(pid)?;
    Ok(ManagedChild { child, _job: job })
}

fn ext_lower(p: &Path) -> String {
    p.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn blocked_stdin_does_not_prevent_timeout_or_cancellation() {
        let dir = std::env::temp_dir().join(format!("agent-group-pipes-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let spec = CommandSpec {
            program: PathBuf::from("powershell.exe"),
            args: [
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Start-Sleep -Seconds 10",
            ]
            .map(OsString::from)
            .to_vec(),
            cwd: dir.clone(),
            stdin_data: Some("a".repeat(1024 * 1024)),
        };
        let result = tokio::time::timeout(
            Duration::from_secs(5),
            run(&spec, Duration::from_millis(400), &dir.join("timeout.log")),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(result.timed_out);

        let cancel = Arc::new(AtomicBool::new(false));
        let signal = async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            cancel.store(true, Ordering::Relaxed);
        };
        let path = dir.join("cancel.log");
        let (result, _) = tokio::join!(
            tokio::time::timeout(
                Duration::from_secs(5),
                run_with_cancel(&spec, Duration::from_secs(20), &path, Some(cancel.clone()))
            ),
            signal
        );
        assert!(result.unwrap().unwrap().cancelled);
    }
}

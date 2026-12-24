//! 子进程执行：无黑窗、可超时、可整棵进程树终止、限长日志落盘。

use std::ffi::OsString;
use std::io::Write;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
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

/// Windows：把进程挂进 Job Object，句柄关闭即整棵树被杀，避免残留孙进程。
#[cfg(windows)]
mod job {
    use std::ffi::c_void;
    use std::ptr;

    use anyhow::{anyhow, Result};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_SET_QUOTA, PROCESS_TERMINATE,
    };

    pub struct Job {
        handle: HANDLE,
    }

    // HANDLE 是内核对象句柄，可跨线程移动使用。
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    impl Job {
        pub fn new() -> Result<Self> {
            unsafe {
                let handle = CreateJobObjectW(ptr::null(), ptr::null());
                if handle.is_null() {
                    return Err(anyhow!(
                        "CreateJobObject 失败：{}",
                        std::io::Error::last_os_error()
                    ));
                }
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let ok = SetInformationJobObject(
                    handle,
                    JobObjectExtendedLimitInformation,
                    &info as *const _ as *const c_void,
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                if ok == 0 {
                    return Err(anyhow!(
                        "SetInformationJobObject 失败：{}",
                        std::io::Error::last_os_error()
                    ));
                }
                Ok(Self { handle })
            }
        }

        pub fn assign(&self, pid: u32) -> Result<()> {
            unsafe {
                let process = OpenProcess(
                    PROCESS_SET_QUOTA | PROCESS_TERMINATE | PROCESS_QUERY_INFORMATION,
                    0,
                    pid,
                );
                if process.is_null() {
                    return Err(anyhow!(
                        "OpenProcess({pid}) 失败：{}",
                        std::io::Error::last_os_error()
                    ));
                }
                let ok = AssignProcessToJobObject(self.handle, process);
                let err = std::io::Error::last_os_error();
                CloseHandle(process);
                if ok == 0 {
                    return Err(anyhow!("AssignProcessToJobObject 失败：{err}"));
                }
                Ok(())
            }
        }

        pub fn kill_all(&self) {
            unsafe {
                TerminateJobObject(self.handle, 1);
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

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

pub async fn run(spec: &CommandSpec, timeout: Duration, log_path: &Path) -> Result<RunOutput> {
    run_with_cancel(spec, timeout, log_path, None).await
}

/// `cancel` 被置位时立刻终止整棵进程树，结果里 `cancelled = true`。
pub async fn run_with_cancel(
    spec: &CommandSpec,
    timeout: Duration,
    log_path: &Path,
    cancel: Option<Arc<AtomicBool>>,
) -> Result<RunOutput> {
    let started = Instant::now();
    let mut job = job::Job::new().ok();

    let mut cmd = build_command(spec);

    let mut log = crate::run_log::RunLog::create(log_path)
        .with_context(|| format!("无法创建日志文件 {}", log_path.display()))?;
    writeln!(log, "$ {} {:?}", spec.program.display(), spec.args)?;
    writeln!(log, "cwd: {}", spec.cwd.display())?;
    writeln!(log, "---")?;

    let log_out = log.clone();
    let log_err = log.clone();
    let mut child = cmd.kill_on_drop(true).spawn().with_context(|| {
        format!("无法启动 {}（检查 CLI 是否已安装）", spec.program.display())
    })?;

    if let (Some(handle), Some(pid)) = (&job, child.id()) {
        if let Err(e) = handle.assign(pid) {
            writeln!(log, "[warn] 挂入 Job Object 失败：{e}")?;
            job = None;
        }
    }

    let out_pipe = child.stdout.take().context("stdout 不可用")?;
    let err_pipe = child.stderr.take().context("stderr 不可用")?;
    let stdin = child.stdin.take();
    let mut stdout = String::new();
    let mut stderr = String::new();
    let feed = async move {
        if let (Some(mut stdin), Some(data)) = (stdin, &spec.stdin_data) {
            stdin.write_all(data.as_bytes()).await?;
            stdin.shutdown().await?;
        }
        Ok::<_, std::io::Error>(())
    };
    let wait_for_cancel = async {
        let Some(cancel) = cancel else {
            return std::future::pending::<()>().await;
        };
        while !cancel.load(Ordering::Relaxed) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    enum Completion {
        Cancelled,
        TimedOut,
        Exited(std::io::Result<std::process::ExitStatus>, std::io::Result<()>),
    }
    let outcome = tokio::select! {
        biased;
        _ = wait_for_cancel => Completion::Cancelled,
        _ = tokio::time::sleep(timeout.saturating_sub(started.elapsed())) => Completion::TimedOut,
        (status, input, (), ()) = async {
            tokio::join!(
                child.wait(),
                feed,
                collect(out_pipe, "[out] ", log_out, &mut stdout),
                collect(err_pipe, "[err] ", log_err, &mut stderr),
            )
        } => Completion::Exited(status, input),
    };
    let cancelled = matches!(&outcome, Completion::Cancelled);
    let timed_out = matches!(&outcome, Completion::TimedOut);
    let exit = if let Completion::Exited(status, input) = outcome {
        if let Err(e) = input {
            writeln!(log, "[warn] 写入 stdin 失败：{e}")?;
        }
        status?.code()
    } else {
        if let Some(job) = &job {
            job.kill_all();
        } else if let Some(pid) = child.id() {
            let _ = tokio::time::timeout(
                Duration::from_secs(2),
                tokio::task::spawn_blocking(move || kill_tree(pid)),
            ).await;
        }
        let _ = child.start_kill();
        let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
        None
    };

    if cancelled {
        writeln!(log, "---")?;
        writeln!(log, "[warn] 已被用户终止，进程树已清理")?;
    } else if timed_out {
        writeln!(log, "---")?;
        writeln!(log, "[warn] 超时 {:?}，已终止进程树", timeout)?;
    } else {
        writeln!(log, "---")?;
        writeln!(log, "exit: {exit:?}")?;
    }

    Ok(RunOutput {
        exit,
        stdout,
        stderr,
        timed_out,
        cancelled,
        log_path: log_path.to_path_buf(),
        duration: started.elapsed(),
    })
}

/// npm 全局安装的 CLI 在 Windows 上是 .cmd 包装脚本，CreateProcess 不能直接执行，
/// 必须经 `cmd.exe /D /S /C ""prog" "arg"..."`。因此这些适配器一律用 stdin 传 prompt。
pub(crate) fn build_command(spec: &CommandSpec) -> Command {
    let is_shim = matches!(ext_lower(&spec.program).as_str(), "cmd" | "bat");

    let mut cmd = if is_shim {
        let mut c = Command::new("cmd.exe");
        c.arg("/D").arg("/S").arg("/C");
        #[cfg(windows)]
        c.raw_arg(command_line(spec));
        c
    } else {
        let mut c = Command::new(&spec.program);
        c.args(&spec.args);
        c
    };

    cmd.current_dir(&spec.cwd)
        .stdin(if spec.stdin_data.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("NO_COLOR", "1")
        .env("TERM", "dumb")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("CI", "1");

    for (k, v) in proxy_vars() {
        cmd.env(k, v);
    }

    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW

    cmd
}

pub(crate) fn open_terminal(spec: &CommandSpec, secret: Option<&(&str, String)>) -> Result<()> {
    #[cfg(not(windows))]
    {
        let _ = (spec, secret);
        anyhow::bail!("当前平台暂不支持从群聊打开原生终端");
    }
    #[cfg(windows)]
    {
        let mut cmd = build_command(spec);
        cmd.creation_flags(0x0000_0010) // CREATE_NEW_CONSOLE
            .stdin(Stdio::inherit()).stdout(Stdio::inherit()).stderr(Stdio::inherit())
            .env_remove("NO_COLOR").env_remove("TERM").env_remove("CI");
        if let Some((name, value)) = secret {
            cmd.env(name, value);
        }
        let mut child = cmd.spawn().context("无法打开官方终端")?;
        tauri::async_runtime::spawn(async move { let _ = child.wait().await; });
        Ok(())
    }
}

pub(crate) struct ManagedChild {
    pub child: tokio::process::Child,
    _job: job::Job,
}

pub(crate) fn console_command(spec: &CommandSpec) -> Command {
    let mut command = build_command(spec);
    #[cfg(windows)]
    command.creation_flags(0x0000_0010); // CREATE_NEW_CONSOLE
    command.stdin(Stdio::inherit()).stdout(Stdio::inherit()).stderr(Stdio::inherit())
        .env_remove("NO_COLOR").env_remove("TERM").env_remove("CI");
    command
}

pub(crate) fn open_console(pid: u32) -> Result<()> {
    let mut command = Command::new(std::env::current_exe()?);
    command.arg("--native-focus").arg(pid.to_string());
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = command.spawn().context("无法切换到原生终端")?;
    tauri::async_runtime::spawn(async move { let _ = child.wait().await; });
    Ok(())
}

#[cfg(windows)]
pub(crate) fn focus_console(pid: u32) -> bool {
    use windows_sys::Win32::System::Console::{AttachConsole, FreeConsole, GetConsoleWindow};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SetForegroundWindow, ShowWindow, SW_RESTORE};
    unsafe {
        if AttachConsole(pid) == 0 {
            return false;
        }
        let window = GetConsoleWindow();
        let focused = if window.is_null() { false } else {
            ShowWindow(window, SW_RESTORE);
            SetForegroundWindow(window) != 0
        };
        FreeConsole();
        focused
    }
}

#[cfg(not(windows))]
pub(crate) fn focus_console(_pid: u32) -> bool { false }

pub(crate) fn spawn_managed(mut command: Command) -> Result<ManagedChild> {
    let job = job::Job::new()?;
    let child = command.kill_on_drop(true).spawn()?;
    let pid = child.id().context("原生客户端进程未启动")?;
    job.assign(pid)?;
    Ok(ManagedChild { child, _job: job })
}

#[cfg(windows)]
fn command_line(spec: &CommandSpec) -> String {
    let mut parts = vec![quote_token(&spec.program.to_string_lossy())];
    for arg in &spec.args {
        parts.push(quote_token(&arg.to_string_lossy()));
    }
    // /S 会剥掉最外层的一对引号
    format!("\"{}\"", parts.join(" "))
}

#[cfg(windows)]
fn quote_token(s: &str) -> String {
    if s.is_empty() {
        return "\"\"".to_string();
    }
    let needs = s
        .chars()
        .any(|c| c.is_whitespace() || matches!(c, '"' | '&' | '|' | '<' | '>' | '^' | '(' | ')'));
    if needs {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

async fn collect<R: AsyncRead + Unpin>(stream: R, prefix: &'static str, mut log: crate::run_log::RunLog, buf: &mut String) {
    let mut reader = BufReader::new(stream).lines();
    while let Ok(Some(line)) = reader.next_line().await {
        let _ = writeln!(log, "{prefix}{line}");
        buf.push_str(&line);
        buf.push('\n');
    }
}

#[cfg(test)]
#[tokio::test]
async fn bounded_log_does_not_truncate_agent_output() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("run.log");
    let log = crate::run_log::RunLog::create(&path).unwrap();
    let text = format!("{}\nfinal response\n", "任务".repeat(900_000));
    let mut output = String::new();
    collect(text.as_bytes(), "[out] ", log, &mut output).await;
    assert_eq!(output, text);
    let saved = std::fs::read_to_string(path).unwrap();
    assert!(saved.len() <= 4 * 1024 * 1024);
    assert!(saved.ends_with("[out] final response\n"));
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
            args: ["-NoProfile", "-NonInteractive", "-Command", "Start-Sleep -Seconds 10"].map(OsString::from).to_vec(),
            cwd: dir.clone(),
            stdin_data: Some("a".repeat(1024 * 1024)),
        };
        let result = tokio::time::timeout(Duration::from_secs(5),
            run(&spec, Duration::from_millis(400), &dir.join("timeout.log"))).await.unwrap().unwrap();
        assert!(result.timed_out);

        let cancel = Arc::new(AtomicBool::new(false));
        let signal = async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            cancel.store(true, Ordering::Relaxed);
        };
        let path = dir.join("cancel.log");
        let (result, _) = tokio::join!(tokio::time::timeout(Duration::from_secs(5),
            run_with_cancel(&spec, Duration::from_secs(20), &path, Some(cancel.clone()))), signal);
        assert!(result.unwrap().unwrap().cancelled);
    }
}

/// 兜底：npx 之类会派生出孙进程，Job Object 没挂上时用 taskkill 收尾。
#[cfg(windows)]
fn kill_tree(pid: u32) {
    let _ = std::process::Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .status();
}

#[cfg(not(windows))]
fn kill_tree(_pid: u32) {}

/// 用 where.exe 找可执行文件。npm 目录里同名文件有 `.cmd` 和无扩展名两份，
/// 后者是给 bash 用的 sh 包装，CreateProcess 执行不了，所以优先挑 exe/cmd/bat。
pub fn which(exe: &str) -> Option<PathBuf> {
    let out = std::process::Command::new("where.exe")
        .arg(exe)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let candidates: Vec<PathBuf> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(PathBuf::from)
        .collect();
    candidates
        .iter()
        .find(|p| matches!(ext_lower(p).as_str(), "exe" | "cmd" | "bat"))
        .or_else(|| candidates.first())
        .cloned()
}

/// 探测本机 CLI 的 `--version`。仅在命令正常退出后报告版本探测成功。
pub async fn version_of(program: &Path) -> Result<Option<String>> {
    let out = probe_output(program, &["--version"]).await?;
    if !out.status.success() {
        return Err(anyhow!("CLI 无法完成 --version（退出状态：{}）", out.status));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_string))
}

pub async fn check_cli_version(program: &Path) -> Result<()> {
    version_of(program).await.map(|_| ())
}

/// Run a status-only probe without a log and close its process tree on timeout.
pub(crate) async fn status_output(spec: &CommandSpec) -> Result<std::process::Output> {
    let job = job::Job::new()?;
    let child = build_command(spec)
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    job.assign(child.id().context("无法获取检测进程")?)?;
    Ok(tokio::time::timeout(Duration::from_secs(10), child.wait_with_output()).await??)
}

pub(crate) async fn probe_output(program: &Path, args: &[&str]) -> Result<std::process::Output> {
    let spec = CommandSpec {
        program: program.to_path_buf(),
        args: args.iter().map(OsString::from).collect(),
        cwd: std::env::current_dir()?,
        stdin_data: None,
    };
    let child = build_command(&spec)
        .kill_on_drop(true)
        .spawn()
        .context("无法启动 CLI")?;
    Ok(tokio::time::timeout(Duration::from_secs(30), child.wait_with_output())
        .await
        .context("CLI 检测超时")??)
}

fn ext_lower(p: &Path) -> String {
    p.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// 有些 CLI 自己发 HTTPS 请求（codex、claude），读不到 Windows 的系统代理设置。
/// 本机开了系统代理时把地址注入环境变量，让子进程也能出去。
fn proxy_vars() -> Vec<(&'static str, String)> {
    static CACHE: std::sync::OnceLock<Vec<(&'static str, String)>> = std::sync::OnceLock::new();
    CACHE
        .get_or_init(|| {
            if std::env::var_os("HTTPS_PROXY").is_some() || std::env::var_os("https_proxy").is_some() {
                return Vec::new();
            }
            let Some(server) = system_proxy_server() else {
                return Vec::new();
            };
            let url = if server.starts_with("http://") || server.starts_with("https://") || server.starts_with("socks") {
                server
            } else {
                format!("http://{server}")
            };
            vec![
                ("HTTPS_PROXY", url.clone()),
                ("HTTP_PROXY", url.clone()),
                ("ALL_PROXY", url),
                ("NO_PROXY", "localhost,127.0.0.1".into()),
            ]
        })
        .clone()
}

#[cfg(windows)]
fn system_proxy_server() -> Option<String> {
    let enabled = reg_query("ProxyEnable")?;
    if !(enabled.contains("0x1") || enabled.trim() == "1") {
        return None;
    }
    let server = reg_query("ProxyServer")?;
    // 形如 "http=127.0.0.1:7890;https=127.0.0.1:7890"，也可能只有 "127.0.0.1:7890"
    if server.contains('=') {
        server
            .split(';')
            .filter_map(|kv| kv.split_once('='))
            .find(|(k, _)| k.eq_ignore_ascii_case("https") || k.eq_ignore_ascii_case("http"))
            .map(|(_, v)| v.trim().to_string())
    } else {
        Some(server.trim().to_string())
    }
}

#[cfg(windows)]
fn reg_query(value: &str) -> Option<String> {
    let out = std::process::Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
            "/v",
            value,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().find(|l| l.contains("REG_SZ") || l.contains("REG_DWORD"))?;
    let marker = if line.contains("REG_SZ") { "REG_SZ" } else { "REG_DWORD" };
    let idx = line.find(marker)? + marker.len();
    Some(line[idx..].trim().to_string())
}

#[cfg(not(windows))]
fn system_proxy_server() -> Option<String> {
    None
}

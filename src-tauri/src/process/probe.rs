use super::*;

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
        return Err(anyhow!(
            "CLI 无法完成 --version（退出状态：{}）",
            out.status
        ));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(text
        .lines()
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
    Ok(
        tokio::time::timeout(Duration::from_secs(30), child.wait_with_output())
            .await
            .context("CLI 检测超时")??,
    )
}

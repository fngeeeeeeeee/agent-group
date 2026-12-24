use super::*;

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
    let mut child = cmd
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("无法启动 {}（检查 CLI 是否已安装）", spec.program.display()))?;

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
        Exited(
            std::io::Result<std::process::ExitStatus>,
            std::io::Result<()>,
        ),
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
            )
            .await;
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

async fn collect<R: AsyncRead + Unpin>(
    stream: R,
    prefix: &'static str,
    mut log: crate::run_log::RunLog,
    buf: &mut String,
) {
    let mut reader = BufReader::new(stream).lines();
    while let Ok(Some(line)) = reader.next_line().await {
        let _ = writeln!(log, "{prefix}{line}");
        buf.push_str(&line);
        buf.push('\n');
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

//! Only fixed labels, numeric counts and built-in advice may leave the machine.
use super::*;
use crate::agent::diagnosis::hint;

pub(crate) fn save_report(path: &Path, text: &str) -> Result<()> {
    ensure!(
        path.extension()
            .is_some_and(|v| v.eq_ignore_ascii_case("txt")),
        "请选择 .txt 文件"
    );
    let mut file = File::create_new(path).context("无法新建报告，请换一个未使用的文件名或目录")?;
    file.write_all(text.as_bytes()).context("写入报告失败")?;
    file.sync_all().context("保存报告失败")
}

fn classify(detail: &str) -> Option<&'static str> {
    if detail.contains("准备独立目录失败") {
        return Some("工作副本 · 检查磁盘空间、目录权限和 Git 工作树状态。");
    }
    hint(detail)
}

fn signal(line: &str) -> Option<&'static str> {
    if let Some(reason) = line
        .strip_prefix("[err] ")
        .or_else(|| line.strip_prefix("[warn] "))
    {
        return hint(reason);
    }
    let raw = line.strip_prefix("[out] ").unwrap_or(line);
    if !raw.starts_with('{') {
        return None;
    }
    let event: Value = serde_json::from_str(raw).ok()?;
    let error = event
        .get("error")
        .or_else(|| event.pointer("/params/error"))
        .or_else(|| event.pointer("/params/turn/error"))
        .or_else(|| event.pointer("/turn/error"));
    if let Some(e) = error.filter(|e| !e.is_null()) {
        return hint(&e.to_string());
    }
    match event["type"].as_str() {
        Some("error" | "turn.failed") => hint(event["message"].as_str()?),
        _ => None,
    }
}

pub(super) fn build(
    db: &Connection,
    gid: &str,
    id: &str,
    attempt: u32,
    ws: Option<&Workspace>,
) -> Result<Value> {
    let (state, detail, log): (String,Option<String>,Option<String>) = db.query_row(
        "SELECT state,detail,log_path FROM attempts WHERE group_id=?1 AND task_id=?2 AND number=?3",
        rusqlite::params![gid,id,attempt], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))
    ).context("未找到这次调用，请刷新任务记录")?;
    let log = ws
        .zip(log.as_deref())
        .and_then(|(ws, path)| read_log(ws, Path::new(path)).ok());
    let mut stats = String::from("日志不可用，可能已清理、未生成或工作目录已切换");
    let mut reason = None;
    if let Some((text, truncated)) = log {
        let mut counts = [0usize; 4];
        for line in text.lines() {
            let index = if line.starts_with("[out] ") {
                0
            } else if line.starts_with("[err] ") {
                1
            } else if line.starts_with("[warn] ") {
                2
            } else {
                3
            };
            counts[index] += 1;
            if let Some(found) = signal(line) {
                reason = Some(found);
            }
        }
        let scope = if truncated {
            "仅末尾 64 KiB"
        } else {
            "完整读取"
        };
        let [out, err, warn, other] = counts;
        stats = format!(
            "{scope} · 输出 {out} 行 · 标准错误 {err} 行 · 警告 {warn} 行 · 其他 {other} 行"
        );
    }
    let (label, advice) = match state.as_str() {
        "failed" => (
            "失败",
            detail
                .as_deref()
                .and_then(classify)
                .or(reason)
                .unwrap_or("原因未确定 · 请在本机核对错误详情和日志，再决定是否手动重试。"),
        ),
        "unconfirmed" => ("待核对", "先核对原会话和产出，避免重复执行。"),
        "cancelled" => ("已停止", "请先确认已产生的文件和未完成的工作。"),
        "succeeded" => ("成功", "本次调用已成功，无需重试。"),
        "running" => ("运行中", "状态可能变化，请在结束后刷新并核对。"),
        _ => ("状态未知", "请刷新并检查本地任务记录。"),
    };
    let version = env!("CARGO_PKG_VERSION");
    let text = format!(
        "agent-group {version} · 任务诊断\n第 {attempt} 次调用 · {label}\n诊断参考 · {advice}\n日志摘要 · {stats}\n仅含固定分类和统计，未附原始日志。"
    );
    Ok(json!({"text":text}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_are_attempt_scoped_and_strip_all_free_text() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let ws = Workspace::new(dir.path());
        ws.ensure_layout("SECRET")?;
        let path = ws.runs_dir().join("SECRET.log");
        let db = Connection::open_in_memory()?;
        db.execute_batch(
            "CREATE TABLE attempts(group_id, task_id, number, state, detail, log_path)",
        )?;
        for (n, state, detail) in [
            (1, "failed", "SECRET user@example.invalid"),
            (2, "succeeded", "SECRET error"),
            (3, "unconfirmed", "SECRET"),
            (4, "failed", "【诊断】模型权限 · SECRET"),
        ] {
            db.execute(
                "INSERT INTO attempts VALUES('PRIVATE','ID',?1,?2,?3,?4)",
                rusqlite::params![n, state, detail, path.to_str()],
            )?;
        }
        fs::write(
            &path,
            format!(
                "{}\n[err] 429 Bearer SECRET\n[out] 401 SECRET\n[warn] SECRET\n",
                "x".repeat(70000)
            ),
        )?;
        let read = |n| {
            build(&db, "PRIVATE", "ID", n, Some(&ws)).unwrap()["text"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        let report = read(1);
        assert!(report.contains("额度或限流") && report.contains("64 KiB"));
        assert!(report.contains("标准错误 1 行") && report.contains("警告 1 行"));
        for word in [
            "SECRET",
            "PRIVATE",
            "ID",
            "Bearer",
            "@",
            "429",
            "401",
            dir.path().to_str().unwrap(),
        ] {
            assert!(!report.contains(word));
        }
        assert!(read(2).contains("成功") && !read(2).contains("限流"));
        assert!(read(3).contains("待核对"));
        assert!(build(&db, "other", "ID", 1, Some(&ws)).is_err());
        assert!(build(&db, "PRIVATE", "ID", 5, Some(&ws)).is_err());
        fs::remove_file(path)?;
        assert!(
            read(4).contains("日志不可用")
                && read(4).contains("模型权限")
                && !read(4).contains("SECRET")
        );
        let file = dir.path().join("report.txt");
        save_report(&file, &report)?;
        assert!(save_report(&file, "replace").is_err());
        assert_eq!(fs::read_to_string(&file)?, report);
        assert!(save_report(&file.with_extension("cmd"), &report).is_err());
        Ok(())
    }

    #[test]
    fn structured_errors_are_classified_without_using_normal_replies() {
        assert!(
            signal(r#"[out] {"type":"error","message":"401 token expired SECRET"}"#)
                .unwrap()
                .starts_with("账号登录")
        );
        assert!(
            signal(r#"{"params":{"turn":{"error":{"message":"TLS failure"}}}}"#)
                .unwrap()
                .starts_with("网络")
        );
        assert!(signal(r#"[out] {"type":"item.completed","text":"quota"}"#).is_none());
        assert!(signal("cwd: C:/401").is_none());
    }
}

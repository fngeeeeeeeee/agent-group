//! 前端能调用的命令。Phase 1 只有配置读写、CLI 自检和单次试跑。

use std::path::PathBuf;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, State};

use crate::agent::{self, AgentRequest};
use crate::board::{self, TaskBoard};
use crate::config::{self, AgentKind, Config};
use crate::history::{self, HistoryView};
use crate::orchestrator::{self, ChatRetry, ChatStart, Sessions};
use crate::process;
use crate::workspace::Workspace;

#[derive(Debug, Clone, Serialize)]
pub struct CliStatus {
    pub kind: AgentKind,
    pub label: String,
    /// 探测到的可执行文件；未找到时为空
    pub program: Option<String>,
    pub version: Option<String>,
    pub ok: bool,
    pub detail: String,
    pub account: Option<String>,
}

const ALL_KINDS: [AgentKind; 4] = [AgentKind::Claude, AgentKind::Codex, AgentKind::Agy, AgentKind::Dsh];

/// 并发探测本机四个 CLI，Windows 上的 Codex 和 DeepSeek 可逐项回退。
#[tauri::command]
pub async fn detect_clis() -> Vec<CliStatus> {
    static DETECTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = DETECTING.lock().await;
    let hints = tokio::sync::OnceCell::new();
    let [claude, codex, agy, dsh] = ALL_KINDS;
    let (a, b, c, d) = tokio::join!(
        detect_one(claude, &hints), detect_one(codex, &hints),
        detect_one(agy, &hints), detect_one(dsh, &hints)
    );
    vec![a, b, c, d]
}

async fn detect_one(kind: AgentKind, _hints: &tokio::sync::OnceCell<String>) -> CliStatus {
    let (program, result) = match kind {
        #[cfg(windows)]
        AgentKind::Codex | AgentKind::Dsh => agent::detect_automatic(kind, _hints).await,
        _ => {
            let program = agent::find_cli(kind);
            let result = match &program {
                Some(path) => process::version_of(path).await.map_err(|e| format!("版本检查失败：{e:#}")),
                None => Err(agent::missing_cli(kind)),
            };
            (program, result)
        }
    };
    let (version, detail, ok) = match result {
        Ok(Some(version)) => (Some(version.clone()), version, true),
        Ok(None) => (None, "版本检查通过，CLI 未输出版本号".into(), true),
        Err(error) => (None, error, false),
    };
    let account = match &program {
        Some(path) if ok => agent::readiness::describe(kind, path).await,
        _ => None,
    };
    CliStatus {
        account, kind, label: kind.label().to_string(),
        program: program.map(|p| p.display().to_string()), version, ok, detail,
    }
}

#[tauri::command]
pub async fn agent_capabilities(kind: AgentKind, path: Option<String>, model: Option<String>, verify: bool) -> Result<String, String> {
    agent::readiness::capabilities(kind, path.as_deref(), model, verify).await
}

#[derive(Serialize)]
pub struct CheckedCli {
    path: String,
    account: Option<String>,
}

#[tauri::command]
pub async fn check_cli_path(path: String, kind: AgentKind) -> Result<CheckedCli, String> {
    let path = PathBuf::from(path);
    #[cfg(windows)]
    let path = agent::selected_cli(kind, &path)?;
    #[cfg(not(windows))]
    if !path.is_absolute() || !path.is_file() {
        return Err("请选择一个存在的 CLI 可执行文件".into());
    }
    let resolved = path.to_str().ok_or("无法读取 CLI 路径")?.to_owned();
    process::check_cli_version(&path)
        .await
        .map_err(|e| format!("CLI 版本检查失败（{resolved}）：{e:#}"))?;
    Ok(CheckedCli {
        path: resolved,
        account: agent::readiness::describe(kind, &path).await,
    })
}

#[tauri::command]
pub fn load_config() -> Result<Config, String> {
    config::load().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_config(cfg: Config) -> Result<(), String> {
    cfg.validate().map_err(|e| e.to_string())?;
    config::save(&cfg).map_err(|e| e.to_string())
}

/// 右键菜单用：用系统文件管理器打开这个群的工作文件夹
#[tauri::command]
pub fn open_workspace(path: String) -> Result<(), String> {
    let dir = PathBuf::from(&path);
    if !dir.is_dir() {
        return Err(format!("文件夹不存在：{path}"));
    }

    #[cfg(target_os = "windows")]
    let program = "explorer";
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(all(unix, not(target_os = "macos")))]
    let program = "xdg-open";

    std::process::Command::new(program)
        .arg(&dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打不开文件夹：{e}"))
}

/// 切群或启动时把磁盘上的任务板读回来；没有文件就给空板。
#[tauri::command]
pub fn read_board(workspace: String, group_id: Option<String>) -> Result<TaskBoard, String> {
    let ws = match group_id {
        Some(id) => Workspace::for_group(workspace, &id).map_err(|e| e.to_string())?,
        None => Workspace::new(workspace),
    };
    Ok(ws.read_taskboard().map_err(|e| e.to_string())?
        .map(|md| board::parse(&md)).unwrap_or_default())
}

/// 读取上次桌面会话和消息。
#[tauri::command]
pub async fn load_group_history(group_id: String, workspace: String) -> Result<HistoryView, String> {
    history::load(&group_id, &workspace).map_err(|e| format!("{e:#}"))
}

/// 启动一次群聊会话，进度通过 `agent-group:event` 推给前端。
#[tauri::command]
pub async fn start_chat(
    app: AppHandle,
    sessions: State<'_, Sessions>,
    job: ChatStart,
) -> Result<(), String> {
    orchestrator::start(app, sessions.inner().clone(), job)
}

#[tauri::command]
pub async fn retry_chat(
    app: AppHandle,
    sessions: State<'_, Sessions>,
    request: ChatRetry,
) -> Result<(), String> {
    orchestrator::retry(app, sessions.inner().clone(), request)
}

#[tauri::command]
pub fn resume_batch(
    app: AppHandle,
    sessions: State<'_, Sessions>,
    request: ChatRetry,
    task_id: String,
) -> Result<(), String> {
    orchestrator::resume_batch(app, sessions.inner().clone(), request, task_id)
}

#[tauri::command]
pub async fn task_center(app: AppHandle, sessions: State<'_, Sessions>, group_id: String, action: orchestrator::management::Action) -> Result<serde_json::Value, String> {
    let sessions = sessions.inner().clone();
    tokio::task::spawn_blocking(move || {
        use orchestrator::management::Action;
        use tauri_plugin_dialog::DialogExt;
        let preview = match &action {
            Action::Report { preview, .. } => preview.clone(),
            _ => None,
        };
        let result = orchestrator::management::execute(&sessions, &group_id, action)
            .map_err(|e| format!("{e:#}"))?;
        let Some(preview) = preview else { return Ok(result) };
        let report = result["text"].as_str().ok_or("无法生成诊断报告")?;
        if report != preview {
            return Err("调用状态或日志已变化，请刷新报告并重新核对".to_string());
        }
        let Some(file) = app.dialog().file().add_filter("文本文件", &["txt"])
            .set_file_name("agent-group-report.txt").blocking_save_file() else {
            return Ok(serde_json::json!({"saved":false}));
        };
        let path = file.into_path().map_err(|_| "请选择本地文件")?;
        orchestrator::management::save_report(&path, report).map_err(|e| e.to_string())?;
        Ok(serde_json::json!({"saved":true}))
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn retry_parallel_task(sessions: State<'_, Sessions>, group_id: String, task_id: String) -> Result<(), String> {
    sessions.retry_parallel(&group_id, &task_id)
}

#[tauri::command]
pub fn pause_chat(sessions: State<'_, Sessions>, group_id: String) -> Result<(), String> {
    sessions.pause(&group_id)
}

#[tauri::command]
pub fn resume_chat(sessions: State<'_, Sessions>, group_id: String) -> Result<(), String> {
    sessions.resume(&group_id)
}

#[tauri::command]
pub fn open_native_chat(sessions: State<'_, Sessions>, group_id: String, session_id: String, takeover: bool) -> Result<(), String> {
    sessions.open_native(&group_id, &session_id, takeover)
}

#[tauri::command]
pub fn handback_native_chat(sessions: State<'_, Sessions>, group_id: String, session_id: String, turn_id: String) -> Result<(), String> {
    sessions.handback_native(&group_id, &session_id, &turn_id)
}

#[tauri::command]
pub async fn recover_native_chat(app: AppHandle, sessions: State<'_, Sessions>, request: ChatRetry, session_id: String, turn_id: String) -> Result<(), String> {
    orchestrator::recover_native(app, sessions.inner().clone(), request, &session_id, &turn_id)
}

#[tauri::command]
pub fn end_native_failure(group_id: String) -> Result<(), String> {
    history::Recorder::end_native_failure(&group_id).map_err(|error| format!("{error:#}"))
}

#[tauri::command]
pub fn stop_chat(sessions: State<'_, Sessions>, group_id: String) -> Result<(), String> {
    sessions.stop(&group_id);
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct RunOnceResult {    pub text: String,
    pub log: String,
    pub exit: Option<i32>,
    pub timed_out: bool,
    pub secs: f64,
}

/// Phase 1 的自检入口：让单个 CLI 在工作区跑一句任务，返回它的最终答复。
#[tauri::command]
pub async fn run_once(
    kind: AgentKind,
    prompt: String,
    cwd: String,
    bypass: bool,
    model: Option<String>,
    timeout_secs: Option<u64>,
) -> Result<RunOnceResult, String> {
    let root = PathBuf::from(&cwd);
    if !root.is_dir() {
        return Err(format!("工作文件夹不存在：{cwd}"));
    }

    let adapter = agent::resolve_adapter(kind, None).map_err(|e| e.to_string())?;

    let ws = Workspace::new(root.clone());
    std::fs::create_dir_all(ws.runs_dir())
        .map_err(|e| format!("无法创建 {}：{e}", ws.runs_dir().display()))?;
    let log = ws.new_run_log(&format!("try-{}", kind.exe_name()));

    let timeout = Duration::from_secs(timeout_secs.unwrap_or(300));
    let req = AgentRequest {
        prompt,
        system: None,
        cwd: root,
        model,
        timeout,
        bypass,
    };

    let spec = adapter.build(&req).map_err(|e| e.to_string())?;
    let out = process::run(&spec, timeout, &log)
        .await
        .map_err(|e| format!("{e}\n\n日志：{}", log.display()))?;

    let text = adapter
        .extract_final(&out)
        .map_err(|e| format!("{e}\n\n日志：{}", log.display()))?;

    Ok(RunOnceResult {
        text,
        log: log.display().to_string(),
        exit: out.exit,
        timed_out: out.timed_out,
        secs: out.duration.as_secs_f64(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_board_parses_file_and_falls_back_to_empty() {
        let dir = std::env::temp_dir().join(format!("ag-readboard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".group")).unwrap();
        std::fs::write(
            dir.join(".group").join("任务板.md"),
            "# 任务板\n\n## 目标\n做点事\n\n## 进行中\n- 写代码\n",
        )
        .unwrap();

        let b = read_board(dir.display().to_string(), None).unwrap();
        assert_eq!(b.goal, "做点事");
        assert_eq!(b.doing, vec!["写代码"]);

        let empty = read_board("Z:/definitely/not/here".into(), None).unwrap();
        assert_eq!(empty, TaskBoard::default());
    }
}

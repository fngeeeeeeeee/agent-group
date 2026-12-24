//! Local CLI discovery, explicit path selection and opt-in model verification.
use crate::{agent, config::AgentKind, process};
use serde::Serialize;
use std::path::PathBuf;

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

const ALL_KINDS: [AgentKind; 4] = [
    AgentKind::Claude,
    AgentKind::Codex,
    AgentKind::Agy,
    AgentKind::Dsh,
];

/// 并发探测本机四个 CLI，Windows 上的 Codex 和 DeepSeek 可逐项回退。
pub(crate) async fn detect_clis() -> Vec<CliStatus> {
    static DETECTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = DETECTING.lock().await;
    let hints = tokio::sync::OnceCell::new();
    let [claude, codex, agy, dsh] = ALL_KINDS;
    let (a, b, c, d) = tokio::join!(
        detect_one(claude, &hints),
        detect_one(codex, &hints),
        detect_one(agy, &hints),
        detect_one(dsh, &hints)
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
                Some(path) => process::version_of(path)
                    .await
                    .map_err(|e| format!("版本检查失败：{e:#}")),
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
        account,
        kind,
        label: kind.label().to_string(),
        program: program.map(|p| p.display().to_string()),
        version,
        ok,
        detail,
    }
}

pub(crate) async fn agent_capabilities(
    kind: AgentKind,
    path: Option<String>,
    model: Option<String>,
    verify: bool,
) -> Result<String, String> {
    agent::readiness::capabilities(kind, path.as_deref(), model, verify).await
}

#[derive(Serialize)]
pub struct CheckedCli {
    path: String,
    account: Option<String>,
}

pub(crate) async fn check_cli_path(path: String, kind: AgentKind) -> Result<CheckedCli, String> {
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

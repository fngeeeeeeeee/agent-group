//! 四个 CLI 的适配层。差异只在本目录内，上层只认 `AgentAdapter`。

pub mod agy;
pub mod claude;
pub mod codex;
pub mod dsh;
pub(crate) mod readiness;
pub(crate) mod diagnosis;
#[cfg(windows)]
mod discovery;

use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;

use crate::config::AgentKind;
use crate::process::{CommandSpec, RunOutput};

pub struct AgentRequest {
    pub prompt: String,
    /// 追加的系统提示（群规），CLI 不支持时拼进 prompt
    pub system: Option<String>,
    pub cwd: PathBuf,
    pub model: Option<String>,
    pub timeout: Duration,
    /// 用户显式允许放开 CLI 自身权限
    pub bypass: bool,
}

pub trait AgentAdapter: Send + Sync {
    fn kind(&self) -> AgentKind;
    fn build(&self, req: &AgentRequest) -> Result<CommandSpec>;
    /// 从原始输出里取出"最终答复"，用于 @ 解析和界面展示。
    fn extract_final(&self, out: &RunOutput) -> Result<String>;
}

pub fn adapter_for(kind: AgentKind, program: PathBuf) -> Box<dyn AgentAdapter> {
    match kind {
        AgentKind::Claude => Box::new(claude::Claude { program }),
        AgentKind::Codex => Box::new(codex::Codex { program }),
        AgentKind::Agy => Box::new(agy::Agy { program }),
        AgentKind::Dsh => Box::new(dsh::Dsh { program }),
    }
}

/// 按配置找一个可用的适配器；用户手工填了路径就优先用。
pub fn resolve_adapter(kind: AgentKind, override_path: Option<&str>) -> Result<Box<dyn AgentAdapter>> {
    if let Some(raw) = override_path.map(str::trim).filter(|s| !s.is_empty()) {
        let path = PathBuf::from(raw);
        if !path.is_file() {
            return Err(anyhow::anyhow!("指定的 CLI 文件不存在：{}", path.display()));
        }
        return Ok(adapter_for(kind, path));
    }

    find_cli(kind)
        .map(|p| adapter_for(kind, p))
        .ok_or_else(|| anyhow::anyhow!("{}", missing_cli(kind)))
}

pub(crate) fn find_cli(kind: AgentKind) -> Option<PathBuf> {
    #[cfg(windows)]
    if matches!(kind, AgentKind::Codex | AgentKind::Dsh) {
        return discovery::locate(kind);
    }
    crate::process::which(kind.exe_name())
}

#[cfg(windows)]
fn desktop_dsh() -> Option<PathBuf> {
    use winreg::{RegKey, enums::*};

    // The Windows installer records custom install locations even without PATH registration.
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let root = RegKey::predef(hive);
        for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
            let Ok(apps) = root.open_subkey_with_flags(
                r"Software\Microsoft\Windows\CurrentVersion\Uninstall", KEY_READ | view,
            ) else { continue };
            for name in apps.enum_keys().flatten() {
                let Ok(app) = apps.open_subkey(name) else { continue };
                if !app.get_value::<String, _>("DisplayName").is_ok_and(|n| n.eq_ignore_ascii_case("DeepSeek Harness")) {
                    continue;
                }
                let Some(dir) = app.get_value::<String, _>("InstallLocation").ok()
                    .map(|s| PathBuf::from(s.trim().trim_matches('"')))
                    .filter(|p| p.is_absolute() && p.is_dir())
                    .or_else(|| {
                        let icon: String = app.get_value("DisplayIcon").ok()?;
                        let icon = icon.trim().trim_end_matches(",0").trim_matches('"');
                        PathBuf::from(icon).parent().map(|p| p.to_owned())
                    }) else { continue };
                let cli = dir.join("resources/runtime/cli/bin/dsh.cmd");
                if dir.is_absolute() && dir.join("DeepSeek Harness.exe").is_file() && cli.is_file() {
                    return Some(cli);
                }
            }
        }
    }
    None
}

pub(crate) fn missing_cli(kind: AgentKind) -> String {
    if kind == AgentKind::Codex {
        return "请安装 Codex CLI 并用 ChatGPT 登录，或手动选择 codex.exe / codex.cmd。".into();
    }
    if kind == AgentKind::Dsh {
        return "找不到本机 dsh。请在 DeepSeek Harness 的应用菜单中启用「管理 dsh 命令」，或在群成员中手动选择 dsh 路径。".into();
    }
    format!("找不到 {}，请确认已安装并在 PATH 里", kind.label())
}

/// 共享：CLI 完全不支持系统提示时，把群规拼到最前面。
pub fn merge_system(req: &AgentRequest) -> String {
    match &req.system {
        Some(s) => format!("{s}\n\n{}", req.prompt),
        None => req.prompt.clone(),
    }
}

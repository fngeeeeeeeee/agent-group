use super::{AgentKind, AgentRequest, resolve_adapter};
use crate::process;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

fn login_state(ok: bool, text: &str) -> &'static str {
    let text = text.to_ascii_lowercase();
    if !ok && text.contains("not logged in") {
        "未登录。请运行 codex login 并选择 ChatGPT 登录"
    } else if ok && text.contains("logged in using chatgpt") {
        "已使用 ChatGPT 登录，模型权限待首次调用确认"
    } else if ok && text.contains("api key") {
        "当前使用 API Key。使用账号前请切换到 ChatGPT 登录"
    } else {
        "登录状态未知。请运行 codex login status 核对"
    }
}

fn plugin_configured(home: &Path) -> bool {
    std::fs::read_to_string(home.join("profiles/desktop/cordis.patch.yml")).is_ok_and(|data| {
        data.lines()
            .any(|line| line.trim() == "- id: agent-group-desktop")
    })
}

pub(crate) async fn describe(kind: AgentKind, path: &Path) -> Option<String> {
    match kind {
        AgentKind::Codex => {
            let state = match process::probe_output(path, &["login", "status"]).await {
                Ok(out) => login_state(
                    out.status.success(),
                    &format!(
                        "{}\n{}",
                        String::from_utf8_lossy(&out.stdout),
                        String::from_utf8_lossy(&out.stderr)
                    ),
                ),
                Err(_) => login_state(false, ""),
            };
            Some(state.into())
        }
        AgentKind::Dsh => {
            let home = std::env::var_os("DSH_HOME")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("USERPROFILE").map(|v| PathBuf::from(v).join(".dsh")));
            let plugin = if home.is_some_and(|p| p.is_absolute() && plugin_configured(&p)) {
                "已发现桌面插件配置，未验证连接"
            } else {
                "未发现桌面插件配置，普通群聊无需插件"
            };
            let status = match super::dsh::stored_login(path).await {
                Some(true) => "已识别 Harness 本地登录，模型权限待验证",
                Some(false) => "当前 dsh 环境未登录，请核对 Harness 安装位置和用户目录",
                None => "Harness 登录状态未知，可直接发消息或手动验证",
            };
            Some(format!("{status}。{plugin}"))
        }
        _ => None,
    }
}

pub(crate) async fn capabilities(
    kind: AgentKind,
    path: Option<&str>,
    model: Option<String>,
    verify: bool,
) -> Result<String, String> {
    if !matches!(kind, AgentKind::Codex | AgentKind::Dsh) {
        return Err("仅支持 Codex 和 DeepSeek".into());
    }
    let path = match path {
        Some(p) if Path::new(p).is_absolute() && Path::new(p).is_file() => PathBuf::from(p),
        Some(_) => return Err("所选 CLI 路径不可用，请重新选择".into()),
        None => super::find_cli(kind).ok_or_else(|| super::missing_cli(kind))?,
    };
    process::version_of(&path)
        .await
        .map_err(|_| "CLI 版本检测失败，请核对路径")?;
    let account = describe(kind, &path).await.unwrap_or_default();
    let model = model.filter(|s| !s.trim().is_empty());
    if model
        .as_ref()
        .is_some_and(|s| s.starts_with('-') || s.chars().any(char::is_control))
    {
        return Err("无效的模型名称".into());
    }
    if kind == AgentKind::Dsh && model.as_deref().is_some_and(|m| m != "deepseek-flash") {
        return Err(
            "模型权限 · DeepSeek 账号路由仅支持 deepseek-flash，请清除其他模型覆盖。".into(),
        );
    }
    let label = model
        .as_deref()
        .unwrap_or(if kind == AgentKind::Dsh {
            "deepseek-flash"
        } else {
            "Codex 默认模型"
        })
        .to_owned();
    if verify {
        if kind == AgentKind::Codex && !account.starts_with("已使用 ChatGPT") {
            return Err(account);
        }
        probe(kind, path.to_str(), model).await?;
        return Ok(format!(
            "账号调用成功 · {label} 已收到测试回复，仅代表本次调用。"
        ));
    }
    let native = if kind == AgentKind::Dsh {
        crate::native::dsh::capability().await
    } else {
        let ok = process::probe_output(&path, &["app-server", "--help"])
            .await
            .is_ok_and(|o| {
                let help = String::from_utf8_lossy(&o.stdout);
                o.status.success()
                    && ["--listen", "--ws-auth", "--ws-token-file"]
                        .iter()
                        .all(|s| help.contains(s))
            });
        if ok {
            "已检测到 Codex 原生服务参数，接管待实测"
        } else {
            "未确认 Codex 原生服务支持，请检查 CLI 版本"
        }
    };
    Ok(format!(
        "CLI 版本检测通过 · {account} · {native} · {label} 权限待手动验证"
    ))
}

#[cfg(test)]
pub(crate) async fn verify_dsh(path: Option<&str>) -> Result<(), String> {
    probe(AgentKind::Dsh, path, None).await
}

// Called only on explicit user action. Never expose CLI output, account data or logs.
async fn probe(kind: AgentKind, path: Option<&str>, model: Option<String>) -> Result<(), String> {
    let adapter = resolve_adapter(kind, path).map_err(|e| e.to_string())?;
    let tmp = tempfile::tempdir().map_err(|_| "无法创建临时测试目录")?;
    let timeout = Duration::from_secs(60);
    let req = AgentRequest {
        cwd: tmp.path().to_owned(),
        model,
        bypass: false,
        timeout,
        prompt: "不要使用工具，不读写文件。只回复 AG_ACCOUNT_OK".into(),
        system: None,
    };
    let mut cmd = adapter
        .build(&req)
        .map_err(|_| "无法准备账号检测，请检查临时目录")?;
    if kind == AgentKind::Codex {
        cmd.args.insert(1, "--ephemeral".into());
        if let Some(arg) = cmd.args.iter_mut().find(|s| **s == "workspace-write") {
            *arg = "read-only".into();
        }
    }
    let out = process::run(&cmd, timeout, &tmp.path().join("probe.log"))
        .await
        .map_err(|_| "无法启动 CLI，请检查 CLI 路径")?;
    if out.timed_out {
        return Err("验证超时，请检查网络后重试".into());
    }
    if out.exit == Some(0)
        && adapter
            .extract_final(&out)
            .is_ok_and(|s| s.trim() == "AG_ACCOUNT_OK")
    {
        Ok(())
    } else {
        Err(
            super::diagnosis::hint(&format!("{}\n{}", out.stderr, out.stdout))
                .unwrap_or("验证未通过，请核对登录、模型、网络和 CLI 版本。")
                .into(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn login_hints_do_not_echo_output() {
        assert!(login_state(true, "Logged in using ChatGPT").contains("已使用"));
        assert!(login_state(false, "Not logged in").contains("未登录"));
        assert!(login_state(false, "Logged in using ChatGPT").contains("未知"));
        assert!(!login_state(true, "API key: PRIVATE").contains("PRIVATE"));
    }
    #[test]
    fn plugin_is_optional_and_profile_specific() {
        let root = tempfile::tempdir().unwrap();
        assert!(!plugin_configured(root.path()));
        let dir = root.path().join("profiles/desktop");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("cordis.patch.yml"),
            "- insert:\r\n    - id: agent-group-desktop\r\n",
        )
        .unwrap();
        assert!(plugin_configured(root.path()));
    }
    #[cfg(windows)]
    #[tokio::test]
    async fn codex_probe_requires_account_and_explicit_verification() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("codex.cmd");
        let script = r#"@echo off
if "%1"=="--version" echo codex-cli 1.0
if "%1"=="login" echo Logged in using ChatGPT
if "%1"=="app-server" echo --listen --ws-auth --ws-token-file
if "%1"=="exec" (
  echo once>>"%~dp0calls"
  echo {"type":"item.completed","item":{"type":"agent_message","text":"AG_ACCOUNT_OK"}}
)
exit /b 0"#
            .replace('\n', "\r\n");
        std::fs::write(&path, &script).unwrap();
        let check = |verify| {
            capabilities(
                AgentKind::Codex,
                path.to_str(),
                Some("test-model".into()),
                verify,
            )
        };
        assert!(check(false).await.unwrap().contains("原生服务参数"));
        assert!(!dir.path().join("calls").exists());
        assert!(check(true).await.unwrap().contains("test-model"));
        std::fs::write(&path, script.replace("ChatGPT", "API Key")).unwrap();
        assert!(check(true).await.unwrap_err().contains("API Key"));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("calls"))
                .unwrap()
                .lines()
                .count(),
            1
        );
    }
    #[cfg(windows)]
    #[tokio::test]
    async fn custom_path_uses_explicit_test_and_final_event() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("用户 A").join("dsh.cmd");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            "@echo off\r\necho {\"type\":\"final\",\"text\":\"AG_ACCOUNT_OK\"}\r\n",
        )
        .unwrap();
        verify_dsh(path.to_str()).await.unwrap();
        std::fs::write(&path, "@echo off\r\necho private\r\nexit /b 1\r\n").unwrap();
        assert!(
            !verify_dsh(path.to_str())
                .await
                .unwrap_err()
                .contains("private")
        );
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
    }
}

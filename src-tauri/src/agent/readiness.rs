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
            Some(format!("请先登录 Harness，再手动验证账号。{plugin}"))
        }
        _ => None,
    }
}

// Called only on explicit user action. Never expose CLI output, account data or logs.
pub(crate) async fn verify_dsh(path: Option<&str>) -> Result<(), String> {
    let adapter = resolve_adapter(AgentKind::Dsh, path).map_err(|e| e.to_string())?;
    let tmp = tempfile::tempdir().map_err(|_| "无法创建临时测试目录")?;
    let timeout = Duration::from_secs(60);
    let req = AgentRequest {
        cwd: tmp.path().to_owned(),
        model: None,
        bypass: false,
        timeout,
        prompt: "不要使用工具，不读写文件。只回复 AG_ACCOUNT_OK".into(),
        system: None,
    };
    let cmd = adapter
        .build(&req)
        .map_err(|_| "无法准备账号检测，请检查临时目录")?;
    let out = process::run(&cmd, timeout, &tmp.path().join("probe.log"))
        .await
        .map_err(|_| "无法启动 dsh，请检查 CLI 路径")?;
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
        Err("未验证通过。请检查 Harness 登录状态、账号额度、网络和 dsh 版本".into())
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

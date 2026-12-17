//! Resolve local Windows installations without decoding OEM console output.
use super::{AgentKind, desktop_dsh};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn launcher(dir: &Path, name: &str) -> Option<PathBuf> {
    if !dir.is_absolute() {
        return None;
    }
    ["exe", "cmd", "bat"]
        .iter()
        .map(|ext| dir.join(format!("{name}.{ext}")))
        .find(|p| p.is_file())
}

fn bundled(kind: AgentKind, dir: &Path) -> Option<PathBuf> {
    if !dir.is_absolute() {
        return None;
    }
    match kind {
        AgentKind::Codex => {
            let bin = dir.join("OpenAI/Codex/bin");
            launcher(&bin, "codex").or_else(|| {
                fs::read_dir(bin)
                    .ok()?
                    .flatten()
                    .filter_map(|entry| {
                        let id = entry.file_name();
                        let name = id.to_str()?;
                        if name.len() < 8 || !name.bytes().all(|b| b.is_ascii_hexdigit()) {
                            return None;
                        }
                        let exe = entry.path().join("codex.exe");
                        let meta = exe.metadata().ok()?;
                        meta.is_file().then_some((meta.modified().ok(), exe))
                    })
                    .max()
                    .map(|(_, exe)| exe)
            })
        }
        AgentKind::Dsh => ["DeepSeek Harness", "DeepSeek", "deepseek-harness"]
            .iter()
            .find_map(|name| {
                let app = dir.join(name);
                if !app.join("DeepSeek Harness.exe").is_file() {
                    return None;
                }
                launcher(&app.join("resources/runtime/cli/bin"), "dsh")
            }),
        _ => None,
    }
}

pub(super) fn locate(kind: AgentKind) -> Option<PathBuf> {
    let name = kind.exe_name();
    let path = env::var_os("PATH").unwrap_or_default();
    let folder = |key: &str| {
        env::var_os(key)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    env::split_paths(&path)
        .find_map(|dir| launcher(&dir, name))
        .or_else(|| launcher(&folder("APPDATA")?.join("npm"), name))
        .or_else(|| match kind {
            AgentKind::Codex => bundled(kind, &folder("LOCALAPPDATA")?),
            AgentKind::Dsh => desktop_dsh()
                .or_else(|| bundled(kind, &folder("LOCALAPPDATA")?.join("Programs")))
                .or_else(|| bundled(kind, &folder("ProgramFiles")?)),
            _ => None,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires locally installed Codex and Harness, no model call"]
    async fn installed_windows_clients() {
        for kind in [AgentKind::Codex, AgentKind::Dsh] {
            let path = locate(kind).expect("CLI missing");
            crate::process::check_cli_version(&path).await.unwrap();
            let account = crate::agent::readiness::capabilities(kind, path.to_str(), None, false)
                .await
                .unwrap();
            println!("{} version check passed. {account}", kind.label());
        }
    }

    #[tokio::test]
    async fn fresh_profile_in_child_process() {
        const FLAG: &str = "AG_TEST_FRESH_PROFILE";
        if let Some(root) = env::var_os(FLAG) {
            let root = PathBuf::from(root);
            assert_eq!(env::var_os("APPDATA").unwrap(), root.join("Roaming"));
            let cfg = crate::config::load().unwrap();
            assert!(cfg.groups.is_empty() && !cfg.native_clients && !cfg.bypass_permissions);
            let codex = locate(AgentKind::Codex).unwrap();
            assert_eq!(codex, root.join("Roaming/npm/codex.cmd"));
            assert_eq!(
                crate::process::version_of(&codex).await.unwrap().as_deref(),
                Some("fixture")
            );
            let hint = crate::agent::readiness::describe(AgentKind::Codex, &codex)
                .await
                .unwrap();
            assert!(hint.contains("未登录"));
            assert_eq!(
                locate(AgentKind::Dsh).unwrap(),
                root.join("工具 集/dsh.cmd")
            );
            crate::agent::readiness::verify_dsh(None).await.unwrap();
            fs::write(root.join("passed"), []).unwrap();
            return;
        }
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("新用户 甲");
        let tools = root.join("工具 集");
        let npm = root.join("Roaming/npm");
        fs::create_dir_all(&tools).unwrap();
        fs::create_dir_all(&npm).unwrap();
        fs::write(npm.join("codex.cmd"),"@echo off\r\nif \"%~1\"==\"--version\" (echo fixture& exit /b 0)\r\necho Not logged in 1>&2\r\nexit /b 1\r\n").unwrap();
        fs::write(
            tools.join("dsh.cmd"),
            "@echo off\r\necho {\"type\":\"final\",\"text\":\"AG_ACCOUNT_OK\"}\r\n",
        )
        .unwrap();
        let status = std::process::Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "agent::discovery::tests::fresh_profile_in_child_process",
            ])
            .env(FLAG, &root)
            .env("USERPROFILE", &root)
            .env("APPDATA", root.join("Roaming"))
            .env("LOCALAPPDATA", root.join("Local"))
            .env("DSH_HOME", root.join(".dsh"))
            .env("CODEX_HOME", root.join(".codex"))
            .env("PATH", tools)
            .current_dir(&root)
            .status()
            .unwrap();
        assert!(status.success() && root.join("passed").is_file());
    }

    #[test]
    fn unicode_installations_and_multiple_desktop_versions() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("另一个 用户");
        assert!(bundled(AgentKind::Codex, &dir).is_none());
        let bin = dir.join("OpenAI/Codex/bin");
        let exe = bin.join("abcd1234/codex.exe");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::create_dir_all(bin.join("ffffffff")).unwrap();
        fs::write(&exe, []).unwrap();
        assert_eq!(bundled(AgentKind::Codex, &dir), Some(exe));
        let app = dir.join("DeepSeek Harness");
        let cmd = app.join("resources/runtime/cli/bin/dsh.cmd");
        fs::create_dir_all(cmd.parent().unwrap()).unwrap();
        fs::write(&cmd, []).unwrap();
        assert!(bundled(AgentKind::Dsh, &dir).is_none());
        fs::write(app.join("DeepSeek Harness.exe"), []).unwrap();
        assert_eq!(bundled(AgentKind::Dsh, &dir), Some(cmd));
        fs::write(dir.join("codex"), []).unwrap();
        assert!(launcher(&dir, "codex").is_none());
        assert!(launcher(Path::new("."), "codex").is_none());
        fs::write(dir.join("codex.cmd"), []).unwrap();
        assert_eq!(launcher(&dir, "codex"), Some(dir.join("codex.cmd")));
    }
}

//! Resolve local Windows installations without decoding OEM console output.
use super::AgentKind;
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
            .find_map(|name| desktop_cli(kind, &dir.join(name))),
        _ => None,
    }
}

// Never launch the desktop GUI as a CLI, even when both are named Codex.exe.
fn desktop_cli(kind: AgentKind, dir: &Path) -> Option<PathBuf> {
    if !dir.is_absolute() {
        return None;
    }
    match kind {
        AgentKind::Dsh if dir.join("DeepSeek Harness.exe").is_file() => {
            launcher(&dir.join("resources/runtime/cli/bin"), "dsh")
        }
        AgentKind::Codex if dir.join("Codex.exe").is_file() => {
            launcher(&dir.join("resources"), "codex")
        }
        _ => None,
    }
}

// Resolve only inside the chosen installation. Never substitute a different copy on PATH.
pub(crate) fn selected_cli(kind: AgentKind, path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() || !path.is_file() {
        return Err("所选程序不存在，请重新选择。".into());
    }
    let dir = path.parent().ok_or("无法读取程序目录")?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if name.eq_ignore_ascii_case("DeepSeek Harness.exe") {
        if kind != AgentKind::Dsh {
            return Err("所选程序是 DeepSeek Harness，请在 DeepSeek 成员中选择。".into());
        }
        return desktop_cli(kind, dir).ok_or_else(||
            "此安装目录未找到 dsh。请在 Harness 菜单启用「管理 dsh 命令」，再重新检测或直接选择 dsh.cmd。".into());
    }
    // Standalone Codex CLI and its Electron desktop client share a filename.
    if name.eq_ignore_ascii_case("codex.exe") {
        if kind != AgentKind::Codex {
            return Err("请在 Codex 成员中选择此程序。".into());
        }
        if let Some(cli) = desktop_cli(kind, dir) {
            return Ok(cli);
        }
        if dir.join("resources/app.asar").is_file() || dir.join("chrome_elf.dll").is_file() {
            return Err("此 Codex 桌面版未找到内置 CLI，请安装 Codex CLI 并直接选择 codex.exe 或 codex.cmd。".into());
        }
    }
    Ok(path.to_owned())
}

fn expanded_dir(dir: &Path, get: impl Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    let mut parts = dir.to_str()?.split('%');
    let mut value = String::from(parts.next()?);
    while let Some(key) = parts.next() {
        if key.is_empty() || key.eq_ignore_ascii_case("PATH") {
            return None;
        }
        value.push_str(get(key)?.to_str()?);
        value.push_str(parts.next()?);
    }
    let path = PathBuf::from(value);
    path.is_absolute().then_some(path)
}

fn saved_launcher(
    name: &str,
    path: &std::ffi::OsStr,
    get: impl Fn(&str) -> Option<PathBuf>,
) -> Option<PathBuf> {
    env::split_paths(path).find_map(|dir| {
        let dir = expanded_dir(&dir, &get)?;
        // Do not contact network shares when probing additional registry entries.
        #[cfg(windows)]
        if !matches!(dir.components().next(), Some(std::path::Component::Prefix(p))
            if matches!(p.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
        {
            return None;
        }
        launcher(&dir, name)
    })
}

// A running GUI retains the PATH it inherited before a new CLI was installed.
#[cfg(windows)]
fn saved_path(name: &str) -> Option<PathBuf> {
    use winreg::{RegKey, enums::*};
    for (hive, key) in [
        (
            HKEY_LOCAL_MACHINE,
            r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        ),
        (HKEY_CURRENT_USER, "Environment"),
    ] {
        let Ok(vars) = RegKey::predef(hive).open_subkey_with_flags(key, KEY_READ) else {
            continue;
        };
        let Ok(path) = vars.get_value::<String, _>("Path") else {
            continue;
        };
        if let Some(cli) = saved_launcher(name, path.as_ref(), |key| {
            env::var_os(key).map(PathBuf::from)
        }) {
            return Some(cli);
        }
    }
    None
}

#[cfg(windows)]
fn registered_desktop(kind: AgentKind) -> Option<PathBuf> {
    use winreg::{RegKey, enums::*};

    // The Windows installer records custom install locations even without PATH registration.
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let root = RegKey::predef(hive);
        for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
            let Ok(apps) = root.open_subkey_with_flags(
                r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
                KEY_READ | view,
            ) else {
                continue;
            };
            for name in apps.enum_keys().flatten() {
                let Ok(app) = apps.open_subkey(name) else {
                    continue;
                };
                let Ok(display) = app.get_value::<String, _>("DisplayName") else {
                    continue;
                };
                let names: &[&str] = match kind {
                    AgentKind::Dsh => &["DeepSeek Harness"],
                    AgentKind::Codex => &["Codex", "OpenAI Codex"],
                    _ => return None,
                };
                if !names.iter().any(|name| display.eq_ignore_ascii_case(name)) {
                    continue;
                }
                let location = app
                    .get_value::<String, _>("InstallLocation")
                    .ok()
                    .map(|s| PathBuf::from(s.trim().trim_matches('"')));
                let icon = app
                    .get_value::<String, _>("DisplayIcon")
                    .ok()
                    .and_then(|s| {
                        Path::new(s.trim().trim_end_matches(",0").trim_matches('"'))
                            .parent()
                            .map(Path::to_owned)
                    });
                for dir in [location, icon].into_iter().flatten() {
                    if let Some(cli) = desktop_cli(kind, &dir) {
                        return Some(cli);
                    }
                }
            }
        }
    }
    None
}

fn extra_bins(kind: AgentKind, folder: impl Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    let name = kind.exe_name();
    for key in ["NPM_CONFIG_PREFIX", "PNPM_HOME"] {
        if let Some(cli) = folder(key).and_then(|dir| launcher(&dir, name)) {
            return Some(cli);
        }
    }
    if let Some(cli) =
        folder("LOCALAPPDATA").and_then(|dir| launcher(&dir.join("Microsoft/WinGet/Links"), name))
    {
        return Some(cli);
    }
    let home = folder("USERPROFILE")?;
    let private_bin = match kind {
        AgentKind::Codex => ".codex/bin",
        AgentKind::Dsh => ".dsh/bin",
        _ => return None,
    };
    [".local/bin", private_bin, ".bun/bin", "scoop/shims"]
        .iter()
        .find_map(|sub| launcher(&home.join(sub), name))
}

#[cfg(windows)]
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
            AgentKind::Dsh => registered_desktop(kind),
            _ => None,
        })
        .or_else(|| {
            let roots = [
                folder("LOCALAPPDATA").map(|dir| dir.join("Programs")),
                folder("ProgramFiles"),
                folder("ProgramFiles(x86)"),
            ];
            roots.into_iter().flatten().find_map(|dir| match kind {
                AgentKind::Codex => desktop_cli(kind, &dir.join("Codex")),
                AgentKind::Dsh => bundled(kind, &dir),
                _ => None,
            })
        })
        .or_else(|| saved_path(name))
        .or_else(|| extra_bins(kind, folder))
        .or_else(|| match kind {
            AgentKind::Codex => registered_desktop(kind),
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
    fn desktop_selection_resolves_sibling_cli_and_rejects_wrong_member() {
        let temp = tempfile::tempdir().unwrap();
        for (kind, other, gui, cli) in [
            (
                AgentKind::Codex,
                AgentKind::Dsh,
                "Codex.exe",
                "resources/codex.exe",
            ),
            (
                AgentKind::Dsh,
                AgentKind::Codex,
                "DeepSeek Harness.exe",
                "resources/runtime/cli/bin/dsh.cmd",
            ),
        ] {
            let root = temp.path().join("工具 安装").join(kind.exe_name());
            let app = root.join(gui);
            let file = root.join(cli);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&app, []).unwrap();
            fs::write(root.join("resources/app.asar"), []).unwrap();
            assert!(selected_cli(kind, &app).is_err());
            fs::write(&file, []).unwrap();
            assert_eq!(selected_cli(kind, &app).unwrap(), file);
            assert_eq!(selected_cli(kind, &file).unwrap(), file);
            assert!(selected_cli(other, &app).is_err());
        }
    }

    #[test]
    fn manual_cli_selection_preserves_standalone_files() {
        let temp = tempfile::tempdir().unwrap();
        for name in ["codex.exe", "codex.cmd", "custom.bat"] {
            let file = temp.path().join(name);
            assert!(selected_cli(AgentKind::Codex, &file).is_err());
            fs::write(&file, []).unwrap();
            assert_eq!(selected_cli(AgentKind::Codex, &file).unwrap(), file);
        }
    }

    #[test]
    fn saved_path_expansion_requires_absolute_resolved_directories() {
        let root = tempfile::tempdir().unwrap();
        let get = |key: &str| (key == "USERPROFILE").then(|| root.path().to_owned());
        assert_eq!(
            expanded_dir(Path::new("%USERPROFILE%/工具 集"), get),
            Some(root.path().join("工具 集"))
        );
        for bad in ["relative/bin", "%PATH%", "%MISSING%/bin", "%USERPROFILE"] {
            assert!(expanded_dir(Path::new(bad), get).is_none());
        }
    }

    #[test]
    fn saved_path_skips_unresolved_and_missing_entries() {
        let temp = tempfile::tempdir().unwrap();
        let path = env::join_paths(["%UNKNOWN%", "%ROOT%/missing", "%ROOT%/工具 目录"]).unwrap();
        let get = |key: &str| (key == "ROOT").then(|| temp.path().to_owned());
        assert!(saved_launcher("dsh", &path, get).is_none());
        let cli = temp.path().join("工具 目录/dsh.cmd");
        fs::create_dir_all(cli.parent().unwrap()).unwrap();
        fs::write(&cli, []).unwrap();
        assert_eq!(saved_launcher("dsh", &path, get), Some(cli));
    }

    #[test]
    fn finds_custom_prefix_and_user_bins_without_path() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("用户 乙");
        let prefix = root.path().join("自定义 npm");
        let folder = |key: &str| match key {
            "USERPROFILE" => Some(home.clone()),
            "NPM_CONFIG_PREFIX" => Some(prefix.clone()),
            _ => None,
        };
        let codex = prefix.join("codex.cmd");
        let dsh = home.join(".dsh/bin/dsh.exe");
        let local = home.join(".local/bin/codex.exe");
        for file in [&codex, &dsh, &local] {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, []).unwrap();
        }
        assert_eq!(extra_bins(AgentKind::Codex, folder), Some(codex.clone()));
        assert_eq!(extra_bins(AgentKind::Dsh, folder), Some(dsh));
        fs::remove_file(codex).unwrap();
        assert_eq!(extra_bins(AgentKind::Codex, folder), Some(local));
    }

    #[test]
    fn custom_install_requires_both_gui_and_bundled_cli() {
        let temp = tempfile::tempdir().unwrap();
        for (kind, gui, cli) in [
            (AgentKind::Codex, "Codex.exe", "resources/codex.exe"),
            (
                AgentKind::Dsh,
                "DeepSeek Harness.exe",
                "resources/runtime/cli/bin/dsh.exe",
            ),
        ] {
            let dir = temp.path().join("自定义 安装").join(kind.exe_name());
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(gui), []).unwrap();
            assert!(desktop_cli(kind, &dir).is_none());
            let file = dir.join(cli);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, []).unwrap();
            assert_eq!(desktop_cli(kind, &dir), Some(file));
            fs::remove_file(dir.join(gui)).unwrap();
            assert!(desktop_cli(kind, &dir).is_none());
        }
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

use super::{AgentKind, discovery};
use std::{collections::HashSet, path::PathBuf, sync::Mutex, time::Duration};
use tokio::time::timeout;

pub(crate) type Detection = (Option<PathBuf>, Result<Option<String>, String>);

// None before startup detection, Some(None) after all candidates failed.
static CODEX: Mutex<Option<Option<PathBuf>>> = Mutex::new(None);
static DSH: Mutex<Option<Option<PathBuf>>> = Mutex::new(None);

fn cache(kind: AgentKind) -> &'static Mutex<Option<Option<PathBuf>>> {
    match kind {
        AgentKind::Codex => &CODEX,
        AgentKind::Dsh => &DSH,
        _ => unreachable!(),
    }
}

pub(super) fn locate(kind: AgentKind) -> Option<PathBuf> {
    let cached = cache(kind).lock().unwrap().clone();
    match cached {
        Some(path) => path.filter(|p| p.is_file()),
        None => discovery::candidates(kind)
            .into_iter()
            .find_map(|p| discovery::selected_cli(kind, &p).ok()),
    }
}

async fn desktop_dirs() -> String {
    let Some(root) = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    else {
        return String::new();
    };
    let exe = root.join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let mut command = tokio::process::Command::new(exe);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    let output = command
        .kill_on_drop(true)
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("desktop-paths.ps1"),
        ])
        .output();
    match timeout(Duration::from_secs(8), output).await {
        Ok(Ok(out)) => String::from_utf8_lossy(&out.stdout).into_owned(),
        _ => String::new(),
    }
}

#[derive(Default)]
struct Scan {
    seen: HashSet<String>,
    last_error: Option<(PathBuf, String)>,
}

impl Scan {
    async fn probe(&mut self, kind: AgentKind, paths: Vec<PathBuf>) -> Option<Detection> {
        for file in paths {
            let Ok(path) = discovery::selected_cli(kind, &file) else {
                continue;
            };
            let key = path
                .to_string_lossy()
                .replace('/', "\\")
                .to_ascii_lowercase();
            if !self.seen.insert(key) {
                continue;
            }
            let error =
                match timeout(Duration::from_secs(8), crate::process::version_of(&path)).await {
                    Ok(Ok(version)) => return Some((Some(path), Ok(version))),
                    Ok(Err(err)) => format!("{err:#}"),
                    Err(_) => "版本检查超时".into(),
                };
            self.last_error = Some((path, error));
        }
        None
    }

    fn failure(self, kind: AgentKind) -> Detection {
        match self.last_error {
            Some((path, error)) => (
                Some(path),
                Err(format!(
                    "已尝试 {} 个 CLI，均未通过版本检查。最后一次：{error}。请重新检测或手动选路径。",
                    self.seen.len()
                )),
            ),
            None => (None, Err(super::missing_cli(kind))),
        }
    }
}

pub(crate) async fn detect(kind: AgentKind, hints: &tokio::sync::OnceCell<String>) -> Detection {
    let mut scan = Scan::default();
    let result = timeout(Duration::from_secs(35), async {
        let paths = tokio::task::spawn_blocking(move || discovery::candidates(kind))
            .await
            .ok()?;
        if let Some(found) = scan.probe(kind, paths).await {
            return Some(found);
        }
        let dirs = hints.get_or_init(desktop_dirs).await;
        let dirs = dirs.clone();
        let paths = tokio::task::spawn_blocking(move || discovery::hinted(kind, &dirs))
            .await
            .ok()?;
        scan.probe(kind, paths).await
    })
    .await;
    let detection = match result {
        Ok(Some(found)) => found,
        Ok(None) => scan.failure(kind),
        Err(_) => (None, Err("自动检测超时，请重新检测或手动选路径。".into())),
    };
    *cache(kind).lock().unwrap() = Some(if detection.1.is_ok() {
        detection.0.clone()
    } else {
        None
    });
    detection
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::Path};

    fn fixture(dir: &Path, ok: bool) -> PathBuf {
        fs::create_dir_all(dir).unwrap();
        let file = dir.join("codex.cmd");
        #[cfg(windows)]
        fs::write(
            &file,
            if ok {
                "@echo off\r\necho fixture\r\nexit /b 0\r\n"
            } else {
                "@echo off\r\nexit /b 1\r\n"
            },
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::write(
                &file,
                if ok {
                    "#!/bin/sh\necho fixture\n"
                } else {
                    "#!/bin/sh\nexit 1\n"
                },
            )
            .unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        }
        file
    }

    #[tokio::test]
    async fn skips_failed_duplicates_and_stops_after_success() {
        let temp = tempfile::tempdir().unwrap();
        let bad = fixture(&temp.path().join("失效 版本"), false);
        let good = fixture(&temp.path().join("可用 版本"), true);
        let other = fixture(&temp.path().join("other"), true);
        let mut scan = Scan::default();
        let (path, result) = scan
            .probe(
                AgentKind::Codex,
                vec![bad.clone(), bad, good.clone(), other],
            )
            .await
            .unwrap();
        assert_eq!(path, Some(good));
        assert_eq!(result.unwrap().as_deref(), Some("fixture"));
        assert_eq!(scan.seen.len(), 2);
    }

    #[tokio::test]
    async fn reports_failed_launchers_separately_from_missing() {
        let temp = tempfile::tempdir().unwrap();
        let bad = fixture(temp.path(), false);
        let mut scan = Scan::default();
        assert!(
            scan.probe(AgentKind::Codex, vec![bad.clone()])
                .await
                .is_none()
        );
        let (last, error) = scan.failure(AgentKind::Codex);
        assert_eq!(last, Some(bad));
        assert!(error.unwrap_err().contains("1 个 CLI"));
        assert!(Scan::default().failure(AgentKind::Codex).0.is_none());
    }

    #[test]
    fn desktop_hints_require_local_installation_and_ignore_noise() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("桌面 客户端");
        let cli = dir.join("resources/runtime/cli/bin/dsh.cmd");
        fs::create_dir_all(cli.parent().unwrap()).unwrap();
        fs::write(&cli, []).unwrap();
        let hints = format!("noise\r\nAG_DIR=relative\r\nAG_DIR={}\r\n", dir.display());
        assert!(discovery::hinted(AgentKind::Dsh, &hints).is_empty());
        fs::write(dir.join("DeepSeek Harness.exe"), []).unwrap();
        assert_eq!(discovery::hinted(AgentKind::Dsh, &hints), vec![cli]);
        assert!(discovery::hinted(AgentKind::Codex, &hints).is_empty());
    }
}

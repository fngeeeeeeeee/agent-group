//! DeepSeek Harness 适配器：`dsh headless --json`，最终答复在
//! NDJSON 的 `{"type":"final","text":...}` 事件里。

use std::{fs, path::PathBuf};

use anyhow::{Context, Result, anyhow, bail};

use super::{AgentAdapter, AgentRequest};
use crate::config::AgentKind;
use crate::process::{CommandSpec, RunOutput};

pub struct Dsh {
    pub program: PathBuf,
}

// The bundled headless profile disables stored authentication by default.
// Select the official account provider in a per-launch overlay.
const ACCOUNT_ROUTE_PATCH: &str = "\
- id: credentials\n  disabled: false\n\
- id: authorization\n  disabled: false\n\
- id: deepseek-account\n  disabled: false\n\
- id: llm-deepseek-account\n  disabled: false\n\
- id: llm-deepseek\n  disabled: true\n\
- id: agent-default-model\n  config:\n    provider: deepseek-account\n    model: deepseek-flash\n";

/// Use the same provider overlay as a real call, but disable both task entry points.
pub(super) async fn stored_login(program: &std::path::Path) -> Option<bool> {
    let dir = tempfile::tempdir().ok()?;
    let module = dir.path().join("status.mjs");
    let patch = dir.path().join("check.yml");
    fs::write(&module, include_str!("dsh-status.mjs")).ok()?;
    let name = serde_json::to_string(&module.to_str()?.replace('\\', "/")).ok()?;
    let overlay = format!("{ACCOUNT_ROUTE_PATCH}\
- id: headless-startup\n  disabled: true\n\
- id: headless-runner\n  disabled: true\n\
- insert:\n    - id: agent-group-account-status\n      name: {name}\n");
    fs::write(&patch, overlay).ok()?;
    let spec = CommandSpec {
        program: program.to_owned(),
        args: vec!["--profile".into(), "headless".into(), "--patch".into(), patch.into_os_string()],
        cwd: dir.path().to_owned(),
        stdin_data: None,
    };
    let output = crate::process::status_output(&spec).await.ok()?;
    if !output.status.success() { return None; }
    parse_login(std::str::from_utf8(&output.stdout).ok()?)
}

fn parse_login(output: &str) -> Option<bool> {
    let mut values = output.lines().filter_map(|line| line.strip_prefix("AG_DSH_STATUS="));
    match (values.next(), values.next()) {
        (Some("credential-stored"), None) => Some(true),
        (Some("signed-out"), None) => Some(false),
        _ => None,
    }
}

fn account_route_patch() -> Result<PathBuf> {
    let dir = std::env::temp_dir().join("agent-group-dsh");
    fs::create_dir_all(&dir).context("无法创建 DeepSeek CLI 配置临时目录")?;
    let path = dir.join("account-route.yml");
    if fs::read(&path).is_ok_and(|bytes| bytes == ACCOUNT_ROUTE_PATCH.as_bytes()) {
        return Ok(path);
    }

    let temporary = dir.join(format!("{}.tmp", uuid::Uuid::new_v4()));
    fs::write(&temporary, ACCOUNT_ROUTE_PATCH).context("无法写入 DeepSeek 账号路由配置")?;
    if let Err(error) = fs::rename(&temporary, &path) {
        let _ = fs::remove_file(&temporary);
        if !fs::read(&path).is_ok_and(|bytes| bytes == ACCOUNT_ROUTE_PATCH.as_bytes()) {
            return Err(error).context("无法保存 DeepSeek 账号路由配置");
        }
    }
    Ok(path)
}

impl AgentAdapter for Dsh {
    fn kind(&self) -> AgentKind {
        AgentKind::Dsh
    }

    fn build(&self, req: &AgentRequest) -> Result<CommandSpec> {
        if req
            .model
            .as_deref()
            .is_some_and(|model| !matches!(model.trim(), "" | "deepseek-flash"))
        {
            bail!("DeepSeek 当前使用账号路由的 deepseek-flash。请清除该群成员的模型覆盖后重试。");
        }
        let mode = if req.bypass {
            "danger-full-access"
        } else {
            "workspace-write"
        };
        // The lone `-` reads the task from stdin, including for Windows .cmd launchers.
        let patch = account_route_patch()?;
        let args = ["--profile", "headless", "--patch"]
            .into_iter()
            .map(Into::into)
            .chain([patch.into_os_string()])
            .chain(
                [
                    "--json",
                    "--approval-policy",
                    "never",
                    "--permission-mode",
                    mode,
                    "-",
                ]
                .into_iter()
                .map(Into::into),
            )
            .collect();

        Ok(CommandSpec {
            program: self.program.clone(),
            args,
            cwd: req.cwd.clone(),
            stdin_data: Some(super::merge_system(req)),
        })
    }

    fn extract_final(&self, out: &RunOutput) -> Result<String> {
        let mut final_text: Option<String> = None;
        let mut failure: Option<String> = None;

        for line in out.stdout.lines() {
            let line = line.trim();
            if !line.starts_with('{') {
                continue;
            }
            let Ok(event) = serde_json::from_str::<serde_json::Value>(line) else {
                continue;
            };
            match event.get("type").and_then(|v| v.as_str()) {
                Some("final") => {
                    if let Some(kind) = event
                        .pointer("/reason/kind")
                        .and_then(|value| value.as_str())
                        && kind != "completed"
                    {
                        let detail = event
                            .pointer("/reason/error/message")
                            .and_then(|value| value.as_str())
                            .unwrap_or(kind);
                        bail!("dsh 任务失败：{}", tail(detail, 500));
                    }
                    if let Some(text) = event.get("text").and_then(|v| v.as_str()) {
                        final_text = Some(text.to_string());
                    }
                }
                Some("error") => {
                    failure = Some(
                        event
                            .get("message")
                            .and_then(|v| v.as_str())
                            .unwrap_or("dsh 报错")
                            .to_string(),
                    );
                }
                _ => {}
            }
        }

        if let Some(text) = final_text {
            return Ok(text);
        }
        if let Some(msg) = failure {
            return Err(anyhow!("dsh 失败：{msg}"));
        }
        Err(anyhow!(
            "dsh 输出里没有 final 事件（退出码 {:?}）：\n{}",
            out.exit,
            tail(&out.stderr, 500)
        ))
    }
}

fn tail(s: &str, n: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    let start = chars.len().saturating_sub(n);
    chars[start..].iter().collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn login_only_accepts_one_known_result() {
        assert_eq!(super::parse_login("AG_DSH_STATUS=credential-stored\r\n"), Some(true));
        assert_eq!(super::parse_login("AG_DSH_STATUS=signed-out"), Some(false));
        for text in ["", "AG_DSH_STATUS=unknown", "user@example.com", "AG_DSH_STATUS=signed-out\nAG_DSH_STATUS=credential-stored"] {
            assert_eq!(super::parse_login(text), None);
        }
    }

    #[tokio::test]
    #[ignore = "local Harness status only, no model call"]
    async fn installed_harness_login_state() {
        let path = crate::agent::find_cli(crate::config::AgentKind::Dsh).expect("missing dsh");
        let status = super::stored_login(&path).await.expect("status unavailable");
        println!("Harness local sign-in stored: {status}");
    }

    use super::*;
    use std::time::Duration;

    fn dsh() -> Dsh {
        Dsh {
            program: PathBuf::from("dsh.cmd"),
        }
    }

    fn out(stdout: &str) -> RunOutput {
        RunOutput {
            exit: Some(0),
            stdout: stdout.into(),
            stderr: String::new(),
            timed_out: false,
            cancelled: false,
            log_path: PathBuf::from("x.log"),
            duration: Duration::from_secs(1),
        }
    }

    #[test]
    fn reads_final_event() {
        let jsonl = concat!(
            r#"{"type":"session","sessionId":"s1"}"#,
            "\n",
            r#"{"type":"text","text":"思考中"}"#,
            "\n",
            r#"{"type":"final","sessionId":"s1","reason":"done","text":"@Leader 完成"}"#,
        );
        assert_eq!(dsh().extract_final(&out(jsonl)).unwrap(), "@Leader 完成");
    }

    #[test]
    fn surfaces_error_event() {
        let jsonl = r#"{"type":"error","message":"model not configured"}"#;
        assert!(
            dsh()
                .extract_final(&out(jsonl))
                .unwrap_err()
                .to_string()
                .contains("model not configured")
        );
    }

    #[test]
    fn surfaces_failed_final_event() {
        let jsonl = r#"{"type":"final","text":"","reason":{"kind":"error","error":{"message":"no API key for provider route"}}}"#;
        assert!(
            dsh()
                .extract_final(&out(jsonl))
                .unwrap_err()
                .to_string()
                .contains("no API key")
        );
    }

    #[test]
    fn build_uses_stdin_dash_and_policy_flags() {
        let req = AgentRequest {
            prompt: "do it".into(),
            system: None,
            cwd: PathBuf::from("C:/ws"),
            model: None,
            timeout: Duration::from_secs(60),
            bypass: false,
        };
        let spec = dsh().build(&req).unwrap();
        let joined = spec
            .args
            .iter()
            .map(|a| a.to_string_lossy().to_string())
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(spec.program, PathBuf::from("dsh.cmd"));
        assert!(joined.starts_with("--profile headless --patch"));
        let patch = fs::read_to_string(PathBuf::from(&spec.args[3])).unwrap();
        assert!(patch.contains("provider: deepseek-account"));
        assert!(patch.contains("- id: llm-deepseek\n  disabled: true"));
        assert!(joined.contains("--approval-policy never"));
        assert!(joined.contains("--permission-mode workspace-write"));
        assert!(joined.ends_with(" -"));
        assert_eq!(spec.stdin_data.as_deref(), Some("do it"));
        let unsupported = AgentRequest {
            model: Some("a-model".into()),
            ..req
        };
        assert!(dsh().build(&unsupported).is_err());
    }
}

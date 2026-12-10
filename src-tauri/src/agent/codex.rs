//! Codex 适配器：`codex exec --json`，最终答复是最后一条 `item.completed` 且
//! `item.type == "agent_message"` 的 `item.text`。

use std::ffi::OsString;
use std::path::PathBuf;

use anyhow::{anyhow, Result};

use super::{AgentAdapter, AgentRequest};
use crate::config::AgentKind;
use crate::process::{CommandSpec, RunOutput};

pub struct Codex {
    pub program: PathBuf,
}

impl AgentAdapter for Codex {
    fn kind(&self) -> AgentKind {
        AgentKind::Codex
    }

    fn build(&self, req: &AgentRequest) -> Result<CommandSpec> {
        let mut args: Vec<OsString> = vec![
            "exec".into(),
            "--json".into(),
            "--color".into(),
            "never".into(),
            "--skip-git-repo-check".into(),
            "-C".into(),
            req.cwd.clone().into_os_string(),
        ];

        if req.bypass {
            args.push("--dangerously-bypass-approvals-and-sandbox".into());
        } else {
            args.push("-s".into());
            args.push("workspace-write".into());
        }

        if let Some(model) = &req.model {
            args.push("-m".into());
            args.push(model.clone().into());
        }

        // codex 不支持系统提示，群规由上层拼进 prompt；prompt 走 stdin（`-`）
        args.push("-".into());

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
            if line.is_empty() {
                continue;
            }
            let Ok(event) = serde_json::from_str::<serde_json::Value>(line) else {
                continue;
            };
            match event.get("type").and_then(|v| v.as_str()) {
                Some("item.completed") => {
                    let item = &event["item"];
                    if item.get("type").and_then(|v| v.as_str()) == Some("agent_message") {
                        if let Some(text) = item.get("text").and_then(|v| v.as_str()) {
                            final_text = Some(text.to_string());
                        }
                    }
                }
                Some("turn.failed") => {
                    failure = Some(
                        event
                            .pointer("/error/message")
                            .and_then(|v| v.as_str())
                            .unwrap_or("codex 回合失败")
                            .to_string(),
                    );
                }
                Some("error") => {
                    failure = Some(
                        event
                            .get("message")
                            .and_then(|v| v.as_str())
                            .unwrap_or("codex 报错")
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
            return Err(anyhow!("codex 失败：{msg}"));
        }
        Err(anyhow!(
            "codex 输出里没有 agent_message（退出码 {:?}）",
            out.exit
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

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
    fn takes_last_agent_message() {
        let a = Codex { program: PathBuf::from("codex.exe") };
        let jsonl = concat!(
            r#"{"type":"thread.started","thread_id":"t"}"#,
            "\n",
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"第一句"}}"#,
            "\n",
            r#"{"type":"item.completed","item":{"type":"reasoning","text":"思考"}}"#,
            "\n",
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"@Leader 完成"}}"#,
            "\n",
            r#"{"type":"turn.completed"}"#,
        );
        assert_eq!(a.extract_final(&out(jsonl)).unwrap(), "@Leader 完成");
    }

    #[test]
    fn ignores_non_json_noise() {
        let a = Codex { program: PathBuf::from("codex.exe") };
        let jsonl = concat!(
            "warning: deprecated flag\n",
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"@done"}}"#,
        );
        assert_eq!(a.extract_final(&out(jsonl)).unwrap(), "@done");
    }

    #[test]
    fn reports_turn_failure() {
        let a = Codex { program: PathBuf::from("codex.exe") };
        let jsonl = r#"{"type":"turn.failed","error":{"message":"out of quota"}}"#;
        assert!(a.extract_final(&out(jsonl)).unwrap_err().to_string().contains("out of quota"));
    }

    #[test]
    fn build_sets_workspace_sandbox_and_cd() {
        let a = Codex { program: PathBuf::from("codex.exe") };
        let req = AgentRequest {
            prompt: "@Leader hi".into(),
            system: Some("rules".into()),
            cwd: PathBuf::from("C:/ws"),
            model: None,
            timeout: Duration::from_secs(60),
            bypass: false,
        };
        let spec = a.build(&req).unwrap();
        let joined = spec
            .args
            .iter()
            .map(|a| a.to_string_lossy().to_string())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(joined.contains("exec --json"));
        assert!(joined.contains("workspace-write"));
        assert!(joined.contains("-C C:/ws"));
        assert_eq!(spec.stdin_data.as_deref(), Some("rules\n\n@Leader hi"), "群规应随 prompt 走 stdin");
    }
}

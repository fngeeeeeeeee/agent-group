//! Claude Code 适配器：`claude -p <prompt> --output-format json`，最终答复在 `.result`。

use std::ffi::OsString;
use std::path::PathBuf;

use anyhow::{anyhow, Context, Result};

use super::{AgentAdapter, AgentRequest};
use crate::config::AgentKind;
use crate::process::{CommandSpec, RunOutput};

pub struct Claude {
    pub program: PathBuf,
}

impl AgentAdapter for Claude {
    fn kind(&self) -> AgentKind {
        AgentKind::Claude
    }

    fn build(&self, req: &AgentRequest) -> Result<CommandSpec> {
        let mut args: Vec<OsString> = vec![
            "-p".into(),
            "--output-format".into(),
            "json".into(),
        ];

        if req.bypass {
            args.push("--dangerously-skip-permissions".into());
        } else {
            args.push("--allowedTools".into());
            args.push("Read,Write,Edit,Glob,Grep,Bash".into());
        }

        if let Some(model) = &req.model {
            args.push("--model".into());
            args.push(model.clone().into());
        }

        // .cmd 包装脚本承载不了含换行的参数，prompt 与群规一律走 stdin
        Ok(CommandSpec {
            program: self.program.clone(),
            args,
            cwd: req.cwd.clone(),
            stdin_data: Some(super::merge_system(req)),
        })
    }

    fn extract_final(&self, out: &RunOutput) -> Result<String> {
        let text = out.stdout.trim();
        let value: serde_json::Value = match serde_json::from_str(text) {
            Ok(v) => v,
            Err(_) => {
                // stdout 前面偶有告警行，退一步截取第一个 { 到最后一个 }
                let start = text.find('{').ok_or_else(|| anyhow!("claude 没有输出 JSON"))?;
                let end = text.rfind('}').ok_or_else(|| anyhow!("claude JSON 不完整"))?;
                serde_json::from_str(&text[start..=end]).context("解析 claude JSON 输出失败")?
            }
        };

        if value.get("is_error").and_then(|v| v.as_bool()) == Some(true) {
            let detail = value
                .get("result")
                .and_then(|v| v.as_str())
                .unwrap_or("未知错误");
            return Err(anyhow!("claude 返回错误：{detail}"));
        }

        value
            .get("result")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .ok_or_else(|| anyhow!("claude 输出里没有 result 字段"))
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
    fn pulls_result_field() {
        let a = Claude { program: PathBuf::from("claude.exe") };
        let text = a.extract_final(&out(r#"{"result":"@成员A 做 X","is_error":false}"#)).unwrap();
        assert_eq!(text, "@成员A 做 X");
    }

    #[test]
    fn tolerates_leading_noise() {
        let a = Claude { program: PathBuf::from("claude.exe") };
        let text = a.extract_final(&out("warn: something\n{\"result\":\"@done\"}")).unwrap();
        assert_eq!(text, "@done");
    }

    #[test]
    fn surfaces_error_payload() {
        let a = Claude { program: PathBuf::from("claude.exe") };
        let err = a
            .extract_final(&out(r#"{"result":"rate limited","is_error":true}"#))
            .unwrap_err();
        assert!(err.to_string().contains("rate limited"));
    }

    #[test]
    fn default_build_does_not_bypass_permissions() {
        let a = Claude { program: PathBuf::from("claude.exe") };
        let req = AgentRequest {
            prompt: "hi".into(),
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
        assert!(!joined.contains("dangerously"));
        assert!(joined.contains("--allowedTools"));
        assert_eq!(
            spec.stdin_data.as_deref(),
            Some("rules\n\nhi"),
            "群规应随 prompt 走 stdin"
        );
    }
}

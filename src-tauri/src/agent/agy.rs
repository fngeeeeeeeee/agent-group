//! Antigravity CLI 适配器：`agy -p <prompt> --output-format json`，最终答复在 `.response`。
//! 无头模式默认不限时，必须显式给 `--print-timeout`，否则可能挂很久。

use std::ffi::OsString;
use std::path::PathBuf;

use anyhow::{anyhow, Result};

use super::{AgentAdapter, AgentRequest};
use crate::config::AgentKind;
use crate::process::{CommandSpec, RunOutput};

pub struct Agy {
    pub program: PathBuf,
}

impl AgentAdapter for Agy {
    fn kind(&self) -> AgentKind {
        AgentKind::Agy
    }

    fn build(&self, req: &AgentRequest) -> Result<CommandSpec> {
        // 官方是原生 exe，可以直接吃含换行的 argv
        let mut args: Vec<OsString> = vec![
            "--add-dir".into(),
            req.cwd.clone().into_os_string(),
            "--output-format".into(),
            "json".into(),
            "--print-timeout".into(),
            format!("{}s", req.timeout.as_secs().max(60) + 30).into(),
        ];

        if req.bypass {
            args.push("--dangerously-skip-permissions".into());
        } else {
            // auto：无需人工确认即可推进，被拒的工具会出现在 denied_actions
            args.push("--mode".into());
            args.push("auto".into());
        }

        if let Some(model) = &req.model {
            args.push("--model".into());
            args.push(model.clone().into());
        }

        args.push("-p".into());
        args.push(super::merge_system(req).into());

        Ok(CommandSpec {
            program: self.program.clone(),
            args,
            cwd: req.cwd.clone(),
            stdin_data: None,
        })
    }

    fn extract_final(&self, out: &RunOutput) -> Result<String> {
        if out.timed_out || out.exit == Some(3) {
            return Err(anyhow!(
                "agy 超时或报错（`--print-timeout` 到点，退出码 {:?}）",
                out.exit
            ));
        }

        let text = out.stdout.trim();
        let start = text.find('{').ok_or_else(|| anyhow!("agy 没有输出 JSON"))?;
        let end = text.rfind('}').ok_or_else(|| anyhow!("agy JSON 不完整"))?;
        let value: serde_json::Value =
            serde_json::from_str(&text[start..=end]).map_err(|e| anyhow!("解析 agy 输出失败：{e}"))?;

        let status = value.get("status").and_then(|v| v.as_str()).unwrap_or("");
        let response = value
            .get("response")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        if status != "SUCCESS" {
            let detail = value
                .get("error")
                .and_then(|v| v.as_str())
                .unwrap_or("未知错误");
            return Err(anyhow!("agy 状态 {status}：{detail}"));
        }
        if response.trim().is_empty() {
            return Err(anyhow!("agy 返回空回复（可能是权限被软拒）"));
        }
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn out(stdout: &str, exit: i32) -> RunOutput {
        RunOutput {
            exit: Some(exit),
            stdout: stdout.into(),
            stderr: String::new(),
            timed_out: false,
            cancelled: false,
            log_path: PathBuf::from("x.log"),
            duration: Duration::from_secs(1),
        }
    }

    #[test]
    fn pulls_response_field() {
        let a = Agy { program: PathBuf::from("agy.exe") };
        let json = r#"{"status":"SUCCESS","response":"@成员A 做 X","conversation":[]}"#;
        assert_eq!(a.extract_final(&out(json, 0)).unwrap(), "@成员A 做 X");
    }

    #[test]
    fn tolerates_noise_around_json() {
        let a = Agy { program: PathBuf::from("agy.exe") };
        let json = "starting...\n{\"status\":\"SUCCESS\",\"response\":\"@done\"}\n";
        assert_eq!(a.extract_final(&out(json, 0)).unwrap(), "@done");
    }

    #[test]
    fn timeout_exit_code_is_error() {
        let a = Agy { program: PathBuf::from("agy.exe") };
        assert!(a.extract_final(&out("", 3)).is_err());
    }

    #[test]
    fn error_status_is_surfaced() {
        let a = Agy { program: PathBuf::from("agy.exe") };
        let json = r#"{"status":"ERROR","response":"","error":"quota exceeded"}"#;
        assert!(a.extract_final(&out(json, 0)).unwrap_err().to_string().contains("quota"));
    }

    #[test]
    fn build_attaches_workspace_and_timeout() {
        let a = Agy { program: PathBuf::from("agy.exe") };
        let req = AgentRequest {
            prompt: "hi".into(),
            system: None,
            cwd: PathBuf::from("C:/ws"),
            model: None,
            timeout: Duration::from_secs(600),
            bypass: false,
        };
        let spec = a.build(&req).unwrap();
        let joined = spec
            .args
            .iter()
            .map(|a| a.to_string_lossy().to_string())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(joined.contains("--add-dir C:/ws"));
        assert!(joined.contains("--print-timeout 630s"));
        assert!(joined.contains("--mode auto"));
    }
}

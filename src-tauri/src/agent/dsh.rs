//! DeepSeek Harness 适配器：`dsh headless --json`，最终答复在
//! NDJSON 的 `{"type":"final","text":...}` 事件里。
//!
//! 本机通常没全局装 dsh，所以优先用 node.exe 直接跑 npm 的 npx-cli.js，
//! 绕开 .cmd 包装脚本的参数转义问题。

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Result};

use super::{AgentAdapter, AgentRequest};
use crate::config::AgentKind;
use crate::process::{self, CommandSpec, RunOutput};

pub struct Dsh {
    /// 真正的可执行文件（node.exe 或 dsh.exe）
    pub program: PathBuf,
    /// node 模式下 npx-cli.js 及其参数
    pub prefix: Vec<OsString>,
}

impl Dsh {
    pub fn resolve() -> Option<Self> {
        if let Some(dsh) = process::which("dsh") {
            return Some(Self { program: dsh, prefix: Vec::new() });
        }
        let node = process::which("node")?;
        let npx_cli = Path::new(&node)
            .parent()?
            .join("node_modules")
            .join("npm")
            .join("bin")
            .join("npx-cli.js");
        if !npx_cli.exists() {
            return None;
        }
        Some(Self {
            program: node,
            prefix: vec![
                npx_cli.into_os_string(),
                "--yes".into(),
                // 默认 registry 在国内常常几十秒才响应，npx 会看起来像卡死
                "--registry".into(),
                "https://registry.npmmirror.com".into(),
                "@deepseek-ai/dsh".into(),
            ],
        })
    }
}

impl AgentAdapter for Dsh {
    fn kind(&self) -> AgentKind {
        AgentKind::Dsh
    }

    fn build(&self, req: &AgentRequest) -> Result<CommandSpec> {
        let mut args: Vec<OsString> = self.prefix.clone();
        args.push("headless".into());
        args.push("--json".into());
        args.push("--approval-policy".into());
        args.push("never".into());
        args.push("--permission-mode".into());
        args.push(if req.bypass { "danger-full-access" } else { "workspace-write" }.into());
        if let Some(model) = &req.model {
            args.push("--model".into());
            args.push(model.clone().into());
        }
        // `-` 表示从 stdin 读任务，避免 .cmd/cmd.exe 承载长参数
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
            if !line.starts_with('{') {
                continue;
            }
            let Ok(event) = serde_json::from_str::<serde_json::Value>(line) else {
                continue;
            };
            match event.get("type").and_then(|v| v.as_str()) {
                Some("final") => {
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
    use super::*;
    use std::time::Duration;

    fn dsh() -> Dsh {
        Dsh { program: PathBuf::from("node.exe"), prefix: Vec::new() }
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
        assert!(dsh().extract_final(&out(jsonl)).unwrap_err().to_string().contains("model not configured"));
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
        assert!(joined.contains("headless --json"));
        assert!(joined.contains("--approval-policy never"));
        assert!(joined.contains("--permission-mode workspace-write"));
        assert!(joined.ends_with(" -"));
        assert_eq!(spec.stdin_data.as_deref(), Some("do it"));
    }
}

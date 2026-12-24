//! One local call path for serial turns and parallel workers. Scheduling and
//! checkpoint persistence stay with the caller.
use super::{AgentAdapter, AgentRequest};
use crate::{
    agent,
    config::{AgentKind, MemberConfig},
    native, process,
};
use anyhow::{Result, anyhow};
use std::path::{Path, PathBuf};
use std::sync::{Arc, atomic::AtomicBool};
use std::time::Instant;

pub(crate) fn supports_native_parallel(kind: AgentKind) -> bool {
    matches!(kind, AgentKind::Codex | AgentKind::Dsh)
}

pub(crate) struct Invocation<'a> {
    pub request: &'a AgentRequest,
    pub log: &'a Path,
    pub cancel: &'a Arc<AtomicBool>,
    pub control: &'a native::Control,
    pub number: u32,
}

pub(crate) enum PreparedCall {
    Cli(Box<dyn AgentAdapter>, process::CommandSpec),
    Harness,
    Codex(PathBuf),
    Claude(PathBuf),
    Antigravity(PathBuf),
}

impl PreparedCall {
    pub(crate) fn prepare(
        member: &MemberConfig,
        req: &AgentRequest,
        desktop: bool,
    ) -> Result<Self> {
        // Harness dispatch uses the signed-in desktop plugin, even without dsh on PATH.
        if desktop && member.cli == AgentKind::Dsh {
            return Ok(Self::Harness);
        }
        let adapter = agent::resolve_adapter(member.cli, member.cli_path.as_deref())
            .map_err(|e| anyhow!("{} 不可用：{e}", member.name))?;
        let cmd = adapter
            .build(req)
            .map_err(|e| anyhow!("{} 的命令拼装失败：{e}", member.name))?;
        if !desktop {
            return Ok(Self::Cli(adapter, cmd));
        }
        Ok(match member.cli {
            AgentKind::Codex => Self::Codex(cmd.program),
            AgentKind::Claude => Self::Claude(cmd.program),
            AgentKind::Agy => Self::Antigravity(cmd.program),
            AgentKind::Dsh => Self::Harness,
        })
    }

    pub(crate) async fn run(
        self,
        context: Invocation<'_>,
        resume: Option<native::ClaudeResume>,
        announce: impl Fn(Option<native::View>),
        submitted: &mut bool,
    ) -> Result<(String, String)> {
        let Invocation {
            request: req,
            log,
            cancel,
            control,
            number,
        } = context;
        let reply = match self {
            Self::Cli(adapter, cmd) => {
                let out =
                    process::run_with_cancel(&cmd, req.timeout, log, Some(cancel.clone())).await?;
                *submitted = true;
                return read_headless_reply(&*adapter, &out, req);
            }
            Self::Harness => {
                let started = Instant::now();
                let text = native::dsh::run(req, log, cancel, submitted, control, number, announce)
                    .await?;
                return Ok((
                    text,
                    format!(
                        "{:.1}s · DeepSeek Harness 桌面端",
                        started.elapsed().as_secs_f64()
                    ),
                ));
            }
            Self::Codex(program) => {
                native::codex::run(
                    &program, req, log, control, number, cancel, announce, submitted,
                )
                .await?
            }
            Self::Claude(program) => match resume {
                Some(source) => {
                    native::claude::resume(
                        &program, source, req, log, control, number, cancel, announce,
                    )
                    .await?
                }
                None => {
                    native::claude::run(
                        &program, req, log, control, number, cancel, announce, submitted,
                    )
                    .await?
                }
            },
            Self::Antigravity(program) => {
                native::agy::run(
                    &program, req, log, control, number, cancel, announce, submitted,
                )
                .await?
            }
        };
        Ok((
            reply.text,
            format!("{:.1}s · 原生客户端", reply.duration.as_secs_f64()),
        ))
    }
}

fn read_headless_reply(
    adapter: &dyn agent::AgentAdapter,
    out: &process::RunOutput,
    req: &AgentRequest,
) -> anyhow::Result<(String, String)> {
    if out.timed_out {
        anyhow::bail!(
            "已用完本次可用时间（{:.1} 秒），已终止进程树。",
            req.timeout.as_secs_f64()
        );
    }
    let extracted = adapter.extract_final(out);
    if (out.exit != Some(0) || extracted.is_err())
        && let Some(hint) = extracted
            .as_ref()
            .err()
            .and_then(|e| agent::diagnosis::hint(&e.to_string()))
            .or_else(|| agent::diagnosis::hint(&out.stderr))
    {
        anyhow::bail!("【诊断】{hint}");
    }
    let answer = extracted?;
    if out.exit != Some(0) {
        anyhow::bail!("退出码 {:?}", out.exit);
    }
    Ok((
        answer,
        format!("{:.1}s · 退出码 0", out.duration.as_secs_f64()),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(dir: &Path, kind: AgentKind) -> (MemberConfig, AgentRequest) {
        let member = serde_json::from_value(serde_json::json!({
            "name":"Worker", "cli":kind, "is_leader":false, "cli_path":dir.join("cli.cmd")
        }))
        .unwrap();
        let request = AgentRequest {
            prompt: "task".into(),
            system: Some("role".into()),
            cwd: dir.to_owned(),
            model: None,
            timeout: std::time::Duration::from_secs(2),
            bypass: false,
        };
        (member, request)
    }

    #[test]
    fn harness_desktop_uses_plugin_without_falling_back_to_a_cli() {
        let dir = tempfile::tempdir().unwrap();
        let (member, req) = setup(dir.path(), AgentKind::Dsh);
        assert!(matches!(
            PreparedCall::prepare(&member, &req, true),
            Ok(PreparedCall::Harness)
        ));
        assert!(PreparedCall::prepare(&member, &req, false).is_err());
        assert!(supports_native_parallel(member.cli));
        assert!(!supports_native_parallel(AgentKind::Claude));
        assert!(!supports_native_parallel(AgentKind::Agy));
    }

    #[test]
    fn codex_keeps_the_selected_program_and_headless_stdin() {
        let dir = tempfile::tempdir().unwrap();
        let (member, req) = setup(dir.path(), AgentKind::Codex);
        assert!(supports_native_parallel(member.cli));
        assert!(PreparedCall::prepare(&member, &req, true).is_err());
        let path = dir.path().join("cli.cmd");
        std::fs::write(&path, b"").unwrap();
        assert!(
            matches!(PreparedCall::prepare(&member,&req,true),Ok(PreparedCall::Codex(program)) if program == path)
        );
        let PreparedCall::Cli(adapter, cmd) = PreparedCall::prepare(&member, &req, false).unwrap()
        else {
            panic!("expected CLI")
        };
        assert_eq!(adapter.kind(), AgentKind::Codex);
        assert_eq!(cmd.program, path);
        assert_eq!(cmd.stdin_data.as_deref(), Some("role\n\ntask"));
        assert!(cmd.args.iter().any(|a| a == "workspace-write"));
    }
}

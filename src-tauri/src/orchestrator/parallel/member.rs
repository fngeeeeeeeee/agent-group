use super::*;

pub(super) async fn run_member(
    job: &ChatStart,
    cancel: Arc<AtomicBool>,
    cwd: PathBuf,
    member: &MemberSpec,
    control: &native::Control,
    call: u32,
    submitted: &mut bool,
    announce: impl Fn(Option<native::View>),
    assignment: &str,
    timeout: Duration,
    log: &std::path::Path,
) -> anyhow::Result<(String, String)> {
    let req = AgentRequest {
        prompt: prompt::parallel_member_prompt(&job.task, assignment),
        system: Some(prompt::role_context(member, &job.members)).filter(|s| !s.is_empty()),
        cwd,
        model: member.model.clone(),
        timeout,
        bypass: false,
    };
    if job.native_clients {
        let started = Instant::now();
        let answer = match member.cli {
            AgentKind::Dsh => {
                native::dsh::run(&req, log, &cancel, submitted, control, call, announce).await?
            }
            AgentKind::Codex => {
                let adapter = agent::resolve_adapter(member.cli, member.cli_path.as_deref())?;
                let cmd = adapter.build(&req)?;
                native::codex::run(
                    &cmd.program,
                    &req,
                    log,
                    control,
                    call,
                    &cancel,
                    announce,
                    submitted,
                )
                .await?
                .text
            }
            _ => anyhow::bail!("该成员不支持原生并行"),
        };
        return Ok((
            answer,
            format!("{:.1}s · 原生客户端", started.elapsed().as_secs_f64()),
        ));
    }
    let adapter = agent::resolve_adapter(member.cli, member.cli_path.as_deref())?;
    let cmd = adapter.build(&req)?;
    let out = process::run_with_cancel(&cmd, timeout, log, Some(cancel)).await?;
    read_headless_reply(&*adapter, &out, &req)
}

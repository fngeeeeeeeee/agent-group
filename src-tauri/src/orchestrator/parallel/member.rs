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
    if job.native_clients && !agent::supports_native_parallel(member.cli) {
        anyhow::bail!("该成员不支持原生并行");
    }
    let started = Instant::now();
    let prepared = agent::PreparedCall::prepare(member, &req, job.native_clients)?;
    let invocation = agent::Invocation {
        request: &req,
        log,
        cancel: &cancel,
        control,
        number: call,
    };
    // The scheduler uses submitted for native uncertainty only. A failed CLI stays retryable.
    let mut dispatched = false;
    let result = prepared
        .run(invocation, None, announce, &mut dispatched)
        .await;
    if job.native_clients {
        *submitted = dispatched;
        return result.map(|(answer, _)| {
            (
                answer,
                format!("{:.1}s · 原生客户端", started.elapsed().as_secs_f64()),
            )
        });
    }
    result
}

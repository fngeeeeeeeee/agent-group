use super::*;

pub(super) fn read_legacy(workspace: &Workspace) -> Result<Vec<Message>> {
    match fs::read_to_string(workspace.chat_path()) {
        Ok(md) => Ok(parse_legacy(&md)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e).context("无法读取旧版群聊记录 chat.md"),
    }
}

pub(super) fn parse_legacy(md: &str) -> Vec<Message> {
    let mut messages = Vec::<Message>::new();
    let mut date = md
        .lines()
        .nth(1)
        .and_then(|line| line.strip_prefix("- session: "))
        .and_then(|line| line.split_once(" | task: "))
        .and_then(|(stamp, _)| NaiveDateTime::parse_from_str(stamp, "%Y-%m-%dT%H:%M:%S").ok())
        .map(|stamp| stamp.date())
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(1970, 1, 1).unwrap());
    let mut previous_time = None;
    for line in md.lines().take_while(|line| *line != ARCHIVE_MARKER) {
        let header = line.strip_prefix("## ").and_then(|line| {
            let (stamp, author) = line.split_once(' ')?;
            let time = NaiveTime::parse_from_str(stamp, "%H:%M:%S").ok()?;
            (!author.is_empty()).then_some((time, author))
        });
        if let Some((time, author)) = header {
            if previous_time.is_some_and(|previous| time < previous) {
                date = date.succ_opt().unwrap_or(date);
            }
            previous_time = Some(time);
            let ts = Local
                .from_local_datetime(&date.and_time(time))
                .earliest()
                .map(|time| time.timestamp_millis())
                .unwrap_or_else(|| date.and_time(time).and_utc().timestamp_millis());
            let (kind, agent_id) = match author {
                "你" | "用户" => (MessageKind::User, None),
                "系统" => (MessageKind::System, None),
                name => {
                    let agent_id = match name {
                        "Claude" | "Claude Code" => Some(AgentKind::Claude),
                        "Codex" => Some(AgentKind::Codex),
                        "Antigravity" => Some(AgentKind::Agy),
                        "DeepSeek" | "DeepSeek Harness" => Some(AgentKind::Dsh),
                        _ => None,
                    };
                    (MessageKind::Agent, agent_id)
                }
            };
            messages.push(Message {
                kind,
                ts,
                from: author.into(),
                instance_id: None,
                agent_id,
                role: None,
                text: String::new(),
                meta: None,
                error: false,
            });
        } else if let Some(message) = messages.last_mut() {
            message.text.push_str(line);
            message.text.push('\n');
        }
    }
    for message in &mut messages {
        message.text = message.text.trim_matches('\n').to_owned();
    }
    messages
}

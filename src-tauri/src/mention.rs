//! 解析 agent 最终答复里的 @ 目标，并决定下一位执行者。

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub name: String,
    pub is_leader: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteReason {
    /// 明确 @ 了某个已存在的成员
    Mention,
    /// 没有可用的 @ 目标，兜底交给 Leader
    Fallback,
    /// Leader 宣布结束
    Done,
    /// @全体 广播，只提示不触发
    Broadcast,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Routing {
    /// None 表示不再有下一位（会话结束）
    pub target: Option<String>,
    pub reason: RouteReason,
    /// 需要插入聊天记录的系统提示
    pub note: Option<String>,
}

impl Routing {
    fn to(target: &str, reason: RouteReason) -> Self {
        Self { target: Some(target.to_string()), reason, note: None }
    }

    fn to_with_note(target: &str, reason: RouteReason, note: impl Into<String>) -> Self {
        Self { target: Some(target.to_string()), reason, note: Some(note.into()) }
    }
}

/// 取第一个非空行，@ 只在行首生效。
pub fn first_nonempty_line(text: &str) -> &str {
    text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("")
}

/// 从首个非空行提取行首的 @ 目标；没有则返回 None。
pub fn extract_target(text: &str) -> Option<String> {
    let line = first_nonempty_line(text);
    let rest = line.strip_prefix('@')?;
    let end = rest
        .char_indices()
        .find(|(_, c)| is_terminator(*c))
        .map(|(i, _)| i)
        .unwrap_or(rest.len());
    let token = &rest[..end];
    if token.is_empty() { None } else { Some(token.to_string()) }
}

fn is_terminator(c: char) -> bool {
    c.is_whitespace() || matches!(c, '@' | '，' | ',' | '：' | ':' | '。' | '、')
}

/// 根据发送者、其最终答复和群成员表，决定下一位。
pub fn route(sender: &str, text: &str, members: &[Member]) -> Routing {
    let leader = members
        .iter()
        .find(|m| m.is_leader)
        .map(|m| m.name.clone())
        .unwrap_or_default();
    let is_leader = sender == leader;
    let token = extract_target(text);

    match token {
        Some(t) if t == "done" => {
            if is_leader {
                Routing { target: None, reason: RouteReason::Done, note: None }
            } else {
                Routing::to_with_note(
                    &leader,
                    RouteReason::Fallback,
                    format!("{sender} 无权结束会话，已把 @done 转交 Leader"),
                )
            }
        }
        Some(t) if t == "all" || t == "全体" => Routing::to_with_note(
            &leader,
            RouteReason::Broadcast,
            format!("{sender} 发送了广播，广播不触发执行，交由 Leader 决定顺序"),
        ),
        Some(t) if t == sender => Routing::to_with_note(
            &leader,
            RouteReason::Fallback,
            format!("{sender} 不能 @ 自己，已转交 Leader"),
        ),
        Some(t) => match members.iter().find(|m| m.name == t) {
            Some(m) => Routing::to(&m.name, RouteReason::Mention),
            None => Routing::to_with_note(
                &leader,
                RouteReason::Fallback,
                format!("{sender} @ 了未知成员 {t}，已转交 Leader"),
            ),
        },
        None => Routing::to(&leader, RouteReason::Fallback),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn team() -> Vec<Member> {
        vec![
            Member { name: "Leader".into(), is_leader: true },
            Member { name: "成员A".into(), is_leader: false },
            Member { name: "成员B".into(), is_leader: false },
        ]
    }

    #[test]
    fn extracts_target_from_first_line_only() {
        assert_eq!(extract_target("@成员A 请做X\n@成员B 别的内容"), Some("成员A".into()));
        assert_eq!(extract_target("   \n\n@成员B 好"), Some("成员B".into()));
        assert_eq!(extract_target("没有 @ 的普通回复"), None);
        assert_eq!(extract_target(""), None);
    }

    #[test]
    fn stops_at_punctuation() {
        assert_eq!(extract_target("@成员A，请做X"), Some("成员A".into()));
        assert_eq!(extract_target("@成员B：做Y"), Some("成员B".into()));
        assert_eq!(extract_target("@成员A。"), Some("成员A".into()));
    }

    #[test]
    fn ignores_mentions_that_are_not_at_line_start() {
        assert_eq!(extract_target("好的，@成员A 你来做"), None);
    }

    #[test]
    fn leader_can_finish() {
        let r = route("Leader", "@done 任务完成", &team());
        assert_eq!(r.target, None);
        assert_eq!(r.reason, RouteReason::Done);
    }

    #[test]
    fn member_done_is_redirected_to_leader() {
        let r = route("成员A", "@done", &team());
        assert_eq!(r.target.as_deref(), Some("Leader"));
        assert_eq!(r.reason, RouteReason::Fallback);
        assert!(r.note.is_some());
    }

    #[test]
    fn broadcast_goes_to_leader_with_note() {
        let r = route("成员A", "@全体 请注意", &team());
        assert_eq!(r.target.as_deref(), Some("Leader"));
        assert_eq!(r.reason, RouteReason::Broadcast);
    }

    #[test]
    fn known_member_is_routed_directly() {
        let r = route("Leader", "@成员A 实现 todo.py", &team());
        assert_eq!(r.target.as_deref(), Some("成员A"));
        assert_eq!(r.reason, RouteReason::Mention);
        assert!(r.note.is_none());
    }

    #[test]
    fn unknown_member_falls_back_to_leader() {
        let r = route("Leader", "@成员C 做点事", &team());
        assert_eq!(r.target.as_deref(), Some("Leader"));
        assert_eq!(r.reason, RouteReason::Fallback);
        assert!(r.note.unwrap().contains("未知成员"));
    }

    #[test]
    fn self_mention_falls_back_to_leader() {
        let r = route("成员A", "@成员A 我自己继续", &team());
        assert_eq!(r.target.as_deref(), Some("Leader"));
        assert_eq!(r.reason, RouteReason::Fallback);
    }

    #[test]
    fn no_mention_falls_back_to_leader() {
        let r = route("成员A", "已完成 todo.py", &team());
        assert_eq!(r.target.as_deref(), Some("Leader"));
        assert_eq!(r.reason, RouteReason::Fallback);
        assert!(r.note.is_none());
    }
}

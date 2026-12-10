//! 每次调用前组装的 prompt。agent 无状态，靠读工作区文件补上下文。

use crate::mention::Member;
use crate::workspace::Workspace;

pub struct Incoming<'a> {
    pub from: &'a str,
    pub text: &'a str,
}

/// 群规：四个 CLI 共用的一段系统提示。
pub fn protocol_system(ws: &Workspace, members: &[Member], me: &str, leader: &str) -> String {
    let roster = members
        .iter()
        .map(|m| if m.is_leader { format!("{}（Leader）", m.name) } else { m.name.clone() })
        .collect::<Vec<_>>()
        .join("、");

    format!(
        "你正在参与一个多 AI 协作群聊，你的名字是「{me}」。群成员：{roster}。Leader 是「{leader}」。\n\
         工作目录就是当前目录，所有交付物直接写在里面。\n\
         群聊记录和任务板在 {chat} 与 {board}，动手前必须先读这两个文件了解上下文。\n\
         规则：\n\
         1. 每次回复的第一行必须是 @目标，只写一个目标，例如「@成员A 请实现 todo.py」。\n\
         2. 目标只能是群成员之一，或 {leader}。\n\
         3. 不要 @ 自己。不要假装别的成员说过话，也不要替别人写代码。\n\
         4. 严格只做分给你的那部分，做完在回复里说明改了哪些文件、验证结果如何。\n\
         5. 需要维护 {board} 时，把进展更新到对应小节（待办 / 进行中 / 已完成 / 阻塞）。\n",
        chat = ws.rel_chat(),
        board = ws.rel_taskboard(),
    )
}

/// Leader 的每轮 prompt：决定下一位，或用 @done 收尾。
pub fn leader_prompt(task: &str, incoming: &Incoming<'_>, call: u32, max_calls: u32) -> String {
    format!(
        "【总任务】{task}\n\n\
         【你收到的消息】来自「{from}」：\n{text}\n\n\
         【你的职责】你是 Leader，负责分派和收尾。请先读群聊记录与任务板，确认当前进度，然后：\n\
         - 如果还需要人干活：第一行写「@某个成员 具体要做什么」，其余内容写必要说明。\n\
         - 如果任务已全部完成并验证通过：第一行写「@done」，后面简述结论。\n\
         - 一次只派给一个成员，派活要具体、可验收。\n\n\
         【预算】已用 {call}/{max_calls} 次调用，请合理规划。\n",
        from = incoming.from,
        text = incoming.text,
    )
}

/// 成员的每轮 prompt：做完自己那部分，回报 Leader。
pub fn member_prompt(
    task: &str,
    me: &str,
    leader: &str,
    incoming: &Incoming<'_>,
) -> String {
    format!(
        "【总任务】{task}\n\n\
         【你收到的消息】来自「{from}」：\n{text}\n\n\
         【你的身份】你是群成员「{me}」，只负责消息里分给你的那部分。\n\
         请先读群聊记录与任务板，再看工作目录里已有的文件，避免重复劳动或覆盖别人的成果。\n\n\
         完成后直接动手改文件，然后在回复第一行写「@{leader} 汇报内容」。\n\
         如果分给你的任务依赖别人还没做的东西，就在汇报里说明阻塞点，不要自己去做别人的部分。\n",
        from = incoming.from,
        text = incoming.text,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn team() -> Vec<Member> {
        vec![
            Member { name: "Leader".into(), is_leader: true },
            Member { name: "成员A".into(), is_leader: false },
        ]
    }

    fn ws() -> Workspace {
        Workspace::new("C:/tmp/ws")
    }

    #[test]
    fn system_prompt_names_workspace_files() {
        let s = protocol_system(&ws(), &team(), "成员A", "Leader");
        assert!(s.contains(".group/chat.md"));
        assert!(s.contains(".group/任务板.md"));
        assert!(s.contains("Leader（Leader）"));
        assert!(s.contains("成员A"));
    }

    #[test]
    fn leader_prompt_carries_incoming_and_can_finish() {
        let p = leader_prompt("做 todo CLI", &Incoming { from: "成员A", text: "已完成第一部分" }, 3, 40);
        assert!(p.contains("做 todo CLI"));
        assert!(p.contains("已完成第一部分"));
        assert!(p.contains("@done"));
        assert!(p.contains("3/40"));
    }

    #[test]
    fn member_prompt_tells_who_to_report_to() {
        let p = member_prompt("做 todo CLI", "成员A", "Leader", &Incoming { from: "Leader", text: "@成员A 实现 todo.py" });
        assert!(p.contains("@Leader"));
        assert!(p.contains("成员A"));
        assert!(p.contains("@成员A 实现 todo.py"));
    }
}

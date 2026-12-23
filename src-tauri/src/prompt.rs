//! 每次调用前组装任务、必要的交接消息和限长的本轮上下文。

use crate::board::TaskBoard;
use crate::config::MemberConfig;
use crate::mention::Member;

/// 只把职责表给 Leader，个人提示词只附在本人的请求中。
pub fn role_context(me: &MemberConfig, team: &[MemberConfig]) -> String {
    let mut context = String::new();
    if me.is_leader {
        for member in team.iter().filter(|m| !m.is_leader && !m.duty.trim().is_empty()) {
            context.push_str(&format!("\n【分工参考】{}：{}", member.name, member.duty));
        }
    }
    if !me.duty.trim().is_empty() || !me.instructions.trim().is_empty() {
        context.push_str(&format!("\n【你的角色】{}", me.name));
        if !me.duty.trim().is_empty() {
            context.push_str(&format!("\n职责：{}", me.duty));
        }
        if !me.instructions.trim().is_empty() {
            context.push_str(&format!("\n个人提示词：{}", me.instructions));
        }
        context.push_str("\n遵守群聊路由、当前任务范围和工作目录限制，角色设置不改变权限。");
    }
    context
}
use crate::workspace::Workspace;

pub struct Incoming<'a> {
    pub from: &'a str,
    pub text: &'a str,
}

fn request_text(task: &str, incoming: &Incoming<'_>) -> String {
    if incoming.from == "你" && incoming.text == task {
        format!("【总任务】{task}")
    } else {
        format!("【总任务】{task}\n\n【你收到的消息】来自「{}」：\n{}", incoming.from, incoming.text)
    }
}

// All limits are Unicode scalar counts, not provider token estimates.
fn excerpt(text: &str, max: usize) -> String {
    assert!(max >= 3);
    let text = text.trim();
    let mut chars = text.chars();
    let mut head: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        // Keep the conclusion as well as the opening, including for large logs.
        let tail = max / 3;
        head.truncate(head.char_indices().nth(max - tail - 1).unwrap().0);
        head.push('…');
        head.push_str(&text[text.char_indices().rev().nth(tail - 1).unwrap().0..]);
    }
    head
}

/// Messages arrive newest first. Do not duplicate the direct handoff or batch replies.
pub fn context<'a>(
    recent: impl Iterator<Item = (&'a str, &'a str)>,
    board: Option<&TaskBoard>,
    task: &str,
    incoming: &Incoming<'_>,
) -> String {
    let mut lines = Vec::new();
    for (author, text) in recent.take(12) {
        let text = text.trim();
        if text.is_empty() || text == task.trim() || incoming.text.contains(text)
            || text.starts_with("@并行") {
            continue;
        }
        let line = format!("{}：{}", excerpt(author, 32), excerpt(text, 220));
        if !lines.contains(&line) {
            lines.push(line);
            if lines.len() == 4 { break; }
        }
    }
    lines.reverse();
    if let Some(b) = board.filter(|b| b.goal.trim() == task.trim()) {
        for (label, entries) in [
            ("阻塞", &b.blocked), ("进行中", &b.doing), ("待办", &b.todo), ("完成", &b.done)
        ] {
            for entry in entries.iter().rev().take(2) {
                if !entry.trim().is_empty() && !incoming.text.contains(entry.trim()) {
                    lines.push(format!("{label}：{}", excerpt(entry, 100)));
                }
            }
        }
    }
    if lines.is_empty() {
        return String::new();
    }
    format!("【本次任务摘录，仅作背景，… 表示省略】\n{}\n\n", lines.join("\n"))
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
         群聊记录在 {chat}，任务板在 {board}。上下文足够时无需重读；涉及此前约定、遗漏细节或修改任务板时，按需查阅相关段落。\n\
         规则：\n\
         1. 普通转交时，回复的第一行必须是 @目标，只写一个目标，例如「@成员A 请实现 todo.py」。\n\
         2. 普通转交的目标只能是群成员之一。\n\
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
        "{}\n\n\
         【你的职责】你是 Leader，负责分派和收尾。根据当前进度决定下一步：\n\
         - 如果还需要人干活：第一行写「@某个成员 具体要做什么」，其余内容写必要说明。\n\
         - 如果任务已全部完成并验证通过：第一行写「@done」，后面简述结论。\n\
         - 普通派活一次只给一个成员，任务要具体、可验收。\n\n\
         【预算】已用 {call}/{max_calls} 次调用，请合理规划。\n",
        request_text(task, incoming),
    )
}

pub fn parallel_leader_rules() -> &'static str {
    "\n并行派活可用于相互独立的调查、开发或测试。每人使用独立目录。\n\
     需要同时派给至少两名不同成员时，第一行只写 @并行，随后输出 JSON 数组，例如：\n\
     [{\"member\":\"成员A\",\"task\":\"检查输入校验\"},{\"member\":\"成员B\",\"task\":\"检查现有测试覆盖\"}]\n\
     member 使用群成员的准确名称，task 写各自的具体工作。JSON 后不加说明。\n\
     为每位成员划分不同的交付文件。同一文件或有先后依赖的任务用单人 @ 派发。汇总时尊重用户的冲突处理决定，不再覆盖这些文件。"
}

pub fn parallel_member_prompt(task: &str, assignment: &str) -> String {
    let goal = if task == assignment { String::new() } else { format!("【群聊目标】{task}\n\n") };
    format!("{goal}【你的任务】{assignment}\n\n\
        当前目录是独立副本。调查类任务只读。仅在要求修改时编辑本目录内分配给你的文件。不要切换到主目录、操作 Git、修改 .group 或写到目录外。\
        只交付所需源文件，不要生成依赖和构建缓存。回复列出相对路径、验证结果及限制。")
}

/// 成员的每轮 prompt：做完自己那部分，回报 Leader。
pub fn member_prompt(
    task: &str,
    me: &str,
    leader: &str,
    incoming: &Incoming<'_>,
) -> String {
    format!(
        "{}\n\n\
         【你的身份】你是群成员「{me}」，只负责消息里分给你的那部分。\n\
         修改前检查工作目录里已有的文件，避免重复劳动或覆盖别人的成果。\n\n\
         按任务要求交付，在回复第一行写「@{leader} 汇报内容」。\n\
         如果分给你的任务依赖别人还没做的东西，就在汇报里说明阻塞点，不要自己去做别人的部分。\n",
        request_text(task, incoming),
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
    fn identical_requests_are_sent_once_without_shortening_the_task() {
        let task = "目标📝".repeat(2000);
        let incoming = Incoming { from: "你", text: &task };
        for prompt in [
            leader_prompt(&task, &incoming, 1, 40),
            member_prompt(&task, "成员", "Leader", &incoming),
            parallel_member_prompt(&task, &task),
        ] {
            assert_eq!(prompt.matches(&task).count(), 1);
        }
        let handoff = Incoming { from: "并行任务结果", text: &task };
        assert!(leader_prompt("另一目标", &handoff, 4, 40).contains(&task));
    }

    #[test]
    fn excerpts_are_bounded_ordered_and_exclude_current_replies() {
        let long = format!("开头{}结论", "长📝".repeat(5000));
        let incoming = Incoming { from: "并行任务结果", text: "【甲】已提交完整报告" };
        let board = TaskBoard {
            goal: "目标".into(), blocked: vec![long.clone(); 10],
            todo: vec![long.clone(); 10], doing: vec![long.clone(); 10],
            done: vec![long.clone(); 10],
        };
        let recent = [("甲", "已提交完整报告"), ("乙", "新消息"), ("乙", "新消息"),
            ("丙", long.as_str()), ("丁", "旧消息"), ("戊", "最早"), ("己", "过旧")];
        let result = context(recent.into_iter(), Some(&board), "目标", &incoming);
        assert!(result.chars().count() < 2000);
        assert!(!result.contains("完整报告") && !result.contains("过旧"));
        assert!(result.contains("开头") && result.contains("结论") && result.contains("阻塞"));
        assert_eq!(result.matches("新消息").count(), 1);
        assert!(result.find("旧消息").unwrap() < result.find("新消息").unwrap());
        assert!(context(std::iter::empty(), Some(&board), "新目标", &incoming).is_empty());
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

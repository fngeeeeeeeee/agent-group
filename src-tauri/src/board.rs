//! `.group/任务板.md` 的解析。agent 直接改文件里的小节，界面靠这里读回来。

use serde::Serialize;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct TaskBoard {
    pub goal: String,
    pub todo: Vec<String>,
    pub doing: Vec<String>,
    pub done: Vec<String>,
    pub blocked: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Goal,
    Todo,
    Doing,
    Done,
    Blocked,
    Ignored,
}

fn section_of(title: &str) -> Section {
    let t = title
        .trim()
        .trim_end_matches([':', '：'])
        .trim()
        .to_lowercase();
    match t.as_str() {
        "目标" | "goal" | "goals" => Section::Goal,
        "待办" | "待办事项" | "todo" | "to do" => Section::Todo,
        "进行中" | "doing" | "in progress" | "in-progress" => Section::Doing,
        "已完成" | "done" | "completed" => Section::Done,
        "阻塞" | "阻塞项" | "blocked" => Section::Blocked,
        _ => Section::Ignored,
    }
}

/// 只有二级标题算小节边界；更深的小标题跳过，不打断当前小节。
fn heading(line: &str) -> Option<&str> {
    let level = line.chars().take_while(|c| *c == '#').count();
    (level == 2).then(|| line[level..].trim())
}

/// 去掉列表符号和勾选框，返回纯文本；空行、分隔线、代码围栏等返回 None。
fn item_text(line: &str) -> Option<String> {
    let mut s = line.trim();
    if s.is_empty()
        || s.starts_with(|c: char| matches!(c, '#' | '>' | '|' | '`'))
        || s.starts_with("<!--")
        || s.chars().all(|c| c == '-' || c == '*' || c == '_' || c == ' ')
    {
        return None;
    }

    for marker in ["- ", "* ", "+ "] {
        if let Some(rest) = s.strip_prefix(marker) {
            s = rest.trim_start();
            break;
        }
    }

    // 勾选框：[ ] / [x] / [X]，已完成小节里也可能写 [x]
    for box_mark in ["[ ] ", "[x] ", "[X] "] {
        if let Some(rest) = s.strip_prefix(box_mark) {
            s = rest.trim_start();
            break;
        }
    }

    // 有序列表：1. / 1) / 1、
    let digits = s.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 {
        let rest = &s[digits..];
        for sep in [". ", ") ", "、"] {
            if let Some(r) = rest.strip_prefix(sep) {
                s = r.trim_start();
                break;
            }
        }
    }

    let s = s.trim_end_matches([';', '；']).trim();
    (!s.is_empty()).then(|| s.to_string())
}

pub fn parse(md: &str) -> TaskBoard {
    let mut out = TaskBoard::default();
    let mut section = Section::Ignored;
    let mut goal: Vec<String> = Vec::new();
    let mut in_code = false;

    for line in md.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        if let Some(title) = heading(line) {
            section = section_of(title);
            continue;
        }
        let Some(text) = item_text(line) else { continue };
        match section {
            Section::Goal => goal.push(text),
            Section::Todo => out.todo.push(text),
            Section::Doing => out.doing.push(text),
            Section::Done => out.done.push(text),
            Section::Blocked => out.blocked.push(text),
            Section::Ignored => {}
        }
    }

    out.goal = goal.join(" ");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_template() {
        let md = "# 任务板\n\n## 目标\n实现 todo CLI\n\n## 状态\n进行中\n\n## 待办\n- 补测试\n\n## 进行中\n- 写四个子命令\n\n## 已完成\n\n## 阻塞\n\n## 决策\n用 argparse\n";
        let b = parse(md);
        assert_eq!(b.goal, "实现 todo CLI");
        assert_eq!(b.todo, vec!["补测试"]);
        assert_eq!(b.doing, vec!["写四个子命令"]);
        assert!(b.done.is_empty() && b.blocked.is_empty());
    }

    #[test]
    fn parses_checkboxes_and_numbered_items() {
        let md = "## 待办\n- [ ] 写 README\n1. 补 pytest\n* 更新依赖\n[ ] 没有短横线也行\n";
        let b = parse(md);
        assert_eq!(b.todo, vec!["写 README", "补 pytest", "更新依赖", "没有短横线也行"]);
    }

    #[test]
    fn accepts_english_heads_and_moves_items() {
        let md = "## Goal\nShip it\n## Doing\n- code\n## Done\n- [x] plan\n## Blocked\n- license\n";
        let b = parse(md);
        assert_eq!(b.goal, "Ship it");
        assert_eq!(b.doing, vec!["code"]);
        assert_eq!(b.done, vec!["plan"]);
        assert_eq!(b.blocked, vec!["license"]);
    }

    #[test]
    fn ignores_noise_and_empty_input() {
        let b = parse("");
        assert_eq!(b, TaskBoard::default());

        let md = "## 待办\n---\n- \n```\nlet x = 1;\n```\n## 状态\n进行中\n";
        let b = parse(md);
        assert!(b.todo.is_empty(), "分隔线、空条目、代码块都不算任务");
        assert!(b.goal.is_empty());
    }

    #[test]
    fn multi_line_goal_is_joined() {
        let b = parse("## 目标\n做一个 todo CLI\n支持 add / list\n");
        assert_eq!(b.goal, "做一个 todo CLI 支持 add / list");
    }
}

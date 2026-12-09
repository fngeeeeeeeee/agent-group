import type { ChatMessage, CliStatus, TaskBoard, TurnInfo, Usage } from "./types";

// 只在浏览器预览界面时使用（真正跑在 Tauri 里时不会走到这里）
export const MOCK_CLIS: CliStatus[] = [
  {
    kind: "claude",
    label: "Claude Code",
    program: "C:\\Users\\24801\\AppData\\Roaming\\npm\\claude.cmd",
    version: "2.1.218",
    ok: true,
    detail: "2.1.218",
  },
  {
    kind: "codex",
    label: "Codex CLI",
    program: "C:\\Users\\24801\\AppData\\Roaming\\npm\\codex.cmd",
    version: "codex-cli 0.145.0",
    ok: true,
    detail: "0.145.0",
  },
  {
    kind: "agy",
    label: "Antigravity CLI",
    program: "C:\\Users\\24801\\AppData\\Local\\antigravity\\agy.exe",
    version: "agy 0.4.2",
    ok: true,
    detail: "0.4.2",
  },
  {
    kind: "dsh",
    label: "DeepSeek Harness",
    program: null,
    version: null,
    ok: false,
    detail: "未安装，可先自行安装或手动指定路径",
  },
];

const now = Date.now();

export const MOCK_MESSAGES: ChatMessage[] = [
  {
    id: "m1",
    ts: now - 1000 * 60 * 6,
    kind: "system",
    from: "系统",
    text: "会话已开始 · Leader：Claude · 成员：Codex、Antigravity",
  },
  {
    id: "m2",
    ts: now - 1000 * 60 * 6 + 2000,
    kind: "user",
    from: "你",
    text: "给 todo CLI 补齐 add / list / done / rm 四个子命令，验收 pytest 全绿。",
  },
  {
    id: "m3",
    ts: now - 1000 * 60 * 5,
    kind: "agent",
    from: "Claude",
    agent: "claude",
    role: "leader",
    text:
      "@Codex 先读 .group/chat.md 和任务板。目标：把 todo/cli.py 的四个子命令补齐（add / list / done / rm），写完把任务板那一条挪到已完成。",
    meta: "4.2s · 退出码 0",
  },
  {
    id: "m4",
    ts: now - 1000 * 60 * 3,
    kind: "agent",
    from: "Codex",
    agent: "codex",
    role: "member",
    text:
      "@Claude 四个子命令写好了，argparse 实现，`python -m todo add 买牛奶` 能跑通。任务板已更新，建议下一步补测试。",
    meta: "38.6s · 退出码 0",
  },
  {
    id: "m5",
    ts: now - 1000 * 60 * 2,
    kind: "agent",
    from: "Claude",
    agent: "claude",
    role: "leader",
    text:
      "@Antigravity 接口定稿了。按 `id|状态|内容` 的定宽表格写 pytest，覆盖 add / list / done / rm 四条路径，别改实现。",
    meta: "3.1s · 退出码 0",
  },
  {
    id: "m6",
    ts: now - 1000 * 60 * 1,
    kind: "agent",
    from: "Antigravity",
    agent: "agy",
    role: "member",
    text: "@Claude 测试补齐，pytest 6 passed。README 里加了一段用法示例。",
    meta: "21.4s · 退出码 0",
  },
  {
    id: "m7",
    ts: now - 1000 * 45,
    kind: "agent",
    from: "Claude",
    agent: "claude",
    role: "leader",
    text:
      "@done 任务完成：四个子命令可用，pytest 6 passed，README 已更新。交付物都在工作区里。",
    meta: "2.8s · 退出码 0",
  },
];

export const MOCK_BOARD: TaskBoard = {
  goal: "给 todo CLI 补齐 add / list / done / rm 四个子命令，验收 pytest 全绿。",
  todo: [],
  doing: [],
  done: ["实现四个子命令", "补 pytest 测试", "更新 README 用法"],
  blocked: [],
};

export const MOCK_USAGE: Usage = { rounds: 3, calls: 5, elapsedSec: 312 };

export const MOCK_TURN: TurnInfo = {
  from: "claude",
  to: null,
  round: 3,
  call: 5,
  reason: "done",
};

import { EMPTY_BOARD, EMPTY_USAGE, initialMembers } from "./types";
import type { ChatMessage, CliStatus, Group, TaskBoard, TurnInfo, Usage } from "./types";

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

function group(over: Partial<Group> & { id: string; name: string; workspace: string }): Group {
  const now = Date.now();
  return {
    members: initialMembers(),
    draft: "",
    messages: [],
    session: "idle",
    canRetry: false,
    usage: { ...EMPTY_USAGE },
    board: { ...EMPTY_BOARD, todo: [], doing: [], done: [], blocked: [] },
    turn: null,
    runtime: { claude: "idle", codex: "idle", agy: "idle", dsh: "idle" },
    createdAt: now,
    updatedAt: now,
    ...over,
  };
}

const membersA = initialMembers();
membersA.claude = { joined: true, role: "leader" };
membersA.codex = { joined: true, role: "member" };
membersA.agy = { joined: true, role: "member" };

const membersB = initialMembers();
membersB.codex = { joined: true, role: "leader" };
membersB.agy = { joined: true, role: "member" };

// 两个群，成员和文件夹都不同，用来演示互不串台
export const MOCK_GROUPS: Group[] = [
  group({
    id: "demo-1",
    name: "",
    workspace: "D:\\work\\todo-cli",
    members: membersA,
    messages: MOCK_MESSAGES,
    session: "done",
    usage: MOCK_USAGE,
    board: MOCK_BOARD,
    turn: MOCK_TURN,
    updatedAt: now - 1000 * 45,
  }),
  group({
    id: "demo-2",
    name: "修 bug 小分队",
    workspace: "D:\\work\\design-review",
    members: membersB,
    messages: [
      {
        id: "b1",
        ts: now - 1000 * 60 * 60 * 26,
        kind: "system",
        from: "系统",
        text: "会话已开始 · Leader：Codex · 成员：Antigravity",
      },
      {
        id: "b2",
        ts: now - 1000 * 60 * 60 * 26 + 3000,
        kind: "agent",
        from: "Codex",
        agent: "codex",
        role: "leader",
        text: "@Antigravity 首页在 1440 宽下右栏会挤掉图表，先量一下是哪一层没收缩。",
        meta: "6.1s · 退出码 0",
      },
      {
        id: "b3",
        ts: now - 1000 * 60 * 60 * 26 + 9000,
        kind: "agent",
        from: "Antigravity",
        agent: "agy",
        role: "member",
        text: "@Codex 是 grid 里那列写死了 320px，改成 minmax(0, 1fr) 就不挤了。",
        meta: "18.4s · 退出码 0",
      },
    ],
    session: "done",
    usage: { rounds: 1, calls: 2, elapsedSec: 24 },
    board: {
      goal: "修掉首页在窄屏下的布局挤压",
      todo: [],
      doing: [],
      done: ["定位到写死的列宽", "改成 minmax(0, 1fr)"],
      blocked: [],
    },
    turn: { from: "agy", to: "codex", round: 1, call: 2, reason: "mention" },
    updatedAt: now - 1000 * 60 * 60 * 26,
  }),
];

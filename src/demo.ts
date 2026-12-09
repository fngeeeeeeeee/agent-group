import { AGENTS } from "./types";
import type {
  AgentKind,
  AgentRuntime,
  ChatMessage,
  SessionState,
  TaskBoard,
  TurnInfo,
  Usage,
} from "./types";

// 浏览器里预览界面时，用它把一整轮群聊演给你看。
// 真正跑在 Tauri 里时不会走到这里——那边由 Rust 调度器发事件。

export type DemoEmit = {
  message: (m: Omit<ChatMessage, "id">) => void;
  state: (s: SessionState) => void;
  turn: (t: TurnInfo) => void;
  usage: (u: Usage) => void;
  agent: (k: AgentKind, s: AgentRuntime) => void;
  board: (b: TaskBoard) => void;
};

export type DemoCtl = { paused: boolean; stopped: boolean };

class Stopped extends Error {}

async function tick(ms: number, ctl: DemoCtl) {
  let left = ms;
  while (left > 0) {
    if (ctl.stopped) throw new Stopped();
    const slice = Math.min(left, 60);
    await new Promise((r) => setTimeout(r, slice));
    if (!ctl.paused) left -= slice;
  }
}

export async function runDemo(goal: string, e: DemoEmit, ctl: DemoCtl) {
  const t0 = Date.now();
  let calls = 0;
  let rounds = 0;

  const board: TaskBoard = {
    goal,
    todo: ["实现四个子命令", "补 pytest 测试", "更新 README 用法"],
    doing: [],
    done: [],
    blocked: [],
  };
  const flushBoard = () =>
    e.board({
      goal: board.goal,
      todo: [...board.todo],
      doing: [...board.doing],
      done: [...board.done],
      blocked: [...board.blocked],
    });
  const usage = (): Usage => ({
    rounds,
    calls,
    elapsedSec: Math.round((Date.now() - t0) / 1000),
  });
  const say = (
    cli: AgentKind,
    text: string,
    secs: number,
    role: "leader" | "member",
  ) => {
    calls += 1;
    e.message({
      ts: Date.now(),
      kind: "agent",
      from: AGENTS[cli].name,
      agent: cli,
      role,
      text,
      meta: `${secs.toFixed(1)}s · 退出码 0`,
    });
    e.usage(usage());
  };

  try {
    e.state("running");
    e.agent("claude", "running");
    flushBoard();
    await tick(700, ctl);

    // Leader 拆解并派活
    rounds += 1;
    say(
      "claude",
      "@Codex 先读 .group/chat.md 和任务板。目标：把 todo/cli.py 的四个子命令补齐（add / list / done / rm），写完把任务板那一条挪到已完成。",
      4.2,
      "leader",
    );
    e.turn({ from: "claude", to: "codex", round: rounds, call: calls, reason: "user" });
    e.agent("claude", "idle");
    e.agent("codex", "running");
    board.todo = ["补 pytest 测试", "更新 README 用法"];
    board.doing = ["实现四个子命令"];
    flushBoard();
    await tick(1900, ctl);

    say(
      "codex",
      "@Claude 四个子命令写好了，argparse 实现，`python -m todo add 买牛奶` 能跑通。任务板已更新，建议下一步补测试。",
      38.6,
      "member",
    );
    e.turn({ from: "codex", to: "claude", round: rounds, call: calls, reason: "mention" });
    e.agent("codex", "idle");
    e.agent("claude", "running");
    board.doing = ["补 pytest 测试"];
    board.done = ["实现四个子命令"];
    flushBoard();
    await tick(1400, ctl);

    rounds += 1;
    say(
      "claude",
      "@Antigravity 接口定稿了。按 `id|状态|内容` 的定宽表格写 pytest，覆盖 add / list / done / rm 四条路径，别改实现。",
      3.1,
      "leader",
    );
    e.turn({ from: "claude", to: "agy", round: rounds, call: calls, reason: "mention" });
    e.agent("claude", "idle");
    e.agent("agy", "running");
    await tick(2200, ctl);

    say(
      "agy",
      "@Claude 测试补齐，pytest 6 passed。README 里加了一段用法示例。",
      21.4,
      "member",
    );
    e.turn({ from: "agy", to: "claude", round: rounds, call: calls, reason: "mention" });
    e.agent("agy", "idle");
    e.agent("claude", "running");
    board.todo = [];
    board.doing = [];
    board.done = ["实现四个子命令", "补 pytest 测试", "更新 README 用法"];
    flushBoard();
    await tick(1100, ctl);

    rounds += 1;
    say(
      "claude",
      "@done 任务完成：四个子命令可用，pytest 6 passed，README 已更新。交付物都在工作区里。",
      2.8,
      "leader",
    );
    e.turn({ from: "claude", to: null, round: rounds, call: calls, reason: "done" });
    e.agent("claude", "idle");
    flushBoard();
    e.state("done");
  } catch (err) {
    if (err instanceof Stopped) {
      e.agent("claude", "idle");
      e.agent("codex", "idle");
      e.agent("agy", "idle");
      e.message({
        ts: Date.now(),
        kind: "system",
        from: "系统",
        text: "会话已终止，已经写进工作区的文件都保留着。",
      });
      e.state("stopped");
      return;
    }
    throw err;
  }
}

export type AgentKind = "claude" | "codex" | "agy" | "dsh";

export const KINDS: AgentKind[] = ["claude", "codex", "agy", "dsh"];

export const AGENTS: Record<AgentKind, { name: string; cli: string; color: string }> = {
  claude: { name: "Claude", cli: "Claude Code", color: "#52627F" },
  codex: { name: "Codex", cli: "Codex CLI", color: "#4A7A55" },
  agy: { name: "Antigravity", cli: "Antigravity CLI", color: "#8A5A3C" },
  dsh: { name: "DeepSeek", cli: "DeepSeek Harness", color: "#6B5C86" },
};

export type CliStatus = {
  account?: string | null;
  kind: AgentKind;
  label: string;
  program: string | null;
  version: string | null;
  ok: boolean;
  detail: string;
};

export type Role = "leader" | "member";

export type MemberState = {
  joined: boolean;
  role: Role;
  model?: string | null;
  cli_path?: string | null;
};

export type ChatMessage = {
  id: string;
  ts: number;
  kind: "user" | "agent" | "system";
  from: string;
  agent?: AgentKind;
  role?: Role;
  text: string;
  meta?: string;
  error?: boolean;
};

export type SessionState =
  | "idle"
  | "running"
  | "paused"
  | "done"
  | "stopped"
  | "error"
  | "waiting_decision"
  | "interrupted";

export type AgentRuntime = "idle" | "running" | "error" | "done";

export type Limits = {
  max_rounds: number;
  max_calls: number;
  per_call_timeout_secs: number;
  max_duration_secs: number;
};

export const DEFAULT_LIMITS: Limits = {
  max_rounds: 12,
  max_calls: 40,
  per_call_timeout_secs: 600,
  max_duration_secs: 7200,
};

export type TaskBoard = {
  goal: string;
  todo: string[];
  doing: string[];
  done: string[];
  blocked: string[];
};

export const EMPTY_BOARD: TaskBoard = {
  goal: "",
  todo: [],
  doing: [],
  done: [],
  blocked: [],
};

export type TurnReason = "mention" | "fallback" | "user" | "done" | "thinking";

export type TurnInfo = {
  from: AgentKind;
  to: AgentKind | null;
  round: number;
  call: number;
  reason: TurnReason;
};

export type Usage = { rounds: number; calls: number; elapsedSec: number };

export const EMPTY_USAGE: Usage = { rounds: 0, calls: 0, elapsedSec: 0 };

export type MemberConfig = {
  name: string;
  cli: AgentKind;
  is_leader: boolean;
  model?: string | null;
  cli_path?: string | null;
};

export type GroupConfig = {
  id: string;
  name: string;
  workspace: string | null;
  members: MemberConfig[];
};

export type Config = {
  groups: GroupConfig[];
  active_group_id: string | null;
  limits: Limits;
  bypass_permissions: boolean;
  native_clients?: boolean;
};

export type NativeSession = {
  agent: AgentKind;
  session_id: string;
  turn_id: string;
  call: number;
  phase: "running" | "taken_over" | "ready";
  label?: string;
};

// 桌面版从会话存档恢复消息和会话状态，从工作区读取任务板。
export type ParallelTask = {
  attempt: number;
  started_ms?: number | null;
  elapsed_ms?: number | null;
  log?: string | null;
  reply?: string | null;
  delivery?: {
    directory: string;
    git: boolean;
    changes: { path: string; before: string | null; after: string | null }[];
    applied: string[];
    conflicts: string[];
    reviewed: boolean;
  } | null;
  id: string;
  member: string;
  task: string;
  state: "queued" | "running" | "succeeded" | "failed" | "cancelled" | "unconfirmed";
  detail: string | null;
};

export type Group = {
  id: string;
  name: string;
  workspace: string;
  members: Record<AgentKind, MemberState>;
  draft: string;
  messages: ChatMessage[];
  session: SessionState;
  canRetry: boolean;
  parallelTasks?: ParallelTask[];
  archivedBatch?: boolean;
  native?: NativeSession | null;
  nativeArchived?: boolean;
  usage: Usage;
  board: TaskBoard;
  turn: TurnInfo | null;
  runtime: Record<AgentKind, AgentRuntime>;
  createdAt: number;
  updatedAt: number;
};

export function workspaceLocked(group: Group): boolean {
  return group.session === "running" || group.session === "paused"
    || group.session === "waiting_decision" || Boolean(group.nativeArchived);
}

export type RunOnceResult = {
  text: string;
  log: string;
  exit: number | null;
  timed_out: boolean;
  secs: number;
};

export type GroupHistory = {
  parallel_tasks: ParallelTask[];
  archived_batch: boolean;
  state: SessionState;
  can_retry: boolean;
  pending_native?: NativeSession | null;
  messages: (Pick<ChatMessage, "kind" | "ts" | "from" | "text"> & {
    agent_id: AgentKind | null;
    role: Role | null;
    meta: string | null;
    error: boolean;
  })[];
  usage: { rounds: number; calls: number; elapsed_secs: number };
  turn: TurnInfo | null;
};

// ---- 桌面模式：发给 Rust 编排器的会话描述 ----

export type ChatStart = {
  group_id: string;
  workspace: string;
  task: string;
  members: MemberConfig[];
  max_rounds: number;
  max_calls: number;
  per_call_timeout_secs: number;
  max_duration_secs: number;
  bypass: boolean;
  native_clients: boolean;
};

export type ChatRetry = Omit<ChatStart, "task">;

// 编排器通过 agent-group:event 推来的事件，字段名与 Rust 侧一致
export type GroupEvent =
  | { kind: "state"; group_id: string; state: SessionState; can_retry: boolean }
  | { kind: "parallel"; group_id: string; tasks: ParallelTask[] }
  | { kind: "native"; group_id: string; session: NativeSession | null }
  | {
      kind: "message";
      group_id: string;
      from: string;
      agent: AgentKind | null;
      role: Role | null;
      text: string;
      meta: string | null;
      error: boolean;
    }
  | {
      kind: "turn";
      group_id: string;
      from: AgentKind;
      to: AgentKind | null;
      round: number;
      call: number;
      reason: TurnReason;
    }
  | {
      kind: "usage";
      group_id: string;
      rounds: number;
      calls: number;
      elapsed_secs: number;
    }
  | {
      kind: "agent";
      group_id: string;
      agent: AgentKind;
      state: AgentRuntime;
    }
  | {
      kind: "board";
      group_id: string;
      board: TaskBoard;
    };

export function initialMembers(): Record<AgentKind, MemberState> {
  return {
    claude: { joined: false, role: "member" },
    codex: { joined: false, role: "member" },
    agy: { joined: false, role: "member" },
    dsh: { joined: false, role: "member" },
  };
}

// 没起名字的群按成员名拼一个，像「Claude、Codex 和 Antigravity」
export function suggestName(kinds: AgentKind[]): string {
  const names = kinds.map((k) => AGENTS[k].name);
  if (names.length === 0) return "新群聊";
  if (names.length === 1) return names[0];
  return `${names.slice(0, -1).join("、")} 和 ${names[names.length - 1]}`;
}

export function groupName(g: Group): string {
  if (g.name.trim()) return g.name;
  return suggestName(KINDS.filter((k) => g.members[k].joined));
}

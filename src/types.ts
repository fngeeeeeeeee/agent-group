export type AgentKind = "claude" | "codex" | "agy" | "dsh";

export const KINDS: AgentKind[] = ["claude", "codex", "agy", "dsh"];

export const AGENTS: Record<AgentKind, { name: string; cli: string; color: string }> = {
  claude: { name: "Claude", cli: "Claude Code", color: "#52627F" },
  codex: { name: "Codex", cli: "Codex CLI", color: "#4A7A55" },
  agy: { name: "Antigravity", cli: "Antigravity CLI", color: "#8A5A3C" },
  dsh: { name: "DeepSeek", cli: "DeepSeek Harness", color: "#6B5C86" },
};

export type CliStatus = {
  kind: AgentKind;
  label: string;
  program: string | null;
  version: string | null;
  ok: boolean;
  detail: string;
};

export type Role = "leader" | "member";

export type MemberState = { joined: boolean; role: Role };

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

export type SessionState = "idle" | "running" | "paused" | "done" | "stopped" | "error";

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

export type TurnReason = "mention" | "fallback" | "user" | "done";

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

export type Config = {
  workspace: string | null;
  members: MemberConfig[];
  limits: Limits;
  bypass_permissions: boolean;
};

export type RunOnceResult = {
  text: string;
  log: string;
  exit: number | null;
  timed_out: boolean;
  secs: number;
};

export function initialMembers(): Record<AgentKind, MemberState> {
  return {
    claude: { joined: false, role: "member" },
    codex: { joined: false, role: "member" },
    agy: { joined: false, role: "member" },
    dsh: { joined: false, role: "member" },
  };
}

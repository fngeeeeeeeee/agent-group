import { EMPTY_BOARD, EMPTY_USAGE, initialMembers } from "../types";
import type { AgentKind, AgentRuntime, ChatRetry, Group, Limits, MemberConfig } from "../types";

let seq = 0;
export const nextMsgId = () => `m${Date.now().toString(36)}-${seq++}`;
export const nextGroupId = () => `g${Date.now().toString(36)}-${seq++}`;

export const idleRuntime = (): Record<AgentKind, AgentRuntime> => ({
  claude: "idle",
  codex: "idle",
  agy: "idle",
  dsh: "idle",
});

export function emptyGroup(o: {
  id: string;
  name: string;
  workspace?: string;
  members?: MemberConfig[];
}): Group {
  const now = Date.now();
  return {
    id: o.id,
    name: o.name,
    workspace: o.workspace ?? "",
    members: o.members ?? initialMembers(),
    draft: "",
    messages: [],
    session: "idle",
    canRetry: false,
    usage: { ...EMPTY_USAGE },
    board: { ...EMPTY_BOARD, todo: [], doing: [], done: [], blocked: [] },
    turn: null,
    runtime: idleRuntime(),
    createdAt: now,
    updatedAt: now,
  };
}


export function chatOptions(group: Group, limits: Limits, bypass: boolean, nativeClients: boolean): ChatRetry {
  return {
    group_id: group.id,
    workspace: group.workspace,
    members: group.members,
    ...limits,
    bypass,
    native_clients: nativeClients,
  };
}

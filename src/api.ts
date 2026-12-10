import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import type {
  AgentKind,
  ChatStart,
  CliStatus,
  Config,
  GroupEvent,
  RunOnceResult,
  TaskBoard,
} from "./types";

// 在浏览器里预览界面时没有 Tauri 注入，用它决定是否走演示数据
export const IS_TAURI =
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export function detectClis(): Promise<CliStatus[]> {
  return invoke<CliStatus[]>("detect_clis");
}

export async function pickWorkspace(): Promise<string | null> {
  const picked = await open({ directory: true, multiple: false });
  return typeof picked === "string" ? picked : null;
}

export function loadConfig(): Promise<Config> {
  return invoke<Config>("load_config");
}

export function saveConfig(config: Config): Promise<void> {
  return invoke<void>("save_config", { cfg: config });
}

export function openWorkspace(path: string): Promise<void> {
  return invoke<void>("open_workspace", { path });
}

export function readBoard(workspace: string): Promise<TaskBoard> {
  return invoke<TaskBoard>("read_board", { workspace });
}

export function startChat(job: ChatStart): Promise<void> {
  return invoke<void>("start_chat", { job });
}

export function pauseChat(groupId: string): Promise<void> {
  return invoke<void>("pause_chat", { groupId });
}

export function resumeChat(groupId: string): Promise<void> {
  return invoke<void>("resume_chat", { groupId });
}

export function stopChat(groupId: string): Promise<void> {
  return invoke<void>("stop_chat", { groupId });
}

export function onGroupEvent(handler: (e: GroupEvent) => void): Promise<() => void> {
  return listen<GroupEvent>("agent-group:event", (ev) => handler(ev.payload));
}

export function runOnce(o: {
  kind: AgentKind;
  prompt: string;
  cwd: string;
  bypass: boolean;
  timeoutSecs: number;
}): Promise<RunOnceResult> {
  return invoke<RunOnceResult>("run_once", {
    kind: o.kind,
    prompt: o.prompt,
    cwd: o.cwd,
    bypass: o.bypass,
    model: null,
    timeoutSecs: o.timeoutSecs,
  });
}

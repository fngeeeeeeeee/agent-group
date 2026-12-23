import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import type {
  AgentKind,
  ChatRetry,
  ChatStart,
  CliStatus,
  Config,
  GroupEvent,
  GroupHistory,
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

export function agentCapabilities(kind: AgentKind, verify: boolean, path?: string | null, model?: string | null): Promise<string> {
  return invoke("agent_capabilities", { kind, verify, path: path ?? null, model: model ?? null });
}

export async function pickCliPath(kind: AgentKind, currentPath?: string | null) {
  const picked = await open({
    title: kind === "codex" ? "选择 Codex.exe 桌面程序或 Codex CLI"
      : kind === "dsh" ? "选择 DeepSeek Harness.exe 或 dsh 命令行程序"
      : "选择 CLI 可执行文件",
    defaultPath: currentPath ?? undefined,
    filters: [{ name: "可执行文件", extensions: ["exe", "cmd", "bat", "com"] }],
  });
  if (typeof picked !== "string") return null;
  return checkCliPath(kind, picked);
}

export function checkCliPath(kind: AgentKind, path: string) {
  return invoke<{ path: string; account: string | null }>("check_cli_path", { path, kind });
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

export function readBoard(workspace: string, groupId: string): Promise<TaskBoard> {
  return invoke<TaskBoard>("read_board", { workspace, groupId });
}

export function loadGroupHistory(groupId: string, workspace: string): Promise<GroupHistory> {
  return invoke<GroupHistory>("load_group_history", { groupId, workspace });
}

export function startChat(job: ChatStart): Promise<void> {
  return invoke<void>("start_chat", { job });
}

export function retryChat(request: ChatRetry): Promise<void> {
  return invoke<void>("retry_chat", { request });
}

export function resumeBatch(request: ChatRetry, taskId: string): Promise<void> {
  return invoke<void>("resume_batch", { request, taskId });
}

export function retryParallelTask(groupId: string, taskId: string): Promise<void> {
  return invoke<void>("retry_parallel_task", { groupId, taskId });
}

export function pauseChat(groupId: string): Promise<void> {
  return invoke<void>("pause_chat", { groupId });
}

export function resumeChat(groupId: string): Promise<void> {
  return invoke<void>("resume_chat", { groupId });
}

export function openNativeChat(groupId: string, sessionId: string, takeover: boolean): Promise<void> {
  return invoke<void>("open_native_chat", { groupId, sessionId, takeover });
}

export function handbackNativeChat(groupId: string, sessionId: string, turnId: string): Promise<void> {
  return invoke<void>("handback_native_chat", { groupId, sessionId, turnId });
}

export function recoverNativeChat(request: ChatRetry, sessionId: string, turnId: string): Promise<void> {
  return invoke<void>("recover_native_chat", { request, sessionId, turnId });
}

export function endNativeFailure(groupId: string): Promise<void> {
  return invoke<void>("end_native_failure", { groupId });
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

export function taskCenter<T>(groupId: string, action: { kind: string; [key: string]: unknown }): Promise<T> {
  return invoke<T>("task_center", { groupId, action });
}

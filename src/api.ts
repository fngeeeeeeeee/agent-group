import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import type { AgentKind, CliStatus, Config, RunOnceResult } from "./types";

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

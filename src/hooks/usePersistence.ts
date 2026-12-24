import { useState, useCallback, useRef, useEffect, useLayoutEffect, useMemo } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import * as api from "../api";
import { DEFAULT_LIMITS } from "../types";
import type { Config, Group, GroupConfig, Limits, TeamTemplate } from "../types";
import { nextMsgId, emptyGroup } from "./groupModel";
import type { GroupState } from "./useGroupState";
import type { Messages } from "./useMessages";

function groupFromConfig(gc: GroupConfig): Group {
  const members = (gc.members ?? []).map(m=>({...m,instance_id:m.instance_id || crypto.randomUUID()}));
  if (members.length && !members.some(m=>m.is_leader)) members[0].is_leader=true;
  return emptyGroup({ id: gc.id, name: gc.name, workspace: gc.workspace ?? "", members });
}

async function restoreGroup(gc: GroupConfig): Promise<Group> {
  const group = groupFromConfig(gc);
  try {
    const history = await api.loadGroupHistory(group.id, group.workspace);
    const messages = history.messages.map(({ agent_id, role, meta, ...message }, index) => ({
      ...message,
      id: `history-${group.id}-${index}`,
      agent: agent_id ?? undefined,
      role: role ?? undefined,
      meta: meta ?? undefined,
    }));
    return {
      ...group,
      messages,
      session: history.state,
      canRetry: history.can_retry,
      pendingDispatch: history.pending_dispatch,
      parallelTasks: history.parallel_tasks,
      archivedBatch: history.archived_batch,
      native: history.pending_native,
      nativeArchived: Boolean(history.pending_native),
      usage: {
        rounds: history.usage.rounds,
        calls: history.usage.calls,
        elapsedSec: history.usage.elapsed_secs,
      },
      turn: history.turn,
      updatedAt: messages[messages.length - 1]?.ts ?? group.updatedAt,
    };
  } catch (error) {
    return {
      ...group,
      messages: [{
        id: nextMsgId(),
        ts: Date.now(),
        kind: "system",
        from: "系统",
        error: true,
        text: `读取聊天历史失败：${String(error)}`,
      }],
    };
  }
}

export function usePersistence(
  {groups, activeId, activeIdRef, select, setGroups}: GroupState,
  {say}: Messages,
  detect: () => Promise<void>,
) {
  const [templates, setTemplates] = useState<TeamTemplate[]>([]);
  const [limits, setLimits] = useState<Limits>(DEFAULT_LIMITS);
  const [bypass, setBypass] = useState(false);
  const [nativeClients, setNativeClients] = useState(false);
  const [hydrated, setHydrated] = useState(!api.IS_TAURI);
  const [bootError, setBootError] = useState<string | null>(null);
  const bootRef = useRef(false);

  // 启动：桌面应用里读配置恢复各个群；浏览器里直接用演示数据
  useEffect(() => {
    if (bootRef.current || !api.IS_TAURI) return;
    bootRef.current = true;
    void (async () => {
      let restored: Group[] = [];
      let wanted: string | null = null;
      try {
        const cfg = await api.loadConfig();
        setTemplates(cfg.templates ?? []);
        if (cfg.limits) setLimits({ ...DEFAULT_LIMITS, ...cfg.limits });
        setBypass(Boolean(cfg.bypass_permissions));
        setNativeClients(Boolean(cfg.native_clients));
        restored = await Promise.all((cfg.groups ?? []).map(restoreGroup));
        wanted = cfg.active_group_id;
      } catch (e) {
        // 配置读不出来就不写盘，免得把用户手上的文件盖掉
        setBootError(`读取配置失败：${String(e)}`);
        return;
      }
      setGroups(() => restored);
      select(
        wanted && restored.some((g) => g.id === wanted)
          ? wanted
          : (restored[0]?.id ?? null),
      );
      setHydrated(true);
      await detect();
    })();
  }, [detect, select, setGroups]);

  // 群结构写入配置，桌面会话由 Rust 单独存档。
  const persistJson = useMemo(
    () =>
      JSON.stringify({
        groups: groups.map(({ id, name, workspace, members }) => ({
          id,
          name,
          workspace: workspace || null,
          members,
        })),
        templates,
        active_group_id: activeId,
        limits,
        bypass_permissions: bypass,
        native_clients: nativeClients,
      }),
    [groups, templates, activeId, limits, bypass, nativeClients],
  );

  const pendingSave = useRef(Promise.resolve());

  useLayoutEffect(() => {
    if (!api.IS_TAURI || !hydrated) return;
    const save = () => api.saveConfig(JSON.parse(persistJson) as Config);
    pendingSave.current = pendingSave.current.then(save, save);
    void pendingSave.current.catch((error) => {
      const target = activeIdRef.current;
      if (target) say(target, `配置保存失败：${String(error)}`, true);
      else setBootError(`配置保存失败：${String(error)}`);
    });
  }, [persistJson, hydrated, say]);

  useEffect(() => {
    if (!api.IS_TAURI) return;
    let closing = false;
    const listener = getCurrentWindow().onCloseRequested(async (event) => {
      if (closing) return event.preventDefault();
      closing = true;
      try {
        let saving;
        do {
          saving = pendingSave.current;
          await saving;
        } while (saving !== pendingSave.current);
      } catch {
        if (!window.confirm("配置保存失败，退出将丢失最近的修改。仍要退出吗？")) {
          event.preventDefault();
          closing = false;
        }
      }
    });
    return () => { void listener.then((unlisten) => unlisten()); };
  }, []);
  const saveSettings = useCallback((nextLimits: Limits, nextBypass: boolean, nextNativeClients: boolean) => {
    setLimits(nextLimits);
    setBypass(nextBypass);
    setNativeClients(nextNativeClients);
  }, []);

  return { templates, setTemplates, limits, bypass, nativeClients, hydrated, bootError, saveSettings };
}

export type Settings = Pick<ReturnType<typeof usePersistence>, "limits" | "bypass" | "nativeClients">;

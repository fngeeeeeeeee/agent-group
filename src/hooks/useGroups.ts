import { useCallback, useEffect, useMemo } from "react";
import * as api from "../api";
import { EMPTY_BOARD, addInstance, groupName, workspaceLocked } from "../types";
import type { AgentKind, MemberConfig, TeamTemplate } from "../types";
import { instantiateTeam } from "../teams";
import { nextGroupId, emptyGroup } from "./groupModel";
import { useGroupState } from "./useGroupState";
import { useMessages } from "./useMessages";
import { useAgentDetection } from "./useAgentDetection";
import { usePersistence } from "./usePersistence";
import { useMembers } from "./useMembers";
import { useTaskControl } from "./useTaskControl";
import { useNativeSession } from "./useNativeSession";

export function useGroups() {
  const state = useGroupState();
  const {groups, activeId, activeIdRef, groupsRef, select, setGroups, patch} = state;
  const messages = useMessages(state);
  const {say} = messages;
  const detection = useAgentDetection(state, messages);
  const settings = usePersistence(state, messages, detection.detect);
  const {ctlRefs, ...tasks} = useTaskControl(state, messages, settings);
  const members = useMembers(state);
  const controlNative = useNativeSession(state, messages, settings);

  const active = useMemo(
    () => groups.find((g) => g.id === activeId) ?? null,
    [groups, activeId],
  );

  // 切群 / 换文件夹时把磁盘上的任务板读回来；会话期间由 board 事件持续更新
  const activeGroupId = active?.id ?? "";
  const activeWorkspace = active?.workspace ?? "";
  useEffect(() => {
    if (!api.IS_TAURI || !activeGroupId || !activeWorkspace) return;
    let cancelled = false;
    void api
      .readBoard(activeWorkspace, activeGroupId)
      .then((b) => {
        if (!cancelled) patch(activeGroupId, () => ({ board: b }));
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [activeGroupId, activeWorkspace, patch]);

  const joined = active?.members ?? [];
  const leader = joined.find(m=>m.is_leader)?.name;
  const missing = useMemo(() => {
    if (!active) return [];
    const out: string[] = [];
    if (!active.workspace) out.push("工作文件夹");
    if (joined.length === 0) out.push("成员");
    else if (!leader) out.push("Leader");
    return out;
  }, [active, joined, leader]);

  const createGroup = useCallback(
    (input: {
      kinds: AgentKind[];
      template?: TeamTemplate;
      name?: string;
      workspace?: string;
      leader?: AgentKind;
      cliPaths?: Partial<Record<AgentKind, string | null>>;
    }) => {
      const members = input.template
        ? instantiateTeam(input.template, input.cliPaths)
        : input.kinds.reduce<MemberConfig[]>((list,k)=>addInstance(list,k,input.cliPaths?.[k]),[]);
      if (!input.template) {
        const lead = members.find(m=>m.cli===input.leader) ?? members[0];
        for (const m of members) m.is_leader=m===lead;
      }
      const g = emptyGroup({
        id: nextGroupId(),
        name: input.name?.trim() || "",
        workspace: input.workspace ?? "",
        members,
      });
      setGroups((prev) => [...prev, g]);
      select(g.id);
      return g.id;
    },
    [select, setGroups],
  );
  const renameGroup = useCallback(
    (gid: string, name: string) => {
      patch(gid, () => ({ name: name.trim(), updatedAt: Date.now() }));
    },
    [patch],
  );

  const deleteGroup = useCallback(
    (gid: string) => {
      const ctl = ctlRefs.current.get(gid);
      if (ctl) ctl.stopped = true;
      ctlRefs.current.delete(gid);
      if (api.IS_TAURI) void api.stopChat(gid).catch(() => {});
      setGroups((prev) => prev.filter((g) => g.id !== gid));
      if (activeIdRef.current === gid) {
        select(groupsRef.current[0]?.id ?? null);
      }
    },
    [select, setGroups],
  );

  const setDraft = useCallback(
    (gid: string, text: string) => patch(gid, () => ({ draft: text })),
    [patch],
  );

  const setGroupWorkspace = useCallback(
    (gid: string, workspace: string) =>
      patch(gid, (group) => workspaceLocked(group) ? {} : { workspace, board: EMPTY_BOARD, updatedAt: Date.now() }),
    [patch],
  );

  const chooseWorkspace = useCallback(
    async (gid: string) => {
      if (!api.IS_TAURI) {
        say(gid, "演示环境的文件夹是固定的；真正选文件夹要在桌面应用里。");
        return;
      }
      try {
        const picked = await api.pickWorkspace();
        if (!picked) return;
        const group = groupsRef.current.find((g) => g.id === gid);
        if (group && !workspaceLocked(group) && picked !== group.workspace) {
          setGroupWorkspace(gid, picked);
          say(gid, `工作文件夹已切换到 ${picked}`);
        }
      } catch (e) {
        say(gid, `选择文件夹失败：${String(e)}`, true);
      }
    },
    [say, setGroupWorkspace],
  );

  const openWorkspace = useCallback(
    async (gid: string) => {
      const g = groupsRef.current.find((x) => x.id === gid);
      if (!g?.workspace) {
        say(gid, "这个群还没有工作文件夹。", true);
        return;
      }
      if (!api.IS_TAURI) {
        say(gid, "演示环境打不开系统文件夹；桌面应用里可以。");
        return;
      }
      try {
        await api.openWorkspace(g.workspace);
      } catch (e) {
        say(gid, `打不开文件夹：${String(e)}`, true);
      }
    },
    [say],
  );
  const title = active ? groupName(active) : "";

  return {
    ...detection,
    ...settings,
    ...members,
    ...tasks,
    controlNative,
    groups, active, activeId, activeTitle: title,
    joined, leader, missing, select, createGroup,
    renameGroup,
    deleteGroup,
    setDraft,
    setGroupWorkspace,
    chooseWorkspace,
    openWorkspace,
  };
}

export type GroupsApi = ReturnType<typeof useGroups>;

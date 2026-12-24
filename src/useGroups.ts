import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import * as api from "./api";
import { confirm } from "@tauri-apps/plugin-dialog";
import { reviewPrompt } from "./review";
import { runDemo } from "./demo";
import type { DemoCtl, DemoEmit } from "./demo";
import { MOCK_CLIS, MOCK_GROUPS } from "./mock";
import {
  AGENTS,
  KINDS,
  DEFAULT_LIMITS,
  EMPTY_BOARD,
  EMPTY_USAGE,
  addInstance,
  groupName,
  initialMembers,
  workspaceLocked,
} from "./types";
import type {
  AgentKind,
  AgentRuntime,
  ChatMessage,
  ChatRetry,
  CliStatus,
  Config,
  Group,
  GroupConfig,
  Limits,
  MemberConfig,
  TeamTemplate,
} from "./types";

import { instantiateTeam } from "./teams";

let seq = 0;
const nextMsgId = () => `m${Date.now().toString(36)}-${seq++}`;
const nextGroupId = () => `g${Date.now().toString(36)}-${seq++}`;

type PartialMessage = Omit<ChatMessage, "id" | "ts"> & { id?: string; ts?: number };

const idleRuntime = (): Record<AgentKind, AgentRuntime> => ({
  claude: "idle",
  codex: "idle",
  agy: "idle",
  dsh: "idle",
});

function emptyGroup(o: {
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


function chatOptions(group: Group, limits: Limits, bypass: boolean, nativeClients: boolean): ChatRetry {
  return {
    group_id: group.id,
    workspace: group.workspace,
    members: group.members,
    ...limits,
    bypass,
    native_clients: nativeClients,
  };
}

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

// 浏览器预览时用演示数据；模块级常量保证 StrictMode 双渲染拿到同一批 id
const SEED: Group[] = api.IS_TAURI ? [] : MOCK_GROUPS;

export function useGroups() {
  const [clis, setClis] = useState<CliStatus[]>(() => (api.IS_TAURI ? [] : MOCK_CLIS));
  const [templates, setTemplates] = useState<TeamTemplate[]>([]);
  const [limits, setLimits] = useState<Limits>(DEFAULT_LIMITS);
  const [bypass, setBypass] = useState(false);
  const [nativeClients, setNativeClients] = useState(false);
  const [detecting, setDetecting] = useState(false);
  const [hydrated, setHydrated] = useState(!api.IS_TAURI);
  const [bootError, setBootError] = useState<string | null>(null);

  const groupsRef = useRef<Group[]>(SEED);
  const [groups, setGroupsState] = useState<Group[]>(groupsRef.current);
  const activeIdRef = useRef<string | null>(SEED[0]?.id ?? null);
  const [activeId, setActiveId] = useState<string | null>(activeIdRef.current);

  // 提交函数：先同步更新 ref，异步回调才拿得到最新值
  const setGroups = useCallback((fn: (prev: Group[]) => Group[]) => {
    const next = fn(groupsRef.current);
    groupsRef.current = next;
    setGroupsState(next);
  }, []);

  const patch = useCallback(
    (id: string, fn: (g: Group) => Partial<Group>) => {
      setGroups((prev) => prev.map((g) => (g.id === id ? { ...g, ...fn(g) } : g)));
    },
    [setGroups],
  );

  const pushMsg = useCallback(
    (id: string, m: PartialMessage) => {
      patch(id, (g) => ({
        messages: [...g.messages, { ...m,
          instance_id: m.instance_id ?? (m.kind === "agent"
            ? g.members.find(member => member.name === m.from && member.cli === m.agent)?.instance_id
            : undefined),
          id: m.id ?? nextMsgId(), ts: m.ts ?? Date.now() }],
        updatedAt: Date.now(),
      }));
    },
    [patch],
  );

  const say = useCallback(
    (id: string, text: string, error = false) =>
      pushMsg(id, { kind: "system", from: "系统", text, error }),
    [pushMsg],
  );

  const select = useCallback((id: string | null) => {
    activeIdRef.current = id;
    setActiveId(id);
  }, []);

  const emitFor = useCallback(
    (gid: string): DemoEmit => ({
      message: (m) => pushMsg(gid, m),
      state: (s) => patch(gid, () => ({ session: s })),
      turn: (t) => patch(gid, () => ({ turn: t })),
      usage: (u) => patch(gid, () => ({ usage: u })),
      agent: (k, s) => patch(gid, (g) => ({ runtime: { ...g.runtime, [k]: s } })),
      board: (b) => patch(gid, () => ({ board: b })),
    }),
    [patch, pushMsg],
  );

  const detect = useCallback(async () => {
    setDetecting(true);
    try {
      const list = await api.detectClis();
      setClis(list);
      const usable = list.filter((c) => c.ok);
      const text = `自动检测完成：${usable.length} 个 CLI 通过版本检查（${
        usable.map((c) => AGENTS[c.kind].name).join("、") || "无"
      }）。账号状态和手动路径请在成员面板核对。`;
      const target = activeIdRef.current;
      if (target) say(target, text);
    } catch (e) {
      setClis(KINDS.map(kind => ({
        kind, label: AGENTS[kind].name, program: null, version: null,
        ok: false, detail: "未能获取本机检测结果，请重新检测。", scanFailed: true,
      })));
      const target = activeIdRef.current;
      if (target) say(target, `检测失败：${String(e)}`, true);
    } finally {
      setDetecting(false);
    }
  }, [say]);

  // 桌面模式：把 Rust 编排器推来的事件落回对应的群
  useEffect(() => {
    if (!api.IS_TAURI) return;
    let unlisten: (() => void) | undefined;
    let disposed = false;
    void api
      .onGroupEvent((e) => {
        const em = emitFor(e.group_id);
        switch (e.kind) {
          case "state":
            patch(e.group_id, () => ({ session: e.state, canRetry: e.can_retry, pendingDispatch: false }));
            break;
          case "parallel":
            patch(e.group_id, () => ({ parallelTasks: e.tasks, archivedBatch: false }));
            break;
          case "native":
            patch(e.group_id, () => ({ native: e.session, nativeArchived: false }));
            break;
          case "message":
            em.message({
              ts: Date.now(),
              kind: e.agent ? "agent" : "system",
              from: e.from,
              agent: e.agent ?? undefined,
              role: e.role ?? undefined,
              text: e.text,
              meta: e.meta ?? undefined,
              error: e.error || undefined,
            });
            break;
          case "turn":
            em.turn({
              member:e.member, target:e.target,
              from: e.from,
              to: e.to,
              round: e.round,
              call: e.call,
              reason: e.reason,
            });
            break;
          case "usage":
            em.usage({ rounds: e.rounds, calls: e.calls, elapsedSec: e.elapsed_secs });
            break;
          case "agent":
            em.agent(e.agent, e.state);
            break;
          case "board":
            em.board(e.board);
            break;
        }
      })
      .then((un) => {
        if (disposed) un();
        else unlisten = un;
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [emitFor, patch]);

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

  const ctlRefs = useRef<Map<string, DemoCtl>>(new Map());

  useEffect(
    () => () => {
      for (const c of ctlRefs.current.values()) c.stopped = true;
    },
    [],
  );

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

  const changeMembers = useCallback((gid:string, change:(list:MemberConfig[])=>MemberConfig[], pathOnly=false) => {
    patch(gid,g=>{
      if (workspaceLocked(g) && !pathOnly) return {};
      return { members:change(g.members),updatedAt:Date.now() };
    });
  },[patch]);
  const invite = (gid:string,kind:AgentKind,path?:string|null) =>
    changeMembers(gid,list=>addInstance(list,kind,path));
  const removeMember = (gid:string,id:string) => changeMembers(gid,list=>{
    const rest=list.filter(m=>m.instance_id!==id);
    if (rest.length && !rest.some(m=>m.is_leader)) rest[0]={...rest[0],is_leader:true};
    return rest;
  });
  const makeLeader = (gid:string,id:string) =>
    changeMembers(gid,list=>list.map(m=>({...m,is_leader:m.instance_id===id})));
  const renameMember = (gid:string,id:string,name:string) =>
    changeMembers(gid,list=>list.map(m=>m.instance_id===id ? {...m,name} : m));
  const setCliPath = (gid:string,id:string,path:string|null) =>
    changeMembers(gid,list=>list.map(m=>m.instance_id===id ? {...m,cli_path:path} : m),true);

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

  const send = useCallback(
    async (gid: string, raw: string) => {
      const text = raw.trim();
      if (!text) return;
      const snap = groupsRef.current.find((g) => g.id === gid);
      if (!snap) return;
      if (api.IS_TAURI && (snap.session === "running" || snap.session === "paused" || snap.session === "waiting_decision" || snap.nativeArchived)) return;

      patch(gid, () => ({ draft: "" }));
      pushMsg(gid, { kind: "user", from: "你", text });

      const token=text.match(/^@([^\s@，,：:。、]+)/)?.[1]?.toLowerCase();
      const lead = (snap.members.find(m=>m.name.toLowerCase()===token)??snap.members.find(m=>m.is_leader))?.cli;

      if (!snap.workspace) {
        say(gid, "这个群还没有工作文件夹，先点群名右边选一个。", true);
        return;
      }
      if (!lead) {
        say(gid, "这个群还没有 Leader，点右上角「成员」设一位。", true);
        return;
      }

      if (!api.IS_TAURI) {
        if (snap.session === "running" || snap.session === "paused") {
          say(
            gid,
            snap.session === "paused"
              ? "已暂停，这句会在继续后转达给 Leader。"
              : "已插话，这句会在当前这次调用结束后转达给 Leader。",
          );
          return;
        }
        const prevCtl = ctlRefs.current.get(gid);
        if (prevCtl) prevCtl.stopped = true;
        const ctl: DemoCtl = { paused: false, stopped: false };
        ctlRefs.current.set(gid, ctl);
        runDemo(text, emitFor(gid), ctl).catch((e) => {
          say(gid, `演示脚本出错：${String(e)}`, true);
          patch(gid, () => ({ session: "error" }));
        });
        return;
      }

      // 桌面应用：交给 Rust 编排器跑整个群聊循环，进度走事件回来
      patch(gid, () => ({
        session: "running",
        canRetry: false,
        turn: null,
        parallelTasks: undefined,
        archivedBatch: false,
        usage: { ...EMPTY_USAGE },
        runtime: { ...idleRuntime(), [lead]: "running" },
      }));
      try {
        await api.startChat({ ...chatOptions(snap, limits, bypass, nativeClients), task: text });
      } catch (e) {
        say(gid, `启动会话失败：${String(e)}`, true);
        patch(gid, () => ({
          session: "error",
          canRetry: snap.canRetry,
          usage: snap.usage,
          turn: snap.turn,
          parallelTasks: snap.parallelTasks,
          runtime: idleRuntime(),
        }));
      }
    },
    [bypass, emitFor, limits, nativeClients, patch, pushMsg, say],
  );

  const retry = useCallback(
    async (gid: string) => {
      const group = groupsRef.current.find((g) => g.id === gid);
      if (!api.IS_TAURI || !group || (group.session !== "error" && group.session !== "waiting_decision") || !group.canRetry) return;

      patch(gid, () => ({ session: "running", canRetry: false }));
      try {
        await api.retryChat(chatOptions(group, limits, bypass, nativeClients));
      } catch (e) {
        say(gid, `${group.pendingDispatch ? "无法继续派发" : "无法重试"}：${String(e)}`, true);
        patch(gid, () => ({ session: group.session, canRetry: true }));
      }
    },
    [bypass, limits, nativeClients, patch, say],
  );

  const pause = useCallback(
    (gid: string) => {
      const g = groupsRef.current.find((x) => x.id === gid);
      if (!g || g.session !== "running") return;
      if (api.IS_TAURI) {
        patch(gid, () => ({ session: "paused" }));
        void api.pauseChat(gid).catch((e) => {
          say(gid, `暂停失败：${String(e)}`, true);
          patch(gid, () => ({ session: "running" }));
        });
        say(gid, "已暂停：当前这次调用跑完就停，点「继续」接着来。");
        return;
      }
      const ctl = ctlRefs.current.get(gid);
      if (ctl) ctl.paused = true;
      patch(gid, () => ({ session: "paused" }));
      say(gid, "已暂停：当前这次调用跑完就停，点「继续」接着来。");
    },
    [patch, say],
  );

  const resume = useCallback(
    (gid: string) => {
      const g = groupsRef.current.find((x) => x.id === gid);
      if (!g || g.session !== "paused") return;
      if (api.IS_TAURI) {
        void api.resumeChat(gid).catch((e) => say(gid, `继续失败：${String(e)}`, true));
        patch(gid, () => ({ session: "running" }));
        say(gid, "已继续。");
        return;
      }
      const ctl = ctlRefs.current.get(gid);
      if (ctl) ctl.paused = false;
      patch(gid, () => ({ session: "running" }));
      say(gid, "已继续。");
    },
    [patch, say],
  );

  const stop = useCallback(
    (gid: string) => {
      const g = groupsRef.current.find((x) => x.id === gid);
      if (api.IS_TAURI && g?.session === "waiting_decision") {
        if (g.parallelTasks?.length && !g.archivedBatch && !g.canRetry) {
          void api.stopChat(gid).catch((error) => say(gid, String(error), true));
          return;
        }
        void api.endNativeFailure(gid).then(() => patch(gid, () => ({ session: "stopped", canRetry: false, pendingDispatch: false, archivedBatch: false })))
          .catch((error) => say(gid, String(error), true));
        return;
      }
      if (!g || (g.session !== "running" && g.session !== "paused")) return;
      if (api.IS_TAURI) {
        void api.stopChat(gid).catch((e) => say(gid, `终止失败：${String(e)}`, true));
        return;
      }
      const ctl = ctlRefs.current.get(gid);
      if (ctl) ctl.stopped = true;
    },
    [patch, say],
  );

  const retryParallel = useCallback(async (gid: string, taskId: string) => {
    const group = groupsRef.current.find((g) => g.id === gid);
    if (!group || group.session !== "waiting_decision") return;
    if (taskId.startsWith("review:")) {
      const message = reviewPrompt(group.parallelTasks ?? [], taskId);
      if (!message) return;
      try {
        const accepted = api.IS_TAURI
          ? await confirm(message, { title: "确认结束冲突处理", kind: "warning",
              okLabel: "按现状汇总", cancelLabel: "返回核对" })
          : window.confirm(message);
        const latest = groupsRef.current.find(g => g.id === gid);
        if (!accepted || latest?.session !== "waiting_decision" ||
            reviewPrompt(latest.parallelTasks ?? [], taskId) !== message) return;
      } catch (error) {
        say(gid, String(error), true);
        return;
      }
    }
    const request = group.archivedBatch
      ? api.resumeBatch(chatOptions(group, limits, bypass, nativeClients), taskId)
      : api.retryParallelTask(gid, taskId);
    void request.catch((error) => say(gid, String(error), true));
  }, [say, limits, bypass, nativeClients]);

  const saveSettings = useCallback((nextLimits: Limits, nextBypass: boolean, nextNativeClients: boolean) => {
    setLimits(nextLimits);
    setBypass(nextBypass);
    setNativeClients(nextNativeClients);
  }, []);

  function controlNative(gid: string, action: "view" | "takeover" | "handback") {
    const group = groupsRef.current.find((group) => group.id === gid);
    const session = group?.native;
    if (!session) return;
    if (group.nativeArchived) {
      if (action !== "handback") return;
      void api.recoverNativeChat(chatOptions(group, limits, bypass, nativeClients), session.session_id, session.turn_id)
        .then(() => patch(gid, (current) => current.nativeArchived ? { native: null, nativeArchived: false } : {}))
        .catch((error) => say(gid, String(error), true));
      return;
    }
    const operation = action === "handback"
      ? api.handbackNativeChat(gid, session.session_id, session.turn_id)
      : api.openNativeChat(gid, session.session_id, action === "takeover");
    void operation.catch((error) => say(gid, String(error), true));
  }

  const title = active ? groupName(active) : "";

  return {
    clis,
    groups,
    active,
    activeId,
    activeTitle: title,
    limits,
    bypass,
    nativeClients,
    controlNative,
    detecting,
    hydrated,
    bootError,
    joined,
    leader,
    missing,
    detect,
    select,
    templates,
    setTemplates,
    setRole: (gid: string, id: string, duty: string, instructions: string) =>
      changeMembers(gid, list => list.map(m => m.instance_id === id ? {...m, duty, instructions} : m)),
    createGroup,
    invite,
    removeMember,
    makeLeader,
    renameMember,
    setCliPath,
    renameGroup,
    deleteGroup,
    setDraft,
    setGroupWorkspace,
    chooseWorkspace,
    openWorkspace,
    send,
    retry,
    retryParallel,
    pause,
    resume,
    stop,
    saveSettings,
  };
}

export type GroupsApi = ReturnType<typeof useGroups>;

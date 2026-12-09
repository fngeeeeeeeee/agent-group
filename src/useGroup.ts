import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import * as api from "./api";
import { runDemo } from "./demo";
import type { DemoCtl, DemoEmit } from "./demo";
import { MOCK_BOARD, MOCK_CLIS, MOCK_MESSAGES, MOCK_TURN, MOCK_USAGE } from "./mock";
import {
  AGENTS,
  DEFAULT_LIMITS,
  EMPTY_BOARD,
  EMPTY_USAGE,
  KINDS,
  initialMembers,
} from "./types";
import type {
  AgentKind,
  AgentRuntime,
  ChatMessage,
  CliStatus,
  Limits,
  MemberConfig,
  MemberState,
  SessionState,
  TaskBoard,
  TurnInfo,
  Usage,
} from "./types";

let seq = 0;
const nextId = () => `m${Date.now().toString(36)}-${seq++}`;

type PartialMessage = Omit<ChatMessage, "id" | "ts"> & { id?: string; ts?: number };

const IDLE_RUNTIME: Record<AgentKind, AgentRuntime> = {
  claude: "idle",
  codex: "idle",
  agy: "idle",
  dsh: "idle",
};

export function useGroup() {
  const [clis, setClis] = useState<CliStatus[]>(() => (api.IS_TAURI ? [] : MOCK_CLIS));
  const [members, setMembers] = useState<Record<AgentKind, MemberState>>(() => {
    const base = initialMembers();
    if (!api.IS_TAURI) {
      base.claude = { joined: true, role: "leader" };
      base.codex = { joined: true, role: "member" };
      base.agy = { joined: true, role: "member" };
    }
    return base;
  });
  const [workspace, setWorkspace] = useState(() => (api.IS_TAURI ? "" : "D:\\work\\todo-cli"));
  const [limits, setLimits] = useState<Limits>(DEFAULT_LIMITS);
  const [bypass, setBypass] = useState(false);
  const [session, setSession] = useState<SessionState>(() => (api.IS_TAURI ? "idle" : "done"));
  const [messages, setMessages] = useState<ChatMessage[]>(() =>
    api.IS_TAURI ? [] : MOCK_MESSAGES,
  );
  const [board, setBoard] = useState<TaskBoard>(() => (api.IS_TAURI ? EMPTY_BOARD : MOCK_BOARD));
  const [usage, setUsage] = useState<Usage>(() => (api.IS_TAURI ? EMPTY_USAGE : MOCK_USAGE));
  const [turn, setTurn] = useState<TurnInfo | null>(() => (api.IS_TAURI ? null : MOCK_TURN));
  const [runtime, setRuntime] = useState<Record<AgentKind, AgentRuntime>>(IDLE_RUNTIME);
  const [detecting, setDetecting] = useState(false);
  const [busy, setBusy] = useState(false);

  const ctlRef = useRef<DemoCtl>({ paused: false, stopped: true });
  const bootRef = useRef(false);

  const push = useCallback((m: PartialMessage) => {
    setMessages((prev) => [...prev, { ...m, id: m.id ?? nextId(), ts: m.ts ?? Date.now() }]);
  }, []);

  const say = useCallback(
    (text: string, error = false) => push({ kind: "system", from: "系统", text, error }),
    [push],
  );

  const detect = useCallback(async () => {
    setDetecting(true);
    try {
      const list = await api.detectClis();
      setClis(list);
      const usable = list.filter((c) => c.ok);
      say(
        `检测完成：${usable.length} 个可用（${usable.map((c) => AGENTS[c.kind].name).join("、") || "无"}）。勾选要进群的成员，再指定一位 Leader。`,
      );
    } catch (e) {
      say(`检测失败：${String(e)}`, true);
    } finally {
      setDetecting(false);
    }
  }, [say]);

  // 启动：桌面应用里读上一次的配置并探测 CLI；浏览器里直接用演示数据
  useEffect(() => {
    if (bootRef.current || !api.IS_TAURI) return;
    bootRef.current = true;
    void (async () => {
      try {
        const cfg = await api.loadConfig();
        if (cfg.workspace) setWorkspace(cfg.workspace);
        if (cfg.limits) setLimits({ ...DEFAULT_LIMITS, ...cfg.limits });
        setBypass(Boolean(cfg.bypass_permissions));
        if (cfg.members?.length) {
          const next = initialMembers();
          for (const m of cfg.members) {
            next[m.cli] = { joined: true, role: m.is_leader ? "leader" : "member" };
          }
          setMembers(next);
        }
      } catch {
        // 首次运行时还没有配置文件
      }
      await detect();
    })();
  }, [detect]);

  // 配置变了就落盘；成员还不够时后端会拒绝，等补全再存
  useEffect(() => {
    if (!api.IS_TAURI || !workspace) return;
    const list: MemberConfig[] = KINDS.filter((k) => members[k].joined).map((k) => ({
      name: AGENTS[k].name,
      cli: k,
      is_leader: members[k].role === "leader",
      model: null,
      cli_path: null,
    }));
    api
      .saveConfig({
        workspace,
        members: list,
        limits,
        bypass_permissions: bypass,
      })
      .catch(() => undefined);
  }, [workspace, members, limits, bypass]);

  useEffect(
    () => () => {
      ctlRef.current.stopped = true;
    },
    [],
  );

  const joined = useMemo(() => KINDS.filter((k) => members[k].joined), [members]);
  const leader = joined.find((k) => members[k].role === "leader");

  const missing = useMemo(() => {
    const out: string[] = [];
    if (!workspace) out.push("工作区");
    if (joined.length === 0) out.push("成员");
    else if (!leader) out.push("Leader");
    return out;
  }, [workspace, joined, leader]);

  const toggle = useCallback((kind: AgentKind) => {
    setMembers((prev) => {
      const joining = !prev[kind].joined;
      const next = { ...prev, [kind]: { ...prev[kind], joined: joining } };
      if (!joining) {
        next[kind].role = "member";
        if (prev[kind].role === "leader") {
          const fallback = (Object.keys(next) as AgentKind[]).find(
            (k) => k !== kind && next[k].joined,
          );
          if (fallback) next[fallback] = { ...next[fallback], role: "leader" };
        }
      }
      return next;
    });
  }, []);

  const makeLeader = useCallback((kind: AgentKind) => {
    setMembers((prev) => {
      const next = { ...prev };
      for (const k of Object.keys(next) as AgentKind[]) {
        next[k] = { ...next[k], role: k === kind ? "leader" : "member" };
      }
      return next;
    });
  }, []);

  const chooseWorkspace = useCallback(async () => {
    if (!api.IS_TAURI) {
      say("演示环境固定用 D:\\work\\todo-cli；真正选文件夹要在桌面应用里。");
      return;
    }
    try {
      const picked = await api.pickWorkspace();
      if (picked && picked !== workspace) {
        setWorkspace(picked);
        say(`工作区已切换到 ${picked}`);
      }
    } catch (e) {
      say(`选择文件夹失败：${String(e)}`, true);
    }
  }, [say, workspace]);

  const emit = useMemo<DemoEmit>(
    () => ({
      message: (m) => push(m),
      state: setSession,
      turn: setTurn,
      usage: setUsage,
      agent: (k, s) => setRuntime((r) => ({ ...r, [k]: s })),
      board: setBoard,
    }),
    [push],
  );

  const send = useCallback(
    async (raw: string) => {
      const text = raw.trim();
      if (!text) return;

      push({ kind: "user", from: "你", text });

      if (!workspace) {
        say("还没有选工作区，先点顶部的「未选择」选一个文件夹。", true);
        return;
      }
      if (!leader) {
        say("还没有 Leader，先在左侧把一位成员设为 Leader。", true);
        return;
      }

      if (!api.IS_TAURI) {
        if (session === "running" || session === "paused") {
          say(
            session === "paused"
              ? "已暂停，这句会在继续后转达给 Leader。"
              : "已插话，这句会在当前这次调用结束后转达给 Leader。",
          );
          return;
        }
        ctlRef.current.stopped = true;
        const ctl: DemoCtl = { paused: false, stopped: false };
        ctlRef.current = ctl;
        runDemo(text, emit, ctl).catch((e) => {
          say(`演示脚本出错：${String(e)}`, true);
          setSession("error");
        });
        return;
      }

      // 桌面应用：调度器还没接通，这一句先直接交给 Leader 跑一次
      setSession("running");
      setBusy(true);
      setRuntime((r) => ({ ...r, [leader]: "running" }));
      try {
        const r = await api.runOnce({ kind: leader, prompt: text, cwd: workspace });
        setUsage((u) => ({
          ...u,
          calls: u.calls + 1,
          elapsedSec: u.elapsedSec + Math.round(r.secs),
        }));
        push({
          kind: "agent",
          from: AGENTS[leader].name,
          agent: leader,
          role: "leader",
          text: r.text,
          meta: `${r.secs.toFixed(1)}s · 退出码 ${String(r.exit)}${r.timed_out ? " · 超时" : ""}`,
        });
        setSession("done");
      } catch (e) {
        say(String(e), true);
        setSession("error");
      } finally {
        setBusy(false);
        setRuntime((r) => ({ ...r, [leader]: "idle" }));
      }
    },
    [emit, leader, push, say, session, workspace],
  );

  const pause = useCallback(() => {
    if (session !== "running") return;
    ctlRef.current.paused = true;
    setSession("paused");
    say("已暂停：当前这次调用跑完就停，点「继续」接着来。");
  }, [say, session]);

  const resume = useCallback(() => {
    if (session !== "paused") return;
    ctlRef.current.paused = false;
    setSession("running");
    say("已继续。");
  }, [say, session]);

  const stop = useCallback(() => {
    if (session !== "running" && session !== "paused") return;
    ctlRef.current.stopped = true;
  }, [session]);

  const saveSettings = useCallback((nextLimits: Limits, nextBypass: boolean) => {
    setLimits(nextLimits);
    setBypass(nextBypass);
  }, []);

  return {
    clis,
    members,
    workspace,
    limits,
    bypass,
    session,
    messages,
    board,
    usage,
    turn,
    runtime,
    detecting,
    busy,
    joined,
    leader,
    missing,
    detect,
    toggle,
    makeLeader,
    chooseWorkspace,
    send,
    pause,
    resume,
    stop,
    saveSettings,
  };
}

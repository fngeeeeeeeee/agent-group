import { useCallback, useRef, useEffect } from "react";
import { confirm } from "@tauri-apps/plugin-dialog";
import * as api from "../api";
import { EMPTY_USAGE } from "../types";
import { runDemo } from "../demo";
import type { DemoCtl } from "../demo";
import { reviewPrompt } from "../review";
import { idleRuntime, chatOptions } from "./groupModel";
import type { GroupState } from "./useGroupState";
import type { Messages } from "./useMessages";
import type { Settings } from "./usePersistence";

export function useTaskControl(
  {groupsRef, patch}: GroupState,
  {emitFor, pushMsg, say}: Messages,
  {limits, bypass, nativeClients}: Settings,
) {
  const ctlRefs = useRef<Map<string, DemoCtl>>(new Map());

  useEffect(
    () => () => {
      for (const c of ctlRefs.current.values()) c.stopped = true;
    },
    [],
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

  return { send, retry, retryParallel, pause, resume, stop, ctlRefs };
}

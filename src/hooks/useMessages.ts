import { useCallback, useEffect } from "react";
import * as api from "../api";
import type { ChatMessage } from "../types";
import type { DemoEmit } from "../demo";
import { nextMsgId } from "./groupModel";
import type { GroupState } from "./useGroupState";

type PartialMessage = Omit<ChatMessage, "id" | "ts"> & { id?: string; ts?: number };

export function useMessages({patch}: GroupState) {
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
            patch(e.group_id, g => ({
              session: e.state, canRetry: e.can_retry, pendingDispatch: false,
              stateRevision: (g.stateRevision ?? 0) + 1,
            }));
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

  return { pushMsg, say, emitFor };
}

export type Messages = ReturnType<typeof useMessages>;

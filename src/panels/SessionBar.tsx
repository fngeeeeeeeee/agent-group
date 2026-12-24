import { Badge } from "@astryxdesign/core/Badge";
import { AGENTS } from "../types";
import type { SessionState, TurnInfo } from "../types";

type Props = {
  session: SessionState;
  turn: TurnInfo | null;
  missing: string[];
  canControl: boolean;
  onPause: () => void;
  onResume: () => void;
  onStop: () => void;
  onRetry?: () => void;
  pendingDispatch?: boolean;
};

export const LABEL: Record<SessionState, string> = {
  idle: "未开始",
  running: "运行中",
  paused: "已暂停",
  done: "已完成",
  stopped: "已终止",
  error: "出错",
  interrupted: "已中断",
  waiting_decision: "等待决定",
};

const VARIANT: Record<
  SessionState,
  "neutral" | "info" | "success" | "warning" | "error"
> = {
  idle: "neutral",
  running: "info",
  paused: "warning",
  done: "success",
  stopped: "neutral",
  error: "error",
  interrupted: "warning",
  waiting_decision: "warning",
};

export default function SessionBar({
  session,
  turn,
  missing,
  canControl,
  onPause,
  onResume,
  onStop,
  onRetry,
  pendingDispatch,
}: Props) {
  const active = session === "running" || session === "paused";

  return (
    <div className="ag-sessionbar">
      {(session === "interrupted" || missing.length > 0 || active || session === "waiting_decision" || session === "error") && (
        <div className="turn-info">
          <Badge variant={VARIANT[session]} label={LABEL[session]} />
          <span>{(active || session === "interrupted") && turn
            ? `${turn.member ?? AGENTS[turn.from].name}${turn.to ? " → " + (turn.target ?? AGENTS[turn.to].name) : ""} · 第 ${turn.round} 轮`
            : missing.length ? "还差 " + missing.join(" · ") : ""}</span>
        </div>
      )}
      <div style={{ marginLeft: "auto", display: "flex", gap: "var(--spacing-2)" }}>
        {(session === "error" || session === "waiting_decision") && onRetry && (
          <button className="btn" title={pendingDispatch ? "继续尚未派发的调用" : "从上次调用继续"} onClick={onRetry}>
            {pendingDispatch ? "继续派发" : "重试"}
          </button>
        )}
        {session === "waiting_decision" && (
          <button className="btn danger" onClick={onStop}>结束群聊</button>
        )}
        {session === "running" && (
          <button className="btn" disabled={!canControl} onClick={onPause}>暂停</button>
        )}
        {session === "paused" && (
          <button className="btn" disabled={!canControl} onClick={onResume}>继续</button>
        )}
        {active && (
          <button className="btn danger" disabled={!canControl} onClick={onStop}>终止</button>
        )}
      </div>
    </div>
  );
}

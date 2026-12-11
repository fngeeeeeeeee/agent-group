import { Badge } from "@astryxdesign/core/Badge";
import { Button } from "@astryxdesign/core/Button";
import { IS_TAURI } from "../api";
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
};

const LABEL: Record<SessionState, string> = {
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
}: Props) {
  const active = session === "running" || session === "paused";

  return (
    <div className="ag-sessionbar">
      <Badge variant={VARIANT[session]} label={LABEL[session]} />

      {session === "interrupted" ? (
        <span style={{ fontSize: "var(--font-size-xs)", color: "var(--color-text-secondary)" }}>
          {turn
            ? `上次停在第 ${turn.round} 轮 · 第 ${turn.call} 次调用 · ${AGENTS[turn.from].name}${turn.to ? ` → ${AGENTS[turn.to].name}` : ""}`
            : "上次在会话结束前退出了应用"}
        </span>
      ) : active ? (
        <span style={{ fontSize: "var(--font-size-xs)", color: "var(--color-text-secondary)" }}>
          {turn ? (
            <>
              第 {turn.round} 轮 · 第 {turn.call} 次调用 · {AGENTS[turn.from].name}
              {turn.to ? ` → ${AGENTS[turn.to].name}` : " 决策中"}
            </>
          ) : (
            "准备中…"
          )}
        </span>
      ) : missing.length > 0 ? (
        <span style={{ fontSize: "var(--font-size-xs)", color: "var(--color-text-secondary)" }}>
          还差：{missing.join(" · ")}
        </span>
      ) : (
        <span style={{ fontSize: "var(--font-size-xs)", color: "var(--color-text-secondary)" }}>
          {IS_TAURI ? "就绪" : "演示模式：可在这里暂停 / 继续 / 终止"}
        </span>
      )}

      <div style={{ marginLeft: "auto", display: "flex", gap: "var(--spacing-2)" }}>
        {(session === "error" || session === "waiting_decision") && onRetry && (
          <Button
            label="重试"
            variant="primary"
            size="sm"
            tooltip="从失败的 CLI 调用继续"
            onClick={onRetry}
          />
        )}
        {session === "waiting_decision" && (
          <Button label="结束群聊" variant="ghost" size="sm" onClick={onStop} />
        )}
        {session === "running" && (
          <Button
            label="暂停"
            variant="secondary"
            size="sm"
            isDisabled={!canControl}
            onClick={onPause}
          />
        )}
        {session === "paused" && (
          <Button
            label="继续"
            variant="primary"
            size="sm"
            isDisabled={!canControl}
            onClick={onResume}
          />
        )}
        {active && (
          <Button
            label="终止"
            variant="destructive"
            size="sm"
            isDisabled={!canControl}
            onClick={onStop}
          />
        )}
      </div>
    </div>
  );
}

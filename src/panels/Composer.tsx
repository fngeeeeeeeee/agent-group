import { Button } from "@astryxdesign/core/Button";
import { TextArea } from "@astryxdesign/core/TextArea";
import { IS_TAURI } from "../api";
import { AGENTS } from "../types";
import type { AgentKind, SessionState } from "../types";

type Props = {
  value: string;
  target?: AgentKind;
  session: SessionState;
  busy: boolean;
  onChange: (v: string) => void;
  onSend: () => void;
};

const PLACEHOLDER: Record<SessionState, string> = {
  idle: "说一句目标。用 @名字 点名，Enter 发送，Shift+Enter 换行。",
  running: "插话。这句会在当前这次调用结束后转达给 Leader。",
  paused: "已暂停，可以先把想说的写上，继续后转达。",
  done: "任务结束了。说一句新的目标，可以再开一轮。",
  stopped: "已终止。说一句新的目标，可以再开一轮。",
  error: "上一次调用出错了，看看记录里的提示，再试一次。",
  waiting_decision: "原生客户端停止了当前回合，可以重试或结束群聊。",
  interrupted: "上次会话已中断。可以发送新的目标。",
};

export default function Composer({ value, target, session, busy, onChange, onSend }: Props) {
  const canSend = Boolean(target) && value.trim().length > 0 && !busy;

  function onKeyDown(e: React.KeyboardEvent<HTMLTextAreaElement>) {
    if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
      e.preventDefault();
      if (canSend) onSend();
    }
  }

  return (
    <footer
      style={{
        padding: "var(--spacing-3)",
        paddingInline: "max(var(--spacing-3), calc((100% - 760px) / 2))",
        borderTop: "1px solid var(--color-border)",
        display: "grid",
        gap: "var(--spacing-2)",
      }}
    >
      <TextArea
        label="输入"
        isLabelHidden
        rows={2}
        value={value}
        placeholder={IS_TAURI && session === "paused" ? "继续或终止当前会话后，可发送新的目标。" : PLACEHOLDER[session]}
        onChange={onChange}
        isDisabled={!target}
        onKeyDown={onKeyDown}
      />
      <div style={{ display: "flex", alignItems: "center", gap: "var(--spacing-2)" }}>
        <span
          style={{
            flex: 1,
            fontSize: "var(--font-size-xs)",
            color: "var(--color-text-secondary)",
          }}
        >
          {target ? (
            <>
              发给{" "}
              <b style={{ color: "var(--color-text-primary)" }}>{AGENTS[target].name}</b>
              <span style={{ color: "var(--color-text-secondary)" }}> · 由 Leader 分派</span>
            </>
          ) : (
            "点右上角「成员」把 agent 拉进群，并指定一位 Leader"
          )}
        </span>
        <Button
          label={busy ? "等待中…" : "发送"}
          variant="primary"
          size="sm"
          isDisabled={!canSend}
          isLoading={busy}
          onClick={onSend}
        />
      </div>
    </footer>
  );
}

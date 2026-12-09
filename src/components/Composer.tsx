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
    <footer className="composer">
      <div className="field">
        <textarea
          rows={2}
          value={value}
          placeholder={PLACEHOLDER[session]}
          onChange={(e) => onChange(e.target.value)}
          onKeyDown={onKeyDown}
        />
        <div className="field-foot">
          <span className="target">
            {target ? (
              <>
                发给 <b style={{ color: AGENTS[target].color }}>{AGENTS[target].name}</b>
                <span className="target-note"> · 由 Leader 分派</span>
              </>
            ) : (
              "先在左侧加入成员并指定 Leader"
            )}
          </span>
          <button className="btn primary" disabled={!canSend} onClick={onSend}>
            {busy ? "等待中…" : "发送"}
          </button>
        </div>
      </div>
    </footer>
  );
}

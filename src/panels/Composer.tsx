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
  idle: "说点什么…  用 @ 点名成员，告诉 Leader 如何分工",
  running: "插话。这句会在当前这次调用结束后转达给 Leader。",
  paused: "已暂停，可以先把想说的写上，继续后转达。",
  done: "任务结束了。说一句新的目标，可以再开一轮。",
  stopped: "已终止。说一句新的目标，可以再开一轮。",
  error: "上一次调用出错了，看看记录里的提示，再试一次。",
  waiting_decision: "请先在运行记录中处理当前任务。",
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
    <footer className="composer">
      <div className="composer-inner">
        <textarea aria-label="输入" rows={1} value={value}
          placeholder={IS_TAURI && busy ? "当前任务尚未结束，可以先在这里写下草稿。" : PLACEHOLDER[session]}
          onChange={e => onChange(e.target.value)} disabled={!target} onKeyDown={onKeyDown} />
        <button className="send" aria-label="发送" disabled={!canSend} onClick={onSend}>
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round"><path d="M12 19V5M5 12l7-7 7 7"/></svg>
        </button>
      </div>
      <div className="hint">
        <kbd>Enter</kbd> 发送 · <kbd>Shift</kbd> + <kbd>Enter</kbd> 换行 · {target ? `由 ${AGENTS[target].name} 分派` : "请指定 Leader"}
      </div>
    </footer>
  );
}

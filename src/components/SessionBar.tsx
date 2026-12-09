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
};

const LABELS: Record<SessionState, string> = {
  idle: "未开始",
  running: "进行中",
  paused: "已暂停",
  done: "已完成",
  stopped: "已终止",
  error: "出错了",
};

function turnText(turn: TurnInfo | null) {
  if (!turn) return "";
  if (turn.reason === "done" || !turn.to) {
    return `第 ${turn.round} 轮 · ${AGENTS[turn.from].name} 宣布结束`;
  }
  return `第 ${turn.round} 轮 · ${AGENTS[turn.from].name} → ${AGENTS[turn.to].name}`;
}

export default function SessionBar({
  session,
  turn,
  missing,
  canControl,
  onPause,
  onResume,
  onStop,
}: Props) {
  const active = session === "running" || session === "paused";

  return (
    <div className="sessionbar">
      <span className={`state-pill ${session}`}>
        <i />
        {LABELS[session]}
      </span>

      {session === "idle" ? (
        <span className="turn-line">
          {missing.length ? `还差：${missing.join("、")}` : "准备就绪，说一句目标就能开始"}
        </span>
      ) : (
        <span className="turn-line">{turnText(turn) || "单次试跑 · 调度器未接通"}</span>
      )}

      <div className="session-actions">
        {active && canControl && (
          <>
            {session === "running" ? (
              <button className="btn tiny" onClick={onPause}>
                暂停
              </button>
            ) : (
              <button className="btn tiny" onClick={onResume}>
                继续
              </button>
            )}
            <button className="btn tiny danger" onClick={onStop}>
              终止
            </button>
          </>
        )}
      </div>
    </div>
  );
}

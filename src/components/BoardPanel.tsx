import type { Limits, TaskBoard, Usage } from "../types";

type Props = {
  board: TaskBoard;
  usage: Usage;
  limits: Limits;
  onAdjust: () => void;
};

const GROUPS = [
  { key: "doing", label: "进行中" },
  { key: "todo", label: "待办" },
  { key: "blocked", label: "阻塞" },
  { key: "done", label: "已完成" },
] as const;

export default function BoardPanel({ board, usage, limits, onAdjust }: Props) {
  const empty =
    !board.goal && GROUPS.every((g) => board[g.key].length === 0);

  return (
    <aside className="board">
      <div className="panel-head">
        <h2>任务板</h2>
        <span className="count mono">任务板.md</span>
      </div>

      <section className="board-sec">
        <h3>目标</h3>
        {board.goal ? (
          <p className="board-text">{board.goal}</p>
        ) : (
          <p className="board-text muted">还没有目标。在下面说一句要做的事。</p>
        )}
      </section>

      <section className="board-sec">
        <h3>进度</h3>
        {empty ? (
          <p className="board-text muted">Leader 开始派活后，这里会跟着任务板更新。</p>
        ) : (
          GROUPS.map((g) => {
            const items = board[g.key];
            if (items.length === 0) return null;
            return (
              <div className={`board-group ${g.key}`} key={g.key}>
                <h4>
                  <span>{g.label}</span>
                  <b className="mono">{items.length}</b>
                </h4>
                <ul className="board-items">
                  {items.map((it, i) => (
                    <li key={`${g.key}-${i}`}>{it}</li>
                  ))}
                </ul>
              </div>
            );
          })
        )}
      </section>

      <div className="board-sec-head">
        <h3>限额</h3>
        <button className="link-btn" onClick={onAdjust}>
          调整
        </button>
      </div>
      <div className="limits">
        <Meter
          label="轮次"
          value={usage.rounds}
          max={limits.max_rounds}
        />
        <Meter
          label="调用"
          value={usage.calls}
          max={limits.max_calls}
        />
        <Meter
          label="时长"
          value={usage.elapsedSec}
          max={limits.max_duration_secs}
          valueText={spent(usage.elapsedSec)}
          maxText={budget(limits.max_duration_secs)}
        />
      </div>
    </aside>
  );
}

// 用时写成人话：不到一分钟就是"42 秒"，超过就"3 分 20 秒"
function spent(sec: number) {
  if (sec < 60) return `${sec}秒`;
  const m = Math.floor(sec / 60);
  const s = sec % 60;
  return s ? `${m}分${s}秒` : `${m}分钟`;
}

function budget(sec: number) {
  if (sec < 3600) return `${Math.round(sec / 60)}分钟`;
  const h = sec / 3600;
  return Number.isInteger(h) ? `${h}小时` : `${h.toFixed(1)}小时`;
}

function Meter({
  label,
  value,
  max,
  valueText,
  maxText,
}: {
  label: string;
  value: number;
  max: number;
  valueText?: string;
  maxText?: string;
}) {
  const pct = max > 0 ? Math.min(100, (value / max) * 100) : 0;
  return (
    <div className="meter">
      <div className="meter-head">
        <span>{label}</span>
        <span className="mono">
          {valueText ?? value}
          <span className="counter-dim">/{maxText ?? max}</span>
        </span>
      </div>
      <div className="meter-track">
        <span style={{ width: `${pct}%` }} />
      </div>
    </div>
  );
}

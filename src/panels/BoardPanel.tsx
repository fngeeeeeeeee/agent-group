import { Button } from "@astryxdesign/core/Button";
import { ProgressBar } from "@astryxdesign/core/ProgressBar";
import type { Limits, TaskBoard, Usage, ParallelTask } from "../types";
import { Avatar, agentKey } from "../ui/Avatar";

type Props = {
  board: TaskBoard;
  usage: Usage;
  limits: Limits;
  tasks?: ParallelTask[];
  onAdjust: () => void;
};

const sections = [
  ["doing", "进行中"], ["todo", "待办"], ["blocked", "阻塞"], ["done", "已完成"],
] as const;

export default function BoardPanel({ board, tasks, usage, limits, onAdjust }: Props) {
  const total = sections.reduce((n, [key]) => n + board[key].length, 0);
  const done = board.done.length;
  return (
    <>
      <div className="board-head">
        <strong className="board-title">任务板</strong>
        <span className="board-sub">{total ? `${done} / ${total} 完成` : "暂无任务"}</span>
      </div>
      <div className="progress" role="progressbar" aria-label="任务完成度" aria-valuenow={done} aria-valuemax={total || 1}>
        <i style={{ width: (total ? 100 * done / total : 0) + "%" }} />
      </div>
      <div className="board-body">
        <div className="goal"><strong>目标</strong><div>{board.goal || "等待 Leader 更新任务板"}</div></div>
        {sections.map(([key, label]) => {
          const items = board[key];
          if (key === "blocked" && !items.length) return null;
          return <section key={key}>
            <div className="sec-title">{label}<span className="n">{items.length}</span></div>
            {!items.length && <div className="empty">—</div>}
            {items.map((item, i) => {
              const matches = tasks?.filter(t => t.task.trim() === item.trim());
              const owner = matches?.length === 1 ? matches[0].member : undefined;
              return (
                <div className={`task ${key}`} key={i}>
                  <span className="check" aria-hidden="true">{key === "done" ? "✓" : key === "blocked" ? "!" : ""}</span>
                  <div className="t-main">
                    <div className="t-text">{item}</div>
                    {owner && <div className="t-foot"><Avatar kind={agentKey(owner)} name={owner} />{owner}</div>}
                  </div>
                </div>
              );
            })}
          </section>;
        })}
        <details className="limits">
          <summary>运行限额</summary>
          <div className="limit-action">
            <Button label="调整限额" variant="ghost" size="sm" onClick={onAdjust} />
          </div>

          <div style={{ display: "grid", gap: "var(--spacing-2)" }}>
            <ProgressBar
              label="轮次"
              value={usage.rounds}
              max={limits.max_rounds}
              hasValueLabel
              formatValueLabel={(v, max) => `${v}/${max}`}
            />
            <ProgressBar
              label="调用"
              value={usage.calls}
              max={limits.max_calls}
              hasValueLabel
              formatValueLabel={(v, max) => `${v}/${max}`}
              variant={usage.calls >= limits.max_calls ? "warning" : "accent"}
            />
            <ProgressBar
              label="时长"
              value={usage.elapsedSec}
              max={limits.max_duration_secs}
              hasValueLabel
              formatValueLabel={(v, max) => `${spent(v)} / ${budget(max)}`}
            />
          </div>
        </details>
      </div>
    </>
  );
}

// 用时写成人话：不到一分钟就是"42秒"，超过就"3分20秒"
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

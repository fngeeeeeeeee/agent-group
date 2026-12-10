import { Button } from "@astryxdesign/core/Button";
import { ProgressBar } from "@astryxdesign/core/ProgressBar";
import type { Limits, TaskBoard, Usage } from "../types";

type Props = {
  board: TaskBoard;
  usage: Usage;
  limits: Limits;
  onAdjust: () => void;
};

const GROUPS = [
  { key: "doing", label: "进行中", variant: "info" },
  { key: "todo", label: "待办", variant: "neutral" },
  { key: "blocked", label: "阻塞", variant: "error" },
  { key: "done", label: "已完成", variant: "success" },
] as const;

export default function BoardPanel({ board, usage, limits, onAdjust }: Props) {
  const empty = !board.goal && GROUPS.every((g) => board[g.key].length === 0);

  return (
    <div className="ag-col-body">
      <div className="ag-board">
        <section>
          <SectionLabel text="目标" />
          <p
            style={{
              margin: "var(--spacing-1) 0 0",
              fontFamily: "var(--font-family-heading)",
              fontSize: "var(--font-size-sm)",
              lineHeight: 1.55,
              color: board.goal ? "var(--color-text-primary)" : "var(--color-text-secondary)",
            }}
          >
            {board.goal || "还没有目标。在下面说一句要做的事。"}
          </p>
        </section>

        <section>
          <SectionLabel text="进度" />
          {empty ? (
            <p
              style={{
                margin: "var(--spacing-1) 0 0",
                fontSize: "var(--font-size-xs)",
                color: "var(--color-text-secondary)",
              }}
            >
              Leader 开始派活后，这里会跟着任务板更新。
            </p>
          ) : (
            <div style={{ display: "grid", gap: "var(--spacing-3)", marginTop: "var(--spacing-2)" }}>
              {GROUPS.map((g) => {
                const items = board[g.key];
                if (items.length === 0) return null;
                return (
                  <div key={g.key} className="ag-task-group">
                    <div
                      style={{
                        display: "flex",
                        alignItems: "baseline",
                        justifyContent: "space-between",
                        gap: "var(--spacing-2)",
                      }}
                    >
                      <span style={{ fontSize: "var(--font-size-xs)" }}>{g.label}</span>
                      <span
                        style={{
                          fontFamily: "var(--font-family-code)",
                          fontSize: "var(--font-size-xs)",
                          color: `var(--color-text-${g.variant === "neutral" ? "secondary" : g.variant})`,
                        }}
                      >
                        {items.length}
                      </span>
                    </div>
                    {items.map((it, i) => (
                      <div key={`${g.key}-${i}`} className="ag-task">
                        <span
                          aria-hidden="true"
                          style={{
                            marginTop: 6,
                            width: 5,
                            height: 5,
                            flex: "0 0 auto",
                            borderRadius: "var(--radius-full)",
                            background:
                              g.key === "doing"
                                ? "var(--color-info)"
                                : g.key === "blocked"
                                  ? "var(--color-error)"
                                  : g.key === "done"
                                    ? "var(--color-success)"
                                    : "var(--color-neutral)",
                          }}
                        />
                        <span style={{ fontSize: "var(--font-size-xs)", lineHeight: 1.5 }}>{it}</span>
                      </div>
                    ))}
                  </div>
                );
              })}
            </div>
          )}
        </section>

        <section>
          <div
            style={{
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              marginBottom: "var(--spacing-2)",
            }}
          >
            <SectionLabel text="限额" />
            <Button label="调整" variant="ghost" size="sm" onClick={onAdjust} />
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
        </section>
      </div>
    </div>
  );
}

function SectionLabel({ text }: { text: string }) {
  return (
    <span
      style={{
        fontSize: "var(--font-size-xs)",
        letterSpacing: "0.02em",
        color: "var(--color-text-secondary)",
      }}
    >
      {text}
    </span>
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

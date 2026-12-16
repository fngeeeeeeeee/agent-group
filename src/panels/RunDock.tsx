import { useEffect, useMemo, useState, type ReactNode } from "react";
import { Button } from "@astryxdesign/core/Button";
import { IconChevronDown, IconTerminal } from "../ui/icons";
import { AGENTS, type ChatMessage, type NativeSession, type ParallelTask } from "../types";

type Props = {
  messages: ChatMessage[];
  resizeHandle: ReactNode;
  native?: NativeSession | null;
  nativeArchived?: boolean;
  parallelTasks?: ParallelTask[];
  canRetryParallel: boolean;
  onRetryParallel: (taskId: string) => void;
  onNativeAction: (action: "view" | "takeover" | "handback") => void;
};

const STORAGE_KEY = "agent-group.rundock";

function readCollapsed(): boolean {
  try {
    return localStorage.getItem(STORAGE_KEY) === "closed";
  } catch {
    return false;
  }
}

const TASK_STATE: Record<ParallelTask["state"], string> = {
  queued: "待执行",
  unconfirmed: "待核对",
  running: "运行中",
  succeeded: "已完成",
  failed: "失败",
  cancelled: "已取消",
};

export default function RunDock({ messages, resizeHandle, native, nativeArchived, parallelTasks, canRetryParallel, onRetryParallel, onNativeAction }: Props) {
  const [collapsed, setCollapsed] = useState<boolean>(readCollapsed);
  const review = parallelTasks?.find(t => t.delivery && !t.delivery.reviewed && t.delivery.conflicts.length > 0);
  const pendingReview = review?.id;

  useEffect(() => {
    if (pendingReview && canRetryParallel) setCollapsed(false);
  }, [pendingReview, canRetryParallel]);

  useEffect(() => {
    try {
      localStorage.setItem(STORAGE_KEY, collapsed ? "closed" : "open");
    } catch {
      // 隐私模式下写不进去，折叠状态只在本会话有效
    }
  }, [collapsed]);

  const lines = useMemo(
    () =>
      messages
        .filter((m) => m.kind === "agent" && m.meta)
        .map((m) => {
          const time = new Date(m.ts).toLocaleTimeString("zh-CN", {
            hour: "2-digit",
            minute: "2-digit",
            second: "2-digit",
            hour12: false,
          });
          return { id: m.id, time, from: m.from, meta: m.meta ?? "", error: Boolean(m.error) };
        }),
    [messages],
  );

  const last = lines[lines.length - 1];

  return (
    <section id="ag-runlog" className="ag-rundock" data-collapsed={collapsed ? "true" : undefined}>
      {!collapsed && resizeHandle}
      <div className="ag-rundock-bar">
        <button
          type="button"
          className="ag-rundock-head"
          onClick={() => setCollapsed((v) => !v)}
          aria-expanded={!collapsed}
        >
          <IconTerminal size={13} />
          <span style={{ fontSize: "var(--font-size-xs)" }}>运行记录</span>
          <span
            style={{
              fontFamily: "var(--font-family-code)",
              fontSize: "var(--font-size-xs)",
              color: "var(--color-text-secondary)",
            }}
          >
            {parallelTasks?.length ? `${parallelTasks.filter((task) => task.state === "succeeded").length}/${parallelTasks.length} 项完成` : lines.length > 0 ? `${lines.length} 次调用` : "暂无"}
          </span>
          <span
            style={{
              marginLeft: "auto",
              display: "flex",
              alignItems: "center",
              gap: "var(--spacing-2)",
              fontSize: "var(--font-size-xs)",
              color: "var(--color-text-secondary)",
              fontFamily: "var(--font-family-code)",
            }}
          >
            {last ? `${last.from} · ${last.time}` : ""}
            <IconChevronDown
              size={13}
              className={collapsed ? undefined : "ag-chevron-up"}
            />
          </span>
        </button>
        {native && (
          <div className="ag-native-controls">
            <span role="status">
              {native.label ?? AGENTS[native.agent].name}{native.phase !== "running" ? " · 已接管" : ""}
            </span>
            {!nativeArchived && native.agent !== "dsh" && <Button label="查看客户端" variant="ghost" size="sm" onClick={() => onNativeAction("view")} />}
          {nativeArchived && native.phase !== "ready" ? (
            <Button label="重新连接" variant="primary" size="sm" onClick={() => onNativeAction("handback")} />
          ) : native.phase === "running" ? (
              <Button label={native.agent === "dsh" ? "接管并等待交还" : "接管"} variant="secondary" size="sm" onClick={() => onNativeAction("takeover")} />
            ) : (
              <Button label="交还群聊" variant="primary" size="sm" isDisabled={native.phase !== "ready"}
                onClick={() => onNativeAction("handback")} />
            )}
          </div>
        )}
      </div>

      {!collapsed && (
        <div className="ag-rundock-body">
          {parallelTasks?.map((task) => (
            <div key={task.id} className="ag-parallel-task">
              <div className="ag-parallel-task-label">
                <strong>{task.member}</strong> · {TASK_STATE[task.state]} · {task.task}
              </div>
              {task.detail && <details><summary>查看详情</summary><div>{task.detail}</div></details>}
              {task.delivery && (
                <div className="ag-delivery">
                  <div>{task.delivery.git ? "Git 工作树" : "独立目录"} · {task.delivery.directory}</div>
                  {task.delivery.applied.length > 0 && (
                    <details><summary>已合入 {task.delivery.applied.length} 个文件</summary>{task.delivery.applied.join("\n")}</details>
                  )}
                  {task.delivery.conflicts.length > 0 && (
                    <div className="ag-conflicts">
                      {task.delivery.reviewed ? "已采用主目录版本" : "未自动合入"}{"\n"}
                      {task.delivery.conflicts.join("\n")}
                    </div>
                  )}
                </div>
              )}
              {(task.state === "failed" || task.state === "unconfirmed") && canRetryParallel && (
                <Button label={task.state === "unconfirmed" ? "已核对，重新执行" : `重试 ${task.member}`} variant="secondary" size="sm" onClick={() => onRetryParallel(task.id)} />
              )}
            </div>
          ))}
          {canRetryParallel && !!parallelTasks?.length && parallelTasks.every(task => task.state === "succeeded") && (
            review ? (
              <div className="ag-parallel-task">
                <span>请比较上方成员目录和主目录，手动合并要保留的内容。确认后将采用主目录当前版本。</span>
                <Button label="采用主目录现状并汇总" variant="primary" size="sm" onClick={() => onRetryParallel(`review:${review.id}`)} />
              </div>
            ) : <Button label="继续 Leader 汇总" variant="primary" size="sm" onClick={() => onRetryParallel("")} />
          )}
          {lines.length === 0 && !parallelTasks?.length ? (
            <span style={{ color: "var(--color-text-secondary)" }}>
              还没有调用记录。发一句话让 Leader 跑一轮，这里会显示每次调用的耗时和退出码。
            </span>
          ) : (
            lines.map((l) => (
              <div key={l.id} style={{ display: "flex", gap: "var(--spacing-3)" }}>
                <span style={{ color: "var(--color-text-secondary)" }}>{l.time}</span>
                <span style={{ minWidth: 84 }}>{l.from}</span>
                <span
                  style={{
                    color: l.error ? "var(--color-text-error)" : "var(--color-text-primary)",
                  }}
                >
                  {l.meta}
                </span>
              </div>
            ))
          )}
        </div>
      )}
    </section>
  );
}

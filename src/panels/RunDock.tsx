import { useEffect, useMemo, useState, type ReactNode } from "react";
import { Button } from "@astryxdesign/core/Button";
import { IconChevronDown } from "../ui/icons";
import { Avatar, agentKey } from "../ui/Avatar";
import { AGENTS, type AgentKind, type Usage, type Limits, type ChatMessage, type NativeSession, type ParallelTask } from "../types";

type Props = {
  onTasks: (id: string) => void;
  messages: ChatMessage[];
  controls: ReactNode;
  usage?: Usage;
  limits: Limits;
  running: AgentKind[];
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

export const TASK_STATE: Record<ParallelTask["state"], string> = {
  queued: "待执行",
  unconfirmed: "待核对",
  running: "运行中",
  succeeded: "已完成",
  failed: "失败",
  cancelled: "已取消",
};

export default function RunDock({ onTasks, usage, limits, running, controls, messages, resizeHandle, native, nativeArchived, parallelTasks, canRetryParallel, onRetryParallel, onNativeAction }: Props) {
  const [collapsed, setCollapsed] = useState<boolean>(readCollapsed);
  const review = parallelTasks?.find(t => t.delivery && !t.delivery.reviewed && t.delivery.conflicts.length > 0);
  const pendingReview = review?.id;

  useEffect(() => {
    if (canRetryParallel) setCollapsed(false);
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
        .filter((m) => (m.kind === "agent" && m.meta) || m.error)
        .map((m) => {
          const time = new Date(m.ts).toLocaleTimeString("zh-CN", {
            hour: "2-digit",
            minute: "2-digit",
            second: "2-digit",
            hour12: false,
          });
          return { id: m.id, time, text: m.text, kind: m.agent ?? agentKey(m.from), from: m.from, meta: m.meta ?? "", error: Boolean(m.error) };
        }),
    [messages],
  );

  const seconds = usage?.elapsedSec ?? 0;
  function locateMessage(id: string) {
    const item = document.querySelector<HTMLElement>(`[data-msg-id="${CSS.escape(id)}"]`);
    if (!item) return;
    item.scrollIntoView({ block: "center" });
    if (!window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      item.animate([{ opacity: .45 }, { opacity: 1 }], { duration: 500 });
    }
  }
  return (
    <div className="dock-space">
      {!collapsed && resizeHandle}
      <section id="ag-runlog" className="dock" data-collapsed={collapsed || undefined}>
      <div className="dock-bar">
        <button className="dock-left" onClick={() => setCollapsed(!collapsed)} aria-expanded={!collapsed}>
          <strong className="dock-title">运行记录</strong>
          {usage && <span className="dock-usage">
            轮次 <b>{usage.rounds}/{limits.max_rounds}</b> · 调用 <b>{usage.calls}/{limits.max_calls}</b> · 用时 <b>{Math.floor(seconds / 60)}:{String(seconds % 60).padStart(2, "0")}</b>
          </span>}
        </button>
        {controls}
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
        <button className="icon-btn" aria-label={collapsed ? "展开运行记录" : "收起运行记录"} onClick={() => setCollapsed(!collapsed)}>
          <IconChevronDown size={14} className={collapsed ? undefined : "ag-chevron-up"} />
        </button>
      </div>

      {!collapsed && (
        <div className="ag-rundock-body">
          {parallelTasks?.map((task) => (
            <div key={task.id} className={`ag-parallel-task run ${task.state}`}>
              <div className="ag-parallel-task-label">
                <Avatar kind={agentKey(task.member)} name={task.member} /> <strong>{task.member}</strong> · {TASK_STATE[task.state]} · {task.task}
              </div>
              {task.detail && <details><summary>查看详情</summary><div>{task.detail}</div></details>}
              {task.delivery && (
                <div className="ag-delivery">
                  {!!task.delivery.changes?.length && <button className="chip" onClick={() => onTasks(task.id)}>查看差异</button>}
                  <div>{task.delivery.git ? "Git 工作树" : "独立目录"} · {task.delivery.directory}</div>
                  {task.delivery.backup_dir && <div>原件备份 · {task.delivery.backup_dir}</div>}
                  {task.delivery.applied.length > 0 && (
                    <details><summary>已合入 {task.delivery.applied.length} 个文件</summary>{task.delivery.applied.join("\n")}</details>
                  )}
                  {task.delivery.conflicts.length > 0 && (
                    <div className="ag-conflicts">
                      {task.delivery.reviewed ? "已按主目录现状汇总" : "未自动合入"}{"\n"}
                      {task.delivery.conflicts.join("\n")}
                    </div>
                  )}
                </div>
              )}
              {(task.state === "cancelled" || task.state === "failed" || task.state === "unconfirmed") && canRetryParallel && (
                <Button label={task.state === "unconfirmed" ? (task.attempt ? "已核对，重新执行" : "派发此任务") : `重试 ${task.member}`} variant="secondary" size="sm" onClick={() => onRetryParallel(task.id)} />
              )}
            </div>
          ))}
          {canRetryParallel && !!parallelTasks?.length && parallelTasks.every(task => task.state === "succeeded") && (
            review ? (
              <div className="ag-parallel-task">
                <span>请点「查看差异」选择成员版本，或手动合并。确认后将采用主目录当前版本。</span>
                <Button label="采用主目录现状并汇总" variant="primary" size="sm" onClick={() => onRetryParallel(`review:${review.id}`)} />
              </div>
            ) : <Button label="继续 Leader 汇总" variant="primary" size="sm" onClick={() => onRetryParallel("")} />
          )}
          {!lines.length && !parallelTasks?.length && !running.length && <span className="empty">发起任务后，这里会显示每次调用的耗时和结果。</span>}
          <div className="runs">
            {running.filter(kind => !parallelTasks?.some(t => t.state === "running" && agentKey(t.member) === kind)).map(kind => (
              <div className="run running" key={kind}>
                <div className="run-head"><Avatar kind={kind} /><strong className="run-name">{AGENTS[kind].name}</strong><span className="run-state running">运行中</span></div>
                <div className="run-title">正在等待回复</div>
                <div className="run-meta">第 {usage?.rounds} 轮</div>
              </div>
            ))}
            {lines.slice().reverse().map(l => (
              <button type="button" className="run" key={l.id} title={l.meta + "\n" + l.text}
                onClick={() => locateMessage(l.id)}>
                <div className="run-head">
                  <Avatar kind={l.kind} name={l.from} /><strong className="run-name">{l.from}</strong>
                  <span className={`run-state ${l.error ? "error" : "done"}`}>{l.error ? "出错" : "完成"}</span>
                </div>
                <div className="run-title">{l.text}</div>
                <div className="run-meta">{l.time}{l.meta && " · " + l.meta}</div>
              </button>
            ))}
          </div>
        </div>
      )}
      </section>
    </div>
  );
}

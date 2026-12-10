import { useEffect, useMemo, useState } from "react";
import { IconChevronDown, IconTerminal } from "../ui/icons";
import type { ChatMessage } from "../types";

type Props = {
  messages: ChatMessage[];
};

const STORAGE_KEY = "agent-group.rundock";

function readCollapsed(): boolean {
  try {
    return localStorage.getItem(STORAGE_KEY) === "closed";
  } catch {
    return false;
  }
}

export default function RunDock({ messages }: Props) {
  const [collapsed, setCollapsed] = useState<boolean>(readCollapsed);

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
    <section className="ag-rundock" data-collapsed={collapsed ? "true" : undefined}>
      <button
        type="button"
        className="ag-rundock-head"
        onClick={() => setCollapsed((v) => !v)}
        aria-expanded={!collapsed}
        style={{
          all: "unset",
          display: "flex",
          alignItems: "center",
          gap: "var(--spacing-2)",
          height: 32,
          padding: "0 var(--spacing-3)",
          borderBottom: "1px solid var(--color-border)",
          background: "var(--color-background-surface)",
          cursor: "pointer",
          boxSizing: "border-box",
        }}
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
          {lines.length > 0 ? `${lines.length} 次调用` : "暂无"}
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

      {!collapsed && (
        <div className="ag-rundock-body">
          {lines.length === 0 ? (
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

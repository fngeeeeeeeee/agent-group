import { useEffect, useRef } from "react";
import { AGENTS } from "../types";
import type { AgentKind, ChatMessage, SessionState } from "../types";

type Props = {
  messages: ChatMessage[];
  session: SessionState;
  running: AgentKind | null;
  ready: { workspace: boolean; members: number; leader: boolean };
};

export default function Transcript({ messages, session, running, ready }: Props) {
  const endRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    endRef.current?.scrollIntoView({ block: "end" });
  }, [messages.length, session, running]);

  return (
    <div className="ag-transcript">
      {messages.length === 0 && <Blank ready={ready} />}

      {messages.map((m) => {
        const time = new Date(m.ts).toLocaleTimeString("zh-CN", {
          hour: "2-digit",
          minute: "2-digit",
          second: "2-digit",
          hour12: false,
        });

        if (m.kind === "system") {
          return (
            <div
              key={m.id}
              className="ag-sysmsg"
              style={m.error ? { color: "var(--color-text-error)" } : undefined}
            >
              <span>{m.text}</span>
            </div>
          );
        }

        const isUser = m.kind === "user";
        const color = isUser ? "var(--color-text-secondary)" : AGENTS[m.agent ?? "claude"].color;

        return (
          <article
            key={m.id}
            className="ag-msg"
            data-msg-id={m.id}
            data-error={m.error ? "true" : undefined}
          >
            <span
              aria-hidden="true"
              style={{
                marginTop: 6,
                width: 9,
                height: 9,
                borderRadius: "var(--radius-full)",
                background: color,
              }}
            />
            <div style={{ minWidth: 0 }}>
              <header className="ag-msg-head">
                <span style={{ fontWeight: "var(--font-weight-semibold)" }}>{m.from}</span>
                {m.role === "leader" && (
                  <span
                    style={{
                      fontFamily: "var(--font-family-code)",
                      fontSize: "var(--font-size-xs)",
                      color: "var(--color-info)",
                      border: "1px solid var(--color-border)",
                      borderRadius: "var(--radius-full)",
                      padding: "0 6px",
                      lineHeight: 1.6,
                    }}
                  >
                    leader
                  </span>
                )}
                <time
                  style={{
                    marginLeft: "auto",
                    fontFamily: "var(--font-family-code)",
                    fontSize: "var(--font-size-xs)",
                    color: "var(--color-text-secondary)",
                    fontVariantNumeric: "tabular-nums",
                  }}
                >
                  {time}
                </time>
              </header>
              <div className="ag-msg-text" style={{ marginTop: 2 }}>
                <Body text={m.text} />
              </div>
              {m.meta && (
                <div
                  style={{
                    marginTop: "var(--spacing-1)",
                    fontFamily: "var(--font-family-code)",
                    fontSize: "var(--font-size-xs)",
                    color: "var(--color-text-secondary)",
                  }}
                >
                  {m.meta}
                </div>
              )}
            </div>
          </article>
        );
      })}

      {session === "running" && (
        <div className="ag-sysmsg" style={{ color: "var(--color-info)" }}>
          <span>
            {running ? `正在等 ${AGENTS[running].name} 回话` : "正在等 Leader 决定下一位"}
          </span>
        </div>
      )}

      <div ref={endRef} />
    </div>
  );
}

function Body({ text }: { text: string }) {
  // 只把 @某某 提出来加色，其余原样保留（含换行）
  const parts = text.split(/(@[^\s@，,：:。]+)/g);
  return (
    <>
      {parts.map((p, i) =>
        p.startsWith("@") ? (
          <span key={i} style={{ color: "var(--color-info)" }}>{p}</span>
        ) : (
          p
        ),
      )}
    </>
  );
}

function Blank({ ready }: { ready: Props["ready"] }) {
  const steps = [
    { done: ready.workspace, text: "给这个群选一个工作文件夹，所有 agent 都在里面干活" },
    { done: ready.members > 0, text: "点群名右边的「成员」，把 agent 拉进这个群" },
    { done: ready.leader, text: "指定一位 Leader，由它决定谁先动手" },
    { done: false, text: "在下面说一句目标，群聊就开始运转" },
  ];

  return (
    <div style={{ maxWidth: 520, margin: "0 auto", paddingTop: "var(--spacing-6)" }}>
      <h2
        style={{
          margin: 0,
          fontFamily: "var(--font-family-heading)",
          fontSize: "var(--font-size-2xl)",
          fontWeight: "var(--font-weight-semibold)",
          letterSpacing: "-0.02em",
        }}
      >
        还没有开始
      </h2>
      <p style={{ margin: "var(--spacing-2) 0 var(--spacing-5)", color: "var(--color-text-secondary)" }}>
        你当群主，Leader 负责派活，成员在自己的回合里改文件、跑测试、回来汇报。
      </p>
      <ol style={{ listStyle: "none", margin: 0, padding: 0, display: "grid", gap: "var(--spacing-2)" }}>
        {steps.map((s, i) => (
          <li
            key={i}
            style={{
              display: "grid",
              gridTemplateColumns: "1.5rem 1fr",
              gap: "var(--spacing-2)",
              alignItems: "baseline",
              color: s.done ? "var(--color-text-secondary)" : "var(--color-text-primary)",
            }}
          >
            <span
              style={{
                fontFamily: "var(--font-family-code)",
                fontSize: "var(--font-size-xs)",
                color: s.done ? "var(--color-text-success)" : "var(--color-text-secondary)",
              }}
            >
              {s.done ? "✓" : String(i + 1).padStart(2, "0")}
            </span>
            <span>{s.text}</span>
          </li>
        ))}
      </ol>
    </div>
  );
}

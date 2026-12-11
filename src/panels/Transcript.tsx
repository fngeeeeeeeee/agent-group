import { useLayoutEffect, useRef, type CSSProperties } from "react";
import { AGENTS } from "../types";
import type { AgentKind, ChatMessage, SessionState } from "../types";

type Props = {
  messages: ChatMessage[];
  session: SessionState;
  running: AgentKind | null;
  ready: { workspace: boolean; members: number; leader: boolean };
};

export default function Transcript({ messages, session, running, ready }: Props) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const atBottom = useRef(true);

  useLayoutEffect(() => {
    const transcript = scrollRef.current;
    if (transcript) transcript.scrollTop = transcript.scrollHeight;
    atBottom.current = true;
  }, [messages.length, session, running]);

  useLayoutEffect(() => {
    const transcript = scrollRef.current;
    const content = contentRef.current;
    if (!transcript || !content) return;
    const observer = new ResizeObserver(() => {
      if (atBottom.current) transcript.scrollTop = transcript.scrollHeight;
    });
    observer.observe(transcript);
    observer.observe(content);
    return () => observer.disconnect();
  }, []);

  return (
    <div
      className="ag-transcript"
      ref={scrollRef}
      onScroll={({ currentTarget }) => {
        atBottom.current = currentTarget.scrollHeight - currentTarget.clientHeight - currentTarget.scrollTop <= 4;
      }}
    >
      <div className="ag-transcript-content" ref={contentRef}>
        {messages.length === 0 && <Blank ready={ready} />}
        {messages.map((message) => <Message key={message.id} message={message} />)}
        {session === "running" && (
          <div className="ag-sysmsg" style={{ color: "var(--color-info)" }}>
            <span>
              {running ? `正在等 ${AGENTS[running].name} 回话` : "正在等 Leader 决定下一位"}
            </span>
          </div>
        )}
      </div>
    </div>
  );
}

function Message({ message }: { message: ChatMessage }) {
  if (message.kind === "system") {
    return (
      <div className="ag-sysmsg" data-error={message.error || undefined}>
        <span>{message.text}</span>
      </div>
    );
  }

  const agent = message.agent
    ? AGENTS[message.agent]
    : Object.values(AGENTS).find(({ name, cli }) => name === message.from || cli === message.from);
  const style = agent ? ({ "--ag-sender-color": agent.color } as CSSProperties) : undefined;
  const timestamp = new Date(message.ts);

  return (
    <article
      className="ag-msg"
      data-msg-id={message.id}
      data-kind={message.kind}
      data-error={message.error || undefined}
      style={style}
    >
      <header className="ag-msg-head">
        <span className="ag-msg-name">{message.from}</span>
        {message.role === "leader" && <span className="ag-pill">Leader</span>}
        <time>
          {timestamp.toLocaleTimeString("zh-CN", {
            hour: "2-digit",
            minute: "2-digit",
            second: "2-digit",
            hour12: false,
          })}
        </time>
      </header>
      <div className="ag-msg-text"><Body text={message.text} /></div>
      {message.meta && <div className="ag-msg-meta">{message.meta}</div>}
    </article>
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

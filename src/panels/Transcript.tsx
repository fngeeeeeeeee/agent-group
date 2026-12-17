import { useLayoutEffect, useRef } from "react";
import { Avatar, agentKey } from "../ui/Avatar";
import { AGENTS } from "../types";
import type { AgentKind, ChatMessage, SessionState } from "../types";

type Props = {
  messages: ChatMessage[];
  session: SessionState;
  running: {kind?:AgentKind;name?:string}[];
  ready: { workspace: boolean; members: number; leader: boolean };
};

export default function Transcript({ messages, session, running, ready }: Props) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const atBottom = useRef(true);

  const runningKey = running.map(r=>r.name??r.kind).join();
  useLayoutEffect(() => {
    const transcript = scrollRef.current;
    if (transcript) transcript.scrollTop = transcript.scrollHeight;
    atBottom.current = true;
  }, [messages.length, session, runningKey]);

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
      className="messages"
      ref={scrollRef}
      onScroll={({ currentTarget }) => {
        atBottom.current = currentTarget.scrollHeight - currentTarget.clientHeight - currentTarget.scrollTop <= 4;
      }}
    >
      <div className="msgs" ref={contentRef}>
        {messages.length === 0 && <Blank ready={ready} />}
        {messages.map((message) => <Message key={message.id} message={message} />)}
        {session === "running" && running.map(({kind,name}) => (
          <article key={name??kind} className="msg agent">
            <Avatar kind={kind??agentKey(name??"")} name={name} />
            <div className="msg-body">
              <header className="meta"><span className="who">{name??(kind && AGENTS[kind].name)}</span>正在运行</header>
              <div className="bubble"><span className="typing"><i /><i /><i /></span></div>
            </div>
          </article>
        ))}
        {session === "running" && !running.length && <div className="sys">等待 Leader 分派</div>}
      </div>
    </div>
  );
}

function Message({ message }: { message: ChatMessage }) {
  if (message.kind === "system") {
    return (
      <div className="sys" data-msg-id={message.id} data-error={message.error || undefined}>
        <span>{message.text}</span>
      </div>
    );
  }

  const agent = message.agent ?? agentKey(message.from);
  const timestamp = new Date(message.ts);

  return (
    <article
      className={`msg ${message.kind}`}
      data-msg-id={message.id}
      data-kind={message.kind}
      data-error={message.error || undefined}
    >
      <Avatar kind={message.kind === "user" ? "you" : agent} name={message.from} />
      <div className="msg-body">
      <header className="meta" title={message.meta}>
        <span className="who">{message.from}</span>
        {message.role === "leader" && <span className="role-tag">Leader</span>}
        <time>
          {timestamp.toLocaleTimeString("zh-CN", {
            hour: "2-digit",
            minute: "2-digit",
            hour12: false,
          })}
        </time>
      </header>
      <div className="bubble"><Body text={message.text} /></div>
      </div>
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
          <span key={i} className="at">{p}</span>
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
    { done: ready.members > 0, text: "点群名右边的成员头像，把 agent 拉进这个群" },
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

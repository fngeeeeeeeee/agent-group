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
    <div className="transcript">
      {messages.length === 0 && <Blank ready={ready} />}

      {messages.map((m) => {
        const time = new Date(m.ts).toLocaleTimeString("zh-CN", { hour12: false });

        if (m.kind === "system") {
          return (
            <div key={m.id} className={`msg system ${m.error ? "error" : ""}`}>
              <span className="system-text">{m.text}</span>
            </div>
          );
        }

        const isUser = m.kind === "user";
        const color = isUser ? "var(--ink)" : AGENTS[m.agent ?? "claude"].color;

        return (
          <article
            key={m.id}
            className={`msg ${isUser ? "user" : "agent"}`}
            style={{ ["--c" as string]: color }}
          >
            <span className="dot" />
            <header className="msg-head">
              <b>{m.from}</b>
              {m.role === "leader" && <em className="leader-tag">Leader</em>}
              <time>{time}</time>
            </header>
            <Body text={m.text} />
            {m.meta && <footer className="msg-meta">{m.meta}</footer>}
          </article>
        );
      })}

      {session === "running" && (
        <div className="msg running">
          <span className="pulse" />
          <span className="system-text">
            {running ? `正在等 ${AGENTS[running].name} 回话…` : "正在等 Leader 决定下一位…"}
          </span>
        </div>
      )}

      <div ref={endRef} />
    </div>
  );
}

function Body({ text }: { text: string }) {
  // 只高亮 @某某，其余原样保留（含换行）
  const parts = text.split(/(@[^\s@，,：:。]+)/g);
  return (
    <p className="msg-body">
      {parts.map((p, i) =>
        p.startsWith("@") ? (
          <span key={i} className="mention">
            {p}
          </span>
        ) : (
          p
        ),
      )}
    </p>
  );
}

function Blank({ ready }: { ready: Props["ready"] }) {
  const steps = [
    { done: ready.workspace, text: "选一个工作文件夹，所有 agent 都在里面干活" },
    { done: ready.members > 0, text: "把要进群的成员拉进左侧名册" },
    { done: ready.leader, text: "指定一位 Leader，由它决定谁先动手" },
    { done: false, text: "在下面说一句目标，群聊就开始运转" },
  ];

  return (
    <div className="blank">
      <h3>还没有开始</h3>
      <p>你当群主，Leader 负责派活，成员在自己的回合里改文件、跑测试、回来汇报。</p>
      <ol className="ready">
        {steps.map((s, i) => (
          <li key={i} className={s.done ? "done" : ""}>
            <i>{s.done ? "✓" : ""}</i>
            <span>{s.text}</span>
          </li>
        ))}
      </ol>
    </div>
  );
}

import { useEffect, useLayoutEffect, useRef, useState, type ComponentProps } from "react";
import GroupHeader from "./GroupHeader";
import ChatSearch from "./ChatSearch";
import "../styles/search.css";
import { Avatar, agentKey } from "../ui/Avatar";
import { AGENTS } from "../types";
import type { AgentKind, ChatMessage } from "../types";

type Props = {
  header: Omit<ComponentProps<typeof GroupHeader>, "searching" | "onSearch">;
  running: {kind?:AgentKind;name?:string}[];
  ready: { workspace: boolean; members: number; leader: boolean };
};

export default function Transcript({ header, running, ready }: Props) {
  const { messages, session, members } = header.group;
  const [searching, setSearching] = useState(false);
  const [target, setTarget] = useState<{id: string; start: number; length: number} | null>(null);
  const frame = useRef<HTMLDivElement>(null);
  useEffect(() => {
    function find(event: KeyboardEvent) {
      if (!(event.ctrlKey || event.metaKey) || event.key.toLowerCase() !== "f" ||
          event.altKey || event.shiftKey || document.querySelector("dialog[open]") ||
          frame.current?.closest("[inert]")) return;
      event.preventDefault();
      setSearching(true);
      frame.current?.querySelector<HTMLInputElement>("input[type=search]")?.select();
    }
    window.addEventListener("keydown", find);
    return () => window.removeEventListener("keydown", find);
  }, []);
  useLayoutEffect(() => {
    if (!target) return;
    const selected = frame.current?.querySelector<HTMLElement>("[data-found]");
    (selected?.querySelector("mark") ?? selected)?.scrollIntoView({block: "center"});
    const timer = setTimeout(() => setTarget(null), 4500);
    return () => clearTimeout(timer);
  }, [target]);
  const scrollRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const atBottom = useRef(true);

  const runningKey = running.map(r=>r.name??r.kind).join();
  useLayoutEffect(() => {
    const transcript = scrollRef.current;
    if (transcript && atBottom.current) transcript.scrollTop = transcript.scrollHeight;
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
    <>
    <GroupHeader {...header} searching={searching} onSearch={() => setSearching(!searching)} />
    <div className="history-frame" ref={frame}>
    {searching && <ChatSearch messages={messages} members={members}
      close={() => setSearching(false)} jump={(id, start, length) => {
        setSearching(false);
        setTarget({id, start, length});
      }} />}
    <div inert={searching}
      className="messages"
      ref={scrollRef}
      onScroll={({ currentTarget }) => {
        atBottom.current = currentTarget.scrollHeight - currentTarget.clientHeight - currentTarget.scrollTop <= 4;
      }}
    >
      <div className="msgs" ref={contentRef}>
        {messages.length === 0 && <Blank ready={ready} />}
        {messages.map(message => <Message key={message.id} message={message} hit={target?.id === message.id ? target : undefined} />)}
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
    </div>
    </>
  );
}

function Message({ message, hit }: { message: ChatMessage; hit?: {start: number; length: number} }) {
  const text = message.text;
  const highlighted = hit?.length ? <>{text.slice(0, hit.start)}<mark>{text.slice(hit.start, hit.start + hit.length)}</mark>{text.slice(hit.start + hit.length)}</> : null;
  if (message.kind === "system") {
    return (
      <div className="sys" data-found={hit ? true : undefined} data-msg-id={message.id} data-error={message.error || undefined}>
        <span>{highlighted ?? text}</span>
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
      data-found={hit ? true : undefined}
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
      <div className="bubble">{highlighted ?? <Body text={text} />}</div>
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

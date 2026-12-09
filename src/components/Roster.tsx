import { AGENTS, KINDS } from "../types";
import type { AgentKind, AgentRuntime, CliStatus, MemberState } from "../types";

type Props = {
  clis: CliStatus[];
  members: Record<AgentKind, MemberState>;
  runtime: Record<AgentKind, AgentRuntime>;
  onToggle: (kind: AgentKind) => void;
  onLeader: (kind: AgentKind) => void;
};

export default function Roster({ clis, members, runtime, onToggle, onLeader }: Props) {
  const byKind = new Map(clis.map((c) => [c.kind, c]));
  const joined = KINDS.filter((k) => members[k].joined);
  const rest = KINDS.filter((k) => !members[k].joined);
  const leader = joined.find((k) => members[k].role === "leader");

  return (
    <aside className="roster">
      <div className="panel-head">
        <h2>成员</h2>
        <span className="count">{joined.length}</span>
      </div>

      {joined.length === 0 ? (
        <p className="empty-hint">
          还没有成员。检测到可用的 CLI 后，点一下把它拉进群，再指定一位 Leader。
        </p>
      ) : (
        <ul className="list">
          {joined.map((kind) => (
            <Row
              key={kind}
              kind={kind}
              status={byKind.get(kind)}
              joined
              isLeader={members[kind].role === "leader"}
              live={runtime[kind]}
              onToggle={onToggle}
              onLeader={onLeader}
            />
          ))}
        </ul>
      )}

      {rest.length > 0 && (
        <>
          <div className="panel-head sub">
            <h2>未加入</h2>
          </div>
          <ul className="list">
            {rest.map((kind) => (
              <Row
                key={kind}
                kind={kind}
                status={byKind.get(kind)}
                joined={false}
                isLeader={false}
                live={runtime[kind]}
                onToggle={onToggle}
                onLeader={onLeader}
              />
            ))}
          </ul>
        </>
      )}

      <div className="roster-foot">
        {leader ? (
          <>
            当前 Leader：<b>{AGENTS[leader].name}</b>
          </>
        ) : (
          "选中成员后，点名字右侧的「设为 Leader」"
        )}
      </div>
    </aside>
  );
}

function Row({
  kind,
  status,
  joined,
  isLeader,
  live,
  onToggle,
  onLeader,
}: {
  kind: AgentKind;
  status?: CliStatus;
  joined: boolean;
  isLeader: boolean;
  live: AgentRuntime;
  onToggle: (kind: AgentKind) => void;
  onLeader: (kind: AgentKind) => void;
}) {
  const meta = AGENTS[kind];
  const usable = Boolean(status?.ok);
  const sub =
    live === "running"
      ? "运行中…"
      : live === "error"
        ? "调用出错"
        : !status
          ? "未检测到"
          : status.ok
            ? status.version || status.detail
            : status.detail;

  return (
    <li
      className={`member ${joined ? "on" : ""} ${usable ? "" : "off"} ${live}`}
      style={{ ["--c" as string]: meta.color }}
    >
      <button
        className="member-hit"
        onClick={() => usable && onToggle(kind)}
        disabled={!usable}
        title={usable ? (joined ? "移出群聊" : "加入群聊") : status?.detail}
      >
        <span className="dot" />
        <span className="member-lines">
          <span className="member-name">
            {meta.name}
            {joined && isLeader && <em className="leader-tag">Leader</em>}
          </span>
          <span className="member-sub">{sub}</span>
        </span>
      </button>

      {joined && !isLeader && (
        <button
          className="role-pill"
          onClick={() => onLeader(kind)}
          title={`把 ${meta.name} 设为 Leader`}
        >
          设为 Leader
        </button>
      )}
    </li>
  );
}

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
    <div className="ag-col-body">
      <div className="ag-roster">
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
      </div>

      {rest.length > 0 && (
        <>
          <div className="ag-col-head" style={{ borderTop: "1px solid var(--color-border)" }}>
            <span
              style={{
                fontSize: "var(--font-size-xs)",
                color: "var(--color-text-secondary)",
              }}
            >
              未加入
            </span>
          </div>
          <div className="ag-roster">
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
          </div>
        </>
      )}

      <div
        style={{
          padding: "var(--spacing-3)",
          borderTop: "1px solid var(--color-border)",
          color: "var(--color-text-secondary)",
          fontSize: "var(--font-size-xs)",
          marginTop: "auto",
        }}
      >
        {leader ? (
          <>
            当前 Leader：
            <b style={{ color: "var(--color-text-primary)" }}>{AGENTS[leader].name}</b>
          </>
        ) : (
          "加入成员后，在行内把它设为 Leader"
        )}
      </div>
    </div>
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
    <div
      className="ag-roster-row"
      data-off={!usable ? "true" : undefined}
      style={{ gridTemplateColumns: "10px 1fr auto" }}
    >
      <span
        className="ag-dot"
        data-state={live === "running" ? "running" : live === "error" ? "error" : undefined}
        style={joined ? { background: meta.color, boxShadow: "none" } : undefined}
      />
      <button
        type="button"
        onClick={() => usable && onToggle(kind)}
        disabled={!usable}
        title={usable ? (joined ? "移出群聊" : "加入群聊") : status?.detail}
        style={{
          all: "unset",
          display: "flex",
          flexDirection: "column",
          gap: 2,
          minWidth: 0,
          cursor: usable ? "pointer" : "not-allowed",
        }}
      >
        <span style={{ display: "flex", alignItems: "center", gap: "var(--spacing-2)" }}>
          <span style={{ fontWeight: joined ? "var(--font-weight-medium)" : undefined }}>
            {meta.name}
          </span>
          {isLeader && (
            <span
              style={{
                fontFamily: "var(--font-family-code)",
                fontSize: "var(--font-size-xs)",
                color: "var(--color-info)",
                border: "1px solid var(--color-border)",
                borderRadius: "var(--radius-full)",
                padding: "0 6px",
              }}
            >
              leader
            </span>
          )}
        </span>
        <span
          style={{
            fontSize: "var(--font-size-xs)",
            color: "var(--color-text-secondary)",
            overflow: "hidden",
            textOverflow: "ellipsis",
            whiteSpace: "nowrap",
          }}
        >
          {sub}
        </span>
      </button>

      {joined && !isLeader ? (
        <button
          type="button"
          onClick={() => onLeader(kind)}
          title={`把 ${meta.name} 设为 Leader`}
          style={{
            all: "unset",
            cursor: "pointer",
            fontSize: "var(--font-size-xs)",
            color: "var(--color-text-secondary)",
            border: "1px solid var(--color-border)",
            borderRadius: "var(--radius-full)",
            padding: "1px 8px",
          }}
        >
          设为 Leader
        </button>
      ) : (
        <span />
      )}
    </div>
  );
}

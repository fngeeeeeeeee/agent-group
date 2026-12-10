import { AGENTS, KINDS } from "../types";
import type { AgentKind, AgentRuntime, CliStatus, MemberState } from "../types";

type Props = {
  kind: AgentKind;
  status?: CliStatus;
  live: AgentRuntime;
  isLeader: boolean;
  /** 勾选列表里：是否已选中 */
  checked?: boolean;
  /** 勾选列表里：整行可点 */
  onSelect?: (kind: AgentKind) => void;
  /** 按钮行的自带状态（已在群里 / 可用） */
  disabled?: boolean;
  onLeader?: (kind: AgentKind) => void;
  onRemove?: (kind: AgentKind) => void;
};

export default function AgentRow({
  kind,
  status,
  live,
  isLeader,
  checked,
  onSelect,
  disabled,
  onLeader,
  onRemove,
}: Props) {
  const meta = AGENTS[kind];
  const usable = Boolean(status?.ok);
  const off = disabled ?? !usable;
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
      className="ag-agent-row"
      data-off={off ? "true" : undefined}
      data-checked={checked ? "true" : undefined}
    >
      <span
        className="ag-dot"
        data-state={live === "running" ? "running" : live === "error" ? "error" : undefined}
        style={
          onSelect && !checked
            ? { background: "transparent", boxShadow: `inset 0 0 0 1.5px ${meta.color}` }
            : { background: meta.color, boxShadow: "none" }
        }
      />

      {onSelect ? (
        <button
          type="button"
          className="ag-agent-main"
          onClick={() => !off && onSelect(kind)}
          disabled={off}
          title={usable ? (checked ? "取消选择" : "选中") : status?.detail}
        >
          <Line kind={kind} isLeader={isLeader} checked={checked} />
          <Sub text={sub} />
        </button>
      ) : (
        <div className="ag-agent-main">
          <Line kind={kind} isLeader={isLeader} />
          <Sub text={sub} />
        </div>
      )}

      {onLeader || onRemove ? (
        <div className="ag-agent-actions">
          {onLeader && !isLeader && (
            <button
              type="button"
              className="ag-minibtn"
              onClick={() => onLeader(kind)}
              title={`把 ${meta.name} 设为 Leader`}
            >
              设为 Leader
            </button>
          )}
          {onRemove && (
            <button
              type="button"
              className="ag-minibtn"
              onClick={() => onRemove(kind)}
              title={`把 ${meta.name} 移出群聊`}
            >
              移出
            </button>
          )}
        </div>
      ) : (
        <span />
      )}
    </div>
  );
}

function Line({
  kind,
  isLeader,
  checked,
}: {
  kind: AgentKind;
  isLeader: boolean;
  checked?: boolean;
}) {
  return (
    <span className="ag-agent-line">
      <span className="ag-agent-name">{AGENTS[kind].name}</span>
      {isLeader && <span className="ag-pill">leader</span>}
      {checked && (
        <span className="ag-check" aria-hidden="true">
          ✓
        </span>
      )}
    </span>
  );
}

function Sub({ text }: { text: string }) {
  return <span className="ag-agent-sub">{text}</span>;
}

export function joinedKinds(members: Record<AgentKind, MemberState>): AgentKind[] {
  return KINDS.filter((k) => members[k].joined);
}

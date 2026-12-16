import { useState } from "react";
import { IS_TAURI, pickCliPath, verifyDshAccount } from "../api";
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
  cliPath?: string | null;
  onCliPathChange?: (path: string | null) => void;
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
  cliPath,
  onCliPathChange,
}: Props) {
  const meta = AGENTS[kind];
  const [picking, setPicking] = useState(false);
  const [pathError, setPathError] = useState("");
  const [manual, setManual] = useState<{path: string; account: string | null} | null>(null);
  const [checking, setChecking] = useState(false);
  const [result, setResult] = useState("");
  const account = cliPath ? (manual?.path === cliPath ? manual.account : null) : status?.account;
  async function verify() {
    setChecking(true);
    setResult("");
    try {
      await verifyDshAccount(cliPath);
      setResult("已收到 DeepSeek 账号回复");
    } catch (e) {
      setResult(String(e));
    } finally {
      setChecking(false);
    }
  }
  const usable = Boolean(cliPath || status?.ok);
  const off = disabled ?? !usable;
  const sub =
    live === "running"
      ? "运行中…"
      : live === "error"
        ? "调用出错"
        : cliPath || status?.version || status?.detail || "未检测到";

  async function choosePath() {
    setPicking(true);
    setPathError("");
    try {
      const selected = await pickCliPath(kind, cliPath);
      if (selected) {
        setManual(selected);
        setResult("");
        onCliPathChange?.(selected.path);
      }
    } catch (error) {
      setPathError(String(error));
    } finally {
      setPicking(false);
    }
  }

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

      {(onCliPathChange || onLeader || onRemove) && (
        <div className="ag-agent-actions">
          {onCliPathChange && (
            <>
              <button
                type="button"
                className="ag-minibtn"
                disabled={picking || checking}
                aria-label={`选择 ${meta.name} CLI 路径`}
                onClick={() => void choosePath()}
              >
                {picking ? "检测中…" : cliPath ? "换路径" : "选路径"}
              </button>
              {cliPath && (
                <button
                  type="button"
                  className="ag-minibtn"
                  disabled={picking || checking}
                  aria-label={`恢复 ${meta.name} CLI 自动检测`}
                  onClick={() => {
                    setPathError("");
                    setResult("");
                    onCliPathChange(null);
                  }}
                >
                  用自动
                </button>
              )}
            </>
          )}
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
      )}
      {account && <div className="ag-account">{account}</div>}
      {IS_TAURI && kind === "dsh" && usable && live === "idle" && (
        <div className="ag-account" aria-live="polite">
          <button type="button" className="ag-minibtn" disabled={checking || picking} onClick={verify}>
            {checking ? "验证中…" : "验证账号"}
          </button>{" "}
          {result || "发送一条固定测试消息，会消耗账号额度"}
        </div>
      )}
      {pathError && <p className="ag-agent-path-error" role="alert">{pathError}</p>}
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
  return <span className="ag-agent-sub" title={text}>{text}</span>;
}

export function joinedKinds(members: Record<AgentKind, MemberState>): AgentKind[] {
  return KINDS.filter((k) => members[k].joined);
}

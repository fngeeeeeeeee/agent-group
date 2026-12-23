import ConnectionCheck from "./ConnectionCheck";
import { Avatar } from "../ui/Avatar";
import { useEffect, useState } from "react";
import { IS_TAURI, checkCliPath, pickCliPath } from "../api";
import { AGENTS } from "../types";
import type { AgentKind, AgentRuntime, CliStatus, MemberConfig } from "../types";

// Multiple instances can share one saved launcher. Keep only in-flight checks.
const pending = new Map<string, ReturnType<typeof checkCliPath>>();
function inspectHarness(path: string) {
  const existing = pending.get(path);
  if (existing) return existing;
  const check = checkCliPath("dsh", path).finally(() => pending.delete(path));
  pending.set(path, check);
  return check;
}

type Props = {
  kind: AgentKind;
  name?: string;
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
  model?: string | null;
  cliPath?: string | null;
  onCliPathChange?: (path: string | null) => void;
};

export default function AgentRow({
  kind,
  name,
  status,
  live,
  isLeader,
  checked,
  onSelect,
  disabled,
  onLeader,
  onRemove,
  model,
  cliPath,
  onCliPathChange,
}: Props) {
  const meta = AGENTS[kind];
  const [picking, setPicking] = useState(false);
  const [pathError, setPathError] = useState("");
  const [manual, setManual] = useState<{path: string; account: string | null; info?: CliStatus} | null>(null);
  const [checking, setChecking] = useState(false);
  const [selection, setSelection] = useState(0);
  const [inspecting, setInspecting] = useState(false);
  const sameLauncher = kind === "dsh" && status?.ok && cliPath === status.program;
  const inspected = manual && manual.path === cliPath && (kind !== "dsh" || manual.info === status);
  const account = cliPath ? (inspected ? manual.account : sameLauncher ? status?.account : null) : status?.account;
  useEffect(() => {
    if (!IS_TAURI || kind !== "dsh" || !cliPath || sameLauncher || inspected) {
      setInspecting(false);
      return;
    }
    let current = true;
    setInspecting(true);
    setPathError("");
    inspectHarness(cliPath).then(result => {
      if (current) setManual({path: cliPath, account: result.account, info: status});
    }).catch(() => {
      if (!current) return;
      setManual(null);
      setPathError("无法检测已保存的 Harness 路径，请检查程序或改用自动检测。");
    }).finally(() => { if (current) setInspecting(false); });
    return () => { current = false; };
  }, [cliPath, kind, sameLauncher, status, inspected]);
  const usable = Boolean(cliPath || status?.ok);
  const off = disabled ?? !usable;
  const sub =
    live === "running"
      ? "运行中…"
      : live === "error"
        ? "调用出错"
        : cliPath || status?.version || (IS_TAURI && (kind === "codex" || kind === "dsh") ? "自动检测" : status?.detail) || "未检测到";

  async function choosePath() {
    setPicking(true);
    setPathError("");
    try {
      const selected = await pickCliPath(kind, cliPath);
      if (selected) {
        setManual({...selected, info: status});
        setSelection(value => value + 1);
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
      <Avatar kind={kind} />

      {onSelect ? (
        <button
          type="button"
          className="ag-agent-main"
          onClick={() => !off && onSelect(kind)}
          disabled={off}
          title={usable ? (checked ? "取消选择" : "选中") : status?.detail}
        >
          <Line name={name} kind={kind} isLeader={isLeader} checked={checked} />
          <Sub text={sub} />
        </button>
      ) : (
        <div className="ag-agent-main">
          <Line name={name} kind={kind} isLeader={isLeader} />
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
                title={kind === "codex" || kind === "dsh" ? "可选桌面程序或 CLI，验证后保存 CLI 路径" : "选择 CLI 文件"}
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
                    setSelection(value => value + 1);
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
      {IS_TAURI && (kind === "dsh" || kind === "codex") && live !== "running" ? (
        <div className="ag-account">
          {inspecting ? <span role="status">正在识别 Harness 本地登录…</span> : <ConnectionCheck key={JSON.stringify([kind, cliPath, model, selection])}
            kind={kind} info={status} path={cliPath} account={account} model={model}
            disabled={picking} onBusy={setChecking} />}
        </div>
      ) : account && <div className="ag-account">{account}</div>}
      {pathError && <p className="ag-agent-path-error" role="alert">{pathError}</p>}
    </div>
  );
}

function Line({
  name,
  kind,
  isLeader,
  checked,
}: {
  name?: string;
  kind: AgentKind;
  isLeader: boolean;
  checked?: boolean;
}) {
  return (
    <span className="ag-agent-line">
      <span className="ag-agent-name">{name ?? AGENTS[kind].name}</span>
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

export function joinedKinds(members: MemberConfig[]): AgentKind[] {
  return members.map(m=>m.cli);
}

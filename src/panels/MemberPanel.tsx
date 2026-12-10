import { Button } from "@astryxdesign/core/Button";
import { Dialog, DialogHeader } from "@astryxdesign/core/Dialog";
import { Layout } from "@astryxdesign/core/Layout";
import { IS_TAURI } from "../api";
import { KINDS } from "../types";
import type { AgentKind, AgentRuntime, CliStatus, MemberState } from "../types";
import AgentRow from "./AgentRow";

type Props = {
  title: string;
  clis: CliStatus[];
  members: Record<AgentKind, MemberState>;
  runtime: Record<AgentKind, AgentRuntime>;
  onInvite: (kinds: AgentKind[]) => void;
  onRemove: (kind: AgentKind) => void;
  onLeader: (kind: AgentKind) => void;
  onCliPathChange: (kind: AgentKind, path: string | null) => void;
  onClose: () => void;
};

export default function MemberPanel({
  title,
  clis,
  members,
  runtime,
  onInvite,
  onRemove,
  onLeader,
  onCliPathChange,
  onClose,
}: Props) {
  const byKind = new Map(clis.map((c) => [c.kind, c]));
  const joined = KINDS.filter((k) => members[k].joined);
  const rest = KINDS.filter((k) => !members[k].joined);

  return (
    <Dialog isOpen onOpenChange={(next) => !next && onClose()} width={460} purpose="form">
      <Layout
        header={<DialogHeader title={`${title} · 成员`} onOpenChange={onClose} hasDivider />}
        content={
          <div className="ag-memberpanel">
            <section>
              <div className="ag-panel-label">在群里</div>
              {joined.length === 0 ? (
                <p className="ag-panel-hint">还没有成员。从下面拉几个进来。</p>
              ) : (
                <div className="ag-agent-list">
                  {joined.map((kind) => (
                    <AgentRow
                      key={kind}
                      kind={kind}
                      status={byKind.get(kind)}
                      live={runtime[kind]}
                      isLeader={members[kind].role === "leader"}
                      disabled={false}
                      onLeader={onLeader}
                      onRemove={onRemove}
                      cliPath={members[kind].cli_path}
                      onCliPathChange={IS_TAURI ? (path) => onCliPathChange(kind, path) : undefined}
                    />
                  ))}
                </div>
              )}
            </section>

            {rest.length > 0 && (
              <section>
                <div className="ag-panel-label">拉进这个群</div>
                <div className="ag-agent-list">
                  {rest.map((kind) => {
                    const status = byKind.get(kind);
                    return (
                      <AgentRow
                        key={kind}
                        kind={kind}
                        status={status}
                        live={runtime[kind]}
                        isLeader={false}
                        onSelect={(k) => onInvite([k])}
                        cliPath={members[kind].cli_path}
                        onCliPathChange={IS_TAURI ? (path) => onCliPathChange(kind, path) : undefined}
                      />
                    );
                  })}
                </div>
                <p className="ag-panel-hint">
                  同一个 agent 可以同时在多个群里，拉进来不影响它在别处的会话。
                </p>
              </section>
            )}
          </div>
        }
        footer={
          <div
            style={{
              display: "flex",
              justifyContent: "flex-end",
              padding: "var(--spacing-3) var(--spacing-4)",
            }}
          >
            <Button label="完成" variant="primary" onClick={onClose} />
          </div>
        }
      />
    </Dialog>
  );
}

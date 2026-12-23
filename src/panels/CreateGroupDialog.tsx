import { useEffect, useState } from "react";
import { Button } from "@astryxdesign/core/Button";
import { Dialog, DialogHeader } from "@astryxdesign/core/Dialog";
import { Layout } from "@astryxdesign/core/Layout";
import * as api from "../api";
import { AGENTS, KINDS, suggestName } from "../types";
import { developmentTeam } from "../teams";
import type { AgentKind, CliStatus, TeamTemplate } from "../types";
import { IconCheck, IconFolder } from "../ui/icons";
import AgentRow from "./AgentRow";

type Props = {
  templates: TeamTemplate[];
  onDelete: (name: string) => void;
  clis: CliStatus[];
  onClose: () => void;
  onCreate: (input: {
    kinds: AgentKind[];
    template?: TeamTemplate;
    name: string;
    workspace: string;
    leader?: AgentKind;
    cliPaths: Partial<Record<AgentKind, string | null>>;
  }) => void;
};

export default function CreateGroupDialog({ clis, onClose, onCreate, templates, onDelete }: Props) {
  const [choice, setChoice] = useState("");
  const [deleting, setDeleting] = useState(false);
  const teams = [developmentTeam, ...templates];
  const template = teams.find(t => t.name === choice);
  const byKind = new Map(clis.map((c) => [c.kind, c]));
  const [picked, setPicked] = useState<AgentKind[]>([]);
  const [name, setName] = useState("");
  const [leader, setLeader] = useState<AgentKind | null>(null);
  const [workspace, setWorkspace] = useState("");
  const [picking, setPicking] = useState(false);
  const [cliPaths, setCliPaths] = useState<Partial<Record<AgentKind, string | null>>>({});

  const usable = KINDS.filter((k) => cliPaths[k] || byKind.get(k)?.ok);
  const selected = template ? template.members.map(m => m.cli) : picked.filter((k) => usable.includes(k));
  const missing = [...new Set(selected.filter(k => !usable.includes(k)))];

  function toggle(kind: AgentKind) {
    setPicked((prev) =>
      prev.includes(kind)
        ? prev.filter((k) => k !== kind)
        : prev.length < 4 ? [...prev,kind] : prev,
    );
  }

  // Leader 被取消勾选时自动落到剩下的第一位
  useEffect(() => {
    if (!leader || !picked.includes(leader)) setLeader(picked[0] ?? null);
  }, [leader, picked]);

  async function pickFolder() {
    if (!api.IS_TAURI) return;
    setPicking(true);
    try {
      const pickedPath = await api.pickWorkspace();
      if (pickedPath) setWorkspace(pickedPath);
    } catch {
      // 用户取消选择或系统对话框出错，保持原值
    } finally {
      setPicking(false);
    }
  }

  return (
    <Dialog isOpen onOpenChange={(next) => !next && onClose()} width={500} purpose="form">
      <Layout
        header={<DialogHeader title="发起群聊" onOpenChange={onClose} hasDivider />}
        content={
          <div className="ag-form">
            <section>
              <label className="ag-panel-label" htmlFor="team-template">群聊模板</label>
              <div className="ag-team-row">
                <select id="team-template" className="ag-input" value={choice}
                  onChange={e => { setChoice(e.target.value); setDeleting(false); }}>
                  <option value="">自选成员</option>
                  {teams.map(t => <option key={t.name} value={t.name}>
                    {t.name}{t === developmentTeam ? " · 内置" : ""}
                  </option>)}
                </select>
                {template && template !== developmentTeam && (
                  <button className="ag-minibtn" onClick={() => {
                    if (!deleting) { setDeleting(true); return; }
                    onDelete(template.name); setChoice(""); setDeleting(false);
                  }}>{deleting ? "确认删除" : "删除模板"}</button>
                )}
              </div>
              {!template && <p className="ag-panel-hint">可在群聊的成员面板保存自己的分工模板。</p>}
            </section>
            {template ? <section>
              <div className="ag-panel-label">成员分工 · 建群后可调整</div>
              {template.members.map(m => (
                <details className="ag-team-member" key={m.name}>
                  <summary>{m.name}{m.is_leader && " · Leader"}　{m.duty || AGENTS[m.cli].name}</summary>
                  <p>{AGENTS[m.cli].cli} · {m.instructions || "无个人提示词"}</p>
                </details>
              ))}
              {missing.length > 0 && <p className="ag-panel-hint" role="alert">
                请先为 {missing.map(k => AGENTS[k].name).join("、")} 选择可用路径，模板成员会全部保留。
              </p>}
              {[...new Set(selected)].map(kind =>
                <AgentRow key={kind} kind={kind} status={byKind.get(kind)} live="idle" isLeader={false}
                  cliPath={cliPaths[kind]} onCliPathChange={api.IS_TAURI ? path =>
                    setCliPaths(prev => ({...prev, [kind]: path})) : undefined} />
              )}
            </section> : <section>
              <div className="ag-panel-label">拉谁进群</div>
              {usable.length === 0 && (
                <p className="ag-panel-hint">
                  没检测到可用的 CLI。已安装的 CLI 可以手动选路径。
                </p>
              )}
              <div className="ag-agent-list">
                {KINDS.map((kind) => (
                  <AgentRow
                    key={kind}
                    kind={kind}
                    status={byKind.get(kind)}
                    live="idle"
                    isLeader={false}
                    checked={selected.includes(kind)}
                    onSelect={toggle}
                    cliPath={cliPaths[kind]}
                    onCliPathChange={api.IS_TAURI ? (path) => {
                      setCliPaths((prev) => ({ ...prev, [kind]: path }));
                      if (!path && !byKind.get(kind)?.ok) {
                        setPicked((prev) => prev.filter((k) => k !== kind));
                      }
                    } : undefined}
                  />
                ))}
              </div>
            </section>}

            <section>
              <label className="ag-panel-label" htmlFor="ag-group-name">
                群聊名称
              </label>
              <input
                id="ag-group-name"
                className="ag-input"
                value={name}
                placeholder={suggestName(selected)}
                onChange={(e) => setName(e.target.value)}
              />
              <p className="ag-panel-hint">不填就用成员名自动拼一个，之后还能改。</p>
            </section>

            {!template && selected.length > 0 && (
              <section>
                <div className="ag-panel-label">谁是 Leader</div>
                <div className="ag-chips">
                  {[...new Set(selected)].map((kind) => (
                    <button
                      key={kind}
                      type="button"
                      className="ag-chip"
                      data-on={leader === kind ? "true" : undefined}
                      onClick={() => setLeader(kind)}
                    >
                      {leader === kind && <IconCheck size={12} />}
                      {AGENTS[kind].name}
                    </button>
                  ))}
                </div>
                {(["codex","dsh"] as const).filter(k=>selected.includes(k)).map(k=>
                  <div className="tc-row" key={k}>
                    <span>{AGENTS[k].name} × {selected.filter(v=>v===k).length}</span>
                    <button type="button" className="ag-minibtn" disabled={selected.length>=4} onClick={()=>setPicked([...selected,k])}>增加一个 {AGENTS[k].name}</button>
                    <button type="button" className="ag-minibtn" disabled={selected.filter(v=>v===k).length<2} onClick={()=>setPicked(selected.filter((_,i)=>i!==selected.lastIndexOf(k)))}>减少一个</button>
                  </div>)}
                <p className="ag-panel-hint">每群上限 4 人。同类成员默认第一位担任所选 Leader，建群后可更换。</p>
              </section>
            )}

            <section>
              <div className="ag-panel-label">工作文件夹</div>
              <div className="ag-folder-row">
                <span className="ag-folder-path" data-empty={workspace ? undefined : "true"}>
                  {workspace || "还没选，建完群再选也行"}
                </span>
                {api.IS_TAURI ? (
                  <Button
                    label={workspace ? "换一个" : "选择"}
                    variant="secondary"
                    size="sm"
                    icon={<IconFolder size={14} />}
                    isLoading={picking}
                    onClick={pickFolder}
                  />
                ) : (
                  <span className="ag-panel-hint">演示环境里固定用示例文件夹</span>
                )}
              </div>
            </section>
          </div>
        }
        footer={
          <div
            style={{
              display: "flex",
              justifyContent: "flex-end",
              gap: "var(--spacing-2)",
              padding: "var(--spacing-3) var(--spacing-4)",
            }}
          >
            <Button label="取消" variant="secondary" onClick={onClose} />
            <Button
              label="创建群聊"
              variant="primary"
              isDisabled={selected.length === 0 || missing.length > 0}
              onClick={() =>
                onCreate({ template, kinds: selected, name, workspace, leader: leader ?? undefined, cliPaths })
              }
            />
          </div>
        }
      />
    </Dialog>
  );
}

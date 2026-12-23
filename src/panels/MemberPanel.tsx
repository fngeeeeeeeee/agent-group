import { useState } from "react";
import { Button } from "@astryxdesign/core/Button";
import { Dialog, DialogHeader } from "@astryxdesign/core/Dialog";
import { Layout } from "@astryxdesign/core/Layout";
import { IS_TAURI } from "../api";
import { AGENTS, KINDS } from "../types";
import type { AgentKind, AgentRuntime, CliStatus, MemberConfig, TeamTemplate, ParallelTask } from "../types";
import { developmentTeam, snapshotTeam } from "../teams";
import AgentRow from "./AgentRow";

type Props = {
  templates: TeamTemplate[];
  onRole: (id: string, duty: string, instructions: string) => void;
  onSaveTemplate: (team: TeamTemplate) => void;
  title: string;
  clis: CliStatus[];
  detecting: boolean;
  onDetect: () => void;
  members: MemberConfig[];
  tasks?: ParallelTask[];
  current?: string;
  locked: boolean;
  runtime: Record<AgentKind, AgentRuntime>;
  onInvite: (kind: AgentKind, path?:string|null) => void;
  onRemove: (id: string) => void;
  onLeader: (id: string) => void;
  onRename: (id:string,name:string)=>void;
  onCliPathChange: (id: string, path: string | null) => void;
  onClose: () => void;
};

export default function MemberPanel({
  title, current, tasks, locked, onRename, templates, onRole, onSaveTemplate,
  clis, detecting, onDetect,
  members,
  runtime,
  onInvite,
  onRemove,
  onLeader,
  onCliPathChange,
  onClose,
}: Props) {
  const byKind = new Map(clis.map((c) => [c.kind, c]));
  const joined = members;
  const rest = KINDS.filter(k=>!members.some(m=>m.cli===k));
  const [role, setRole] = useState<{id: string; duty: string; instructions: string} | null>(null);
  const [templateName, setTemplateName] = useState("");
  const [saved, setSaved] = useState("");
  const [overwrite, setOverwrite] = useState(false);
  const key = templateName.trim();
  const duplicate = templates.some(t => t.name === key);
  const [edit,setEdit]=useState("");
  const [draft,setDraft]=useState("");
  const [paths,setPaths]=useState<Partial<Record<AgentKind,string|null>>>({});
  const invalid = !draft || /[\s@，,：:。、\u0000-\u001f]/.test(draft) ||
    ["done","all","全体","并行","所有人",...KINDS.map(k=>AGENTS[k].name.toLowerCase())].includes(draft.toLowerCase()) ||
    members.some(m=>m.instance_id!==edit && m.name.toLowerCase()===draft.toLowerCase());
  const running = tasks?.filter(t=>t.state==="running") ?? [];

  return (
    <Dialog isOpen onOpenChange={(next) => !next && onClose()} width={560} purpose="form">
      <Layout
        header={<DialogHeader title={`${title} · 成员`} onOpenChange={onClose} hasDivider />}
        content={
          <div className="ag-memberpanel">
            {IS_TAURI && <div className="ag-connection-actions">
              <strong>连接诊断</strong>
              <button type="button" className="ag-minibtn" disabled={detecting || locked} onClick={onDetect}>
                {detecting ? "正在检测…" : "重新检测"}
              </button>
            </div>}
            <section>
              <div className="ag-panel-label">在群里</div>
              {joined.length === 0 ? (
                <p className="ag-panel-hint">还没有成员。从下面拉几个进来。</p>
              ) : (
                <div className="ag-agent-list">
                  {joined.map(m => (
                    <div key={m.instance_id}>
                      <AgentRow kind={m.cli} name={m.name} status={byKind.get(m.cli)}
                        live={running.length ? running.some(t=>t.instance_id===m.instance_id)?"running":"idle" : current && current!==m.name?"idle":runtime[m.cli]}
                        isLeader={m.is_leader} disabled={false}
                        onLeader={locked?undefined:()=>onLeader(m.instance_id)}
                        onRemove={locked?undefined:()=>onRemove(m.instance_id)}
                        model={m.model} cliPath={m.cli_path}
                        onCliPathChange={IS_TAURI ? path=>onCliPathChange(m.instance_id,path) : undefined} />
                      {m.duty && <div className="ag-duty">{m.duty}</div>}
                      {!locked && role?.id === m.instance_id ? (
                        <div className="ag-role-form">
                          <label>职责 · Leader 派活时可见
                            <input className="ag-input" placeholder="例如前端工程师" maxLength={80}
                              value={role.duty} onChange={e => setRole({...role, duty: e.target.value})} />
                          </label>
                          <label>个人提示词 · 仅加入该成员的请求
                            <textarea className="ag-input" rows={4} maxLength={1500}
                              placeholder="说明工作范围、交付要求和注意事项，请勿填写密钥。"
                              value={role.instructions} onChange={e => setRole({...role, instructions: e.target.value})} />
                          </label>
                          <div className="ag-chips">
                            <button className="ag-minibtn" onClick={() => {
                              onRole(role.id, role.duty.trim(), role.instructions.trim());
                              setRole(null);
                            }}>保存角色</button>
                            <button className="ag-minibtn" onClick={() => setRole(null)}>取消</button>
                          </div>
                        </div>
                      ) : !locked && <div className="ag-instance-tools">
                        {edit===m.instance_id ? <>
                          <input className="ag-input" aria-label="成员名称" maxLength={32} value={draft} onChange={e=>setDraft(e.target.value)} />
                          <button className="ag-minibtn" disabled={invalid} onClick={()=>{onRename(edit,draft);setEdit("");}}>保存名称</button>
                          <button className="ag-minibtn" onClick={()=>setEdit("")}>取消</button>
                          {invalid && <small>请使用唯一名称，避开保留词、空格及分隔符。</small>}
                        </> : <>
                          <button className="ag-minibtn" disabled={!!role || !!edit}
                            onClick={() => setRole({id: m.instance_id, duty: m.duty ?? "", instructions: m.instructions ?? ""})}>
                            {m.duty || m.instructions ? "编辑角色" : "设置角色"}
                          </button>
                          <button className="ag-minibtn" disabled={!!role} onClick={()=>{setDraft(m.name);setEdit(m.instance_id);}}>改名</button>
                          {(m.cli==="codex" || m.cli==="dsh") && members.find(v=>v.cli===m.cli)===m &&
                            <button className="ag-minibtn" disabled={members.length>=4} onClick={()=>onInvite(m.cli,m.cli_path)}>增加一个 {AGENTS[m.cli].name}</button>}
                        </>}
                      </div>}
                    </div>
                  ))}
                </div>
              )}
            </section>

            {!locked && members.length > 0 && !role && !edit && (
              <section>
                <label className="ag-panel-label" htmlFor="team-name">保存群聊模板</label>
                <div className="ag-team-row">
                  <input id="team-name" className="ag-input" maxLength={40} value={templateName}
                    placeholder="输入模板名称" onChange={e => {
                      setTemplateName(e.target.value); setSaved(""); setOverwrite(false);
                    }} />
                  <button className="ag-minibtn" disabled={!key || key === developmentTeam.name} onClick={() => {
                    if (duplicate && !overwrite) { setOverwrite(true); return; }
                    onSaveTemplate(snapshotTeam(key, members));
                    setSaved(key); setTemplateName(""); setOverwrite(false);
                  }}>{duplicate ? overwrite ? "确认覆盖" : "覆盖模板" : "保存模板"}</button>
                </div>
                <p className="ag-panel-hint" role="status">{key === developmentTeam.name ? "请避开内置模板名称。" :
                  saved ? "已添加「" + saved + "」，可在发起群聊时选用。" :
                  "保存成员、Leader、职责和个人提示词。新群单独选择工作目录和 CLI 路径。"}</p>
              </section>
            )}

            {!locked && members.length<4 && rest.length > 0 && (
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
                        onSelect={k=>onInvite(k,paths[k])}
                        cliPath={paths[kind]}
                        onCliPathChange={IS_TAURI ? (path) => setPaths(prev=>({...prev,[kind]:path})) : undefined}
                      />
                    );
                  })}
                </div>
                <p className="ag-panel-hint">
                  每群最多 4 人。同类成员共享本机账号额度，分别接收任务。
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

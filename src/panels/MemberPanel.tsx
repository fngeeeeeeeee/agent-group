import { useState } from "react";
import { Button } from "@astryxdesign/core/Button";
import { Dialog, DialogHeader } from "@astryxdesign/core/Dialog";
import { Layout } from "@astryxdesign/core/Layout";
import { IS_TAURI } from "../api";
import { AGENTS, KINDS } from "../types";
import type { AgentKind, AgentRuntime, CliStatus, MemberConfig, ParallelTask } from "../types";
import AgentRow from "./AgentRow";

type Props = {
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
  title, current, tasks, locked, onRename,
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
                      {!locked && <div className="ag-instance-tools">
                        {edit===m.instance_id ? <>
                          <input className="ag-input" aria-label="成员名称" maxLength={32} value={draft} onChange={e=>setDraft(e.target.value)} />
                          <button className="ag-minibtn" disabled={invalid} onClick={()=>{onRename(edit,draft);setEdit("");}}>保存名称</button>
                          <button className="ag-minibtn" onClick={()=>setEdit("")}>取消</button>
                          {invalid && <small>请使用唯一名称，避开保留词、空格及分隔符。</small>}
                        </> : <>
                          <button className="ag-minibtn" onClick={()=>{setDraft(m.name);setEdit(m.instance_id);}}>改名</button>
                          {(m.cli==="codex" || m.cli==="dsh") && members.find(v=>v.cli===m.cli)===m &&
                            <button className="ag-minibtn" disabled={members.length>=4} onClick={()=>onInvite(m.cli,m.cli_path)}>增加一个 {AGENTS[m.cli].name}</button>}
                        </>}
                      </div>}
                    </div>
                  ))}
                </div>
              )}
            </section>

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

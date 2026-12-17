import { useEffect, useState } from "react";
import { taskCenter } from "../api";

const names = { log: "运行日志", cache: "差异缓存", copy: "临时副本", worktree: "Git 工作树" };
type Entry = {
  key: string; path: string; bytes: number; category: keyof typeof names;
  member: string; warning: boolean; modified: number;
};
type Scan = { entries: Entry[]; skipped: number };

function size(bytes: number) {
  const unit = Math.min(3, Math.floor(Math.log(Math.max(bytes,1))/Math.log(1024)));
  return (bytes / 1024 ** unit).toFixed(unit ? 2 : 0) + " " + ["B","KiB","MiB","GiB"][unit];
}
const sum = (items: Entry[]) => size(items.reduce((total, item) => total + item.bytes, 0));

export default function TaskStorage({gid, locked}: {gid: string; locked: boolean}) {
  const [scan, setScan] = useState<Scan>();
  const [selected, select] = useState<string[]>([]);
  const [confirm, setConfirm] = useState(false);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");
  const [version, reload] = useState(0);
  useEffect(() => {
    let active = true;
    setScan(undefined);
    select([]);
    setConfirm(false);
    taskCenter<Scan>(gid, {kind:"inventory"}).then(result => {
      if (active) setScan(result);
    }).catch(e=>{ if (active) setNotice(String(e)); });
    return () => { active = false; };
  }, [gid, version]);
  async function clean() {
    setBusy(true);
    try {
      const result = await taskCenter<{removed:number;failed:string[]}>(gid, {kind:"clean",selected});
      setNotice(["已清理约 " + size(result.removed), ...result.failed].join("\n"));
    } catch(e) { setNotice(String(e)); }
    finally { setBusy(false); reload(v=>v+1); }
  }
  const entries = scan?.entries ?? [];
  const picked = entries.filter(e=>selected.includes(e.key));
  return <div className="tc-storage">
    <div className="tc-actions">
      <div className="tc-row">
        <strong>{scan ? entries.length + " 项 · " + sum(entries) : notice ? "清理清单" : "正在扫描…"}</strong>
        <button disabled={busy} onClick={()=>{setNotice("");reload(v=>v+1);}}>重新扫描</button>
        {!confirm ? <button disabled={!picked.length || locked || busy} onClick={()=>setConfirm(true)}>
          清理所选（{picked.length} 项 · {sum(picked)}）
        </button> : <>
          <button disabled={busy} onClick={()=>setConfirm(false)}>取消</button>
          <button disabled={busy || locked} className="tc-danger" onClick={clean}>确认永久删除 {picked.length} 项 · {sum(picked)}</button>
        </>}
      </div>
      {confirm ? <div className="tc-warning">删除后无法恢复，相关日志或文件差异将不可查看。
        {picked.some(e=>e.warning) && "副本和工作树内尚未合入的内容也将一并删除，请先核对。"}
      </div> : <p>仅列出本群当前工作目录的记录。保留聊天、任务板、主目录文件和冲突备份。{scan?.skipped ? "已跳过 " + scan.skipped + " 个待处理或无法核实的项目。" : ""}</p>}
      {locked && <p>请先结束当前任务并处理待确认事项。</p>}
      {notice && <pre role="status">{notice}</pre>}
    </div>
    <div className="tc-list">
      {scan && !entries.length && <p>暂无可清理的文件。</p>}
      {(confirm ? picked : entries).map(e=><label key={e.key}>
        <input type="checkbox" checked={selected.includes(e.key)} disabled={confirm || busy}
          onChange={ev=>select(ev.target.checked ? [...selected,e.key] : selected.filter(k=>k!==e.key))} />
        <div><strong>{names[e.category]} · {e.member}</strong>　{new Date(e.modified).toLocaleString()}
          <div>{e.path}</div></div>
        <strong>{size(e.bytes)}</strong>
      </label>)}
    </div>
  </div>;
}

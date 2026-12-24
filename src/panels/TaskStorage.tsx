import { useEffect, useState } from "react";
import { taskCenter } from "../api";
import { categories, filterStorage, oldDiagnostics } from "../storageReview";
import type { Category, Entry } from "../storageReview";

type Scan = { entries: Entry[]; skipped: number; backup_bytes: number | null };

function size(bytes: number) {
  const unit = Math.min(3, Math.floor(Math.log(Math.max(bytes,1))/Math.log(1024)));
  return (bytes / 1024 ** unit).toFixed(unit ? 2 : 0) + " " + ["B","KiB","MiB","GiB"][unit];
}
const sum = (items: Entry[]) => size(items.reduce((total, item) => total + item.bytes, 0));

export default function TaskStorage({gid, locked}: {gid: string; locked: boolean}) {
  const [scan, setScan] = useState<Scan>();
  const [selected, select] = useState<Set<string>>(new Set());
  const [category, setCategory] = useState<Category | "all">("all");
  const [days, setDays] = useState(0);
  const [now, setNow] = useState(Date.now);
  const [confirm, setConfirm] = useState(false);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");
  const [version, reload] = useState(0);
  function resetSelection() {
    select(new Set());
    setConfirm(false);
  }
  useEffect(() => {
    let active = true;
    setScan(undefined);
    resetSelection();
    taskCenter<Scan>(gid, {kind:"inventory"}).then(result => {
      if (active) { setNow(Date.now()); setScan(result); }
    }).catch(e=>{ if (active) setNotice(String(e)); });
    return () => { active = false; };
  }, [gid, version]);
  async function clean() {
    setBusy(true);
    try {
      const result = await taskCenter<{removed:number;failed:string[]}>(gid, {kind:"clean",selected:picked.map(e=>e.key)});
      setNotice(["已清理约 " + size(result.removed), ...result.failed].join("\n"));
    } catch(e) { setNotice(String(e)); }
    finally { setBusy(false); reload(v=>v+1); }
  }
  const entries = scan?.entries ?? [];
  const visible = filterStorage(entries, category, days, now);
  const picked = visible.filter(e=>selected.has(e.key));
  const old = oldDiagnostics(visible, now);
  const frozen = busy || confirm || locked;
  const toggle = (key: string) => select(previous => {
    const next = new Set(previous);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    return next;
  });
  return <div className="tc-storage">
    <div className="tc-actions">
      <div className="tc-row">
        <strong>{scan ? "可选 " + entries.length + " 项 · " + sum(entries) : notice ? "清理清单" : "正在扫描…"}</strong>
        {scan && <span>备份已保护 · {scan.backup_bytes == null ? "大小未知" : size(scan.backup_bytes)}</span>}
        <button disabled={busy || confirm} onClick={()=>{setNotice("");reload(v=>v+1);}}>重新扫描</button>
        {!confirm ? <button disabled={!picked.length || locked || busy} onClick={()=>setConfirm(true)}>
          清理所选（{picked.length} 项 · {sum(picked)}）
        </button> : <>
          <button disabled={busy} onClick={()=>setConfirm(false)}>取消</button>
          <button disabled={busy || locked} className="tc-danger" onClick={clean}>确认永久删除 {picked.length} 项 · {sum(picked)}</button>
        </>}
      </div>
      {scan && !confirm && <div className="tc-row">
        <select aria-label="文件类别" disabled={busy} value={category} onChange={e=>{
          resetSelection(); setCategory(e.target.value as Category | "all");
        }}>
          <option value="all">全部类别</option>
          {(Object.keys(categories) as Category[]).map(key => {
            const rows = entries.filter(e => e.category === key);
            return <option key={key} value={key}>{categories[key]} · {rows.length} 项 · {sum(rows)}</option>;
          })}
        </select>
        <select aria-label="最后修改时间" disabled={busy} value={days} onChange={e=>{
          resetSelection(); setDays(Number(e.target.value));
        }}>
          <option value={0}>全部时间</option>
          {[7, 30, 90].map(n=><option key={n} value={n}>{n} 天前</option>)}
        </select>
        <span>当前 {visible.length} 项 · {sum(visible)}</span>
        <button disabled={frozen || !old.length} title="仅选择当前筛选中 30 天前的成功日志和无冲突差异缓存，替换当前选择"
          onClick={()=>select(new Set(old.map(e=>e.key)))}>仅勾选旧日志和缓存 · {sum(old)}</button>
        <button disabled={busy || !picked.length} onClick={resetSelection}>清空选择</button>
      </div>}
      {confirm ? <div className="tc-warning">删除后无法恢复，相关日志或文件差异将不可查看。
        {picked.some(e=>e.category==="copy" || e.category==="worktree") && "副本和工作树内尚未合入的内容也将一并删除，请先核对。"}
      </div> : <p>仅统计本群当前工作目录。快捷勾选只含 30 天前的成功日志和无冲突缓存。保留聊天、任务板、主目录文件和备份。{scan?.skipped ? "已跳过 " + scan.skipped + " 个待处理或无法核实的项目。" : ""}</p>}
      {locked && <p>请先结束当前任务并处理待确认事项。</p>}
      {notice && <pre role="status">{notice}</pre>}
    </div>
    <div className="tc-list">
      {scan && !entries.length && <p>暂无可清理的文件。</p>}
      {scan && entries.length > 0 && !visible.length && <p>没有符合筛选条件的文件。</p>}
      {(confirm ? picked : visible).map(e=><label key={e.key}>
        <input type="checkbox" checked={selected.has(e.key)} disabled={frozen}
          onChange={()=>toggle(e.key)} />
        <div><strong>{categories[e.category]} · {e.member}{e.warning && " · 需核对"}</strong>　{new Date(e.modified).toLocaleString()}
          <div>{e.path}</div></div>
        <strong>{size(e.bytes)}</strong>
      </label>)}
    </div>
  </div>;
}

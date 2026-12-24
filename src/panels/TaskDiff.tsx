import { useEffect, useMemo, useState } from "react";
import { taskCenter } from "../api";
import type { ParallelTask } from "../types";

type Preview = {
  original: string | null; main: string | null; member: string | null;
  revision: string; matches: boolean; conflict: boolean;
};

// Keep line endings significant and bound the work even for generated files.
export function diffLines(left: string, right: string) {
  const split = (s: string) => s.match(/[^\n]*\n|[^\n]+$/g) ?? [];
  const a = split(left), b = split(right);
  let i = 0, j = 0, m = a.length, n = b.length;
  const rows: { kind: string; text: string; old?: number; next?: number }[] = [];
  const same = (count: number) => {
    if (count > 8) {
      same(3);
      rows.push({ kind: "…", text: "省略 " + (count - 6) + " 行相同内容" });
      i += count - 6;
      j += count - 6;
      same(3);
    } else {
      while (count-- > 0) rows.push({ kind: " ", text: a[i], old: ++i, next: ++j });
    }
  };
  let start = 0;
  while (start < m && a[start] === b[start]) start++;
  same(start);
  while (m > i && n > j && a[m - 1] === b[n - 1]) { m--; n--; }
  const width = n - j + 1;
  const pos = (x: number, y: number) => (x - start) * width + y - start;
  const cells = (m - i + 1) * width;
  const table = cells <= 500000 ? new Uint32Array(cells) : null;
  if (table) {
    for (let x = m - 1; x >= i; x--) {
      for (let y = n - 1; y >= j; y--) {
        table[pos(x,y)] = a[x] === b[y] ? table[pos(x+1,y+1)] + 1
          : Math.max(table[pos(x+1,y)], table[pos(x,y+1)]);
      }
    }
  }
  while (i < m || j < n) {
    if (rows.length >= 2000) {
      rows.push({ kind: "…", text: "差异过长，仅显示前 2000 行" });
      return rows;
    }
    if (i < m && j < n && a[i] === b[j]) {
      let k = 1;
      while (i+k < m && j+k < n && a[i+k] === b[j+k]) k++;
      same(k);
    } else if (j === n || (i < m && (!table || table[pos(i+1,j)] >= table[pos(i,j+1)]))) {
      rows.push({ kind: "-", text: a[i], old: ++i });
    } else {
      rows.push({ kind: "+", text: b[j], next: ++j });
    }
  }
  same(a.length - m);
  return rows;
}

function Lines({ left, right }: { left: string | null; right: string | null }) {
  const rows = useMemo(() => left === null || right === null || left === right
    ? [] : diffLines(left, right), [left, right]);
  if (left === null || right === null) return <p>缺少原文、非 UTF-8 文本或超过 256 KiB，请在本机核对文件。</p>;
  if (left === right) return <p>文本内容相同。</p>;
  return <div className="tc-diff">{rows.map((r,i) =>
    <div key={i} data-kind={r.kind}><span>{r.old}</span><span>{r.next}</span><b>{r.kind}</b>
      <code>{r.text.replace(/\n$/, "").replace(/\r$/, "␍")}{r.kind !== "…" && !r.text.endsWith("\n") && " ⟵ 无换行"}</code>
    </div>)}</div>;
}

function FileReview({ gid, task, index, review, refresh }: {
  gid: string; task: ParallelTask; index: number; review: boolean; refresh: () => void;
}) {
  const [data, setData] = useState<Preview>();
  const [original, setOriginal] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");
  const [version, reload] = useState(0);
  const id = task.id;
  const file = task.delivery!.changes[index];
  useEffect(() => {
    let active = true;
    setData(undefined);
    setConfirm(false);
    taskCenter<Preview>(gid, {kind:"preview", id, index}).then(p => {
      if (active) { setData(p); setOriginal(!p.conflict && p.original !== null); }
    }).catch(e => { if (active) setNotice(String(e)); });
    return () => { active = false; };
  }, [gid, id, index, version, review]);
  async function adopt() {
    setBusy(true);
    try {
      const result = await taskCenter<{backup:string|null}>(gid, {kind:"adopt", id, index, revision:data!.revision});
      setNotice("已更新主目录。" + (result.backup ? "原件备份在 " + result.backup : ""));
      refresh();
    } catch (e) { setNotice(String(e)); }
    finally { setBusy(false); reload(v => v+1); }
  }
  return <>
    <div className="tc-row">
      <button disabled={!data || data.original === null} aria-pressed={original} onClick={() => setOriginal(true)}>原始版本 → 成员</button>
      <button aria-pressed={!original} onClick={() => setOriginal(false)}>当前主目录 → 成员</button>
      <button disabled={busy} onClick={() => {setNotice(""); reload(v => v+1);}}>重新读取</button>
    </div>
    {notice && <p role="status">{notice}</p>}
    {data && <>
      <Lines left={original ? data.original : data.main} right={data.member} />
      {data.matches ? <p>主目录与该成员版本一致。</p> : review && data.conflict && (
        <div className="tc-warning">
          {confirm ? <>
            <p>确认{file.after ? "写入" : "删除"}主目录中的 {file.path}？已有文件会先备份。此操作立即生效。</p>
            <button disabled={busy} onClick={() => setConfirm(false)}>取消</button>{" "}
            <button disabled={busy} onClick={adopt}>{file.after ? "确认写入" : "确认删除"}</button>
          </> : <>
            <p>默认保留主目录现状。采用其他成员的同名文件会替换上一次选择。</p>
            <button onClick={() => setConfirm(true)}>{file.after ? "采用 " + task.member + " 版本" : "按成员版本删除"}</button>
          </>}
        </div>
      )}
    </>}
  </>;
}

export default function TaskDiff({gid, task, review, refresh}: {
  gid:string; task:ParallelTask; review:boolean; refresh:()=>void;
}) {
  const d = task.delivery!;
  const [index, select] = useState(() => review
    ? Math.max(0, d.changes.findIndex(f => !d.applied.includes(f.path))) : 0);
  return <section>
    <strong>文件变更 · {d.changes.length}</strong>
    <p>{d.directory}</p>
    {d.backup_dir && <p>自动合入前的原件备份（按原目录结构保存） · {d.backup_dir}</p>}
    <select aria-label="选择变更文件" value={index} onChange={e=>select(Number(e.target.value))}>
      {d.changes.map((f,i) => <option key={i} value={i}>
        {d.applied.includes(f.path) ? "已合入" : d.reviewed ? "已核对" : d.conflicts.length ? "未合入" : "待处理"}
        {" · "}{!f.after ? "删除" : !f.before ? "新增" : "修改"} · {f.path}
      </option>)}
    </select>
    {d.changes[index] && <FileReview key={index} {...{gid,task,index,review,refresh}} />}
  </section>;
}

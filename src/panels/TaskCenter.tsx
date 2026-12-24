import { useEffect, useRef, useState } from "react";
import { IS_TAURI, taskCenter } from "../api";
import { AGENTS, workspaceLocked, type Group, type ParallelTask } from "../types";
import { TASK_STATE } from "./RunDock";
import { copyText } from "../ui/clipboard";
import TaskDiff from "./TaskDiff";
import TaskStorage from "./TaskStorage";
import "../styles/tasks.css";

type Props = {
  group: Group; initialId: string; onClose: () => void;
  retry: (id: string) => void; stopGroup: () => void; retryGroup: () => void;
};

function failureHint(task: ParallelTask) {
  const diagnosis = task.detail?.split("【诊断】")[1]?.split("\n")[0];
  if (task.state === "unconfirmed" && !task.attempt) return "尚未派发，可手动执行。";
  if (task.state === "unconfirmed") return (diagnosis ?? "") + "请先核对原会话，避免重复执行。";
  if (diagnosis) return diagnosis;
  if (task.state !== "failed") return null;
  const reason = task.detail?.split("日志：")[0] ?? "";
  if (/model_not_found|unsupported model|模型不可用/i.test(reason)) return "模型不可用，请检查账号支持的模型。";
  if (/unauthorized|login|登录|401|鉴权/i.test(reason)) return "登录异常，请检查本机客户端账号。";
  if (/quota|rate.limit|429|额度/i.test(reason)) return "调用受限，请检查额度或稍后手动重试。";
  if (/超时|timeout|timed out/i.test(reason)) return "运行超时，请核对时长限制和任务进度。";
  if (/准备独立目录失败|权限|permission denied/i.test(reason)) return "目录或权限异常，请检查工作目录和写入权限。";
  if (/找不到|未安装|not found/i.test(reason)) return "路径异常，请检查本机 CLI 路径。";
  return "调用失败，请查看错误详情和本次日志。";
}

function duration(t: ParallelTask, now: number) {
  const ms = t.elapsed_ms ?? (t.started_ms && t.state === "running" ? now - t.started_ms : null);
  if (ms == null) return "—";
  const secs = Math.max(0, Math.floor(ms/1000));
  return secs < 60 ? secs + " 秒" : Math.floor(secs/60) + " 分 " + secs%60 + " 秒";
}

type View = "report" | "log";

function AttemptView({gid, task, mode}: {gid: string; task: ParallelTask; mode: View}) {
  const [attempt, choose] = useState(task.attempt);
  const [version, reload] = useState(0);
  const report = mode === "report";
  return <section>
    <div className="tc-row">
      <strong>{report ? "脱敏诊断预览" : "本地原始日志"}</strong>
      <select value={attempt} aria-label="日志调用次数" onChange={e=>choose(Number(e.target.value))}>
        {Array.from({length:task.attempt},(_,i)=><option key={i} value={i+1}>第 {i+1} 次调用</option>)}
      </select>
      <button onClick={()=>reload(v=>v+1)}>{report ? "刷新报告" : "刷新日志"}</button>
    </div>
    <AttemptContent key={[mode,attempt,version,task.state].join("-")}
      gid={gid} id={task.id} attempt={attempt} mode={mode} />
  </section>;
}

function AttemptContent({gid,id,attempt,mode}: {gid:string; id:string; attempt:number; mode:View}) {
  const [content, setContent] = useState("");
  const [notice, setNotice] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(()=>{
    let active = true;
    taskCenter<{text:string; truncated?:boolean}>(gid,{kind:mode,id,attempt})
      .then(r=>{if (active) setContent((r.truncated ? "仅显示末尾 64 KiB\n" : "") + (r.text || "暂无内容"));})
      .catch(e=>{if (active) setNotice(String(e));});
    return ()=>{active=false;};
  },[gid,id,attempt,mode]);

  async function share(save: boolean) {
    setBusy(true);
    setNotice("");
    try {
      if (save) {
        const result = await taskCenter<{saved:boolean}>(gid,{kind:"report",id,attempt,preview:content});
        setNotice(result.saved ? "已保存脱敏报告" : "已取消保存");
      } else {
        setNotice(await copyText(content) ? "已复制脱敏报告" : "复制失败，请手动选择报告文字");
      }
    } catch (e) { setNotice(String(e)); }
    finally { setBusy(false); }
  }

  return <>
    <p>{mode === "report" ? "仅分享下方预览。报告不含任务原文、成员名、路径、账号或日志原文。" :
      "本地日志可能包含敏感信息，请谨慎分享。"}</p>
    {content && <pre>{content}</pre>}
    {mode === "report" && content && <div className="tc-row">
      <button disabled={busy} onClick={()=>void share(false)}>复制脱敏报告</button>
      <button disabled={busy} onClick={()=>void share(true)}>另存为 TXT</button>
    </div>}
    <p role="status">{notice || (!content ? "正在读取…" : "")}</p>
  </>;
}

export default function TaskCenter({group,initialId,onClose,retry,stopGroup,retryGroup}: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [disk,setDisk] = useState(false);
  const [selected,select] = useState(initialId);
  const [history,setHistory] = useState<ParallelTask[]>([]);
  const [now,setNow] = useState(Date.now);
  const [error,setError] = useState("");
  const [version,reload] = useState(0);
  const [view,setView] = useState<View | null>(null);
  const gid = group.id;
  const live = group.parallelTasks ?? [];
  const active = group.session === "running" || group.session === "paused";
  useEffect(()=>{ dialog.current?.showModal(); },[]);
  useEffect(()=>{
    if (!active) return;
    const timer = setInterval(()=>setNow(Date.now()),1000);
    return ()=>clearInterval(timer);
  },[active]);
  useEffect(()=>{
    if (!IS_TAURI || disk) return;
    let valid = true;
    taskCenter<ParallelTask[]>(gid,{kind:"tasks"}).then(rows=>{if(valid) setHistory(rows);})
      .catch(e=>{if(valid) setError(String(e));});
    return ()=>{valid=false;};
  },[disk,gid,group.session,group.turn,group.parallelTasks,group.messages.length,version]);
  const tasks = [...live, ...history.filter(t=>!live.some(l=>l.id===t.id))];
  const task = tasks.find(t=>t.id===selected) ?? tasks[0];
  const parallel = live.some(t=>t.id===task?.id);
  const pending = group.session === "waiting_decision" && !group.canRetry;
  const review = pending && live.every(t=>t.state==="succeeded") &&
    live.find(t=>t.delivery?.conflicts.length && !t.delivery.reviewed);
  const resume = pending && live.length > 0 && live.every(t=>t.state==="succeeded");
  const refresh = ()=>reload(v=>v+1);
  const retryable = task && ["failed","unconfirmed","cancelled"].includes(task.state);
  async function native(t:ParallelTask,operation:string) {
    if (!t.native) return;
    setError("");
    try { await taskCenter(gid,{kind:"native",id:t.id,attempt:t.attempt,session:t.native.session_id,turn:t.native.turn_id,operation}); }
    catch(e){setError(String(e));}
  }
  async function stop(t:ParallelTask) {
    try { await taskCenter(gid,{kind:"stop",id:t.id,attempt:t.attempt}); }
    catch(e) { setError(String(e)); }
  }
  return <dialog className="tc" aria-label="任务中心" ref={dialog} onCancel={onClose}>
    <div className="tc-head">
      <strong>任务中心</strong><span>{group.name}</span>
      <button aria-pressed={!disk} onClick={()=>setDisk(false)}>任务记录</button>
      <button aria-pressed={disk} disabled={!IS_TAURI} onClick={()=>setDisk(true)}>磁盘清理</button>
      <button onClick={onClose} aria-label="关闭任务中心">关闭</button>
    </div>
    {disk ? <TaskStorage gid={gid} locked={workspaceLocked(group)} /> :
      <div className="tc-grid">
        <aside>
          <div className="tc-row">
            {live.length ? "并行完成 " + live.filter(t=>t.state==="succeeded").length + " / " + live.length : "最近任务"}
            <button onClick={()=>{setError("");refresh();}}>刷新</button>
          </div>
          {tasks.map(t=><button key={t.id} className="tc-item" aria-pressed={task?.id===t.id}
            onClick={()=>{select(t.id);setView(null);setError("");}}>
            <strong>{t.member}</strong> <span data-state={t.state}>{TASK_STATE[t.state]}</span>
            <div>{t.task}</div>
            <small>{t.attempt ? "第 " + t.attempt + " 次" : "尚未派发"} · {duration(t,now)}
              {t.delivery?.conflicts.length && !t.delivery.reviewed ? " · 有冲突" : ""}
            </small>
          </button>)}
          <p>显示当前并行批次及最近 100 条任务</p>
        </aside>
        <article key={task?.id + "-" + task?.attempt}>
          {group.native && <p role="status">{group.native.label ?? AGENTS[group.native.agent].name} · {
            group.native.phase === "running" ? "运行中，审批请在原生客户端处理" :
            group.native.phase === "ready" ? "已完成，可在运行记录交还群聊" : "已接管，等待客户端完成"
          }</p>}
          {error && <p role="alert">{error}</p>}
          {!task ? <p>{IS_TAURI ? "暂无任务记录。" : "请在桌面版查看本地任务。"}</p> : <>
            <div className="tc-row">
              <strong>{task.member}</strong><span data-state={task.state}>{TASK_STATE[task.state]}</span>
              {duration(task,now)}
              {task.started_ms && new Date(task.started_ms).toLocaleString()}
              {parallel && active && task.state==="running" &&
                <button className="tc-danger" onClick={()=>stop(task)}>仅停止此任务</button>}
              {parallel && retryable && pending && !review &&
                <button onClick={()=>retry(task.id)}>{task.state==="unconfirmed"?(task.attempt ? "已核对，重新执行" : "派发此任务"):"仅重试此任务"}</button>}
              {IS_TAURI && !!task.attempt && <>
                <button aria-pressed={view==="report"} onClick={()=>setView(view==="report" ? null : "report")}>
                  {view==="report" ? "返回详情" : "诊断报告"}
                </button>
                <button aria-pressed={view==="log"} onClick={()=>setView(view==="log" ? null : "log")}>
                  {view==="log" ? "返回详情" : "查看日志"}
                </button>
              </>}
            </div>
            {view ? <AttemptView gid={gid} task={task} mode={view}/> : <>
            <div className="tc-goal">{task.task}</div>
            {task.native && <section>
              <strong>{task.native.label ?? "Codex 原生会话"}</strong>
              <p>会话 {task.native.session_id} · 回合 {task.native.turn_id}</p>
              {parallel && active && task.state==="running" && <div className="tc-row">
                {task.native.agent==="codex" && <button onClick={()=>native(task,"view")}>查看终端</button>}
                {task.native.phase==="running" ?
                  <button onClick={()=>native(task,"takeover")}>接管此任务</button> :
                  <button disabled={task.native.phase!=="ready"} onClick={()=>native(task,"handback")}>{task.native.phase==="ready"?"交还此任务":"等待客户端完成"}</button>}
              </div>}
            </section>}
            {failureHint(task) && <div className="tc-warning">{failureHint(task)}</div>}
            {task.detail && <details><summary>查看详情</summary><pre>{task.detail}</pre></details>}
            {parallel && active && retryable && <p>其余成员结束后可手动重试。</p>}
              {task.reply && <details><summary>成员回复</summary><pre>{task.reply}</pre></details>}
              {task.delivery?.conflicts.map(s=><p key={s}>{s}</p>)}
              {!!task.delivery?.changes?.length && <TaskDiff gid={gid} task={task} review={parallel && !!review} refresh={refresh}/>}
            </>}
          </>}
        </article>
        {(resume || group.canRetry || (active && !live.some(t=>t.state==="running"))) &&
          <footer>
            {review ? <>请先核对各成员的冲突文件。未选择的文件保留主目录现状。
              <button onClick={()=>retry("review:"+review.id)}>按主目录现状汇总</button></>
            : resume ? <button onClick={()=>retry("")}>继续 Leader 汇总</button>
            : group.canRetry ? <button onClick={retryGroup}>{group.pendingDispatch ? "继续派发" : "重试本群上次调用"}</button>
            : <button onClick={stopGroup}>停止整个群任务</button>}
          </footer>}
      </div>}
  </dialog>;
}

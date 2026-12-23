import { useState } from "react";
import { agentCapabilities } from "../api";
import { connectionReport, diagnose, type Check, type Tool } from "../connection";
import { AGENTS, type CliStatus } from "../types";
import { copyText } from "../ui/clipboard";

type Props = {
  kind: Tool;
  info?: CliStatus;
  path?: string | null;
  account?: string | null;
  model?: string | null;
  home?: boolean;
  disabled?: boolean;
  onBusy?: (busy: boolean) => void;
};

export default function ConnectionCheck({ kind, info, path, account, model, home, disabled, onBusy }: Props) {
  const [pending, setPending] = useState<Check["action"]>();
  const [last, setLast] = useState<{ info?: CliStatus; check: Check }>();
  const check = last && last.info === info ? last.check : undefined;
  const status = diagnose(kind, info, !!path, account, check);
  const program = path || info?.program;
  const report = connectionReport(kind, status, !!path, check);
  const [copied, setCopied] = useState<{ report: string; ok: boolean }>();
  const available = !!path || info?.ok;
  const busy = !!pending || disabled;

  async function run(action: Check["action"]) {
    setPending(action);
    setCopied(undefined);
    setLast(undefined);
    onBusy?.(true);
    try {
      const message = await agentCapabilities(kind, action === "verify", path || info?.program, model);
      setLast({ info, check: { action, ok: true, message } });
    } catch (error) {
      setLast({ info, check: { action, ok: false, message: String(error) } });
    } finally {
      setPending(undefined);
      onBusy?.(false);
    }
  }

  return <div className="ag-connection" aria-busy={!!pending}>
    <div className="ag-connection-heading" aria-live="polite">
      {home && <strong>{AGENTS[kind].name}</strong>}
      <span data-state={pending ? "pending" : status.state}>
        {pending ? (pending === "verify" ? "正在验证…" : "正在检测…") : status.label}
      </span>
      {!pending && status.state === "failed" && <strong>{status.reason}</strong>}
    </div>
    {!pending && <div>{status.hint}</div>}
    {program && <details>
      <summary>{path ? "手动路径" : info?.ok ? "自动检测详情" : "最后尝试的路径"}</summary>
      <div>{program}</div>
      {!path && <div>{info?.detail}</div>}
      {!check && (path ? account : info?.account) && <div>{path ? account : info?.account}</div>}
    </details>}
    {check?.ok && check.action === "inspect" && <div role="status">{check.message}</div>}
    <div className="ag-connection-actions">
      {available && <>
        <button type="button" className="ag-minibtn" disabled={busy} onClick={() => void run("inspect")}>检测能力</button>
        <button type="button" className="ag-minibtn" disabled={busy} onClick={() => void run("verify")}>验证账号和模型</button>
      </>}
      <button type="button" className="ag-minibtn" disabled={busy}
        title="只复制工具、路径来源、检查步骤、状态和原因分类"
        onClick={async () => setCopied({ report, ok: await copyText(report) })}>复制脱敏报告</button>
    </div>
    {available && <div>仅「验证账号和模型」会发送测试消息并消耗额度。</div>}
    {copied?.report === report && <div role="status">{copied.ok ? "已复制，不含路径、账号和日志。" :
      <>复制失败，请手动复制下方报告。<pre>{report}</pre></>}</div>}
  </div>;
}

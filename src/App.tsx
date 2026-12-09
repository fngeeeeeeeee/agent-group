import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import "./App.css";

type AgentKind = "claude" | "codex" | "agy" | "dsh";

type CliStatus = {
  kind: AgentKind;
  label: string;
  program: string | null;
  version: string | null;
  ok: boolean;
  detail: string;
};

type RunOnceResult = {
  text: string;
  log: string;
  exit: number | null;
  timed_out: boolean;
  secs: number;
};

// Phase 1 的临时调试页，正式界面等视觉需求确定后再做
function App() {
  const [clis, setClis] = useState<CliStatus[]>([]);
  const [detecting, setDetecting] = useState(false);
  const [workspace, setWorkspace] = useState("");
  const [kind, setKind] = useState<AgentKind>("codex");
  const [prompt, setPrompt] = useState("用一句话说明你能做什么");
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<RunOnceResult | null>(null);
  const [error, setError] = useState("");

  async function detect() {
    setDetecting(true);
    setError("");
    try {
      setClis(await invoke<CliStatus[]>("detect_clis"));
    } catch (e) {
      setError(String(e));
    } finally {
      setDetecting(false);
    }
  }

  async function pickWorkspace() {
    const picked = await open({ directory: true, multiple: false });
    if (typeof picked === "string") setWorkspace(picked);
  }

  async function run() {
    setBusy(true);
    setError("");
    setResult(null);
    try {
      setResult(
        await invoke<RunOnceResult>("run_once", {
          kind,
          prompt,
          cwd: workspace,
          bypass: false,
          model: null,
          timeoutSecs: 300,
        }),
      );
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <main className="page">
      <h1>Agent 群聊 · 调试台</h1>

      <section>
        <button onClick={detect} disabled={detecting}>
          {detecting ? "检测中…" : "检测本机 CLI"}
        </button>
        <ul className="clis">
          {clis.map((c) => (
            <li key={c.kind} className={c.ok ? "ok" : "bad"}>
              <b>{c.label}</b>
              <span>{c.ok ? "可用" : "不可用"}</span>
              <code>{c.program ?? "未找到"}</code>
              <small>{c.detail}</small>
            </li>
          ))}
        </ul>
      </section>

      <section>
        <div className="row">
          <button onClick={pickWorkspace}>选择工作文件夹</button>
          <code>{workspace || "还没选"}</code>
        </div>

        <div className="row">
          <select value={kind} onChange={(e) => setKind(e.target.value as AgentKind)}>
            <option value="claude">Claude Code</option>
            <option value="codex">Codex</option>
            <option value="agy">Antigravity</option>
            <option value="dsh">DeepSeek Harness</option>
          </select>
          <button onClick={run} disabled={busy || !workspace}>
            {busy ? "执行中…" : "试跑"}
          </button>
        </div>

        <textarea value={prompt} onChange={(e) => setPrompt(e.target.value)} rows={4} />
      </section>

      {error && <pre className="error">{error}</pre>}

      {result && (
        <section>
          <h2>
            回复（{result.secs.toFixed(1)}s，退出码 {String(result.exit)}
            {result.timed_out ? "，超时" : ""}）
          </h2>
          <pre className="reply">{result.text}</pre>
          <small className="log">日志：{result.log}</small>
        </section>
      )}
    </main>
  );
}

export default App;

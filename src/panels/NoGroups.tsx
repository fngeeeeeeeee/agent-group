import { Button } from "@astryxdesign/core/Button";
import { IconPlus } from "../ui/icons";
import { IS_TAURI } from "../api";
import { AGENTS, type CliStatus } from "../types";

type Props = {
  clis: CliStatus[];
  detecting: boolean;
  onDetect: () => void;
  onCreate: () => void;
  error: string | null;
};

const STEPS = [
  "点「发起群聊」，勾选要进群的 agent",
  "指定一位 Leader，由它决定谁先动手",
  "给这个群选一个工作文件夹",
  "在下面说一句目标，群聊就开始运转",
];

export default function NoGroups({ onCreate, error, clis, detecting, onDetect }: Props) {
  return (
    <div className="ag-empty">
      <h2 className="ag-empty-title">{IS_TAURI ? "连接本机 Agent" : "先拉个群"}</h2>
      <p className="ag-empty-lede">
        安装并登录任意一个工具就能开始。发起群聊时可选 CLI 路径，Codex 和 DeepSeek Harness 也可直接选桌面程序。
      </p>
      {IS_TAURI && !error && (
        <section className="ag-setup" aria-live="polite">
          {(["codex", "dsh"] as const).map(kind => {
            const info = clis.find(c => c.kind === kind);
            return <div key={kind}>
              <strong>{AGENTS[kind].name}</strong> · {detecting ? "检测中…" : info?.version || (info?.ok ? "CLI 已找到" : "待配置")}
              {!detecting && <div>{info?.account || info?.detail || "请重新检测"}</div>}
              {!detecting && info?.program && <details><summary>安装路径</summary>{info.program}</details>}
            </div>;
          })}
          <Button label="重新检测" variant="secondary" size="sm" isLoading={detecting} onClick={onDetect} />
        </section>
      )}

      <Button label="发起群聊" variant="primary" icon={<IconPlus size={15} />} onClick={onCreate} />

      <ol className="ag-empty-steps">
        {STEPS.map((text, i) => (
          <li key={text}>
            <span>{String(i + 1).padStart(2, "0")}</span>
            <span>{text}</span>
          </li>
        ))}
      </ol>

      {error && (
        <p
          style={{
            marginTop: "var(--spacing-4)",
            fontSize: "var(--font-size-xs)",
            color: "var(--color-text-error)",
          }}
        >
          {error}
        </p>
      )}
    </div>
  );
}

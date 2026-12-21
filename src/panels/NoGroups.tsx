import { Button } from "@astryxdesign/core/Button";
import { IconPlus } from "../ui/icons";
import { IS_TAURI } from "../api";
import ConnectionCheck from "./ConnectionCheck";
import type { CliStatus } from "../types";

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
        启动时自动查找可用的 CLI。安装工具后点「重新检测」，仍未找到时可在群聊中选择桌面程序或 CLI。
      </p>
      {IS_TAURI && !error && (
        <section className="ag-setup" aria-live="polite">
          <strong>连接诊断</strong>
          {detecting ? <div>正在查找本机工具…</div> :
            (["codex", "dsh"] as const).map(kind =>
              <ConnectionCheck key={kind} home kind={kind} info={clis.find(c => c.kind === kind)} />
            )}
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

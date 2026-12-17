import { useState } from "react";
import { Button } from "@astryxdesign/core/Button";
import { Dialog, DialogHeader } from "@astryxdesign/core/Dialog";
import { Layout } from "@astryxdesign/core/Layout";
import { NumberInput } from "@astryxdesign/core/NumberInput";
import { Switch } from "@astryxdesign/core/Switch";
import { IS_TAURI } from "../api";
import type { Limits } from "../types";

type Props = {
  limits: Limits;
  bypass: boolean;
  nativeClients: boolean;
  onSave: (limits: Limits, bypass: boolean, nativeClients: boolean) => void;
  onClose: () => void;
};

export default function SettingsDialog({ limits, bypass, nativeClients, onSave, onClose }: Props) {
  const [rounds, setRounds] = useState<number | null>(limits.max_rounds);
  const [calls, setCalls] = useState<number | null>(limits.max_calls);
  const [timeoutMin, setTimeoutMin] = useState<number | null>(
    Math.round(limits.per_call_timeout_secs / 60),
  );
  const [durationMin, setDurationMin] = useState<number | null>(
    Math.round(limits.max_duration_secs / 60),
  );
  const [open, setOpen] = useState(bypass);
  const [native, setNative] = useState(nativeClients);

  const valid = [rounds, calls, timeoutMin, durationMin].every(
    (n) => n !== null && Number.isInteger(n) && n > 0,
  );

  function submit() {
    if (!valid) return;
    onSave(
      {
        max_rounds: rounds as number,
        max_calls: calls as number,
        per_call_timeout_secs: (timeoutMin as number) * 60,
        max_duration_secs: (durationMin as number) * 60,
      },
      open,
      native,
    );
    onClose();
  }

  return (
    <Dialog isOpen onOpenChange={(next) => !next && onClose()} width={440} purpose="form">
      <Layout
        header={<DialogHeader title="限额与权限" onOpenChange={() => onClose()} hasDivider />}
        content={
          <div style={{ display: "grid", gap: "var(--spacing-4)", padding: "var(--spacing-4)" }}>
            <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: "var(--spacing-3)" }}>
              <NumberInput
                label="最多轮次"
                value={rounds}
                onChange={setRounds}
                min={1}
                isIntegerOnly
              />
              <NumberInput
                label="最多调用"
                value={calls}
                onChange={setCalls}
                min={1}
                isIntegerOnly
              />
              <NumberInput
                label="单次超时"
                value={timeoutMin}
                onChange={setTimeoutMin}
                min={1}
                isIntegerOnly
                units="分钟"
              />
              <NumberInput
                label="总时长上限"
                value={durationMin}
                onChange={setDurationMin}
                min={1}
                isIntegerOnly
                units="分钟"
              />
            </div>

            <Switch
              label="放开权限"
              description="给 CLI 传跳过确认的参数，agent 不再为每次写文件 / 跑命令停下来问你。"
              value={open}
              onChange={setOpen}
            />

            {IS_TAURI && <Switch
              label="原生客户端接管"
              description="Codex 和 DeepSeek 的并行任务可在任务中心逐项接管。DeepSeek 需启用新版 Harness 插件。在原会话中审批。点接管后可在 Harness 补充指令，完成后点交还群聊。终止时会请求停止当前回合。关闭后使用本机 CLI。"
              value={native}
              onChange={setNative}
            />}

            <p
              style={{
                margin: 0,
                fontSize: "var(--font-size-xs)",
                color: "var(--color-text-secondary)",
              }}
            >
              限额只是本应用自己的护栏，不改变你已经在各 CLI 里配好的模型和 Key。
            </p>
          </div>
        }
        footer={
          <div
            style={{
              display: "flex",
              justifyContent: "flex-end",
              gap: "var(--spacing-2)",
              padding: "var(--spacing-3) var(--spacing-4)",
            }}
          >
            <Button label="取消" variant="secondary" onClick={onClose} />
            <Button label="保存" variant="primary" isDisabled={!valid} onClick={submit} />
          </div>
        }
      />
    </Dialog>
  );
}

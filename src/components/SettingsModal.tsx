import { useEffect, useId, useState } from "react";
import type { Limits } from "../types";

type Props = {
  limits: Limits;
  bypass: boolean;
  onSave: (limits: Limits, bypass: boolean) => void;
  onClose: () => void;
};

export default function SettingsModal({ limits, bypass, onSave, onClose }: Props) {
  const [rounds, setRounds] = useState(String(limits.max_rounds));
  const [calls, setCalls] = useState(String(limits.max_calls));
  const [timeoutMin, setTimeoutMin] = useState(String(Math.round(limits.per_call_timeout_secs / 60)));
  const [durationMin, setDurationMin] = useState(
    String(Math.round(limits.max_duration_secs / 60)),
  );
  const [open, setOpen] = useState(bypass);
  const [error, setError] = useState<string | null>(null);
  const titleId = useId();

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") onClose();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  function submit() {
    const nums = [rounds, calls, timeoutMin, durationMin].map((v) => Number(v.trim()));
    if (nums.some((n) => !Number.isInteger(n) || n <= 0)) {
      setError("四个数字都填正整数。");
      return;
    }
    const [maxRounds, maxCalls, timeout, duration] = nums;
    onSave(
      {
        max_rounds: maxRounds,
        max_calls: maxCalls,
        per_call_timeout_secs: timeout * 60,
        max_duration_secs: duration * 60,
      },
      open,
    );
    onClose();
  }

  return (
    <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="modal" role="dialog" aria-modal="true" aria-labelledby={titleId}>
        <header className="modal-head">
          <h2 id={titleId}>限额与权限</h2>
          <button className="icon-btn" onClick={onClose} aria-label="关闭">
            ✕
          </button>
        </header>

        <div className="modal-body">
          <p className="modal-note">
            达到任意一条上限，群聊就会停下来等你决定，不会继续消耗额度。
          </p>

          <div className="grid2">
            <label className="num-field">
              <span>最多轮次</span>
              <input
                inputMode="numeric"
                value={rounds}
                onChange={(e) => setRounds(e.target.value)}
              />
            </label>
            <label className="num-field">
              <span>最多调用</span>
              <input inputMode="numeric" value={calls} onChange={(e) => setCalls(e.target.value)} />
            </label>
            <label className="num-field">
              <span>单次超时（分钟）</span>
              <input
                inputMode="numeric"
                value={timeoutMin}
                onChange={(e) => setTimeoutMin(e.target.value)}
              />
            </label>
            <label className="num-field">
              <span>最长时长（分钟）</span>
              <input
                inputMode="numeric"
                value={durationMin}
                onChange={(e) => setDurationMin(e.target.value)}
              />
            </label>
          </div>

          <label className="check">
            <input type="checkbox" checked={open} onChange={(e) => setOpen(e.target.checked)} />
            <span>
              <b>放开 CLI 权限</b>
              <em>
                允许 agent 在工作区外读写文件、执行命令。只有在你完全信任这几个 CLI
                时才打开；默认关闭，走各 CLI 自己的沙箱。
              </em>
            </span>
          </label>

          {error && <p className="modal-error">{error}</p>}
        </div>

        <footer className="modal-foot">
          <button className="btn" onClick={onClose}>
            取消
          </button>
          <button className="btn primary" onClick={submit}>
            保存
          </button>
        </footer>
      </div>
    </div>
  );
}

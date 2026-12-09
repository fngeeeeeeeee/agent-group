type Props = {
  workspace: string;
  detecting: boolean;
  calls: number;
  maxCalls: number;
  locked: boolean;
  onPickWorkspace: () => void;
  onDetect: () => void;
  onSettings: () => void;
};

export default function TopBar({
  workspace,
  detecting,
  calls,
  maxCalls,
  locked,
  onPickWorkspace,
  onDetect,
  onSettings,
}: Props) {
  return (
    <header className="topbar">
      <div className="brand">
        <span className="brand-mark">群</span>
        <span className="brand-name">Agent 群聊</span>
      </div>

      <button
        className="workspace"
        onClick={onPickWorkspace}
        disabled={locked}
        title={locked ? "会话进行中，结束后再换工作区" : "选择工作文件夹"}
      >
        <span className="workspace-label">工作区</span>
        <span className={`workspace-path ${workspace ? "" : "empty"}`}>
          {workspace || "未选择，点击这里选文件夹"}
        </span>
      </button>

      <div className="topbar-right">
        <span className="counter">
          调用 <b>{calls}</b>
          <span className="counter-dim">/{maxCalls}</span>
        </span>
        <button className="btn ghost" onClick={onDetect} disabled={detecting}>
          {detecting ? "检测中…" : "检测本机 CLI"}
        </button>
        <button className="icon-btn" onClick={onSettings} aria-label="限额与权限" title="限额与权限">
          <svg width="15" height="15" viewBox="0 0 16 16" fill="none" aria-hidden="true">
            <path
              d="M2 4.5h6M11 4.5h3M2 11.5h3M8 11.5h6"
              stroke="currentColor"
              strokeWidth="1.3"
              strokeLinecap="round"
            />
            <circle cx="9.5" cy="4.5" r="1.6" stroke="currentColor" strokeWidth="1.3" />
            <circle cx="6.5" cy="11.5" r="1.6" stroke="currentColor" strokeWidth="1.3" />
          </svg>
        </button>
      </div>
    </header>
  );
}

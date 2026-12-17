import { useThemeMode } from "../ui/ThemeRoot";
import { IconBoard, IconMoon, IconSettings, IconSun } from "../ui/icons";

type Props = {
  onTasks?: () => void;
  detecting: boolean;
  ready: number;
  total: number;
  boardVisible: boolean;
  onToggleBoard: () => void;
  onDetect: () => void;
  onSettings: () => void;
};

export default function TopBar({
  onTasks,
  detecting,
  ready,
  total,
  boardVisible,
  onToggleBoard,
  onDetect,
  onSettings,
}: Props) {
  const { mode, toggle } = useThemeMode();

  return (
    <header className="top">
      <div className="brand">
        <span className="logo" aria-hidden="true">
          <svg width="17" height="17" viewBox="0 0 24 24" fill="none">
          <circle cx="7" cy="7" r="2.8" fill="currentColor" opacity=".95"/>
          <circle cx="17" cy="9.5" r="2.1" fill="currentColor" opacity=".6"/>
          <circle cx="10.5" cy="17" r="2.5" fill="currentColor" opacity=".78"/>
          <path d="M9 8 14.6 9.6M8.6 9.6l1 4.8M14.8 11.3 11.2 15.4" stroke="currentColor" strokeWidth="1.1" opacity=".55"/>
        </svg>
        </span>
        <span className="brand-name">agent-group</span>
      </div>
      <div className="top-right">
        <button className="chip" disabled={!onTasks} onClick={onTasks}>任务中心</button>
        <button className="chip" disabled={detecting} onClick={onDetect} title="重新检测 CLI 版本，不验证模型额度">
          <i className="dot" data-ready={ready > 0} />
          {detecting ? "检测中…" : total ? `CLI 就绪 ${ready} / ${total}` : "检测 CLI"}
        </button>
      <button
        id="ag-board-toggle"
        type="button"
        className="icon-btn"
        aria-label="任务板"
        title={boardVisible ? "收起任务板" : "展开任务板"}
        aria-controls="ag-board"
        aria-expanded={boardVisible}
        onClick={onToggleBoard}
      >
        <IconBoard size={16} />
      </button>

        <button className="icon-btn" aria-label={mode === "dark" ? "切到浅色" : "切到深色"} onClick={toggle}>
          {mode === "dark" ? <IconSun size={16} /> : <IconMoon size={16} />}
        </button>
        <button className="icon-btn" aria-label="设置" onClick={onSettings}><IconSettings size={16} /></button>
      </div>
    </header>
  );
}

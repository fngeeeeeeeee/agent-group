import { Badge } from "@astryxdesign/core/Badge";
import { Button } from "@astryxdesign/core/Button";
import { useThemeMode } from "../ui/ThemeRoot";
import { IconBoard, IconMoon, IconRefresh, IconSettings, IconSun } from "../ui/icons";

type Props = {
  detecting: boolean;
  calls: number;
  maxCalls: number;
  boardVisible: boolean;
  onToggleBoard: () => void;
  onDetect: () => void;
  onSettings: () => void;
};

export default function TopBar({
  detecting,
  calls,
  maxCalls,
  boardVisible,
  onToggleBoard,
  onDetect,
  onSettings,
}: Props) {
  const { mode, toggle } = useThemeMode();

  return (
    <header className="ag-topbar">
      <span className="ag-brand">
        <span
          aria-hidden="true"
          style={{
            width: 8,
            height: 8,
            borderRadius: "var(--radius-full)",
            background: "var(--color-accent)",
            boxShadow: "0 0 0 3px var(--color-accent-muted)",
          }}
        />
        Agent 群聊
      </span>

      <span className="ag-topbar-spacer" />

      <span className="ag-topbar-usage">
        <Badge
          variant={calls >= maxCalls ? "warning" : "neutral"}
          label={`调用 ${calls}/${maxCalls}`}
        />
      </span>

      <Button
        label={detecting ? "检测中…" : "检测 CLI"}
        variant="ghost"
        size="sm"
        icon={<IconRefresh size={14} />}
        isLoading={detecting}
        isDisabled={detecting}
        onClick={onDetect}
      />

      <button
        id="ag-board-toggle"
        type="button"
        className="ag-iconbtn ag-board-toggle"
        aria-label="任务板"
        title={boardVisible ? "收起任务板" : "展开任务板"}
        aria-controls="ag-board"
        aria-expanded={boardVisible}
        onClick={onToggleBoard}
      >
        <IconBoard size={16} />
      </button>

      <Button
        label={mode === "dark" ? "切到浅色" : "切到深色"}
        variant="ghost"
        size="sm"
        isIconOnly
        icon={mode === "dark" ? <IconSun size={15} /> : <IconMoon size={15} />}
        onClick={toggle}
      />

      <Button
        label="设置"
        variant="ghost"
        size="sm"
        isIconOnly
        icon={<IconSettings size={15} />}
        onClick={onSettings}
      />
    </header>
  );
}

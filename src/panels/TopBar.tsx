import { Badge } from "@astryxdesign/core/Badge";
import { Button } from "@astryxdesign/core/Button";
import { useThemeMode } from "../ui/ThemeRoot";
import { IconMoon, IconRefresh, IconSettings, IconSun } from "../ui/icons";

type Props = {
  detecting: boolean;
  calls: number;
  maxCalls: number;
  onDetect: () => void;
  onSettings: () => void;
};

export default function TopBar({
  detecting,
  calls,
  maxCalls,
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

      <Badge
        variant={calls >= maxCalls ? "warning" : "neutral"}
        label={`调用 ${calls}/${maxCalls}`}
      />

      <Button
        label={detecting ? "检测中…" : "检测 CLI"}
        variant="ghost"
        size="sm"
        icon={<IconRefresh size={14} />}
        isLoading={detecting}
        isDisabled={detecting}
        onClick={onDetect}
      />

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

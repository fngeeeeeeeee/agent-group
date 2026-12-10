import { Badge } from "@astryxdesign/core/Badge";
import { Button } from "@astryxdesign/core/Button";
import { useThemeMode } from "../ui/ThemeRoot";
import { IconFolder, IconMoon, IconRefresh, IconSettings, IconSun } from "../ui/icons";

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

      <Button
        label={workspace || "选择工作文件夹"}
        variant="ghost"
        size="sm"
        icon={<IconFolder size={14} />}
        isDisabled={locked}
        onClick={onPickWorkspace}
        tooltip={workspace ? "换个工作文件夹" : "所有 agent 都在这个文件夹里干活"}
      />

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

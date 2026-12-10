import { createContext, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { Theme } from "@astryxdesign/core/theme";
import { gothicTheme } from "@astryxdesign/theme-gothic/built";
import { neutralTheme } from "@astryxdesign/theme-neutral/built";

export type ThemeMode = "dark" | "light";

const STORAGE_KEY = "agent-group.theme";

type ThemeControls = {
  mode: ThemeMode;
  setMode: (mode: ThemeMode) => void;
  toggle: () => void;
};

const ThemeModeContext = createContext<ThemeControls | null>(null);

export function useThemeMode(): ThemeControls {
  const controls = useContext(ThemeModeContext);
  if (!controls) throw new Error("useThemeMode must be used inside <ThemeRoot>");
  return controls;
}

function readMode(): ThemeMode {
  try {
    return localStorage.getItem(STORAGE_KEY) === "light" ? "light" : "dark";
  } catch {
    return "dark";
  }
}

export default function ThemeRoot({ children }: { children: ReactNode }) {
  const [mode, setMode] = useState<ThemeMode>(readMode);

  // index.html 预置的首帧底色到此为止，之后交给主题 CSS
  useEffect(() => {
    document.documentElement.style.removeProperty("background");
  }, []);

  const controls = useMemo<ThemeControls>(
    () => ({
      mode,
      setMode: (next) => {
        setMode(next);
        try {
          localStorage.setItem(STORAGE_KEY, next);
        } catch {
          // 隐私模式下 localStorage 不可写，主题回退为本次会话有效
        }
      },
      toggle: () => {
        const next: ThemeMode = mode === "dark" ? "light" : "dark";
        setMode(next);
        try {
          localStorage.setItem(STORAGE_KEY, next);
        } catch {
          // 同上
        }
      },
    }),
    [mode],
  );

  return (
    <ThemeModeContext.Provider value={controls}>
      <Theme theme={mode === "dark" ? gothicTheme : neutralTheme} mode={mode}>
        {children}
      </Theme>
    </ThemeModeContext.Provider>
  );
}

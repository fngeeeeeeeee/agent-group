import { useState, useCallback } from "react";
import * as api from "../api";
import { AGENTS, KINDS } from "../types";
import type { CliStatus } from "../types";
import { MOCK_CLIS } from "../mock";
import type { GroupState } from "./useGroupState";
import type { Messages } from "./useMessages";

export function useAgentDetection({activeIdRef}: GroupState, {say}: Messages) {
  const [clis, setClis] = useState<CliStatus[]>(() => (api.IS_TAURI ? [] : MOCK_CLIS));
  const [detecting, setDetecting] = useState(false);
  const detect = useCallback(async () => {
    setDetecting(true);
    try {
      const list = await api.detectClis();
      setClis(list);
      const usable = list.filter((c) => c.ok);
      const text = `自动检测完成：${usable.length} 个 CLI 通过版本检查（${
        usable.map((c) => AGENTS[c.kind].name).join("、") || "无"
      }）。账号状态和手动路径请在成员面板核对。`;
      const target = activeIdRef.current;
      if (target) say(target, text);
    } catch (e) {
      setClis(KINDS.map(kind => ({
        kind, label: AGENTS[kind].name, program: null, version: null,
        ok: false, detail: "未能获取本机检测结果，请重新检测。", scanFailed: true,
      })));
      const target = activeIdRef.current;
      if (target) say(target, `检测失败：${String(e)}`, true);
    } finally {
      setDetecting(false);
    }
  }, [say]);

  return { clis, detecting, detect };
}

import { useState, useCallback, useRef } from "react";
import * as api from "../api";
import type { Group } from "../types";
import { MOCK_GROUPS } from "../mock";

// 浏览器预览时用演示数据；模块级常量保证 StrictMode 双渲染拿到同一批 id
const SEED: Group[] = api.IS_TAURI ? [] : MOCK_GROUPS;

export function useGroupState() {
  const groupsRef = useRef<Group[]>(SEED);
  const [groups, setGroupsState] = useState<Group[]>(groupsRef.current);
  const activeIdRef = useRef<string | null>(SEED[0]?.id ?? null);
  const [activeId, setActiveId] = useState<string | null>(activeIdRef.current);

  // 提交函数：先同步更新 ref，异步回调才拿得到最新值
  const setGroups = useCallback((fn: (prev: Group[]) => Group[]) => {
    const next = fn(groupsRef.current);
    groupsRef.current = next;
    setGroupsState(next);
  }, []);

  const patch = useCallback(
    (id: string, fn: (g: Group) => Partial<Group>) => {
      setGroups((prev) => prev.map((g) => (g.id === id ? { ...g, ...fn(g) } : g)));
    },
    [setGroups],
  );
  const select = useCallback((id: string | null) => {
    activeIdRef.current = id;
    setActiveId(id);
  }, []);

  return { groups, groupsRef, setGroups, patch, activeId, activeIdRef, select };
}

export type GroupState = ReturnType<typeof useGroupState>;

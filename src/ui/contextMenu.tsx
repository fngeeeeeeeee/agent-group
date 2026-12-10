import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

export type MenuItem =
  | { label: string; run: () => void; danger?: boolean }
  | { divider: true };

export type MenuState = { x: number; y: number; items: MenuItem[] };

/**
 * 接管整个窗口的右键菜单。build 返回 null 时不拦截，
 * 让输入框保留系统自带的剪切/粘贴菜单。
 */
export function useContextMenu(build: (e: MouseEvent) => MenuItem[] | null) {
  const [menu, setMenu] = useState<MenuState | null>(null);
  const buildRef = useRef(build);
  buildRef.current = build;

  useEffect(() => {
    function onContextMenu(e: MouseEvent) {
      const items = buildRef.current(e);
      if (!items) return;
      e.preventDefault();
      setMenu({ x: e.clientX, y: e.clientY, items });
    }
    document.addEventListener("contextmenu", onContextMenu);
    return () => document.removeEventListener("contextmenu", onContextMenu);
  }, []);

  const close = useCallback(() => setMenu(null), []);
  return { menu, close };
}

export function ContextMenuView({
  menu,
  onClose,
}: {
  menu: MenuState | null;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);

  useLayoutEffect(() => {
    if (!menu) {
      setPos(null);
      return;
    }
    const el = ref.current;
    const pad = 8;
    const w = el?.offsetWidth ?? 180;
    const h = el?.offsetHeight ?? 0;
    setPos({
      left: Math.max(pad, Math.min(menu.x, window.innerWidth - w - pad)),
      top: Math.max(pad, Math.min(menu.y, window.innerHeight - h - pad)),
    });
  }, [menu]);

  useEffect(() => {
    if (!menu) return;
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") onClose();
    }
    window.addEventListener("keydown", onKey);
    window.addEventListener("resize", onClose);
    window.addEventListener("blur", onClose);
    window.addEventListener("scroll", onClose, true);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("resize", onClose);
      window.removeEventListener("blur", onClose);
      window.removeEventListener("scroll", onClose, true);
    };
  }, [menu, onClose]);

  if (!menu) return null;

  return (
    <>
      <div
        className="ag-menu-backdrop"
        onMouseDown={onClose}
        onContextMenu={(e) => {
          e.preventDefault();
          onClose();
        }}
      />
      <div
        ref={ref}
        className="ag-menu ag-ctxmenu"
        role="menu"
        style={
          pos
            ? { left: pos.left, top: pos.top }
            : { left: menu.x, top: menu.y, visibility: "hidden" }
        }
      >
        {menu.items.map((it, i) =>
          "divider" in it ? (
            <div key={i} className="ag-menu-divider" role="separator" />
          ) : (
            <button
              key={i}
              type="button"
              role="menuitem"
              className={it.danger ? "ag-menu-danger" : undefined}
              onClick={() => {
                onClose();
                it.run();
              }}
            >
              {it.label}
            </button>
          ),
        )}
      </div>
    </>
  );
}

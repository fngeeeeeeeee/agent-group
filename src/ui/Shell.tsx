import { useEffect, useState } from "react";
import type { CSSProperties, ReactNode } from "react";
import ResizeHandle from "./ResizeHandle";

type Props = {
  top: (boardVisible: boolean, toggleBoard: () => void) => ReactNode;
  left: ReactNode;
  main: ReactNode;
  right: ReactNode;
  dock: (resizeHandle: ReactNode) => ReactNode;
};

const STORAGE_KEY = "agent-group.layout";
const HANDLE_SIZE = 12;
const OVERLAY_BREAKPOINT = 960;
const MIN_CHAT = 390;
const MIN_BOARD = 224;
const MIN_DOCK = 112;
const DEFAULT_LAYOUT = { groups: 252, board: 316, dock: 144, boardOpen: true };

function savedSize(value: unknown, fallback: number) {
  return typeof value === "number" && Number.isFinite(value) ? value : fallback;
}

function readLayout(): typeof DEFAULT_LAYOUT {
  try {
    const saved: Partial<typeof DEFAULT_LAYOUT> | null = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "null");
    return {
      groups: savedSize(saved?.groups, DEFAULT_LAYOUT.groups),
      board: savedSize(saved?.board, DEFAULT_LAYOUT.board),
      dock: savedSize(saved?.dock, DEFAULT_LAYOUT.dock),
      boardOpen: typeof saved?.boardOpen === "boolean" ? saved.boardOpen : DEFAULT_LAYOUT.boardOpen,
    };
  } catch {
    return DEFAULT_LAYOUT;
  }
}

function viewport() {
  return { width: window.innerWidth, height: window.innerHeight };
}

function clamp(size: number, min: number, max: number) {
  return Math.round(Math.min(max, Math.max(min, size)));
}

export default function Shell({ top, left, main, right, dock }: Props) {
  const [layout, setLayout] = useState(readLayout);
  const [{ width: viewportWidth, height }, setViewport] = useState(viewport);
  const [overlayOpen, setOverlayOpen] = useState(false);

  useEffect(() => {
    function onResize() {
      const size = viewport();
      setViewport(size);
      if (size.width >= OVERLAY_BREAKPOINT) setOverlayOpen(false);
    }
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  useEffect(() => {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(layout));
    } catch {
      // 存储不可用时，当前窗口仍可调整布局。
    }
  }, [layout]);

  const width = viewportWidth - 24;
  const narrow = viewportWidth < OVERLAY_BREAKPOINT;
  const inlineBoard = !narrow && layout.boardOpen;
  const overlayBoard = narrow && overlayOpen;
  const boardVisible = inlineBoard || overlayBoard;

  const groupMin = narrow ? 120 : 172;
  const groupLimit = narrow
    ? Math.max(groupMin, Math.floor(width * 0.32))
    : Math.min(480, width - MIN_CHAT - HANDLE_SIZE - (inlineBoard ? MIN_BOARD + HANDLE_SIZE : 0));
  const groupWidth = clamp(layout.groups, groupMin, groupLimit);
  const boardLimit = Math.min(520, width - MIN_CHAT - groupWidth - 2 * HANDLE_SIZE);
  const boardWidth = inlineBoard ? clamp(layout.board, MIN_BOARD, boardLimit) : layout.board;
  const groupMax = inlineBoard ? Math.min(groupLimit, width - MIN_CHAT - boardWidth - 2 * HANDLE_SIZE) : groupLimit;
  const dockMax = Math.max(MIN_DOCK, Math.min(Math.floor(height * 0.5), height - 56 - 280));
  const dockHeight = clamp(layout.dock, MIN_DOCK, dockMax);

  function resize(key: "groups" | "board" | "dock", size: number) {
    setLayout((previous) => ({
      ...previous,
      // 拖动左边时锁住右栏的当前宽度，即使窗口变窄后右栏已经被压缩。
      board: key === "groups" && inlineBoard ? boardWidth : previous.board,
      [key]: size,
    }));
  }

  function toggleBoard() {
    if (narrow) setOverlayOpen((open) => !open);
    else setLayout((previous) => ({ ...previous, boardOpen: !previous.boardOpen }));
  }

  function closeOverlay() {
    setOverlayOpen(false);
    document.getElementById("ag-board-toggle")?.focus();
  }

  function moveLight(event: React.PointerEvent<HTMLDivElement>) {
    if (event.pointerType !== "mouse" || event.buttons || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const body = event.currentTarget;
    const rect = body.getBoundingClientRect();
    body.style.setProperty("--tilt-x", `${(.5 - (event.clientY - rect.top) / rect.height) * 1.8}deg`);
    body.style.setProperty("--tilt-y", `${((event.clientX - rect.left) / rect.width - .5) * 1.8}deg`);
    const panel = (event.target as Element).closest<HTMLElement>(".ag-col");
    if (!panel) return;
    const bounds = panel.getBoundingClientRect();
    panel.style.setProperty("--mx", `${event.clientX - bounds.left}px`);
    panel.style.setProperty("--my", `${event.clientY - bounds.top}px`);
  }

  return (
    <div
      className="ag-shell"
      style={{
        "--ag-handle-size": `${HANDLE_SIZE}px`,
        "--ag-groups-width": `${groupWidth}px`,
        "--ag-board-width": `${boardWidth}px`,
        "--ag-dock-height": `${dockHeight}px`,
      } as CSSProperties}
      onKeyDown={(event) => {
        if (overlayBoard && event.key === "Escape" && !event.defaultPrevented) closeOverlay();
      }}
    >
      {top(boardVisible, toggleBoard)}
      <div className="ag-body" onPointerMove={moveLight}
        onPointerLeave={e => {
          e.currentTarget.style.removeProperty("--tilt-x");
          e.currentTarget.style.removeProperty("--tilt-y");
        }}
        data-board={inlineBoard ? "inline" : overlayBoard ? "overlay" : undefined}>
        <aside id="ag-groups" className="ag-col ag-col--groups side" inert={overlayBoard}>{left}</aside>
        {overlayBoard ? <div /> : (
          <ResizeHandle
            label="调整群列表宽度"
            controls="ag-groups"
            axis="x"
            direction={1}
            min={groupMin}
            max={groupMax}
            value={groupWidth}
            onResize={(size) => resize("groups", size)}
          />
        )}
        <main className="ag-col ag-main chat" inert={overlayBoard}>{main}</main>
        {inlineBoard && (
          <ResizeHandle
            label="调整任务板宽度"
            controls="ag-board"
            axis="x"
            direction={-1}
            min={MIN_BOARD}
            max={boardLimit}
            value={boardWidth}
            onResize={(size) => resize("board", size)}
          />
        )}
        {overlayBoard && <div className="ag-board-scrim" aria-hidden="true" onClick={closeOverlay} />}
        <aside id="ag-board" className="ag-col ag-col--board board" aria-label="任务板" hidden={!boardVisible}>
          {right}
        </aside>
      </div>
      {dock(
        <ResizeHandle
          label="调整运行记录高度"
          controls="ag-runlog"
          axis="y"
          direction={-1}
          min={MIN_DOCK}
          max={dockMax}
          value={dockHeight}
          onResize={(size) => resize("dock", size)}
        />,
      )}
    </div>
  );
}

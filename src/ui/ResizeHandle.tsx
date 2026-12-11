import { useRef, useState } from "react";
import type { KeyboardEvent, PointerEvent } from "react";

type Props = {
  label: string;
  controls: string;
  axis: "x" | "y";
  direction: 1 | -1;
  min: number;
  max: number;
  value: number;
  onResize: (size: number) => void;
};

export default function ResizeHandle({ label, controls, axis, direction, min, max, value, onResize }: Props) {
  const start = useRef<{ position: number; size: number } | null>(null);
  const [dragging, setDragging] = useState(false);
  const isHorizontalAxis = axis === "x";

  function position(e: PointerEvent) {
    return isHorizontalAxis ? e.clientX : e.clientY;
  }

  function resize(size: number) {
    const next = Math.round(Math.min(max, Math.max(min, size)));
    if (next !== value) onResize(next);
  }

  function onPointerDown(e: PointerEvent<HTMLDivElement>) {
    if (e.button !== 0 || !e.isPrimary) return;
    e.preventDefault();
    e.currentTarget.focus();
    e.currentTarget.setPointerCapture(e.pointerId);
    start.current = { position: position(e), size: value };
    setDragging(true);
  }

  function onPointerMove(e: PointerEvent<HTMLDivElement>) {
    if (!start.current || !e.currentTarget.hasPointerCapture(e.pointerId)) return;
    resize(start.current.size + (position(e) - start.current.position) * direction);
  }

  function onLostCapture() {
    start.current = null;
    setDragging(false);
  }

  function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    const previous = isHorizontalAxis ? "ArrowLeft" : "ArrowUp";
    const next = isHorizontalAxis ? "ArrowRight" : "ArrowDown";
    const step = e.shiftKey ? 32 : 8;
    switch (e.key) {
      case previous: resize(value - step * direction); break;
      case next: resize(value + step * direction); break;
      case "Home": resize(min); break;
      case "End": resize(max); break;
      default: return;
    }
    e.preventDefault();
  }

  return (
    <div
      className={`ag-resizer ag-resizer--${axis}`}
      data-dragging={dragging || undefined}
      role="separator"
      tabIndex={0}
      aria-label={label}
      aria-orientation={isHorizontalAxis ? "vertical" : "horizontal"}
      aria-controls={controls}
      aria-valuemin={min}
      aria-valuemax={max}
      aria-valuenow={value}
      aria-valuetext={`${value} 像素`}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onLostPointerCapture={onLostCapture}
      onKeyDown={onKeyDown}
    />
  );
}

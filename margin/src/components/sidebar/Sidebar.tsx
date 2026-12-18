import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { preference, usePreference } from "../../lib/preferences";
import "./Sidebar.css";

const maximum = () => Math.max(168, Math.min(520, window.innerWidth - 360));
const clamp = (width: number) => Math.max(168, Math.min(maximum(), width));
/** The width the sidebar was dragged to on this device. */
const savedWidth = preference<number>({
  key: "sidebar.width",
  shared: false,
  fallback: 224,
  legacy: {
    key: "margin.sidebar-width",
    read: (raw) => (Number.isFinite(Number(raw)) && Number(raw) >= 168 ? Number(raw) : undefined),
  },
});

/** Open takes room beside the panes; peek floats over them without resizing them. */
export type SidebarState = "open" | "closed" | "peek";

interface SidebarProps {
  right: boolean;
  state: SidebarState;
  children: ReactNode;
  onMouseEnter?: () => void;
  onMouseLeave?: () => void;
}

/** The sidebar in a slot beside the panes. Opening and closing animate the slot's width,
 *  so the panes ease aside, while the sidebar slides in or out; a peek keeps the slot
 *  closed and floats the sidebar over the panes. */
export function Sidebar({ right, state, children, onMouseEnter, onMouseLeave }: SidebarProps) {
  const [resizing, setResizing] = useState(false);
  const [saved, save] = usePreference(savedWidth);
  /** The width while dragging, kept once the drag ends. */
  const [dragged, setDragged] = useState<number | null>(null);
  const [, setWindowWidth] = useState(window.innerWidth);
  const width = clamp(dragged ?? saved);
  const drag = useRef<{ x: number; width: number } | null>(null);
  useEffect(() => {
    if (!resizing && dragged !== null) {
      save(dragged);
      setDragged(null);
    }
  }, [resizing, dragged]);
  useEffect(() => {
    const resize = () => setWindowWidth(window.innerWidth);
    window.addEventListener("resize", resize);
    return () => window.removeEventListener("resize", resize);
  }, []);
  const slot = ["sidebar-slot", `sidebar-${state}`, right && "on-right", resizing && "resizing"]
    .filter(Boolean)
    .join(" ");
  return (
    <div
      className={slot}
      style={{ "--sidebar-width": `${width}px` } as CSSProperties}
      onMouseEnter={onMouseEnter}
      onMouseLeave={onMouseLeave}
    >
    <aside
      className="sidebar resizable-sidebar"
      inert={state === "closed"}
      aria-hidden={state === "closed" || undefined}
    >
      {children}
      <div
        className={`sidebar-divider${right ? " on-right" : ""}`}
        role="separator"
        aria-label="Resize sidebar"
        aria-orientation="vertical"
        aria-valuemin={168}
        aria-valuemax={typeof window === "undefined" ? 520 : maximum()}
        aria-valuenow={width}
        tabIndex={0}
        onPointerDown={(event) => {
          if (event.button !== 0) return;
          event.preventDefault();
          event.currentTarget.focus();
          drag.current = { x: event.clientX, width };
          setResizing(true);
          event.currentTarget.setPointerCapture(event.pointerId);
        }}
        onPointerMove={(event) => {
          if (drag.current)
            setDragged(
              clamp(drag.current.width + (event.clientX - drag.current.x) * (right ? -1 : 1)),
            );
        }}
        onPointerUp={(event) => {
          drag.current = null;
          setResizing(false);
          if (event.currentTarget.hasPointerCapture(event.pointerId))
            event.currentTarget.releasePointerCapture(event.pointerId);
        }}
        onPointerCancel={() => {
          drag.current = null;
          setResizing(false);
        }}
        onLostPointerCapture={() => {
          drag.current = null;
          setResizing(false);
        }}
        onDoubleClick={() => save(224)}
        onKeyDown={(event) => {
          const step = event.shiftKey ? 30 : 10;
          if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
          event.preventDefault();
          save(
            clamp(
              event.key === "Home"
                ? 168
                : event.key === "End"
                  ? maximum()
                  : width + (event.key === "ArrowRight" ? step : -step) * (right ? -1 : 1),
            ),
          );
        }}
      />
    </aside>
    </div>
  );
}

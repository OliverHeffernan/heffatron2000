import { useEffect, useRef, useState, type ReactNode } from "react";
import "./Sidebar.css";

const key = "margin.sidebar-width";
const maximum = () => Math.max(168, Math.min(520, window.innerWidth - 360));
const clamp = (width: number) => Math.max(168, Math.min(maximum(), width));

interface SidebarProps {
  right: boolean;
  hidden: boolean;
  children: ReactNode;
}

export function Sidebar({ right, hidden, children }: SidebarProps) {
  const [width, setWidth] = useState(() => {
    try {
      const saved = Number(localStorage.getItem(key));
      return clamp(Number.isFinite(saved) && saved >= 168 ? saved : 224);
    } catch {
      return 224;
    }
  });
  const drag = useRef<{ x: number; width: number } | null>(null);
  useEffect(() => {
    try {
      localStorage.setItem(key, String(width));
    } catch {
      /* Width still works for this session. */
    }
  }, [width]);
  useEffect(() => {
    const resize = () => setWidth((value) => clamp(value));
    window.addEventListener("resize", resize);
    return () => window.removeEventListener("resize", resize);
  }, []);
  return (
    <aside className="sidebar resizable-sidebar" hidden={hidden} style={{ width, flexBasis: width }}>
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
          event.currentTarget.setPointerCapture(event.pointerId);
        }}
        onPointerMove={(event) => {
          if (drag.current)
            setWidth(
              clamp(drag.current.width + (event.clientX - drag.current.x) * (right ? -1 : 1)),
            );
        }}
        onPointerUp={(event) => {
          drag.current = null;
          if (event.currentTarget.hasPointerCapture(event.pointerId))
            event.currentTarget.releasePointerCapture(event.pointerId);
        }}
        onPointerCancel={() => {
          drag.current = null;
        }}
        onLostPointerCapture={() => {
          drag.current = null;
        }}
        onDoubleClick={() => setWidth(clamp(224))}
        onKeyDown={(event) => {
          const step = event.shiftKey ? 30 : 10;
          if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
          event.preventDefault();
          setWidth((value) =>
            clamp(
              event.key === "Home"
                ? 168
                : event.key === "End"
                  ? maximum()
                  : value + (event.key === "ArrowRight" ? step : -step) * (right ? -1 : 1),
            ),
          );
        }}
      />
    </aside>
  );
}

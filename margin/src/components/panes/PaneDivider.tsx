import type { KeyboardEvent, RefObject } from "react";
import type { LayoutNode, Pane, Region } from "../../lib/layout";

type Split = Exclude<LayoutNode, Pane>;

interface PaneDividerProps {
  split: Split;
  region: Region;
  surface: RefObject<HTMLDivElement | null>;
  enabled: () => boolean;
  /** Sets the split's ratio; the layout keeps it between 0.1 and 0.9. */
  resize: (ratio: number) => void;
}

/** Arrow keys move the divider by 2.5% of the split; Home centres it. */
function keyStep(event: KeyboardEvent, horizontal: boolean) {
  const [forward, back] = horizontal ? ["ArrowRight", "ArrowLeft"] : ["ArrowDown", "ArrowUp"];
  if (event.key === forward) return 0.025;
  if (event.key === back) return -0.025;
  return 0;
}

/** The draggable line between the two sides of a split. Double-click resets it halfway. */
export function PaneDivider({ split, region, surface, enabled, resize }: PaneDividerProps) {
  const { x, y, width, height } = region;
  const horizontal = split.axis === "horizontal";
  const style = horizontal
    ? { left: `${x + width * split.ratio}%`, top: `${y}%`, height: `${height}%` }
    : { top: `${y + height * split.ratio}%`, left: `${x}%`, width: `${width}%` };
  return (
    <div
      className={`pane-divider ${horizontal ? "horizontal" : "vertical"}`}
      style={style}
      role="separator"
      tabIndex={0}
      aria-label={horizontal ? "Resize side-by-side panes" : "Resize stacked panes"}
      aria-orientation={horizontal ? "vertical" : "horizontal"}
      aria-valuemin={10}
      aria-valuemax={90}
      aria-valuenow={Math.round(split.ratio * 100)}
      onDoubleClick={() => resize(0.5)}
      onKeyDown={(event) => {
        if (!enabled()) return;
        const step = keyStep(event, horizontal);
        if (!step && event.key !== "Home") return;
        event.preventDefault();
        resize(event.key === "Home" ? 0.5 : split.ratio + step);
      }}
      onPointerDown={(event) => {
        event.currentTarget.setPointerCapture(event.pointerId);
        event.currentTarget.focus();
        event.preventDefault();
      }}
      onPointerMove={(event) => {
        if (!event.currentTarget.hasPointerCapture(event.pointerId)) return;
        const rect = surface.current!.getBoundingClientRect();
        const across = ((event.clientX - rect.left) / rect.width) * 100;
        const down = ((event.clientY - rect.top) / rect.height) * 100;
        resize(horizontal ? (across - x) / width : (down - y) / height);
      }}
      onPointerUp={(event) => {
        if (event.currentTarget.hasPointerCapture(event.pointerId)) {
          event.currentTarget.releasePointerCapture(event.pointerId);
        }
      }}
    />
  );
}

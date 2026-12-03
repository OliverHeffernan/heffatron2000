import type { CSSProperties } from "react";
import type { Region } from "../../lib/layout";

/** Places a pane's island, or with `body` its widget area under the tab bar, inside the
 *  layout surface, leaving a gap of twice `--pane-gap` between islands. */
export function position({ x, y, width, height }: Region, body = false): CSSProperties {
  const gap = "var(--pane-gap)";
  const toolbar = body ? "var(--pane-toolbar-height)" : "0px";
  return {
    left: `calc(${x}% + ${gap})`,
    top: `calc(${y}% + ${toolbar} + ${gap})`,
    width: `calc(${width}% - 2 * ${gap})`,
    height: `calc(${height}% - ${toolbar} - 2 * ${gap})`,
  };
}

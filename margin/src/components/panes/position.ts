import type { CSSProperties } from "react";
import type { Region } from "../../lib/layout";

/** Places a pane's frame, or with `body` its widget area under the tab bar, inside the
 *  layout surface, leaving 1px gutters between panes. */
export function position({ x, y, width, height }: Region, body = false): CSSProperties {
  if (body) {
    return {
      left: `calc(${x}% + 2px)`,
      top: `calc(${y}% + var(--pane-toolbar-height) + 2px)`,
      width: `calc(${width}% - 4px)`,
      height: `calc(${height}% - var(--pane-toolbar-height) - 4px)`,
    };
  }
  return {
    left: `calc(${x}% + 1px)`,
    top: `calc(${y}% + 1px)`,
    width: `calc(${width}% - 2px)`,
    height: `calc(${height}% - 2px)`,
  };
}

import type { CSSProperties } from "react";
import type { Region } from "../../lib/layout";

/** Places a pane's island, or with `body` its widget area under the tab bar, inside the
 *  layout surface, leaving a gap of twice `--pane-gap` between islands. A pane below
 *  another rises by `--pane-tray-lift`, so its tab tray sits as far from the island
 *  above as from its own; `--pane-lift` tells its tab bar how far it rose. */
export function position({ x, y, width, height }: Region, body = false): CSSProperties {
  const gap = "var(--pane-gap)";
  const toolbar = body ? "var(--pane-toolbar-height)" : "0px";
  const lift = y > 0 ? "var(--pane-tray-lift)" : "0px";
  return {
    "--pane-lift": lift,
    left: `calc(${x}% + ${gap})`,
    top: `calc(${y}% + ${toolbar} + ${gap} - ${lift})`,
    width: `calc(${width}% - 2 * ${gap})`,
    height: `calc(${height}% - ${toolbar} - 2 * ${gap} + ${lift})`,
  } as CSSProperties;
}

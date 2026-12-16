import type { SplitEdge, WidgetTab } from "./layout";

/** A change to the focused pane of the workspace on screen, as the palette asks for it.
 *  The workspace's pane layout applies it with the same code as its keyboard shortcuts. */
export type PaneCommand =
  /** Focus, move the tab, split, or swap with the nearest pane in a direction. A split
   *  opens `tab`, else a terminal where the pane's tab is. */
  | { kind: "focus" | "move" | "split" | "swap"; edge: SplitEdge; tab?: WidgetTab }
  /** The next or previous tab in the pane. */
  | { kind: "cycle"; step: 1 | -1 }
  /** A new tab in the pane: `tab`, else a terminal where the pane's tab is. */
  | { kind: "add"; tab?: WidgetTab }
  | { kind: "close" }
  /** Edit the open tab's name in its tab bar. */
  | { kind: "rename" }
  | { kind: "equalize" };

export const paneCommandEvent = "margin:pane-command";

export function runPaneCommand(command: PaneCommand) {
  window.dispatchEvent(new CustomEvent<PaneCommand>(paneCommandEvent, { detail: command }));
}

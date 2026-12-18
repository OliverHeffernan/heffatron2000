import type { SplitEdge } from "./layout";

/** Changes to the workspaces an agent asked for at the end of a turn, as the daemon checked
 *  them (fields left out arrive as null): folders are absolute and existing, links are web addresses, a chat is a
 *  top-level thread, and typed text has no control characters. */
export type Open =
  | { terminal: { cwd?: string } }
  | { chat: string }
  | { browser: string }
  | { markdown: string }
  | { file: { path: string; line?: number } };
export type AppAction = { index: number; as?: string; focus?: boolean } & (
  | { action: "new_workspace"; folder: string; name?: string; open?: Open }
  | { action: "select_workspace"; workspace: string }
  | { action: "rename_workspace"; workspace: string; name: string }
  | { action: "close_workspace"; workspace: string }
  | { action: "open_tab"; workspace?: string; pane?: string; open: Open }
  | { action: "split"; pane?: string; tab?: string; edge: SplitEdge; open?: Open }
  | { action: "move_tab"; tab: string; pane: string; before?: string }
  | { action: "swap_panes"; pane: string; with: string }
  | { action: "focus"; tab?: string; pane?: string }
  | { action: "resize"; pane: string; ratio: number }
  | { action: "close_tab"; tab: string }
  | { action: "type"; tab: string; text: string; run?: boolean }
  | { action: "clear_heff_context" }
);
export interface AppActionBatch {
  id: string;
  taskId: string;
  actions: AppAction[];
}
export interface ActionResult {
  index: number;
  ok: boolean;
  summary: string;
  /** The terminal tab the action opened, which Heff may later type into. */
  terminal?: string;
  /** What the action made or acted on, and the thread whose chat it shows. */
  workspace?: string;
  pane?: string;
  tab?: string;
  thread?: string;
}

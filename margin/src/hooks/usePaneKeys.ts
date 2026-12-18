import {
  useEffect,
  type Dispatch,
  type MutableRefObject,
  type SetStateAction,
} from "react";
import { chatMotion } from "../lib/chatMotion";
import {
  addTab,
  equalize,
  movePane,
  moveTab,
  nearestPane,
  replacePane,
  splitPane,
  splitTab,
  type Layout,
  type PaneRegion,
  type SplitEdge,
  type WidgetTab,
} from "../lib/layout";
import { paneCommandEvent, type PaneCommand } from "../lib/paneCommands";
import { enterWidget, useKeyActions, type KeyHandler } from "../lib/keymap";
import { chatMotions, type Mode } from "../lib/shortcuts";

/** Where focus goes after the layout changes: a tab, a pane, or the pane holding a tab. */
export interface FocusTarget {
  tabId?: string;
  paneId?: string;
  sourceTabId?: string;
  /** Go into the tab's widget, not only onto its tab. */
  enter?: boolean;
}

interface PaneKeys {
  active: boolean;
  /** False skips PANES mode: moving between panes goes straight into their widgets. */
  panesMode: boolean;
  panes: PaneRegion[];
  focused?: string;
  /** False while the workspace is hidden or a dialog is open. */
  enabled: () => boolean;
  setFocusedId: (id: string) => void;
  setLayout: Dispatch<SetStateAction<Layout>>;
  restoreFocus: MutableRefObject<FocusTarget | null>;
  /** A terminal tab that starts where tab `from` is. */
  newTerminal: (from?: string | null) => Promise<WidgetTab>;
  /** Starts editing tab `tabId`'s name. */
  rename: (tabId: string) => void;
  /** Closes tabs, once the user confirms closing any that is busy. */
  requestClose: (tabIds: string[], then: FocusTarget) => void;
}

/** [focus, move, split, edge] for each direction in PANES mode. */
const directions = [
  ["pane_left", "move_pane_left", "split_left", "left"],
  ["pane_down", "move_pane_down", "split_down", "bottom"],
  ["pane_up", "move_pane_up", "split_up", "top"],
  ["pane_right", "move_pane_right", "split_right", "right"],
] as const;

const focusTab = (tabId?: string | null) => document.getElementById(`tab-${tabId}`)?.focus();
/** Asks the app to show the sidebar, popping it out if it is closed, and focus the
 *  selected workspace. */
const focusWorkspace = () => window.dispatchEvent(new Event("margin:show-workspaces"));

/** Keyboard navigation inside a workspace: the PANES actions, going down into a widget
 *  and back up, and CHAT motions. WORKSPACES mode is handled by the app; which keys run
 *  each action comes from the keymap (lib/keymap.ts). */
export function usePaneKeys(options: PaneKeys) {
  const { active, panesMode, panes, focused, enabled } = options;
  const { setFocusedId, setLayout, restoreFocus, newTerminal, rename, requestClose } = options;
  /** This workspace is on screen and takes keys. */
  const live = () => active && enabled();

  /** Focuses, moves the tab, splits or swaps towards `edge` from the focused pane. */
  function towards(kind: "focus" | "move" | "split" | "swap", edge: SplitEdge, opened?: WidgetTab, into = false) {
    const region = panes.find((item) => item.node.id === focused);
    const pane = region?.node;
    if (!region || !pane) return;
    if (kind === "split") {
      const newPaneId = crypto.randomUUID();
      void (opened ? Promise.resolve(opened) : newTerminal(pane.activeTab)).then((item) => {
        restoreFocus.current = { paneId: newPaneId, ...(into ? { enter: true } : {}) };
        setFocusedId(newPaneId);
        setLayout((previous) => splitPane(previous, pane.id, edge, newPaneId, item));
      });
    } else if (kind === "move") {
      const tabId = pane.activeTab;
      const target = nearestPane(panes, region, edge);
      if (tabId && pane.tabs.length > 1) {
        // A tab with siblings splits off in that direction, like dropping it on that edge.
        const newPaneId = crypto.randomUUID();
        restoreFocus.current = { paneId: newPaneId, tabId, ...(into ? { enter: true } : {}) };
        setFocusedId(newPaneId);
        setLayout((previous) => splitTab(previous, tabId, pane.id, edge, newPaneId));
      } else if (tabId && target) {
        restoreFocus.current = { paneId: target.id, tabId, ...(into ? { enter: true } : {}) };
        setFocusedId(target.id);
        setLayout((previous) => moveTab(previous, tabId, target.id));
      }
    } else if (kind === "swap") {
      const target = nearestPane(panes, region, edge);
      if (!target) return;
      restoreFocus.current = { paneId: pane.id };
      setLayout((previous) => movePane(previous, pane.id, target.id));
    } else {
      const next = nearestPane(panes, region, edge);
      if (!next) return;
      setFocusedId(next.id);
      // From inside a widget, or without PANES mode, go straight into the next one.
      if (into) enterWidget(next.activeTab);
      else focusTab(next.activeTab);
    }
  }

  function cycle(step: number, into = false) {
    const pane = panes.find((item) => item.node.id === focused)?.node;
    if (!pane) return;
    const current = pane.tabs.findIndex((item) => item.id === pane.activeTab);
    const next = pane.tabs[(current + step + pane.tabs.length) % pane.tabs.length];
    if (!next) return;
    setLayout((previous) =>
      replacePane(previous, pane.id, (node) =>
        "tabs" in node ? { ...node, activeTab: next.id } : node,
      ),
    );
    if (into) requestAnimationFrame(() => enterWidget(next.id));
    else focusTab(next.id);
  }

  /** This workspace takes the keys; a modal over a pane keeps its own. */
  const here = (target: Element | null) => live() && !target?.closest(".pane-modal");
  const into = (mode: Mode) => mode !== "p" || !panesMode;

  const actions: Record<string, KeyHandler> = {};
  for (const [focus, move, split, edge] of directions) {
    actions[focus] = ({ target, mode }) => here(target) && (towards("focus", edge, undefined, into(mode)), true);
    actions[move] = ({ target, mode }) => here(target) && (towards("move", edge, undefined, into(mode)), true);
    actions[split] = ({ target, mode }) => here(target) && (towards("split", edge, undefined, into(mode)), true);
  }
  actions.previous_tab = ({ target, mode }) => here(target) && (cycle(-1, into(mode)), true);
  // Unbound by default; bound in a mode, it renames the focused pane's open tab from there.
  actions.rename_tab = ({ target }) => {
    if (!here(target)) return false;
    const pane = panes.find((item) => item.node.id === focused)?.node;
    if (pane?.activeTab) rename(pane.activeTab);
    return true;
  };
  actions.next_tab = ({ target, mode }) => here(target) && (cycle(1, into(mode)), true);
  actions.enter = ({ target, mode }) => {
    if (!here(target)) return false;
    // Enter on a button, link or field keeps its own meaning; tabs and the log descend.
    if (target?.closest('button:not([role="tab"]), a, summary, input, select, textarea')) return false;
    if (mode === "p") {
      const pane = panes.find((item) => item.node.id === focused)?.node;
      return enterWidget(pane?.activeTab);
    }
    if (mode === "c") {
      const textarea = target?.closest(".pane-widget-host")?.querySelector<HTMLElement>(".composer textarea");
      textarea?.focus();
      return !!textarea;
    }
    return false;
  };
  actions.back = ({ target, mode }) => {
    if (!here(target)) return false;
    if (mode === "p") {
      focusWorkspace();
      return true;
    }
    const host = target?.closest(".pane-widget-host");
    // A browser tab's page and address bar go back to BROWSER mode; the tab handles that.
    if (mode === "i" && host?.matches('[data-widget="browser"]')) return false;
    if (mode === "i" && host) {
      // Focusing the log must not scroll it: the reader stays where they were.
      host.querySelector<HTMLElement>(".messages")?.focus({ preventScroll: true });
      return true;
    }
    if (!host) return false;
    if (panesMode) focusTab(panes.find((item) => item.node.id === focused)?.node.activeTab);
    else focusWorkspace();
    return true;
  };
  for (const motion of chatMotions) {
    actions[motion] = ({ target }) => {
      if (!here(target)) return false;
      const host = target?.closest<HTMLElement>(".pane-widget-host");
      const scroll = host?.querySelector<HTMLElement>(".workspace-scroll");
      if (!host || !scroll) return false;
      chatMotion(motion, host, scroll);
      return true;
    };
  }
  useKeyActions(actions);

  useEffect(() => {
    if (!active) return;
    /** What the palette asks of this workspace's focused pane. */
    function command(event: Event) {
      const detail = (event as CustomEvent<PaneCommand>).detail;
      const pane = panes.find((item) => item.node.id === focused)?.node;
      switch (detail.kind) {
        case "focus":
        case "move":
        case "split":
        case "swap":
          return towards(detail.kind, detail.edge, detail.tab);
        case "cycle":
          return cycle(detail.step);
        case "add":
          void (detail.tab ? Promise.resolve(detail.tab) : newTerminal(pane?.activeTab)).then((item) => {
            restoreFocus.current = { tabId: item.id, paneId: pane?.id };
            setLayout((previous) => addTab(previous, item, pane?.id));
          });
          return;
        case "close":
          if (pane?.activeTab) requestClose([pane.activeTab], { paneId: pane.id });
          return;
        case "rename":
          if (pane?.activeTab) rename(pane.activeTab);
          return;
        case "equalize":
          setLayout((previous) => equalize(previous));
      }
    }
    window.addEventListener(paneCommandEvent, command);
    return () => window.removeEventListener(paneCommandEvent, command);
  }, [active, focused, panes]);
}

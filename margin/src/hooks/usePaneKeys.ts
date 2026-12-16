import {
  useEffect,
  useRef,
  type Dispatch,
  type MutableRefObject,
  type SetStateAction,
} from "react";
import { chatMotion } from "../lib/chatMotion";
import {
  addTab,
  closeWidget,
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
import {
  chatMotions,
  matchesSequence,
  matchesShortcut,
  type ShortcutMap,
  type ShortcutName,
} from "../lib/shortcuts";

/** Where focus goes after the layout changes: a tab, a pane, or the pane holding a tab. */
export interface FocusTarget {
  tabId?: string;
  paneId?: string;
  sourceTabId?: string;
}

interface PaneKeys {
  active: boolean;
  shortcuts?: ShortcutMap;
  mode: string;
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

/** Modal keyboard navigation inside a workspace: PANES, then the widget modes (CHAT,
 *  TERMINAL) and PROMPT. WORKSPACES mode is handled by the app. */
export function usePaneKeys(options: PaneKeys) {
  const { active, shortcuts, mode, panes, focused, enabled } = options;
  const { setFocusedId, setLayout, restoreFocus, newTerminal, rename } = options;
  // How much of a key sequence such as "g g" has been typed, and when.
  const sequence = useRef({ typed: 0, at: 0 });
  useEffect(() => {
    if (!active || !shortcuts) return;
    const keys = shortcuts;
    const match = (event: KeyboardEvent, name: ShortcutName) => matchesShortcut(event, keys[name]);
    const stop = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
    };

    /** Focuses, moves the tab, splits or swaps towards `edge` from the focused pane. */
    function towards(kind: "focus" | "move" | "split" | "swap", edge: SplitEdge, opened?: WidgetTab) {
      const region = panes.find((item) => item.node.id === focused);
      const pane = region?.node;
      if (!region || !pane) return;
      if (kind === "split") {
        const newPaneId = crypto.randomUUID();
        void (opened ? Promise.resolve(opened) : newTerminal(pane.activeTab)).then((item) => {
          restoreFocus.current = { paneId: newPaneId };
          setFocusedId(newPaneId);
          setLayout((previous) => splitPane(previous, pane.id, edge, newPaneId, item));
        });
      } else if (kind === "move") {
        const tabId = pane.activeTab;
        const target = nearestPane(panes, region, edge);
        if (tabId && pane.tabs.length > 1) {
          // A tab with siblings splits off in that direction, like dropping it on that edge.
          const newPaneId = crypto.randomUUID();
          restoreFocus.current = { paneId: newPaneId, tabId };
          setFocusedId(newPaneId);
          setLayout((previous) => splitTab(previous, tabId, pane.id, edge, newPaneId));
        } else if (tabId && target) {
          restoreFocus.current = { paneId: target.id, tabId };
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
        if (next) {
          setFocusedId(next.id);
          focusTab(next.activeTab);
        }
      }
    }

    function cycle(step: number) {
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
      focusTab(next.id);
    }

    function panesKey(event: KeyboardEvent, control: boolean) {
      const region = panes.find((item) => item.node.id === focused);
      const pane = region?.node;
      const direction = directions.find(
        ([focus, move, split]) => match(event, focus) || match(event, move) || match(event, split),
      );
      if (direction && region && pane) {
        stop(event);
        const [, move, split, edge] = direction;
        towards(match(event, split) ? "split" : match(event, move) ? "move" : "focus", edge);
      } else if (match(event, "previous_tab") || match(event, "next_tab")) {
        if (!pane) return;
        stop(event);
        cycle(match(event, "previous_tab") ? -1 : 1);
      } else if (match(event, "enter") && !control) {
        // Down: into the focused pane's active widget.
        const host = pane?.activeTab ? document.getElementById(`widget-${pane.activeTab}`) : null;
        if (!host) return;
        stop(event);
        // Without preventScroll the browser scrolls the tall message log to its top.
        const target = host.querySelector<HTMLElement>(".messages, .xterm textarea") ?? host;
        target.focus({ preventScroll: true });
      } else if (match(event, "back")) {
        stop(event);
        focusWorkspace();
      }
    }

    function chatMotionKey(event: KeyboardEvent, target: Element | null) {
      const host = target?.closest<HTMLElement>(".pane-widget-host");
      const scroll = host?.querySelector<HTMLElement>(".workspace-scroll");
      if (!host || !scroll) return;
      // Sequences such as "g g" must be finished within a second.
      const now = Date.now();
      const typed = now - sequence.current.at < 1000 ? sequence.current.typed : 0;
      sequence.current = { typed: 0, at: 0 };
      const find = (count: number) => {
        const results = chatMotions.map(
          (name) => [name, matchesSequence(event, keys[name], count), count] as const,
        );
        const done = results.find(([, result]) => result === "done");
        return done ?? results.find(([, result]) => result === "more");
      };
      const found = (typed ? find(typed) : undefined) ?? find(0);
      if (!found) return;
      stop(event);
      const [motion, result, count] = found;
      if (result === "more") sequence.current = { typed: count + 1, at: now };
      else chatMotion(motion, host, scroll);
    }

    function widgetKey(event: KeyboardEvent, target: Element | null, control: boolean) {
      const host = target?.closest(".pane-widget-host");
      // Escape stays with the terminal (Neovim, shells); terminal_back leaves it.
      const up = mode === "terminal" ? match(event, "terminal_back") : match(event, "back");
      if (mode === "prompt" && up) {
        stop(event);
        // Focusing the log must not scroll it: the reader stays where they were.
        host?.querySelector<HTMLElement>(".messages")?.focus({ preventScroll: true });
      } else if (mode === "prompt" && match(event, "prompt_send")) {
        const composer = target?.closest<HTMLFormElement>(".composer");
        if (!composer) return;
        stop(event);
        composer.requestSubmit();
      } else if (mode !== "prompt" && up) {
        stop(event);
        focusTab(panes.find((item) => item.node.id === focused)?.node.activeTab);
      } else if (mode === "chat" && match(event, "enter") && !control) {
        const textarea = host?.querySelector<HTMLElement>(".composer textarea");
        if (!textarea) return;
        stop(event);
        textarea.focus();
      } else if (mode === "chat" && !control) {
        chatMotionKey(event, target);
      }
    }

    const keydown = (event: KeyboardEvent) => {
      // The chat search box handles its own keys, including Escape.
      const ignored = event.defaultPrevented || event.isComposing || mode === "search";
      if (ignored || !enabled()) return;
      const target = event.target instanceof Element ? event.target : null;
      if (target?.closest('[role="menu"], [role="listbox"], [role="combobox"]')) return;
      // A modal over a pane keeps its keys, including Escape, from that pane.
      if (target?.closest(".pane-modal, .pane-tab-rename")) return;
      // rename_tab has no default. Bound with a modifier it works from every mode; a plain
      // key only renames from PANES, so it can still be typed elsewhere.
      const anywhere = /(ctrl|control|cmd|meta|alt)\+/i.test(keys.rename_tab);
      if (match(event, "rename_tab") && (mode === "panes" || anywhere)) {
        const pane = panes.find((item) => item.node.id === focused)?.node;
        if (!pane?.activeTab) return;
        stop(event);
        rename(pane.activeTab);
        return;
      }
      // Enter on a button, link or field keeps its own meaning; tabs and the log descend.
      const control = !!target?.closest(
        'button:not([role="tab"]), a, summary, input, select, textarea',
      );
      if (mode === "panes") panesKey(event, control);
      else widgetKey(event, target, control);
    };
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
          if (!pane?.activeTab) return;
          restoreFocus.current = { paneId: pane.id };
          setLayout((previous) => closeWidget(previous, pane.id, pane.activeTab!));
          return;
        case "rename":
          if (pane?.activeTab) rename(pane.activeTab);
          return;
        case "equalize":
          setLayout((previous) => equalize(previous));
      }
    }
    document.addEventListener("keydown", keydown, true);
    window.addEventListener(paneCommandEvent, command);
    return () => {
      document.removeEventListener("keydown", keydown, true);
      window.removeEventListener(paneCommandEvent, command);
    };
  }, [active, shortcuts, mode, focused, panes]);
}

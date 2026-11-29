import {
  useEffect,
  type Dispatch,
  type MutableRefObject,
  type RefObject,
  type SetStateAction,
} from "react";
import {
  changeWidget,
  closeWidget,
  emptyTabWidget,
  layoutRegions,
  type Layout,
  type PaneRegion,
} from "../lib/layout";
import type { FocusTarget } from "./usePaneKeys";

interface TabShortcuts {
  active: boolean;
  focused?: string;
  panes: PaneRegion[];
  menuOpen: boolean;
  surface: RefObject<HTMLDivElement | null>;
  enabled: () => boolean;
  addEmpty: (paneId?: string) => void;
  closeMenu: () => void;
  setLayout: Dispatch<SetStateAction<Layout>>;
  restoreFocus: MutableRefObject<FocusTarget | null>;
}

/** Cmd/Ctrl+T opens an empty tab and Cmd/Ctrl+W closes the focused one. In an empty tab,
 *  a widget's letter key chooses that widget. */
export function useTabShortcuts(options: TabShortcuts) {
  const { active, focused, panes, menuOpen, surface, enabled } = options;
  const { addEmpty, closeMenu, setLayout, restoreFocus } = options;
  useEffect(() => {
    function keydown(event: KeyboardEvent) {
      const key = event.key.toLowerCase();
      const command = (event.metaKey || event.ctrlKey) && !event.altKey && !event.shiftKey;
      if (event.defaultPrevented || event.isComposing || !command) return;
      if (!["w", "t"].includes(key) || !enabled()) return;
      // Own native new/close-tab commands, including in an empty layout.
      event.preventDefault();
      event.stopPropagation();
      if (event.repeat) return;
      if (key === "t") {
        addEmpty(focused);
        return;
      }
      restoreFocus.current = { paneId: focused };
      closeMenu();
      setLayout((previous) => {
        const node = layoutRegions(previous).find((region) => region.node.id === focused)?.node;
        if (!node || !("tabs" in node) || !node.activeTab) return previous;
        return closeWidget(previous, node.id, node.activeTab);
      });
    }
    // Capture before xterm/editors consume Ctrl+W as a text editing command.
    document.addEventListener("keydown", keydown, true);
    return () => document.removeEventListener("keydown", keydown, true);
  }, [active, focused]);

  useEffect(() => {
    function keydown(event: KeyboardEvent) {
      const popup = document.querySelector(
        '[role="menu"], [role="listbox"], [aria-haspopup][aria-expanded="true"]',
      );
      if (!enabled() || menuOpen || popup) return;
      const target = event.target instanceof Element ? event.target : null;
      if (!target || !surface.current?.contains(target)) return;
      const widget = emptyTabWidget(event, target);
      const pane = panes.find(({ node }) => node.id === focused)?.node;
      const selected = pane?.tabs.find((item) => item.id === pane.activeTab);
      const host = target.closest("[data-empty-tab]")?.getAttribute("data-empty-tab");
      if (!widget || !pane || selected?.widget !== "empty" || host !== selected.id) return;
      event.preventDefault();
      event.stopPropagation();
      restoreFocus.current = { tabId: selected.id, paneId: pane.id };
      setLayout((previous) => changeWidget(previous, selected.id, widget));
    }
    document.addEventListener("keydown", keydown);
    return () => document.removeEventListener("keydown", keydown);
  }, [active, focused, panes, menuOpen]);
}

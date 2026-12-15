import {
  useEffect,
  type Dispatch,
  type MutableRefObject,
  type SetStateAction,
} from "react";
import { closeWidget, layoutRegions, type Layout } from "../lib/layout";
import { matchesShortcut, type ShortcutMap } from "../lib/shortcuts";
import type { FocusTarget } from "./usePaneKeys";

interface TabShortcuts {
  active: boolean;
  focused?: string;
  enabled: () => boolean;
  shortcuts: ShortcutMap;
  addTerminal: (paneId?: string) => Promise<void>;
  setLayout: Dispatch<SetStateAction<Layout>>;
  restoreFocus: MutableRefObject<FocusTarget | null>;
}

/** `new_tab` opens a terminal tab and `close_tab` closes the focused tab. */
export function useTabShortcuts(options: TabShortcuts) {
  const { active, focused, enabled, shortcuts } = options;
  const { addTerminal, setLayout, restoreFocus } = options;
  useEffect(() => {
    function keydown(event: KeyboardEvent) {
      if (event.defaultPrevented || event.isComposing) return;
      const open = matchesShortcut(event, shortcuts.new_tab);
      if (!(open || matchesShortcut(event, shortcuts.close_tab)) || !enabled()) return;
      // Own native new/close-tab commands, including in an empty layout.
      event.preventDefault();
      event.stopPropagation();
      if (event.repeat) return;
      // Not from a modal over a pane, whose pane it would change underneath it.
      if (event.target instanceof Element && event.target.closest(".pane-modal")) return;
      if (open) {
        void addTerminal(focused);
        return;
      }
      restoreFocus.current = { paneId: focused };
      setLayout((previous) => {
        const node = layoutRegions(previous).find((region) => region.node.id === focused)?.node;
        if (!node || !("tabs" in node) || !node.activeTab) return previous;
        return closeWidget(previous, node.id, node.activeTab);
      });
    }
    // Capture before xterm and editors see the keys.
    document.addEventListener("keydown", keydown, true);
    return () => document.removeEventListener("keydown", keydown, true);
  }, [active, focused, shortcuts]);

}

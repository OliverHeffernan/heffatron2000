import {
  useEffect,
  type Dispatch,
  type MutableRefObject,
  type SetStateAction,
} from "react";
import { closeWidget, layoutRegions, type Layout } from "../lib/layout";
import type { FocusTarget } from "./usePaneKeys";

interface TabShortcuts {
  active: boolean;
  focused?: string;
  enabled: () => boolean;
  addTerminal: (paneId?: string) => Promise<void>;
  setLayout: Dispatch<SetStateAction<Layout>>;
  restoreFocus: MutableRefObject<FocusTarget | null>;
}

/** Cmd/Ctrl+T opens a terminal tab and Cmd/Ctrl+W closes the focused tab. */
export function useTabShortcuts(options: TabShortcuts) {
  const { active, focused, enabled } = options;
  const { addTerminal, setLayout, restoreFocus } = options;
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
      // Not from a modal over a pane, whose pane it would change underneath it.
      if (event.target instanceof Element && event.target.closest(".pane-modal")) return;
      if (key === "t") {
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
    // Capture before xterm/editors consume Ctrl+W as a text editing command.
    document.addEventListener("keydown", keydown, true);
    return () => document.removeEventListener("keydown", keydown, true);
  }, [active, focused]);

}

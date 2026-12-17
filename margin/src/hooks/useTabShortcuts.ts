import type { Dispatch, MutableRefObject, SetStateAction } from "react";
import { useKeyActions } from "../lib/keymap";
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

/** `new_tab` opens a terminal tab and `close_tab` closes the focused tab. */
export function useTabShortcuts(options: TabShortcuts) {
  const { active, focused, enabled, addTerminal, setLayout, restoreFocus } = options;
  // Handled even when they do nothing, so the native new and close commands never run;
  // Cmd+W would close the whole window.
  const live = () => active && enabled();
  useKeyActions({
    new_tab: ({ event, target }) => {
      if (!live()) return false;
      if (!event.repeat && !target?.closest(".pane-modal")) void addTerminal(focused);
      return true;
    },
    close_tab: ({ event, target }) => {
      if (!live()) return false;
      // Not from a modal over a pane, whose pane it would change underneath it.
      if (event.repeat || target?.closest(".pane-modal")) return true;
      restoreFocus.current = { paneId: focused };
      setLayout((previous) => {
        const node = layoutRegions(previous).find((region) => region.node.id === focused)?.node;
        if (!node || !("tabs" in node) || !node.activeTab) return previous;
        return closeWidget(previous, node.id, node.activeTab);
      });
      return true;
    },
  });
}

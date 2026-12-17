import type { Dispatch, MutableRefObject, SetStateAction } from "react";
import { homePage } from "../lib/browser";
import { closePending } from "../lib/closeGuard";
import { useKeyActions, type KeyHandler } from "../lib/keymap";
import { addTab, browserTab, type Layout, type PaneRegion } from "../lib/layout";
import { keyName } from "../lib/shortcuts";
import { terminalTabs } from "../lib/terminalTabs";
import type { FocusTarget } from "./usePaneKeys";

interface TabShortcuts {
  active: boolean;
  focused?: string;
  panes: PaneRegion[];
  enabled: () => boolean;
  addTerminal: (paneId?: string) => Promise<void>;
  setLayout: Dispatch<SetStateAction<Layout>>;
  restoreFocus: MutableRefObject<FocusTarget | null>;
  /** Closes tabs, once the user confirms closing any that is busy. */
  requestClose: (tabIds: string[], then: FocusTarget) => void;
}

const windows = typeof navigator !== "undefined" && /^win/i.test(navigator.platform);

/** On Windows, Ctrl+W typed in a terminal whose shell has a program in front, which
 *  takes it as its own key (delete a word), rather than at an idle prompt. */
function terminalKeepsCtrlW(event: KeyboardEvent, target: Element | null) {
  if (!windows || keyName(event) !== "<C-w>") return false;
  const host = target?.closest<HTMLElement>('.pane-widget-host[data-widget="terminal"]');
  return !!host && !!terminalTabs.running(host.id.slice("widget-".length));
}

/** `new_tab` and `new_terminal_tab` open a terminal tab, `new_browser_tab` a browser tab
 *  on the home page, and `close_tab` closes the focused tab. */
export function useTabShortcuts(options: TabShortcuts) {
  const { active, focused, panes, enabled, addTerminal, setLayout, restoreFocus, requestClose } = options;
  // Handled even when they do nothing, so the native new and close commands never run;
  // Cmd+W would close the whole window.
  const live = () => active && enabled();
  const newTerminal: KeyHandler = ({ event, target }) => {
    if (!live()) return false;
    if (!event.repeat && !target?.closest(".pane-modal")) void addTerminal(focused);
    return true;
  };
  useKeyActions({
    new_tab: newTerminal,
    new_terminal_tab: newTerminal,
    new_browser_tab: ({ event, target }) => {
      if (!live()) return false;
      if (event.repeat || target?.closest(".pane-modal")) return true;
      const item = browserTab(homePage);
      restoreFocus.current = { tabId: item.id, paneId: focused };
      setLayout((previous) => addTab(previous, item, focused));
      return true;
    },
    close_tab: ({ event, target }) => {
      // Pressed again while the close dialog asks, it does nothing.
      if (active && closePending()) return true;
      if (!live()) return false;
      // Unhandled, the key goes on to the terminal's program.
      if (terminalKeepsCtrlW(event, target)) return false;
      // Not from a modal over a pane, whose pane it would change underneath it.
      if (event.repeat || target?.closest(".pane-modal")) return true;
      const tabId = panes.find((region) => region.node.id === focused)?.node.activeTab;
      if (tabId) requestClose([tabId], { paneId: focused });
      return true;
    },
  });
}

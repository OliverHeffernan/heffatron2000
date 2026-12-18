import { createContext, useContext } from "react";
import { PanelLeft } from "lucide-react";
import { useConfig } from "../ConfigProvider";
import { macTitlebar } from "./TitlebarSpacer";

/** What the sidebar button does, from App, which owns the sidebar's state. */
export const SidebarControl = createContext<{
  open: boolean;
  toggle: () => void;
  peek: () => void;
  unpeek: () => void;
} | null>(null);

/** With heffatron.titlebar.layout = "inside" on macOS, the button that shows and hides the
 *  sidebar sits left of the first tab of the top-left pane, in place of the tool stripe's.
 *  heffatron.titlebar.sidebar_button = false removes it. */
export function SidebarButton() {
  const control = useContext(SidebarControl);
  const { config } = useConfig();
  if (!control || !macTitlebar || config?.titlebar !== "inside" || config.titlebarSidebarButton === false)
    return null;
  return (
    <button
      type="button"
      className="stripe-button pane-sidebar-button"
      aria-label="Workspaces"
      aria-pressed={control.open}
      title={control.open ? "Hide workspaces" : "Show workspaces"}
      onClick={control.toggle}
      onMouseEnter={control.peek}
      onMouseLeave={control.unpeek}
    >
      <PanelLeft size={16} aria-hidden="true" />
    </button>
  );
}

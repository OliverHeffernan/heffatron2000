import type { ReactNode } from "react";
import type { PaneDragHandlers } from "../../hooks/usePaneDrag";
import type { PaneRegion, Widget, WidgetTab } from "../../lib/layout";
import { position } from "./position";
import { WidgetChooser } from "./WidgetChooser";

interface WidgetHostProps {
  region: PaneRegion;
  item: WidgetTab;
  drag: PaneDragHandlers;
  focus: () => void;
  /** Fills an empty tab with the widget the user picked. */
  choose: (widget: Widget) => void;
  /** The widget, rendered only when the tab has one. */
  children?: ReactNode;
}

/** The tab panel that holds one widget, placed over its pane and hidden unless its tab is
 *  active. An empty tab shows the widget chooser instead. */
export function WidgetHost({ region, item, drag, focus, choose, children }: WidgetHostProps) {
  const paneId = region.node.id;
  const empty = item.widget === "empty";
  return (
    <div
      className="pane-body pane-widget-host"
      id={`widget-${item.id}`}
      role="tabpanel"
      aria-labelledby={`tab-${item.id}`}
      hidden={region.node.activeTab !== item.id}
      style={position(region, true)}
      data-empty-tab={empty ? item.id : undefined}
      tabIndex={-1}
      data-widget={item.widget}
      onFocusCapture={focus}
      onPointerDownCapture={focus}
      onDragOverCapture={(event) => drag.dragOver(event, paneId, true)}
      onDropCapture={(event) => drag.drop(event, paneId, undefined, true)}
    >
      {empty ? <WidgetChooser choose={choose} /> : children}
    </div>
  );
}

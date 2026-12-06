import type { ReactNode } from "react";
import type { PaneDragHandlers } from "../../hooks/usePaneDrag";
import type { PaneRegion, WidgetTab } from "../../lib/layout";
import { position } from "./position";

interface WidgetHostProps {
  region: PaneRegion;
  item: WidgetTab;
  drag: PaneDragHandlers;
  focus: () => void;
  /** Just opened, or shown in place of a tab that closed: it fades in. */
  entering?: boolean;
  children?: ReactNode;
}

/** The tab panel that holds one widget, placed over its pane and hidden unless its tab is
 *  active. */
export function WidgetHost({ region, item, drag, focus, entering, children }: WidgetHostProps) {
  const paneId = region.node.id;
  return (
    <div
      className={`pane-body pane-widget-host${entering ? " pane-widget-entering" : ""}`}
      id={`widget-${item.id}`}
      role="tabpanel"
      aria-labelledby={`tab-${item.id}`}
      hidden={region.node.activeTab !== item.id}
      style={position(region, true)}
      tabIndex={-1}
      data-widget={item.widget}
      data-pane-id={paneId}
      onFocusCapture={focus}
      onPointerDownCapture={focus}
      onDragOverCapture={(event) => drag.dragOver(event, paneId, true)}
      onDropCapture={(event) => drag.drop(event, paneId, undefined, true)}
    >
      {children}
    </div>
  );
}

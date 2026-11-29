import { PanelTopClose, Plus } from "lucide-react";
import type { PaneDragHandlers } from "../../hooks/usePaneDrag";
import { tabLabel, type PaneRegion } from "../../lib/layout";
import { PaneTab } from "./PaneTab";
import { position } from "./position";

interface PaneFrameProps {
  region: PaneRegion;
  focused: boolean;
  /** A tab is being dragged over this pane's tab bar. */
  dropTarget: boolean;
  /** The tab whose menu is open, if any. */
  menuTabId?: string;
  enabled: () => boolean;
  focus: () => void;
  select: (tabId: string) => void;
  openMenu: (tabId: string, x: number, y: number) => void;
  addTab: () => void;
  close: () => void;
  drag: PaneDragHandlers;
}

/** A pane's border and tab bar. Its widgets render separately, positioned over the frame. */
export function PaneFrame(props: PaneFrameProps) {
  const { region, focused, dropTarget, menuTabId, enabled, focus, select, openMenu, drag } = props;
  const pane = region.node;
  const selected = pane.tabs.find((item) => item.id === pane.activeTab);
  const className = ["pane", focused && "pane-focused", dropTarget && "pane-drop-target"]
    .filter(Boolean)
    .join(" ");
  return (
    <section
      className={className}
      style={position(region)}
      aria-label={`${selected ? tabLabel(selected) : "Empty"} pane`}
      onFocusCapture={focus}
      onPointerDownCapture={focus}
      onDragOver={(event) => drag.dragOver(event, pane.id, true)}
      onDrop={(event) => drag.drop(event, pane.id, undefined, true)}
    >
      <header
        className="pane-toolbar"
        draggable
        onDragStart={(event) => {
          // Drag the whole tab group from empty tab-bar space, not from its controls.
          if ((event.target as Element).closest("button, select, label")) {
            event.preventDefault();
            return;
          }
          drag.startDrag(event, { kind: "pane", id: pane.id });
        }}
        onDragEnd={drag.endDrag}
        onDragOver={(event) => drag.dragOver(event, pane.id)}
        onDrop={(event) => drag.drop(event, pane.id)}
      >
        <div className="pane-tabs" role="tablist" aria-label="Pane widgets">
          {pane.tabs.map((item, index) => (
            <PaneTab
              key={item.id}
              pane={pane}
              item={item}
              index={index}
              menuOpen={menuTabId === item.id}
              enabled={enabled}
              select={select}
              openMenu={(x, y) => openMenu(item.id, x, y)}
              drag={drag}
            />
          ))}
        </div>
        <button
          className="icon pane-add"
          title="New tab (⌘T / Ctrl+T)"
          aria-label="New tab"
          aria-keyshortcuts="Meta+t Control+t"
          onClick={props.addTab}
        >
          <Plus size={13} aria-hidden="true" />
        </button>
        <button
          className="icon pane-close"
          title="Close pane and all its widgets"
          aria-label="Close pane"
          onClick={props.close}
        >
          <PanelTopClose size={13} />
        </button>
      </header>
    </section>
  );
}

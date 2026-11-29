import type { KeyboardEvent } from "react";
import type { PaneDragHandlers } from "../../hooks/usePaneDrag";
import { tabLabel, type Pane, type WidgetTab } from "../../lib/layout";
import { tabIcon } from "./tabIcons";

interface PaneTabProps {
  pane: Pane;
  item: WidgetTab;
  index: number;
  menuOpen: boolean;
  enabled: () => boolean;
  select: (tabId: string) => void;
  openMenu: (x: number, y: number) => void;
  drag: PaneDragHandlers;
}

/** The index of the tab arrow keys, Home or End move to, or -1 for other keys. */
function arrowTarget(event: KeyboardEvent, index: number, count: number) {
  switch (event.key) {
    case "ArrowRight":
      return (index + 1) % count;
    case "ArrowLeft":
      return (index + count - 1) % count;
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return -1;
  }
}

/** One tab in a pane's tab bar. Right-click or Shift+F10 opens its menu; drag it to move it. */
export function PaneTab({
  pane,
  item,
  index,
  menuOpen,
  enabled,
  select,
  openMenu,
  drag,
}: PaneTabProps) {
  const Icon = tabIcon(item);
  const selected = item.id === pane.activeTab;
  return (
    <button
      id={`tab-${item.id}`}
      role="tab"
      aria-selected={selected}
      aria-controls={`widget-${item.id}`}
      tabIndex={selected ? 0 : -1}
      draggable
      title={item.file?.path}
      data-empty-tab={item.widget === "empty" ? item.id : undefined}
      aria-haspopup="menu"
      aria-expanded={menuOpen}
      aria-keyshortcuts="Shift+F10"
      onClick={() => select(item.id)}
      onContextMenu={(event) => {
        event.preventDefault();
        event.stopPropagation();
        openMenu(event.clientX, event.clientY);
      }}
      onKeyDown={(event) => {
        if (!enabled()) return;
        if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) {
          event.preventDefault();
          event.stopPropagation();
          const rect = event.currentTarget.getBoundingClientRect();
          openMenu(rect.left, rect.bottom);
          return;
        }
        const next = arrowTarget(event, index, pane.tabs.length);
        if (next < 0) return;
        event.preventDefault();
        select(pane.tabs[next].id);
        document.getElementById(`tab-${pane.tabs[next].id}`)?.focus();
      }}
      onDragStart={(event) => drag.startDrag(event, { kind: "tab", id: item.id })}
      onDragEnd={drag.endDrag}
      onDragOver={(event) => drag.dragOver(event, pane.id)}
      onDrop={(event) => {
        // Dropping on a tab's right half places the dragged tab after it.
        const rect = event.currentTarget.getBoundingClientRect();
        const after = event.clientX > rect.left + rect.width / 2;
        drag.drop(event, pane.id, after ? pane.tabs[index + 1]?.id : item.id);
      }}
    >
      <Icon size={13} aria-hidden="true" />
      <span>{tabLabel(item)}</span>
    </button>
  );
}

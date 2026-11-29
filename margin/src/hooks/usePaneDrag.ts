import {
  useRef,
  useState,
  type Dispatch,
  type DragEvent,
  type RefObject,
  type SetStateAction,
} from "react";
import {
  movePane,
  moveTab,
  nearestEdge,
  splitTab,
  type Layout,
  type PaneRegion,
  type SplitEdge,
} from "../lib/layout";

/** A tab dragged onto another tab bar or a pane edge, or a whole tab group dragged by its bar. */
type Drag = { kind: "tab" | "pane"; id: string };
export type DropTarget = { paneId: string; edge: SplitEdge | null };

interface PaneDrag {
  panes: PaneRegion[];
  surface: RefObject<HTMLDivElement | null>;
  setLayout: Dispatch<SetStateAction<Layout>>;
  setFocusedId: (id: string) => void;
  /** Animates the layout change a drop makes. */
  animate: () => void;
  closeMenu: () => void;
}

/** Drag and drop between panes. Dropping a tab on a tab bar moves it; on a pane body,
 *  it splits that pane on the nearest edge. Dropping a tab bar swaps the two groups. */
export function usePaneDrag({
  panes,
  surface,
  setLayout,
  setFocusedId,
  animate,
  closeMenu,
}: PaneDrag) {
  const dragging = useRef<Drag | null>(null);
  const [dropTarget, setDropTarget] = useState<DropTarget | null>(null);

  const paneOf = (tabId: string) =>
    panes.find(({ node }) => node.tabs.some((item) => item.id === tabId));
  /** Dropping a pane's only tab on its own body would leave an empty pane behind. */
  const ownOnlyTab = (tabId: string, paneId: string) => {
    const source = paneOf(tabId);
    return source?.node.id === paneId && source.node.tabs.length === 1;
  };
  const edgeAt = (event: DragEvent, paneId: string): SplitEdge => {
    const region = panes.find(({ node }) => node.id === paneId)!;
    const rect = surface.current!.getBoundingClientRect();
    const x = (((event.clientX - rect.left) / rect.width) * 100 - region.x) / region.width;
    const y = (((event.clientY - rect.top) / rect.height) * 100 - region.y) / region.height;
    return nearestEdge(x, y);
  };

  function startDrag(event: DragEvent, drag: Drag) {
    event.stopPropagation();
    closeMenu();
    dragging.current = drag;
    event.dataTransfer.effectAllowed = "move";
    event.dataTransfer.setData("text/plain", drag.id);
  }
  function endDrag() {
    dragging.current = null;
    setDropTarget(null);
  }
  /** `body` is true over a pane's widget area, where a tab drop splits the pane. */
  function dragOver(event: DragEvent, paneId: string, body = false) {
    const drag = dragging.current;
    if (!drag) return;
    event.preventDefault();
    event.stopPropagation();
    if (body && drag.kind === "tab" && ownOnlyTab(drag.id, paneId)) {
      event.dataTransfer.dropEffect = "none";
      setDropTarget(null);
      return;
    }
    event.dataTransfer.dropEffect = "move";
    const edge = body && drag.kind === "tab" ? edgeAt(event, paneId) : null;
    setDropTarget((previous) =>
      previous?.paneId === paneId && previous.edge === edge ? previous : { paneId, edge },
    );
  }
  /** `beforeId` places a tab dropped on a tab bar before that tab. */
  function drop(event: DragEvent, paneId: string, beforeId?: string, body = false) {
    const drag = dragging.current;
    if (!drag) return;
    event.preventDefault();
    event.stopPropagation();
    const edge = body && drag.kind === "tab" ? edgeAt(event, paneId) : null;
    if (edge && ownOnlyTab(drag.id, paneId)) {
      endDrag();
      return;
    }
    const newPaneId = crypto.randomUUID();
    animate();
    setLayout((previous) => {
      if (drag.kind === "pane") return movePane(previous, drag.id, paneId);
      if (edge) return splitTab(previous, drag.id, paneId, edge, newPaneId);
      return moveTab(previous, drag.id, paneId, beforeId);
    });
    setFocusedId(drag.kind === "pane" ? drag.id : edge ? newPaneId : paneId);
    endDrag();
  }
  return {
    dropTarget,
    clearDropTarget: () => setDropTarget(null),
    startDrag,
    endDrag,
    dragOver,
    drop,
  };
}

export type PaneDragHandlers = ReturnType<typeof usePaneDrag>;

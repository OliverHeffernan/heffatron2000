import {
  useLayoutEffect,
  useRef,
  useState,
  type Dispatch,
  type DragEvent,
  type PointerEvent,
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

/** A tab dragged onto another tab bar or a pane edge, with the browser's drag and drop. */
type Drag = { kind: "tab" | "pane"; id: string };
export type DropTarget = { paneId: string; edge: SplitEdge | null };

interface PaneDrag {
  panes: PaneRegion[];
  surface: RefObject<HTMLDivElement | null>;
  setLayout: Dispatch<SetStateAction<Layout>>;
  setFocusedId: (id: string) => void;
  /** Animates the layout change a drop makes. */
  animate: () => void;
}

/** A whole tab group being moved with the pointer, from empty space in its tab bar. */
interface GroupDrag {
  paneId: string;
  pointer: number;
  x: number;
  y: number;
  /** Past the few pixels that tell a drag from a click. */
  started: boolean;
  target: string | null;
}

const reducedMotion = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Drag and drop between panes. Dropping a tab on a tab bar moves it; on a pane body,
 *  it splits that pane on the nearest edge. A tab group dragged by its tab bar lifts the
 *  whole pane, follows the pointer, and swaps places with the pane it is dropped on. */
export function usePaneDrag({
  panes,
  surface,
  setLayout,
  setFocusedId,
  animate,
}: PaneDrag) {
  const dragging = useRef<Drag | null>(null);
  const [dropTarget, setDropTarget] = useState<DropTarget | null>(null);
  const group = useRef<GroupDrag | null>(null);
  /** Where a dropped group was on screen, to glide it into its new place. */
  const landing = useRef<Map<HTMLElement, DOMRect> | null>(null);

  /** A pane's frame and all its tabs' widgets, which move together. */
  const groupElements = (paneId: string) => [
    ...(surface.current?.querySelectorAll<HTMLElement>(`[data-pane-id="${CSS.escape(paneId)}"]`) ??
      []),
  ];
  /** The pane under a point on screen, other than `except`. */
  function paneAt(clientX: number, clientY: number, except: string) {
    const rect = surface.current?.getBoundingClientRect();
    if (!rect) return null;
    const x = ((clientX - rect.left) / rect.width) * 100;
    const y = ((clientY - rect.top) / rect.height) * 100;
    const region = panes.find(
      ({ node, ...box }) =>
        node.id !== except &&
        x >= box.x &&
        x <= box.x + box.width &&
        y >= box.y &&
        y <= box.y + box.height,
    );
    return region?.node.id ?? null;
  }
  /** Lets a group's elements settle back to their places, then drops the inline styles. */
  function settle(elements: HTMLElement[]) {
    for (const element of elements) {
      element.classList.remove("pane-group-dragging");
      const clear = () => {
        element.style.transition = "";
        element.style.transform = "";
      };
      if (reducedMotion()) {
        clear();
        continue;
      }
      element.style.transition = "transform 220ms cubic-bezier(0.2, 0.8, 0.2, 1)";
      element.style.transform = "";
      element.addEventListener("transitionend", clear, { once: true });
      window.setTimeout(clear, 300);
    }
  }
  function groupDown(event: PointerEvent<HTMLElement>, paneId: string) {
    if (event.button !== 0) return;
    // Controls keep their clicks, and the space under the window buttons moves the window.
    if ((event.target as Element).closest("button, select, label, input, [data-tauri-drag-region]"))
      return;
    group.current = {
      paneId,
      pointer: event.pointerId,
      x: event.clientX,
      y: event.clientY,
      started: false,
      target: null,
    };
    event.currentTarget.setPointerCapture(event.pointerId);
  }
  function groupMove(event: PointerEvent<HTMLElement>) {
    const drag = group.current;
    if (!drag || drag.pointer !== event.pointerId) return;
    const dx = event.clientX - drag.x;
    const dy = event.clientY - drag.y;
    if (!drag.started) {
      if (Math.hypot(dx, dy) < 4) return;
      drag.started = true;
      setFocusedId(drag.paneId);
    }
    // Moved directly, not through React, so the pane keeps up with the pointer.
    for (const element of groupElements(drag.paneId)) {
      element.classList.add("pane-group-dragging");
      element.style.transition = "none";
      element.style.transform = `translate(${dx}px, ${dy}px) scale(0.985)`;
    }
    const target = paneAt(event.clientX, event.clientY, drag.paneId);
    if (target !== drag.target) {
      drag.target = target;
      setDropTarget(target ? { paneId: target, edge: null } : null);
    }
  }
  function groupUp(event: PointerEvent<HTMLElement>, cancelled = false) {
    const drag = group.current;
    if (!drag || drag.pointer !== event.pointerId) return;
    group.current = null;
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
    if (!drag.started) return;
    setDropTarget(null);
    const elements = groupElements(drag.paneId);
    const target = cancelled ? null : drag.target;
    if (!target) {
      settle(elements);
      return;
    }
    landing.current = new Map(
      elements.map((element) => [element, element.getBoundingClientRect()] as const),
    );
    animate();
    setLayout((previous) => movePane(previous, drag.paneId, target));
  }
  useLayoutEffect(() => {
    // After a group drop: start each element where it was let go, then glide it home.
    const before = landing.current;
    if (!before) return;
    landing.current = null;
    for (const [element, rect] of before) {
      if (!element.isConnected) continue;
      element.style.transition = "none";
      element.style.transform = "";
      const after = element.getBoundingClientRect();
      element.style.transform = `translate(${rect.left - after.left}px, ${rect.top - after.top}px) scale(0.985)`;
      void element.offsetWidth;
    }
    settle([...before.keys()].filter((element) => element.isConnected));
  }, [panes]);
  useLayoutEffect(() => {
    // Escape puts a dragged group back where it was.
    const keydown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && tab.current?.ghost) {
        event.preventDefault();
        event.stopPropagation();
        endTab();
        return;
      }
      const drag = group.current;
      if (event.key !== "Escape" || !drag?.started) return;
      event.preventDefault();
      event.stopPropagation();
      group.current = null;
      setDropTarget(null);
      settle(groupElements(drag.paneId));
    };
    document.addEventListener("keydown", keydown, true);
    return () => document.removeEventListener("keydown", keydown, true);
  }, []);

  const paneOf = (tabId: string) =>
    panes.find(({ node }) => node.tabs.some((item) => item.id === tabId));
  /** Dropping a pane's only tab on its own body would leave an empty pane behind. */
  const ownOnlyTab = (tabId: string, paneId: string) => {
    const source = paneOf(tabId);
    return source?.node.id === paneId && source.node.tabs.length === 1;
  };
  const edgeAt = (event: { clientX: number; clientY: number }, paneId: string): SplitEdge => {
    const region = panes.find(({ node }) => node.id === paneId)!;
    const rect = surface.current!.getBoundingClientRect();
    const x = (((event.clientX - rect.left) / rect.width) * 100 - region.x) / region.width;
    const y = (((event.clientY - rect.top) / rect.height) * 100 - region.y) / region.height;
    return nearestEdge(x, y);
  };

  /** Where a tab dragged to a point would land: before a tab in a tab bar (or at its end),
   *  or on an edge of a pane's body, splitting it. Null where it cannot go. */
  function tabTargetAt(x: number, y: number, tabId: string) {
    const element = document.elementFromPoint(x, y);
    const host = element?.closest<HTMLElement>("[data-pane-id]");
    const paneId = host?.dataset.paneId;
    if (!element || !host || !paneId || !surface.current?.contains(host)) return null;
    const pane = panes.find(({ node }) => node.id === paneId)?.node;
    if (!pane) return null;
    if (element.closest(".pane-toolbar")) {
      const over = element.closest<HTMLElement>('[role="tab"]');
      const overId = over?.id.replace(/^tab-/, "");
      let beforeId: string | undefined;
      if (over && overId) {
        const rect = over.getBoundingClientRect();
        const index = pane.tabs.findIndex((item) => item.id === overId);
        beforeId = x > rect.left + rect.width / 2 ? pane.tabs[index + 1]?.id : overId;
      }
      return { paneId, edge: null, beforeId };
    }
    if (ownOnlyTab(tabId, paneId)) return null;
    return { paneId, edge: edgeAt({ clientX: x, clientY: y }, paneId), beforeId: undefined };
  }

  /** A tab dragged with the pointer. WebKit's own drag and drop draws only part of a tab and
   *  reports the pointer too rarely for a copy to follow it, so tabs are dragged by hand. */
  const tab = useRef<{
    id: string;
    pointer: number;
    x: number;
    y: number;
    source: HTMLElement;
    ghost: HTMLElement | null;
    grab: { x: number; y: number };
    target: ReturnType<typeof tabTargetAt>;
  } | null>(null);
  function endTab() {
    const drag = tab.current;
    tab.current = null;
    if (!drag) return;
    drag.ghost?.remove();
    drag.source.classList.remove("pane-tab-dragging");
    setDropTarget(null);
  }
  function tabDown(event: PointerEvent<HTMLElement>, tabId: string) {
    if (event.button !== 0) return;
    const rect = event.currentTarget.getBoundingClientRect();
    tab.current = {
      id: tabId,
      pointer: event.pointerId,
      x: event.clientX,
      y: event.clientY,
      source: event.currentTarget,
      ghost: null,
      grab: { x: event.clientX - rect.left, y: event.clientY - rect.top },
      target: null,
    };
    event.currentTarget.setPointerCapture(event.pointerId);
  }
  function tabMove(event: PointerEvent<HTMLElement>) {
    const drag = tab.current;
    if (!drag || drag.pointer !== event.pointerId) return;
    if (!drag.ghost) {
      if (Math.hypot(event.clientX - drag.x, event.clientY - drag.y) < 4) return;
      drag.ghost = ghostOf(drag.source);
      drag.source.classList.add("pane-tab-dragging");
    }
    // The wrapper moves, not the copy: a tab bar clips whatever leaves its own box.
    drag.ghost.style.transform = `translate(${event.clientX - drag.grab.x}px, ${event.clientY - drag.grab.y}px)`;
    const target = tabTargetAt(event.clientX, event.clientY, drag.id);
    drag.target = target;
    const next = target ? { paneId: target.paneId, edge: target.edge } : null;
    setDropTarget((previous) =>
      previous?.paneId === next?.paneId && previous?.edge === next?.edge ? previous : next,
    );
  }
  function tabUp(event: PointerEvent<HTMLElement>, cancelled = false) {
    const drag = tab.current;
    if (!drag || drag.pointer !== event.pointerId) return;
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
    const target = drag.ghost && !cancelled ? drag.target : null;
    endTab();
    if (!target) return;
    const newPaneId = crypto.randomUUID();
    animate();
    setLayout((previous) =>
      target.edge
        ? splitTab(previous, drag.id, target.paneId, target.edge, newPaneId)
        : moveTab(previous, drag.id, target.paneId, target.beforeId),
    );
    setFocusedId(target.edge ? newPaneId : target.paneId);
  }

  function startDrag(event: DragEvent, drag: Drag) {
    event.stopPropagation();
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
    groupDown,
    groupMove,
    groupUp,
    clearDropTarget: () => setDropTarget(null),
    tabDown,
    tabMove,
    tabUp,
    startDrag,
    endDrag,
    dragOver,
    drop,
  };
}

export type PaneDragHandlers = ReturnType<typeof usePaneDrag>;

/** A copy of a dragged tab, drawn as the open tab's pill, that follows the pointer. It sits
 *  inside a tab bar of its own so the tab bar's styles apply to it. */
function ghostOf(source: HTMLElement) {
  const rect = source.getBoundingClientRect();
  const layout = document.createElement("div");
  layout.className = "tabbed-pane-layout tab-drag-ghost";
  const bar = document.createElement("div");
  bar.className = "pane-tabs pane-tabs-tray";
  const copy = source.cloneNode(true) as HTMLElement;
  copy.removeAttribute("id");
  copy.setAttribute("aria-selected", "true");
  copy.setAttribute("aria-hidden", "true");
  copy.className = "";
  copy.style.width = `${rect.width}px`;
  bar.append(copy);
  layout.append(bar);
  document.body.append(layout);
  return layout;
}

import { useEffect, useRef, useState, type ReactNode } from "react";
import { usePaneDrag } from "../../hooks/usePaneDrag";
import { usePaneKeys, type FocusTarget } from "../../hooks/usePaneKeys";
import { useSavedLayout } from "../../hooks/useSavedLayout";
import { useTabShortcuts } from "../../hooks/useTabShortcuts";
import type { FileReference } from "../../lib/fileReferences";
import {
  changeWidget,
  closePane,
  closeWidget,
  isFileReference,
  layoutRegions,
  openEditorTab,
  openEmptyTab,
  replacePane,
  splitPreview,
  tab,
  type LayoutNode,
  type PaneRegion,
  type Widget,
  type WidgetTab,
} from "../../lib/layout";
import { navigationMode, type ShortcutMap } from "../../lib/shortcuts";
import { EmptyWorkspace } from "./EmptyWorkspace";
import { PaneDivider } from "./PaneDivider";
import { PaneFrame } from "./PaneFrame";
import { position } from "./position";
import { TabMenu, type MenuPosition } from "./TabMenu";
import { WidgetHost } from "./WidgetHost";
import "./PaneLayout.css";

type OpenFile = (reference: FileReference) => void;

interface PaneLayoutProps {
  taskId: string;
  active?: boolean;
  mode?: string;
  setMode?: (mode: string) => void;
  shortcuts?: ShortcutMap;
  /** A file to open in the focused pane; each new nonce opens it once. */
  openRequest?: { file: FileReference; nonce: number };
  /** Renders a widget. `change` swaps the tab's widget; `openFile` opens Neovim beside it. */
  render: (
    widget: Widget,
    change: (widget: Widget) => void,
    id: string,
    file: FileReference | undefined,
    openFile: OpenFile,
  ) => ReactNode;
}

/** A thread's split panes of widget tabs, with keyboard modes, drag and drop and resizing. */
export function PaneLayout(props: PaneLayoutProps) {
  const { taskId, render, active = true, mode = "threads", setMode = () => {}, shortcuts } = props;
  const { openRequest } = props;
  const surface = useRef<HTMLDivElement>(null);
  const restoreFocus = useRef<FocusTarget | null>(null);
  const opened = useRef(0);
  const [layout, setLayout] = useSavedLayout(taskId);
  const [menu, setMenu] = useState<MenuPosition | null>(null);
  const [animating, setAnimating] = useState(false);
  const regions = layoutRegions(layout);
  const panes = regions.filter((region): region is PaneRegion => "tabs" in region.node);
  const [focusedId, setFocusedId] = useState(panes[0]?.node.id);
  const focused = panes.some(({ node }) => node.id === focusedId) ? focusedId : panes[0]?.node.id;
  const enabled = () =>
    active &&
    !surface.current?.closest("[hidden], [inert]") &&
    !document.querySelector('dialog[open], [role="dialog"][aria-modal="true"]');

  const closeMenu = () => setMenu(null);
  const update = (id: string, action: (node: LayoutNode) => LayoutNode | null) =>
    setLayout((previous) => replacePane(previous, id, action));
  const select = (paneId: string, tabId: string) =>
    update(paneId, (node) => ("tabs" in node ? { ...node, activeTab: tabId } : node));
  const change = (id: string, widget: Widget) =>
    setLayout((previous) => changeWidget(previous, id, widget));
  function openFile(id: string, reference: FileReference) {
    if (!enabled() || !isFileReference(reference)) return;
    restoreFocus.current = { sourceTabId: id };
    setLayout((previous) => openEditorTab(previous, id, reference));
  }
  function addEmpty(paneId?: string) {
    restoreFocus.current = { paneId };
    setMenu(null);
    setLayout((previous) => openEmptyTab(previous, paneId));
  }
  function openMenu(paneId: string, tabId: string, x: number, y: number) {
    if (!enabled()) return;
    setFocusedId(paneId);
    setMenu({
      paneId,
      tabId,
      x: Math.max(4, Math.min(x, window.innerWidth - 164)),
      y: Math.max(4, Math.min(y, window.innerHeight - 48)),
    });
  }
  function dismissMenu() {
    if (menu) restoreFocus.current = { tabId: menu.tabId, paneId: menu.paneId };
    setMenu(null);
  }
  function addWidget(widget: Widget) {
    const item = tab(widget);
    const pane = { id: crypto.randomUUID(), tabs: [item], activeTab: item.id };
    restoreFocus.current = { tabId: item.id, paneId: pane.id };
    setFocusedId(pane.id);
    setLayout(pane);
  }

  const drag = usePaneDrag({
    panes,
    surface,
    setLayout,
    setFocusedId,
    animate: () => setAnimating(true),
    closeMenu,
  });
  usePaneKeys({
    active,
    shortcuts,
    mode,
    menuOpen: !!menu,
    panes,
    focused,
    enabled,
    setFocusedId,
    setLayout,
    restoreFocus,
  });
  useTabShortcuts({
    active,
    focused,
    panes,
    menuOpen: !!menu,
    surface,
    enabled,
    addEmpty,
    closeMenu,
    setLayout,
    restoreFocus,
  });
  useEffect(() => {
    if (!openRequest || openRequest.nonce === opened.current) return;
    if (!isFileReference(openRequest.file)) return;
    opened.current = openRequest.nonce;
    const pane = panes.find(({ node }) => node.id === focused) ?? panes[0];
    const source = pane?.node.activeTab;
    if (!source) {
      const editor: WidgetTab = { ...tab("terminal"), file: { ...openRequest.file } };
      setLayout({ id: crypto.randomUUID(), tabs: [editor], activeTab: editor.id });
      return;
    }
    restoreFocus.current = { sourceTabId: source };
    setLayout((previous) => openEditorTab(previous, source, openRequest.file));
  }, [openRequest]);
  useEffect(() => {
    // Mode follows focus, so clicking into a widget or the chat box sets it too.
    if (!active) return;
    const focusin = (event: FocusEvent) => {
      const next = event.target instanceof Element ? navigationMode(event.target) : null;
      if (next && next !== mode) setMode(next);
    };
    document.addEventListener("focusin", focusin);
    return () => document.removeEventListener("focusin", focusin);
  }, [active, mode, setMode]);
  useEffect(() => {
    if (!animating) return;
    const timeout = window.setTimeout(() => setAnimating(false), 200);
    return () => window.clearTimeout(timeout);
  }, [animating, layout]);
  useEffect(() => {
    // After the layout changes, focus the tab or pane the change asked for.
    const pending = restoreFocus.current;
    if (!pending) return;
    restoreFocus.current = null;
    if (!enabled()) return;
    const byId = (id?: string) => panes.find(({ node }) => node.id === id)?.node;
    const pane = pending.sourceTabId
      ? panes.find(({ node }) => node.tabs.some((item) => item.id === pending.sourceTabId))?.node
      : (byId(pending.paneId) ?? byId(focused) ?? panes[0]?.node);
    if (pending.sourceTabId && !pane) return;
    if (pane) setFocusedId(pane.id);
    const target =
      (pending.tabId && document.getElementById(`tab-${pending.tabId}`)) ||
      (pane?.activeTab && document.getElementById(`tab-${pane.activeTab}`)) ||
      surface.current?.querySelector<HTMLElement>('[aria-label="New tab"]');
    if (target) target.focus();
  }, [layout, menu]);
  useEffect(() => {
    if (!active) setMenu(null);
  }, [active]);

  // Frames and ALL widget hosts are flat siblings. A widget's parent and key never change,
  // even across pane moves/reordering; portals into changing containers would remount it.
  // Sort the hosts by stable ID so even their DOM order is independent of the split tree.
  const hosts = panes
    .flatMap((region) => region.node.tabs.map((item) => ({ region, item })))
    .sort((a, b) => a.item.id.localeCompare(b.item.id));
  const { dropTarget } = drag;
  const targetRegion = dropTarget?.edge
    ? panes.find(({ node }) => node.id === dropTarget.paneId)
    : undefined;
  const preview =
    targetRegion && dropTarget?.edge ? splitPreview(targetRegion, dropTarget.edge) : null;
  const animation = animating ? " pane-layout-animating" : "";

  return (
    <div
      className={`pane-layout tabbed-pane-layout${animation}`}
      data-navigation-mode={active ? mode : undefined}
    >
      <div
        className="pane-surface"
        ref={surface}
        onDragLeave={(event) => {
          if (!event.currentTarget.contains(event.relatedTarget as Node | null)) {
            drag.clearDropTarget();
          }
        }}
      >
        {!layout && <EmptyWorkspace addTab={() => addEmpty()} addWidget={addWidget} />}
        {regions.map((region) => {
          const { node } = region;
          if (!("tabs" in node)) {
            const resize = (ratio: number) => {
              const clamped = Math.max(0.1, Math.min(0.9, ratio));
              update(node.id, (current) =>
                "tabs" in current ? current : { ...current, ratio: clamped },
              );
            };
            return (
              <PaneDivider
                key={node.id}
                split={node}
                region={region}
                surface={surface}
                enabled={enabled}
                resize={resize}
              />
            );
          }
          return (
            <PaneFrame
              key={node.id}
              region={region as PaneRegion}
              focused={focused === node.id}
              dropTarget={dropTarget?.paneId === node.id && !dropTarget.edge}
              menuTabId={menu?.tabId}
              enabled={enabled}
              focus={() => setFocusedId(node.id)}
              select={(tabId) => select(node.id, tabId)}
              openMenu={(tabId, x, y) => openMenu(node.id, tabId, x, y)}
              addTab={() => addEmpty(node.id)}
              close={() => {
                restoreFocus.current = {};
                setLayout((previous) => closePane(previous, node.id));
              }}
              drag={drag}
            />
          );
        })}
        {hosts.map(({ region, item }) => (
          <WidgetHost
            key={`widget-${item.id}`}
            region={region}
            item={item}
            drag={drag}
            focus={() => setFocusedId(region.node.id)}
            choose={(widget) => {
              restoreFocus.current = { tabId: item.id, paneId: region.node.id };
              change(item.id, widget);
            }}
          >
            {item.widget !== "empty" &&
              render(
                item.widget,
                (widget) => change(item.id, widget),
                item.id,
                item.file,
                (reference) => openFile(item.id, reference),
              )}
          </WidgetHost>
        ))}
        {preview && (
          <div className="pane-drop-preview" style={position(preview)} role="status">
            Split {dropTarget!.edge}
          </div>
        )}
        {menu && active && (
          <TabMenu
            menu={menu}
            taskId={taskId}
            enabled={enabled}
            dismiss={dismissMenu}
            hide={closeMenu}
            closeTab={() => {
              restoreFocus.current = { paneId: menu.paneId };
              setLayout((previous) => closeWidget(previous, menu.paneId, menu.tabId));
              setMenu(null);
            }}
          />
        )}
      </div>
    </div>
  );
}

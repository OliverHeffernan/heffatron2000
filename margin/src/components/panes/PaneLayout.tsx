import { useEffect, useLayoutEffect, useRef, useState, type Dispatch, type ReactNode, type SetStateAction } from "react";
import { useCompact } from "../../hooks/useCompact";
import { useEntering } from "../../hooks/useEntering";
import { usePaneDrag } from "../../hooks/usePaneDrag";
import { usePaneKeys, type FocusTarget } from "../../hooks/usePaneKeys";
import { useTabShortcuts } from "../../hooks/useTabShortcuts";
import { showContextMenu } from "../../lib/contextMenu";
import type { FileReference } from "../../lib/fileReferences";
import { homePage } from "../../lib/browser";
import {
  addTab,
  browserTab,
  closeWidget,
  findTab,
  isFileReference,
  layoutRegions,
  openEditorTab,
  renameTab,
  replacePane,
  splitPreview,
  type Layout,
  type LayoutNode,
  type PaneRegion,
  type WidgetTab,
} from "../../lib/layout";
import { confirmClose, tabsOf, type Busy } from "../../lib/closeGuard";
import { enterWidget } from "../../lib/keymap";
import { motionMs, reducedMotion } from "../../lib/motion";
import { navigationMode } from "../../lib/shortcuts";
import { useConfig } from "../ConfigProvider";
import type { TabStatus } from "../../lib/tabStatus";
import { EmptyWorkspace } from "./EmptyWorkspace";
import { PaneDivider } from "./PaneDivider";
import { PaneFrame } from "./PaneFrame";
import { position } from "./position";
import { WidgetHost } from "./WidgetHost";
import "./PaneLayout.css";

type OpenFile = (reference: FileReference) => void;

interface PaneLayoutProps {
  workspaceId: string;
  layout: Layout;
  setLayout: Dispatch<SetStateAction<Layout>>;
  active?: boolean;
  mode?: string;
  setMode?: (mode: string) => void;
  /** A tab to focus once it is in the layout; each new nonce focuses it once. */
  focusRequest?: { tabId: string; nonce: number };
  /** A tab's name. */
  label: (item: WidgetTab) => string;
  /** What a tab shows beside its name, if anything. */
  status: (item: WidgetTab) => TabStatus | undefined;
  /** What closing these tabs would interrupt, such as a running program. */
  busy: (tabs: WidgetTab[]) => Busy[];
  /** A terminal tab that starts where tab `from` is. */
  newTerminal: (from?: string | null) => Promise<WidgetTab>;
  /** Renders a tab's widget. `openFile` opens Neovim beside it; `close` closes the tab. */
  render: (item: WidgetTab, openFile: OpenFile, close: () => void) => ReactNode;
}

/** A workspace's split panes of terminal and chat tabs, with keyboard modes, drag and drop
 *  and resizing. On a narrow screen it shows the focused pane alone, full size, with every
 *  tab in the workspace in its tab bar; the panes themselves stay as they are. */
export function PaneLayout(props: PaneLayoutProps) {
  const { workspaceId, layout, setLayout, render, label, focusRequest } = props;
  const panesMode = useConfig().config?.panesMode ?? true;
  const { newTerminal } = props;
  const { active = true, mode = "workspaces", setMode = () => {} } = props;
  const surface = useRef<HTMLDivElement>(null);
  const restoreFocus = useRef<FocusTarget | null>(null);
  const focusNonce = useRef(0);
  const [animating, setAnimating] = useState(false);
  /** The tab whose name is being edited in its tab bar. */
  const [renaming, setRenaming] = useState<string | null>(null);
  const regions = layoutRegions(layout);
  const panes = regions.filter((region): region is PaneRegion => "tabs" in region.node);
  const [focusedId, setFocusedId] = useState(panes[0]?.node.id);
  const focused = panes.some(({ node }) => node.id === focusedId) ? focusedId : panes[0]?.node.id;
  const compact = useCompact();
  const focusedRegion = panes.find(({ node }) => node.id === focused);
  /** What is drawn: every pane, or on a narrow screen the focused one over the whole
   *  surface, listing every tab. */
  const shown: typeof regions =
    compact && focusedRegion
      ? [
          {
            node: { ...focusedRegion.node, tabs: panes.flatMap(({ node }) => node.tabs) },
            x: 0,
            y: 0,
            width: 100,
            height: 100,
          },
        ]
      : regions;
  // New tabs grow into their tab bar and fade in. When a pane's open tab closes, the tab
  // that takes its place fades in rather than snapping into view.
  const tabIds = panes.flatMap(({ node }) => node.tabs.map((item) => item.id));
  const newTabs = useEntering(tabIds);
  const openBefore = useRef(new Map<string, string | null>());
  const [revealed, setRevealed] = useState<ReadonlySet<string>>(new Set());
  useLayoutEffect(() => {
    const ids = new Set(tabIds);
    const next = panes
      .filter(({ node }) => {
        const before = openBefore.current.get(node.id);
        return before && !ids.has(before) && node.activeTab && node.activeTab !== before;
      })
      .map(({ node }) => node.activeTab!);
    openBefore.current = new Map(panes.map(({ node }) => [node.id, node.activeTab]));
    if (next.length && !reducedMotion()) {
      setRevealed(new Set(next));
    }
  }, [layout]);
  useEffect(() => {
    if (!revealed.size) return;
    const timeout = window.setTimeout(() => setRevealed(new Set()), motionMs(600));
    return () => window.clearTimeout(timeout);
  }, [revealed]);
  const enabled = () =>
    active &&
    !surface.current?.closest("[hidden], [inert]") &&
    // A pane modal blocks only its own pane, which ignores keys from inside it.
    !document.querySelector('dialog[open], [role="dialog"][aria-modal="true"]:not(.pane-modal)');

  const update = (id: string, action: (node: LayoutNode) => LayoutNode | null) =>
    setLayout((previous) => replacePane(previous, id, action));
  /** Shows `tabId` in the pane that holds it, which on a narrow screen need not be the
   *  pane drawn, and focuses that pane. */
  const select = (paneId: string, tabId: string) => {
    const owner =
      panes.find(({ node }) => node.tabs.some((item) => item.id === tabId))?.node.id ?? paneId;
    setFocusedId(owner);
    update(owner, (node) => ("tabs" in node ? { ...node, activeTab: tabId } : node));
  };
  const closeTabs = (previous: Layout, tabIds: string[]) =>
    tabIds.reduce((layout, tabId) => {
      const found = findTab(layout, tabId);
      return found ? closeWidget(layout, found.pane.id, tabId) : layout;
    }, previous);
  /** Closes a tab whose program or shell ended. */
  const closeTab = (tabId: string) => setLayout((previous) => closeTabs(previous, [tabId]));
  /** Closes tabs the user asked to close, once they confirm closing any that is busy,
   *  then focuses `then`. */
  function requestClose(tabIds: string[], then: FocusTarget) {
    const reasons = props.busy(tabsOf(layout, tabIds));
    void confirmClose(tabIds.length > 1 ? "tabs" : "tab", reasons).then((ok) => {
      if (!ok) return;
      restoreFocus.current = then;
      setLayout((previous) => closeTabs(previous, tabIds));
    });
  }
  function openFile(id: string, reference: FileReference) {
    if (!enabled() || !isFileReference(reference)) return;
    restoreFocus.current = { sourceTabId: id };
    setLayout((previous) => openEditorTab(previous, id, reference));
  }
  /** A new tab is always a terminal, starting where the pane's current tab is. */
  async function addTerminal(paneId?: string) {
    const source = panes.find(({ node }) => node.id === (paneId ?? focused))?.node.activeTab;
    const item = await newTerminal(source);
    restoreFocus.current = { tabId: item.id, paneId };
    setLayout((previous) => addTab(previous, item, paneId));
  }
  function startRename(tabId: string) {
    const pane = panes.find(({ node }) => node.tabs.some((item) => item.id === tabId))?.node;
    if (pane) setFocusedId(pane.id);
    setRenaming(tabId);
  }
  /** Ends editing a tab's name; a null name keeps the old one. */
  function finishRename(tabId: string, name: string | null) {
    setRenaming((current) => (current === tabId ? null : current));
    if (name !== null) setLayout((previous) => renameTab(previous, tabId, name));
  }
  /** A tab's native right-click menu. */
  function openMenu(paneId: string, tabId: string, x: number, y: number) {
    if (!enabled()) return;
    setFocusedId(paneId);
    const pane = panes.find(({ node }) => node.id === paneId)?.node;
    if (!pane) return;
    const toRight = pane.tabs.slice(pane.tabs.findIndex((item) => item.id === tabId) + 1);
    void showContextMenu(
      [
        {
          text: "Close Tab",
          action: () => requestClose([tabId], { paneId }),
        },
        {
          text: "Rename Tab…",
          action: () => startRename(tabId),
        },
        {
          text: "New Browser Tab",
          action: () => {
            const item = browserTab(homePage);
            restoreFocus.current = { tabId: item.id, paneId };
            setLayout((previous) => addTab(previous, item, paneId));
          },
        },
        "separator",
        {
          text: "Close Tabs to the Right",
          enabled: toRight.length > 0,
          action: () =>
            requestClose(
              toRight.map((item) => item.id),
              { tabId, paneId },
            ),
        },
      ],
      x,
      y,
    );
  }

  const drag = usePaneDrag({
    panes,
    surface,
    setLayout,
    setFocusedId,
    animate: () => setAnimating(true),
  });
  usePaneKeys({
    active,
    panesMode,
    panes,
    focused,
    enabled,
    setFocusedId,
    setLayout,
    restoreFocus,
    newTerminal,
    rename: startRename,
    requestClose,
  });
  useTabShortcuts({
    active,
    focused,
    panes,
    enabled,
    addTerminal,
    setLayout,
    restoreFocus,
    requestClose,
  });
  useEffect(() => {
    if (!focusRequest || focusRequest.nonce === focusNonce.current) return;
    focusNonce.current = focusRequest.nonce;
    restoreFocus.current = { tabId: focusRequest.tabId, sourceTabId: focusRequest.tabId };
    const pane = panes.find(({ node }) => node.tabs.some((item) => item.id === focusRequest.tabId));
    if (pane) setFocusedId(pane.node.id);
  }, [focusRequest, layout]);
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
    const timeout = window.setTimeout(() => setAnimating(false), motionMs(280));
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
    if (pending.enter && enterWidget(pending.tabId ?? pane?.activeTab)) return;
    const target =
      (pending.tabId && document.getElementById(`tab-${pending.tabId}`)) ||
      (pane?.activeTab && document.getElementById(`tab-${pane.activeTab}`));
    if (target) target.focus();
  }, [layout]);

  // Frames and ALL widget hosts are flat siblings. A widget's parent and key never change,
  // even across pane moves/reordering; portals into changing containers would remount it.
  // Sort the hosts by stable ID so even their DOM order is independent of the split tree.
  const hosts = shown
    .filter((region): region is PaneRegion => "tabs" in region.node)
    .flatMap((region) => region.node.tabs.map((item) => ({ region, item })))
    .sort((a, b) => a.item.id.localeCompare(b.item.id));
  const { dropTarget } = drag;
  const targetRegion = dropTarget?.edge
    ? panes.find(({ node }) => node.id === dropTarget.paneId)
    : undefined;
  const preview =
    targetRegion && dropTarget?.edge ? splitPreview(targetRegion, dropTarget.edge) : null;
  // When a pane closes, the panes left glide into its space.
  const paneCount = useRef(panes.length);
  const shrunk = panes.length < paneCount.current;
  useEffect(() => {
    if (panes.length < paneCount.current) setAnimating(true);
    paneCount.current = panes.length;
  }, [panes.length]);
  const animation = animating || shrunk ? " pane-layout-animating" : "";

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
        {!layout && <EmptyWorkspace addTab={() => void addTerminal()} />}
        {shown.map((region) => {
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
              enabled={enabled}
              focus={() => setFocusedId(node.id)}
              select={(tabId) => select(node.id, tabId)}
              openMenu={(tabId, x, y) => openMenu(node.id, tabId, x, y)}
              label={label}
              renaming={renaming}
              finishRename={finishRename}
              status={props.status}
              entering={newTabs}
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
            entering={newTabs.has(item.id) || revealed.has(item.id)}
            focus={() => setFocusedId(region.node.id)}
          >
            {render(
              item,
              (reference) => openFile(item.id, reference),
              () => closeTab(item.id),
            )}
          </WidgetHost>
        ))}
        {preview && (
          <div className="pane-drop-preview" style={position(preview)} role="status">
            Split {dropTarget!.edge}
          </div>
        )}
      </div>
    </div>
  );
}

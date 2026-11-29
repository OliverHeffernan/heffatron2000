import { useEffect, useRef, useState, type CSSProperties, type DragEvent, type ReactNode } from "react";
import { Braces, File, FileCode2, FileImage, FileJson2, FileText, FolderTree, GitCompareArrows, MessageSquare, PanelTopClose, Plus, ShieldCheck, Terminal, type LucideIcon } from "lucide-react";
import type { FileReference } from "../lib/fileReferences";
import { matchesShortcut, navigationMode } from "../lib/shortcuts";
import "./PaneLayout.css";

export type Widget = "conversation" | "brief" | "evidence" | "diff" | "terminal" | "explorer";
export type WidgetTab = { id: string; widget: Widget | "empty"; file?: FileReference };
export type Pane = { id: string; tabs: WidgetTab[]; activeTab: string | null };
type LayoutNode = Pane | {
  id: string; axis: "horizontal" | "vertical"; ratio: number; first: LayoutNode; second: LayoutNode;
};
export type Layout = LayoutNode | null;
const widgets: [Widget, string][] = [["conversation", "Chat"], ["brief", "Change brief"], ["evidence", "Evidence"], ["diff", "Full diff"], ["terminal", "Terminal"], ["explorer", "File explorer"]];
const widgetIcons: Record<Widget, LucideIcon> = { conversation: MessageSquare, brief: FileText, evidence: ShieldCheck, diff: GitCompareArrows, terminal: Terminal, explorer: FolderTree };
const widgetKeys: Record<Widget, string> = { conversation: "c", brief: "b", evidence: "e", diff: "d", terminal: "t", explorer: "f" };
const label = (item: WidgetTab) => item.widget === "empty" ? "New tab" : item.widget === "terminal" && item.file ? item.file.path.split(/[\\/]/).at(-1)! : widgets.find(([key]) => key === item.widget)![1];
function tabIcon(item: WidgetTab): LucideIcon {
  if (item.widget === "empty") return Plus;
  if (item.widget !== "terminal" || !item.file) return widgetIcons[item.widget];
  const extension = item.file.path.split(/[\\/]/).at(-1)!.split(".").at(-1)!.toLowerCase();
  if (["png", "jpg", "jpeg", "gif", "webp", "svg", "ico", "avif"].includes(extension)) return FileImage;
  if (["json", "jsonc", "jsonl"].includes(extension)) return FileJson2;
  if (["yaml", "yml", "toml", "xml", "ini", "env"].includes(extension)) return Braces;
  if (["md", "mdx", "txt", "rst", "log"].includes(extension)) return FileText;
  if (["ts", "tsx", "js", "jsx", "mjs", "cjs", "py", "rs", "go", "java", "c", "h", "cpp", "cs", "rb", "php", "sh", "css", "scss", "html", "svelte", "vue", "sql", "swift", "kt"].includes(extension)) return FileCode2;
  return File;
}
const isWidget = (value: unknown): value is WidgetTab["widget"] | "file" => value === "empty" || value === "file" || widgets.some(([key]) => key === value);
const tab = (widget: WidgetTab["widget"]): WidgetTab => ({ id: crypto.randomUUID(), widget });
const leaf = (): Pane => {
  const initial = tab("conversation");
  return { id: crypto.randomUUID(), tabs: [initial], activeTab: initial.id };
};
function isFileReference(value: unknown): value is FileReference {
  if (!value || typeof value !== "object") return false;
  const file = value as Record<string, unknown>;
  if (typeof file.path !== "string" || !file.path.trim() || /[\u0000-\u001f\u007f]/.test(file.path)) return false;
  if (file.line !== undefined && (typeof file.line !== "number" || !Number.isSafeInteger(file.line) || file.line < 1)) return false;
  return file.endLine === undefined || (typeof file.endLine === "number" && Number.isSafeInteger(file.endLine) && typeof file.line === "number" && file.endLine >= file.line);
}

// Undefined is corrupt; null is an intentionally empty workspace. Prune old empty
// leaves only after validating them, so malformed siblings cannot silently disappear.
function readLayout(value: unknown): Layout | undefined {
  const paneIds = new Set<string>();
  const tabIds = new Set<string>();
  function read(value: unknown, depth: number): Layout | undefined {
    if (value === null) return null;
    if (!value || typeof value !== "object" || depth > 12) return undefined;
    const node = value as Record<string, unknown>;
    if (typeof node.id !== "string" || !node.id || paneIds.has(node.id)) return undefined;
    paneIds.add(node.id);
    if ("widget" in node) {
      if (!isWidget(node.widget) || tabIds.has(node.id) || (node.file !== undefined && !isFileReference(node.file)) || (node.widget === "file" && !isFileReference(node.file))) return undefined;
      tabIds.add(node.id);
      return { id: node.id, tabs: [{ id: node.id, widget: node.widget === "file" ? "terminal" : node.widget, ...((node.widget === "file" || node.widget === "terminal") && node.file ? { file: node.file as FileReference } : {}) }], activeTab: node.id };
    }
    if (Array.isArray(node.tabs)) {
      const tabs: WidgetTab[] = [];
      for (const item of node.tabs) {
        if (!item || typeof item.id !== "string" || !item.id || !isWidget(item.widget) || tabIds.has(item.id) || (item.file !== undefined && !isFileReference(item.file)) || (item.widget === "file" && !isFileReference(item.file))) return undefined;
        tabIds.add(item.id);
        tabs.push({ id: item.id, widget: item.widget === "file" ? "terminal" : item.widget, ...((item.widget === "file" || item.widget === "terminal") && item.file ? { file: item.file } : {}) });
      }
      if (tabs.length ? !tabs.some(item => item.id === node.activeTab) : node.activeTab !== null) return undefined;
      return tabs.length ? { id: node.id, tabs, activeTab: node.activeTab as string } : null;
    }
    if ((node.axis !== "horizontal" && node.axis !== "vertical") || typeof node.ratio !== "number" || !Number.isFinite(node.ratio) || node.ratio < .1 || node.ratio > .9) return undefined;
    const first = read(node.first, depth + 1);
    const second = read(node.second, depth + 1);
    if (first === undefined || second === undefined) return undefined;
    return first && second ? { id: node.id, axis: node.axis, ratio: node.ratio, first, second } : first ?? second;
  }
  return read(value, 0);
}
export function migrateLayout(value: unknown): Layout {
  return readLayout(value) ?? null;
}
export function validLayout(value: unknown): value is Layout {
  // Legacy layouts are accepted by migrateLayout, not claimed to be the new type.
  function current(node: unknown): boolean {
    if (node === null) return true;
    if (!node || typeof node !== "object") return false;
    if ("tabs" in node) return Array.isArray(node.tabs) && node.tabs.length > 0 && node.tabs.every(item => item.widget !== "file");
    if (!("first" in node) || !node.first || !("second" in node) || !node.second) return false;
    return "first" in node && "second" in node && current(node.first) && current(node.second);
  }
  return readLayout(value) !== undefined && current(value);
}
function join(node: Exclude<LayoutNode, Pane>, first: Layout, second: Layout): Layout {
  return first && second ? { ...node, first, second } : first ?? second;
}
export function replacePane(root: Layout, id: string, replace: (node: LayoutNode) => Layout): Layout {
  if (!root) return null;
  if (root.id === id) return replace(root);
  return "tabs" in root ? root : join(root, replacePane(root.first, id, replace), replacePane(root.second, id, replace));
}
export function closePane(root: Layout, id: string): Layout {
  return replacePane(root, id, () => null);
}
export function closeWidget(root: Layout, paneId: string, tabId: string): Layout {
  return replacePane(root, paneId, pane => {
    if (!("tabs" in pane)) return pane;
    const index = pane.tabs.findIndex(item => item.id === tabId);
    if (index < 0) return pane;
    const tabs = pane.tabs.filter(item => item.id !== tabId);
    if (!tabs.length) return null;
    return { ...pane, tabs, activeTab: pane.activeTab === tabId ? tabs[Math.min(index, tabs.length - 1)]?.id ?? null : pane.activeTab };
  });
}
export function openEmptyTab(root: Layout, paneId?: string): Layout {
  const item = tab("empty");
  if (!root) return { id: crypto.randomUUID(), tabs: [item], activeTab: item.id };
  const pane = layoutRegions(root).find(({ node }) => node.id === paneId && "tabs" in node)?.node ?? layoutRegions(root).find(({ node }) => "tabs" in node)?.node;
  return pane ? replacePane(root, pane.id, current => "tabs" in current ? { ...current, tabs: [...current.tabs, item], activeTab: item.id } : current) : root;
}
// Unmodified chooser keys belong only to the focused empty tab/chooser, never to
// an editor, another widget, or a popup layered over this workspace.
export function emptyTabWidget(event: Pick<KeyboardEvent, "key" | "altKey" | "shiftKey" | "metaKey" | "ctrlKey" | "repeat" | "isComposing" | "defaultPrevented">, target: Element | null): Widget | undefined {
  if (event.defaultPrevented || event.repeat || event.isComposing || event.altKey || event.shiftKey || event.metaKey || event.ctrlKey || !target?.closest("[data-empty-tab]") || target.closest('input, textarea, select, [contenteditable]:not([contenteditable="false"]), [role="textbox"], [role="menu"], [role="listbox"], [hidden], [inert]')) return;
  return widgets.find(([widget]) => widgetKeys[widget] === event.key.toLowerCase())?.[0];
}
export function changeWidget(root: Layout, tabId: string, widget: Widget): Layout {
  const pane = layoutRegions(root).find(({ node }) => "tabs" in node && node.tabs.some(item => item.id === tabId))?.node;
  return pane ? replacePane(root, pane.id, current => "tabs" in current ? {
    ...current,
    tabs: current.tabs.map(item => item.id !== tabId || widget === item.widget ? item : { id: item.id, widget }),
  } : current) : root;
}
export function openEditorTab(root: Layout, sourceTabId: string, reference: FileReference): Layout {
  if (!isFileReference(reference)) return root;
  // Resolve ownership from the current tree, not the pane where a host was
  // created: stable chat/explorer hosts can move between panes.
  const pane = layoutRegions(root).find(({ node }) => "tabs" in node && node.tabs.some(item => item.id === sourceTabId))?.node;
  if (!pane || !("tabs" in pane)) return root;
  // Never restart an existing shell/editor: it may contain unsaved work.
  const opened: WidgetTab = { ...tab("terminal"), file: { ...reference } };
  return replacePane(root, pane.id, () => ({
    ...pane,
    tabs: [...pane.tabs, opened],
    activeTab: opened.id,
  }));
}
export function moveTab(root: Layout, tabId: string, targetId: string, beforeId?: string): Layout {
  const panes = layoutRegions(root).map(region => region.node).filter((node): node is Pane => "tabs" in node);
  const source = panes.find(pane => pane.tabs.some(item => item.id === tabId));
  const target = panes.find(pane => pane.id === targetId);
  const moving = source?.tabs.find(item => item.id === tabId);
  if (!source || !target || !moving || beforeId === tabId) return root;
  // Reordering a singleton within its own pane must not remove its destination.
  const removed = source === target ? replacePane(root, source.id, () => ({ ...source, tabs: source.tabs.filter(item => item.id !== tabId) })) : closeWidget(root, source.id, tabId);
  return replacePane(removed, targetId, node => {
    if (!("tabs" in node)) return node;
    const tabs = [...node.tabs];
    const index = beforeId ? tabs.findIndex(item => item.id === beforeId) : -1;
    tabs.splice(index < 0 ? tabs.length : index, 0, moving);
    return { ...node, tabs, activeTab: moving.id };
  });
}
export type SplitEdge = "left" | "right" | "top" | "bottom";
export function splitTab(root: Layout, tabId: string, targetId: string, edge: SplitEdge, paneId: string = crypto.randomUUID()): Layout {
  const panes = layoutRegions(root).map(region => region.node).filter((node): node is Pane => "tabs" in node);
  const source = panes.find(pane => pane.tabs.some(item => item.id === tabId));
  const target = panes.find(pane => pane.id === targetId);
  const moving = source?.tabs.find(item => item.id === tabId);
  // Splitting the only tab away from itself would create an empty pane.
  if (!source || !target || !moving || (source === target && source.tabs.length === 1)) return root;
  const removed = closeWidget(root, source.id, tabId);
  const opened: Pane = { id: paneId, tabs: [moving], activeTab: moving.id };
  const before = edge === "left" || edge === "top";
  return replacePane(removed, targetId, current => ({
    id: crypto.randomUUID(), axis: edge === "left" || edge === "right" ? "horizontal" : "vertical", ratio: .5,
    first: before ? opened : current, second: before ? current : opened,
  }));
}
// Moving a pane swaps its complete tab group with the destination, keeping the split geometry.
export function movePane(root: Layout, sourceId: string, targetId: string): Layout {
  const nodes = layoutRegions(root).map(region => region.node);
  const source = nodes.find(node => node.id === sourceId && "tabs" in node);
  const target = nodes.find(node => node.id === targetId && "tabs" in node);
  if (!source || !target || source === target) return root;
  function swap(node: LayoutNode): LayoutNode {
    if (node === source) return target!;
    if (node === target) return source!;
    return "tabs" in node ? node : { ...node, first: swap(node.first), second: swap(node.second) };
  }
  return root ? swap(root) : null;
}
export function splitPane(root: Layout, paneId: string, edge: SplitEdge, id = crypto.randomUUID()): Layout {
  const empty = tab("empty");
  return replacePane(root, paneId, current => {
    if (!("tabs" in current)) return current;
    const added: Pane = { id, tabs: [empty], activeTab: empty.id };
    const before = edge === "left" || edge === "top";
    return { id: crypto.randomUUID(), axis: edge === "left" || edge === "right" ? "horizontal" : "vertical", ratio: .5,
      first: before ? added : current, second: before ? current : added };
  });
}

type Region = { node: LayoutNode; x: number; y: number; width: number; height: number };
export function layoutRegions(node: Layout, x = 0, y = 0, width = 100, height = 100): Region[] {
  if (!node) return [];
  const region = { node, x, y, width, height };
  if ("tabs" in node) return [region];
  return [region, ...(node.axis === "horizontal"
    ? [...layoutRegions(node.first, x, y, width * node.ratio, height), ...layoutRegions(node.second, x + width * node.ratio, y, width * (1 - node.ratio), height)]
    : [...layoutRegions(node.first, x, y, width, height * node.ratio), ...layoutRegions(node.second, x, y + height * node.ratio, width, height * (1 - node.ratio))])];
}
const position = ({ x, y, width, height }: Region, body = false): CSSProperties => ({
  left: `calc(${x}% + ${body ? 2 : 1}px)`,
  top: body ? `calc(${y}% + var(--pane-toolbar-height) + 2px)` : `calc(${y}% + 1px)`,
  width: `calc(${width}% - ${body ? 4 : 2}px)`,
  height: body ? `calc(${height}% - var(--pane-toolbar-height) - 4px)` : `calc(${height}% - 2px)`,
});
type Drag = { kind: "tab" | "pane"; id: string };

export function PaneLayout({ taskId, render, active = true, mode = "threads", setMode = () => {}, shortcuts, openRequest }: { taskId: string; active?: boolean; mode?: string; setMode?: (mode: string) => void; shortcuts?: import("../lib/shortcuts").ShortcutMap; /** A file to open in the focused pane; each new nonce opens it once. */ openRequest?: { file: FileReference; nonce: number }; render: (widget: Widget, change: (widget: Widget) => void, id: string, file: FileReference | undefined, openFile: (reference: FileReference) => void) => ReactNode }) {
  const surface = useRef<HTMLDivElement>(null);
  const dragging = useRef<Drag | null>(null);
  const menuElement = useRef<HTMLDivElement>(null);
  const restoreFocus = useRef<{ tabId?: string; paneId?: string; sourceTabId?: string } | null>(null);
  const [menu, setMenu] = useState<{ paneId: string; tabId: string; x: number; y: number } | null>(null);
  const [dropTarget, setDropTarget] = useState<{ paneId: string; edge: SplitEdge | null } | null>(null);
  const [animating, setAnimating] = useState(false);
  const [layout, setLayout] = useState<Layout>(() => {
    try {
      const raw = localStorage.getItem(`margin.layout.${taskId}`);
      const saved = raw === null ? undefined : readLayout(JSON.parse(raw));
      if (saved !== undefined) return saved;
    } catch { /* Corrupt or unavailable storage starts a fresh layout. */ }
    return leaf();
  });
  const regions = layoutRegions(layout);
  const panes = regions.filter((region): region is Region & { node: Pane } => "tabs" in region.node);
  const [focusedId, setFocusedId] = useState(panes[0]?.node.id);
  const focused = panes.some(({ node }) => node.id === focusedId) ? focusedId : panes[0]?.node.id;
  const opened = useRef(0);
  useEffect(() => {
    if (!openRequest || openRequest.nonce === opened.current || !isFileReference(openRequest.file)) return;
    opened.current = openRequest.nonce;
    const source = panes.find(({ node }) => node.id === focused)?.node.activeTab ?? panes[0]?.node.activeTab;
    if (!source) {
      const editor: WidgetTab = { ...tab("terminal"), file: { ...openRequest.file } };
      setLayout({ id: crypto.randomUUID(), tabs: [editor], activeTab: editor.id });
      return;
    }
    restoreFocus.current = { sourceTabId: source };
    setLayout(previous => openEditorTab(previous, source, openRequest.file));
  }, [openRequest]);
  useEffect(() => {
    if (!active || !shortcuts) return;
    const keydown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing || !shortcutsEnabled() || menu) return;
      const target = event.target instanceof Element ? event.target : null;
      if (target?.closest('[role="menu"], [role="listbox"], [role="combobox"]')) return;
      const match = (name: import("../lib/shortcuts").ShortcutName) => matchesShortcut(event, shortcuts[name]);
      // Enter on a button, link or field keeps its own meaning; tabs and the log descend.
      const control = !!target?.closest('button:not([role="tab"]), a, summary, input, select, textarea');
      const focusActiveTab = () => {
        const pane = panes.find(item => item.node.id === focused)?.node;
        if (pane?.activeTab) document.getElementById(`tab-${pane.activeTab}`)?.focus();
      };
      const focusThread = () => document.querySelector<HTMLElement>('.sidebar [aria-current="page"]')?.focus();
      if (mode === "panes") {
        const directions = [
          ["pane_left", "move_pane_left", "split_left", "left"], ["pane_down", "move_pane_down", "split_down", "bottom"],
          ["pane_up", "move_pane_up", "split_up", "top"], ["pane_right", "move_pane_right", "split_right", "right"],
        ] as const;
        const direction = directions.find(([focus, move, split]) => match(focus) || match(move) || match(split));
        if (direction && focused) {
          event.preventDefault(); event.stopPropagation();
          const [focus, move, split, edge] = direction;
          if (match(split)) {
            const newPaneId = crypto.randomUUID();
            restoreFocus.current = { paneId: newPaneId };
            setFocusedId(newPaneId);
            setLayout(previous => splitPane(previous, focused, edge, newPaneId));
          }
          else if (match(move)) {
            const region = panes.find(item => item.node.id === focused)!;
            const cx = region.x + region.width / 2, cy = region.y + region.height / 2;
            const candidates = panes.filter(item => item.node.id !== focused && (edge === "left" ? item.x + item.width / 2 < cx : edge === "right" ? item.x + item.width / 2 > cx : edge === "top" ? item.y + item.height / 2 < cy : item.y + item.height / 2 > cy));
            const targetPane = candidates.sort((a,b) => Math.hypot(a.x+a.width/2-cx,a.y+a.height/2-cy)-Math.hypot(b.x+b.width/2-cx,b.y+b.height/2-cy))[0]?.node;
            const selected = panes.find(item => item.node.id === focused)?.node;
            if (selected?.activeTab && selected.tabs.length > 1) {
              // A tab with siblings splits off in that direction, like dropping it on that edge.
              const newPaneId = crypto.randomUUID();
              restoreFocus.current = { paneId: newPaneId, tabId: selected.activeTab };
              setFocusedId(newPaneId);
              setLayout(previous => splitTab(previous, selected.activeTab!, selected.id, edge, newPaneId));
            } else if (targetPane && selected?.activeTab) {
              restoreFocus.current = { paneId: targetPane.id, tabId: selected.activeTab };
              setFocusedId(targetPane.id);
              setLayout(previous => moveTab(previous, selected.activeTab!, targetPane.id));
            }
          } else {
            const region = panes.find(item => item.node.id === focused)!;
            const cx = region.x + region.width / 2, cy = region.y + region.height / 2;
            const candidates = panes.filter(item => item.node.id !== focused && (edge === "left" ? item.x + item.width / 2 < cx : edge === "right" ? item.x + item.width / 2 > cx : edge === "top" ? item.y + item.height / 2 < cy : item.y + item.height / 2 > cy));
            const next = candidates.sort((a,b) => Math.hypot(a.x+a.width/2-cx,a.y+a.height/2-cy)-Math.hypot(b.x+b.width/2-cx,b.y+b.height/2-cy))[0]?.node;
            if (next) { setFocusedId(next.id); document.getElementById(`tab-${next.activeTab}`)?.focus(); }
          }
        } else if (match("previous_tab") || match("next_tab")) {
          const pane = panes.find(item => item.node.id === focused)?.node;
          if (pane) {
            event.preventDefault(); event.stopPropagation();
            const current = pane.tabs.findIndex(item => item.id === pane.activeTab);
            const delta = match("previous_tab") ? -1 : 1;
            const next = pane.tabs[(current + delta + pane.tabs.length) % pane.tabs.length];
            if (next) { setLayout(previous => replacePane(previous, pane.id, node => "tabs" in node ? { ...node, activeTab: next.id } : node)); document.getElementById(`tab-${next.id}`)?.focus(); }
          }
        } else if (match("enter") && !control) {
          // Down: into the focused pane's active widget.
          const pane = panes.find(item => item.node.id === focused)?.node;
          const host = pane?.activeTab ? document.getElementById(`widget-${pane.activeTab}`) : null;
          if (host) {
            event.preventDefault(); event.stopPropagation();
            (host.querySelector<HTMLElement>(".messages, .xterm textarea") ?? host).focus();
          }
        } else if (match("back")) { event.preventDefault(); event.stopPropagation(); focusThread(); }
        return;
      }
      // Escape stays with the terminal (Neovim, shells); terminal_back leaves it.
      const up = mode === "terminal" ? match("terminal_back") : match("back");
      if (mode === "prompt" && up) {
        event.preventDefault(); event.stopPropagation();
        target?.closest<HTMLElement>(".pane-widget-host")?.querySelector<HTMLElement>(".messages")?.focus();
      } else if (mode === "prompt" && match("prompt_send")) {
        const composer = target?.closest<HTMLFormElement>(".composer");
        if (composer) { event.preventDefault(); event.stopPropagation(); composer.requestSubmit(); }
      } else if (mode !== "prompt" && up) {
        event.preventDefault(); event.stopPropagation(); focusActiveTab();
      } else if (mode === "chat" && match("enter") && !control) {
        const textarea = target?.closest(".pane-widget-host")?.querySelector<HTMLElement>(".composer textarea");
        if (textarea) { event.preventDefault(); event.stopPropagation(); textarea.focus(); }
      } else if (mode === "chat" && !control && (match("chat_down") || match("chat_up"))) {
        const scroll = target?.closest(".pane-widget-host")?.querySelector<HTMLElement>(".workspace-scroll");
        if (scroll) { event.preventDefault(); event.stopPropagation(); scroll.scrollBy({ top: (match("chat_down") ? 1 : -1) * Math.max(80, scroll.clientHeight * .65), behavior: "smooth" }); }
      }
    };
    document.addEventListener("keydown", keydown, true);
    return () => document.removeEventListener("keydown", keydown, true);
  }, [active, shortcuts, mode, focused, layout, menu, panes]);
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
    try { localStorage.setItem(`margin.layout.${taskId}`, JSON.stringify(layout)); } catch { /* Session layout still works. */ }
  }, [layout, taskId]);
  useEffect(() => {
    if (!animating) return;
    const timeout = window.setTimeout(() => setAnimating(false), 200);
    return () => window.clearTimeout(timeout);
  }, [animating, layout]);
  const shortcutsEnabled = () => active && !surface.current?.closest("[hidden], [inert]") && !document.querySelector('dialog[open], [role="dialog"][aria-modal="true"]');
  useEffect(() => {
    const pending = restoreFocus.current;
    if (!pending) return;
    restoreFocus.current = null;
    if (!shortcutsEnabled()) return;
    const pane = pending.sourceTabId ? panes.find(({ node }) => node.tabs.some(item => item.id === pending.sourceTabId))?.node : panes.find(({ node }) => node.id === pending.paneId)?.node ?? panes.find(({ node }) => node.id === focused)?.node ?? panes[0]?.node;
    if (pending.sourceTabId && !pane) return;
    if (pane) setFocusedId(pane.id);
    const target = (pending.tabId && document.getElementById(`tab-${pending.tabId}`)) || (pane?.activeTab && document.getElementById(`tab-${pane.activeTab}`)) || surface.current?.querySelector<HTMLElement>('[aria-label="New tab"]');
    if (target) target.focus();
  }, [layout, menu]);
  const dismissMenu = () => {
    if (menu) restoreFocus.current = { tabId: menu.tabId, paneId: menu.paneId };
    setMenu(null);
  };
  useEffect(() => {
    if (!menu) return;
    menuElement.current?.querySelector<HTMLElement>('[role="menuitem"]')?.focus();
    const outside = (event: PointerEvent) => { if (!menuElement.current?.contains(event.target as Node)) dismissMenu(); };
    const keydown = (event: KeyboardEvent) => {
      // A dialog opened after the menu owns its own Escape/Tab handling.
      if (!shortcutsEnabled()) { setMenu(null); return; }
      if (event.key === "Escape" || event.key === "Tab") { event.preventDefault(); event.stopPropagation(); dismissMenu(); }
    };
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("keydown", keydown, true);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      document.removeEventListener("keydown", keydown, true);
    };
  }, [menu]);
  useEffect(() => { if (!active) setMenu(null); }, [active]);
  const openMenu = (paneId: string, tabId: string, x: number, y: number) => {
    if (!shortcutsEnabled()) return;
    setFocusedId(paneId);
    setMenu({ paneId, tabId, x: Math.max(4, Math.min(x, window.innerWidth - 164)), y: Math.max(4, Math.min(y, window.innerHeight - 48)) });
  };
  const addEmpty = (paneId?: string) => {
    restoreFocus.current = { paneId };
    setMenu(null);
    setLayout(previous => openEmptyTab(previous, paneId));
  };
  useEffect(() => {
    function keydown(event: KeyboardEvent) {
      const key = event.key.toLowerCase();
      if (event.defaultPrevented || event.isComposing || event.altKey || event.shiftKey || !(event.metaKey || event.ctrlKey) || !["w", "t"].includes(key) || !shortcutsEnabled()) return;
      // Own native new/close-tab commands, including in an empty layout.
      event.preventDefault();
      event.stopPropagation();
      if (event.repeat) return;
      if (key === "t") { addEmpty(focused); return; }
      restoreFocus.current = { paneId: focused };
      setMenu(null);
      setLayout(previous => {
        const node = layoutRegions(previous).find(region => region.node.id === focused)?.node;
        return node && "tabs" in node && node.activeTab ? closeWidget(previous, node.id, node.activeTab) : previous;
      });
    }
    // Capture before xterm/editors consume Ctrl+W as a text editing command.
    document.addEventListener("keydown", keydown, true);
    return () => document.removeEventListener("keydown", keydown, true);
  }, [active, focused]);
  useEffect(() => {
    function keydown(event: KeyboardEvent) {
      if (!shortcutsEnabled() || menu || document.querySelector('[role="menu"], [role="listbox"], [aria-haspopup][aria-expanded="true"]')) return;
      const target = event.target instanceof Element ? event.target : null;
      if (!target || !surface.current?.contains(target)) return;
      const widget = emptyTabWidget(event, target);
      const pane = panes.find(({ node }) => node.id === focused)?.node;
      const selected = pane?.tabs.find(item => item.id === pane.activeTab);
      if (!widget || selected?.widget !== "empty" || target.closest("[data-empty-tab]")?.getAttribute("data-empty-tab") !== selected.id) return;
      event.preventDefault();
      event.stopPropagation();
      restoreFocus.current = { tabId: selected.id, paneId: pane!.id };
      setLayout(previous => changeWidget(previous, selected.id, widget));
    }
    document.addEventListener("keydown", keydown);
    return () => document.removeEventListener("keydown", keydown);
  }, [active, focused, layout, menu]);
  const update = (id: string, action: (node: LayoutNode) => Layout) => setLayout(previous => replacePane(previous, id, action));
  const change = (id: string, widget: Widget) => setLayout(previous => changeWidget(previous, id, widget));
  const openFile = (id: string, reference: FileReference) => {
    if (!shortcutsEnabled() || !isFileReference(reference)) return;
    restoreFocus.current = { sourceTabId: id };
    setLayout(previous => openEditorTab(previous, id, reference));
  };
  const startDrag = (event: DragEvent, drag: Drag) => {
    event.stopPropagation();
    setMenu(null);
    dragging.current = drag;
    event.dataTransfer.effectAllowed = "move";
    event.dataTransfer.setData("text/plain", drag.id);
  };
  const endDrag = () => { dragging.current = null; setDropTarget(null); };
  const edgeAt = (event: DragEvent, paneId: string): SplitEdge => {
    const region = panes.find(({ node }) => node.id === paneId)!;
    const rect = surface.current!.getBoundingClientRect();
    const x = ((event.clientX - rect.left) / rect.width * 100 - region.x) / region.width;
    const y = ((event.clientY - rect.top) / rect.height * 100 - region.y) / region.height;
    // Nearest normalized edge divides the pane into four predictable drop zones.
    return x < y ? (x < 1 - y ? "left" : "bottom") : (y < 1 - x ? "top" : "right");
  };
  const dragOver = (event: DragEvent, paneId: string, body = false) => {
    if (!dragging.current) return;
    event.preventDefault();
    event.stopPropagation();
    const source = panes.find(({ node }) => node.tabs.some(item => item.id === dragging.current?.id));
    if (body && dragging.current.kind === "tab" && source?.node.id === paneId && source.node.tabs.length === 1) {
      event.dataTransfer.dropEffect = "none";
      setDropTarget(null);
      return;
    }
    event.dataTransfer.dropEffect = "move";
    const edge = body && dragging.current.kind === "tab" ? edgeAt(event, paneId) : null;
    setDropTarget(previous => previous?.paneId === paneId && previous.edge === edge ? previous : { paneId, edge });
  };
  const drop = (event: DragEvent, paneId: string, beforeId?: string, body = false) => {
    const drag = dragging.current;
    if (!drag) return;
    event.preventDefault();
    event.stopPropagation();
    const edge = body && drag.kind === "tab" ? edgeAt(event, paneId) : null;
    const source = panes.find(({ node }) => node.tabs.some(item => item.id === drag.id));
    if (edge && source?.node.id === paneId && source.node.tabs.length === 1) { endDrag(); return; }
    const newPaneId = crypto.randomUUID();
    setAnimating(true);
    setLayout(previous => drag.kind === "pane" ? movePane(previous, drag.id, paneId) : edge ? splitTab(previous, drag.id, paneId, edge, newPaneId) : moveTab(previous, drag.id, paneId, beforeId));
    setFocusedId(drag.kind === "pane" ? drag.id : edge ? newPaneId : paneId);
    endDrag();
  };
  function renderRegion(region: Region): ReactNode {
    const { node, x, y, width, height } = region;
    if (!("tabs" in node)) {
      const horizontal = node.axis === "horizontal";
      const resize = (ratio: number) => update(node.id, current => "tabs" in current ? current : { ...current, ratio: Math.max(.1, Math.min(.9, ratio)) });
      return <div key={node.id} className={`pane-divider ${horizontal ? "horizontal" : "vertical"}`} style={horizontal ? { left: `${x + width * node.ratio}%`, top: `${y}%`, height: `${height}%` } : { top: `${y + height * node.ratio}%`, left: `${x}%`, width: `${width}%` }}
        role="separator" tabIndex={0} aria-label={horizontal ? "Resize side-by-side panes" : "Resize stacked panes"} aria-orientation={horizontal ? "vertical" : "horizontal"} aria-valuemin={10} aria-valuemax={90} aria-valuenow={Math.round(node.ratio * 100)}
        onDoubleClick={() => resize(.5)}
        onKeyDown={event => {
          if (!shortcutsEnabled()) return;
          const delta = horizontal ? (event.key === "ArrowRight" ? .025 : event.key === "ArrowLeft" ? -.025 : 0) : (event.key === "ArrowDown" ? .025 : event.key === "ArrowUp" ? -.025 : 0);
          if (delta || event.key === "Home") { event.preventDefault(); resize(event.key === "Home" ? .5 : node.ratio + delta); }
        }}
        onPointerDown={event => { event.currentTarget.setPointerCapture(event.pointerId); event.currentTarget.focus(); event.preventDefault(); }}
        onPointerMove={event => {
          if (!event.currentTarget.hasPointerCapture(event.pointerId)) return;
          const rect = surface.current!.getBoundingClientRect();
          resize(horizontal ? (((event.clientX - rect.left) / rect.width * 100) - x) / width : (((event.clientY - rect.top) / rect.height * 100) - y) / height);
        }}
        onPointerUp={event => { if (event.currentTarget.hasPointerCapture(event.pointerId)) event.currentTarget.releasePointerCapture(event.pointerId); }} />;
    }
    const selected = node.tabs.find(item => item.id === node.activeTab);
    return <section className={`pane${focused === node.id ? " pane-focused" : ""}${dropTarget?.paneId === node.id && !dropTarget.edge ? " pane-drop-target" : ""}`} key={node.id} style={position(region)} aria-label={`${selected ? label(selected) : "Empty"} pane`}
      onFocusCapture={() => setFocusedId(node.id)} onPointerDownCapture={() => setFocusedId(node.id)} onDragOver={event => dragOver(event, node.id, true)} onDrop={event => drop(event, node.id, undefined, true)}>
      <header className="pane-toolbar" draggable onDragStart={event => {
        if ((event.target as Element).closest("button, select, label")) { event.preventDefault(); return; }
        startDrag(event, { kind: "pane", id: node.id });
      }} onDragEnd={endDrag} onDragOver={event => dragOver(event, node.id)} onDrop={event => drop(event, node.id)}>
        <div className="pane-tabs" role="tablist" aria-label="Pane widgets">
          {node.tabs.map((item, index) => <button key={item.id} id={`tab-${item.id}`} role="tab" aria-selected={item.id === node.activeTab} aria-controls={`widget-${item.id}`} tabIndex={item.id === node.activeTab ? 0 : -1} draggable title={item.file?.path} data-empty-tab={item.widget === "empty" ? item.id : undefined}
            aria-haspopup="menu" aria-expanded={menu?.tabId === item.id} aria-keyshortcuts="Shift+F10"
            onClick={() => update(node.id, current => "tabs" in current ? { ...current, activeTab: item.id } : current)}
            onContextMenu={event => {
              event.preventDefault();
              event.stopPropagation();
              openMenu(node.id, item.id, event.clientX, event.clientY);
            }}
            onKeyDown={event => {
              if (!shortcutsEnabled()) return;
              if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) {
                event.preventDefault();
                event.stopPropagation();
                const rect = event.currentTarget.getBoundingClientRect();
                openMenu(node.id, item.id, rect.left, rect.bottom);
                return;
              }
              const next = event.key === "ArrowRight" ? (index + 1) % node.tabs.length : event.key === "ArrowLeft" ? (index + node.tabs.length - 1) % node.tabs.length : event.key === "Home" ? 0 : event.key === "End" ? node.tabs.length - 1 : -1;
              if (next < 0) return;
              event.preventDefault();
              update(node.id, current => "tabs" in current ? { ...current, activeTab: node.tabs[next].id } : current);
              document.getElementById(`tab-${node.tabs[next].id}`)?.focus();
            }}
            onDragStart={event => startDrag(event, { kind: "tab", id: item.id })} onDragEnd={endDrag} onDragOver={event => dragOver(event, node.id)}
            onDrop={event => {
              const after = event.clientX > event.currentTarget.getBoundingClientRect().left + event.currentTarget.getBoundingClientRect().width / 2;
              drop(event, node.id, after ? node.tabs[index + 1]?.id : item.id);
            }}>{(() => { const Icon = tabIcon(item); return <Icon size={13} aria-hidden="true" />; })()}<span>{label(item)}</span></button>)}
        </div>
        <button className="icon pane-add" title="New tab (⌘T / Ctrl+T)" aria-label="New tab" aria-keyshortcuts="Meta+t Control+t" onClick={() => addEmpty(node.id)}><Plus size={13} aria-hidden="true" /></button>
        <button className="icon pane-close" title="Close pane and all its widgets" aria-label="Close pane" onClick={() => {
          restoreFocus.current = {};
          setLayout(previous => closePane(previous, node.id));
        }}><PanelTopClose size={13} /></button>
      </header>
    </section>;
  }
  // Chrome and ALL widget hosts are flat siblings. A widget's parent and key never change,
  // even across pane moves/reordering; portals into changing containers would remount it.
  // Sort the hosts by stable ID so even their DOM order is independent of the split tree.
  const hosts = panes.flatMap(region => region.node.tabs.map(item => ({ region, item }))).sort((a, b) => a.item.id.localeCompare(b.item.id));
  const targetRegion = dropTarget?.edge ? panes.find(({ node }) => node.id === dropTarget.paneId) : undefined;
  const preview = targetRegion && dropTarget?.edge ? {
    ...targetRegion,
    x: targetRegion.x + (dropTarget.edge === "right" ? targetRegion.width / 2 : 0),
    y: targetRegion.y + (dropTarget.edge === "bottom" ? targetRegion.height / 2 : 0),
    width: targetRegion.width / (dropTarget.edge === "left" || dropTarget.edge === "right" ? 2 : 1),
    height: targetRegion.height / (dropTarget.edge === "top" || dropTarget.edge === "bottom" ? 2 : 1),
  } : null;
  return <div className={`pane-layout tabbed-pane-layout${animating ? " pane-layout-animating" : ""}`} data-navigation-mode={active ? mode : undefined}>{active && <div className="navigation-mode" role="status">{mode.toUpperCase()}</div>}<div className="pane-surface" ref={surface} onDragLeave={event => {
    if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setDropTarget(null);
  }}>
    {!layout && <div className="pane-workspace-empty"><button aria-label="New tab" onClick={() => addEmpty()}>New tab <kbd>⌘T / Ctrl+T</kbd></button><label>Add widget <select aria-label="Add widget" value="" onChange={event => {
      const item = tab(event.target.value as Widget);
      const pane = { id: crypto.randomUUID(), tabs: [item], activeTab: item.id };
      restoreFocus.current = { tabId: item.id, paneId: pane.id };
      setFocusedId(pane.id);
      setLayout(pane);
    }}><option value="" disabled>Choose a widget…</option>{widgets.map(([key, name]) => <option key={key} value={key}>{name}</option>)}</select></label></div>}
    {regions.map(renderRegion)}
    {hosts.map(({ region, item }) => <div className="pane-body pane-widget-host" key={`widget-${item.id}`} id={`widget-${item.id}`} role="tabpanel" aria-labelledby={`tab-${item.id}`} hidden={region.node.activeTab !== item.id} style={position(region, true)} data-empty-tab={item.widget === "empty" ? item.id : undefined} tabIndex={-1} data-widget={item.widget}
      onFocusCapture={() => setFocusedId(region.node.id)} onPointerDownCapture={() => setFocusedId(region.node.id)} onDragOverCapture={event => dragOver(event, region.node.id, true)} onDropCapture={event => drop(event, region.node.id, undefined, true)}>
      {item.widget === "empty" ? <div className="pane-widget-chooser">
        <h2>Choose a widget</h2><p>Pick a widget or press its key.</p>
        <div className="pane-widget-options">{widgets.map(([widget, name]) => {
          const Icon = widgetIcons[widget];
          return <button key={widget} aria-keyshortcuts={widgetKeys[widget]} onClick={() => {
            restoreFocus.current = { tabId: item.id, paneId: region.node.id };
            change(item.id, widget);
          }}><Icon size={18} aria-hidden="true" /><span>{name}</span><kbd>{widgetKeys[widget].toUpperCase()}</kbd></button>;
        })}</div>
      </div> : render(item.widget, widget => change(item.id, widget), item.id, item.file, reference => openFile(item.id, reference))}
    </div>)}
    {preview && <div className="pane-drop-preview" style={position(preview)} role="status">Split {dropTarget!.edge}</div>}
    {menu && active && <div ref={menuElement} id={`tab-menu-${taskId}`} className="pane-tab-menu" role="menu" aria-label="Tab actions" style={{ left: menu.x, top: menu.y }} onContextMenu={event => event.preventDefault()}>
      <button role="menuitem" onKeyDown={event => {
        if (["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) { event.preventDefault(); event.currentTarget.focus(); }
      }} onClick={() => {
        if (!shortcutsEnabled()) return;
        restoreFocus.current = { paneId: menu.paneId };
        setLayout(previous => closeWidget(previous, menu.paneId, menu.tabId));
        setMenu(null);
      }}>Close tab</button>
    </div>}
  </div></div>;
}

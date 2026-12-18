import type { FileReference } from "./fileReferences";

/** Pane layouts: a binary tree of splits whose leaves are panes of tabs. Every tab is a
 *  terminal, a chat, a browser page or a rendered Markdown file. These functions never mutate a layout; each returns a new one. */

export type Widget = "terminal" | "chat" | "browser" | "markdown";
/** A terminal tab is a shell started in `cwd` (else its workspace's folder), or Neovim on
 *  `file` in the worktree of the chat `taskId` it was opened from. A chat tab shows
 *  thread `taskId`. */
export type WidgetTab = {
  id: string;
  widget: Widget;
  file?: FileReference;
  taskId?: string;
  cwd?: string;
  /** A browser tab's page. */
  url?: string;
  /** A markdown tab's file, by its full path. */
  path?: string;
  /** The thread whose app actions opened the tab; only that thread may close it. */
  openedBy?: string;
  /** A name the user gave the tab, shown instead of its automatic one. */
  name?: string;
};
export type Pane = { id: string; tabs: WidgetTab[]; activeTab: string | null };
export type LayoutNode =
  | Pane
  | {
      id: string;
      axis: "horizontal" | "vertical";
      ratio: number;
      first: LayoutNode;
      second: LayoutNode;
    };
export type Layout = LayoutNode | null;
export const terminalTab = (cwd?: string): WidgetTab => ({
  id: crypto.randomUUID(),
  widget: "terminal",
  ...(cwd ? { cwd } : {}),
});
export const chatTab = (taskId: string): WidgetTab => ({
  id: crypto.randomUUID(),
  widget: "chat",
  taskId,
});
export const browserTab = (url: string): WidgetTab => ({
  id: crypto.randomUUID(),
  widget: "browser",
  url,
});
export const markdownTab = (path: string): WidgetTab => ({
  id: crypto.randomUUID(),
  widget: "markdown",
  path,
});
/** A pane holding one tab. */
export const leaf = (item: WidgetTab = terminalTab()): Pane => ({
  id: crypto.randomUUID(),
  tabs: [item],
  activeTab: item.id,
});
export function isFileReference(value: unknown): value is FileReference {
  if (!value || typeof value !== "object") return false;
  const file = value as Record<string, unknown>;
  if (typeof file.path !== "string" || !file.path.trim() || /[\u0000-\u001f\u007f]/.test(file.path))
    return false;
  if (
    file.line !== undefined &&
    (typeof file.line !== "number" || !Number.isSafeInteger(file.line) || file.line < 1)
  )
    return false;
  return (
    file.endLine === undefined ||
    (typeof file.endLine === "number" &&
      Number.isSafeInteger(file.endLine) &&
      typeof file.line === "number" &&
      file.endLine >= file.line)
  );
}

function readTab(value: unknown): WidgetTab | undefined {
  if (!value || typeof value !== "object") return undefined;
  const item = value as Record<string, unknown>;
  if (typeof item.id !== "string" || !item.id) return undefined;
  const tab = readWidget(item, item.id);
  if (!tab) return undefined;
  return {
    ...tab,
    ...(typeof item.openedBy === "string" && item.openedBy ? { openedBy: item.openedBy } : {}),
    ...(typeof item.name === "string" && item.name.trim() ? { name: item.name.trim() } : {}),
  };
}
function readWidget(item: Record<string, unknown>, id: string): WidgetTab | undefined {
  const taskId = typeof item.taskId === "string" && item.taskId ? item.taskId : undefined;
  if (item.widget === "chat") return taskId ? { id, widget: "chat", taskId } : undefined;
  if (item.widget === "browser") {
    return typeof item.url === "string" && /^(https?|file):\/\//.test(item.url)
      ? { id, widget: "browser", url: item.url }
      : undefined;
  }
  if (item.widget === "markdown") {
    return typeof item.path === "string" && item.path.trim() && !/[\u0000-\u001f]/.test(item.path)
      ? { id, widget: "markdown", path: item.path }
      : undefined;
  }
  if (item.widget !== "terminal") return undefined;
  // An editor needs the chat whose worktree holds its file.
  if (item.file !== undefined) {
    if (!isFileReference(item.file) || !taskId) return undefined;
    return { id, widget: "terminal", file: item.file, taskId };
  }
  const cwd = typeof item.cwd === "string" && item.cwd ? item.cwd : undefined;
  return { id, widget: "terminal", ...(cwd ? { cwd } : {}) };
}

// Undefined is corrupt; null is an intentionally empty workspace.
export function readLayout(value: unknown): Layout | undefined {
  const paneIds = new Set<string>();
  const tabIds = new Set<string>();
  function read(value: unknown, depth: number): Layout | undefined {
    if (value === null) return null;
    if (!value || typeof value !== "object" || depth > 12) return undefined;
    const node = value as Record<string, unknown>;
    if (typeof node.id !== "string" || !node.id || paneIds.has(node.id)) return undefined;
    paneIds.add(node.id);
    if (Array.isArray(node.tabs)) {
      const tabs: WidgetTab[] = [];
      for (const value of node.tabs) {
        const item = readTab(value);
        if (!item || tabIds.has(item.id)) return undefined;
        tabIds.add(item.id);
        tabs.push(item);
      }
      if (tabs.length ? !tabs.some((item) => item.id === node.activeTab) : node.activeTab !== null)
        return undefined;
      return tabs.length ? { id: node.id, tabs, activeTab: node.activeTab as string } : null;
    }
    if (
      (node.axis !== "horizontal" && node.axis !== "vertical") ||
      typeof node.ratio !== "number" ||
      !Number.isFinite(node.ratio) ||
      node.ratio < 0.1 ||
      node.ratio > 0.9
    )
      return undefined;
    const first = read(node.first, depth + 1);
    const second = read(node.second, depth + 1);
    if (first === undefined || second === undefined) return undefined;
    return first && second
      ? { id: node.id, axis: node.axis, ratio: node.ratio, first, second }
      : (first ?? second);
  }
  return read(value, 0);
}
/** Every pane in a layout. */
export const panesOf = (root: Layout): Pane[] =>
  layoutRegions(root)
    .map((region) => region.node)
    .filter((node): node is Pane => "tabs" in node);
/** The pane holding a tab, and the tab. */
export function findTab(root: Layout, tabId: string) {
  for (const pane of panesOf(root)) {
    const item = pane.tabs.find((tab) => tab.id === tabId);
    if (item) return { pane, item };
  }
  return undefined;
}
/** Puts `next` in place of tab `tabId`, keeping its place and selection. */
export function replaceTab(root: Layout, tabId: string, next: WidgetTab): Layout {
  const found = findTab(root, tabId);
  if (!found) return root;
  return replacePane(root, found.pane.id, (current) =>
    "tabs" in current
      ? {
          ...current,
          tabs: current.tabs.map((item) => (item.id === tabId ? next : item)),
          activeTab: current.activeTab === tabId ? next.id : current.activeTab,
        }
      : current,
  );
}
/** Gives tab `tabId` a name; an empty one restores its automatic name. */
export function renameTab(root: Layout, tabId: string, name: string): Layout {
  const item = findTab(root, tabId)?.item;
  if (!item) return root;
  const { name: _old, ...rest } = item;
  return replaceTab(root, tabId, name.trim() ? { ...rest, name: name.trim() } : rest);
}
/** Adds `item` to a pane (the given one, else the first) and selects it. */
/** Adds a tab to a pane, the first one by default, and shows it there unless `select` is
 *  false, as for a tab opened in the background beside one on screen. */
export function addTab(root: Layout, item: WidgetTab, paneId?: string, select = true): Layout {
  if (!root) return leaf(item);
  const panes = panesOf(root);
  const pane = panes.find((node) => node.id === paneId) ?? panes[0];
  return pane
    ? replacePane(root, pane.id, (current) =>
        "tabs" in current
          ? {
              ...current,
              tabs: [...current.tabs, item],
              activeTab: select || !current.activeTab ? item.id : current.activeTab,
            }
          : current,
      )
    : root;
}
/** Selects a tab in its pane. */
export function selectTab(root: Layout, tabId: string): Layout {
  const found = findTab(root, tabId);
  if (!found) return root;
  return replacePane(root, found.pane.id, (current) =>
    "tabs" in current ? { ...current, activeTab: tabId } : current,
  );
}
function join(node: Exclude<LayoutNode, Pane>, first: Layout, second: Layout): Layout {
  return first && second ? { ...node, first, second } : (first ?? second);
}
export function replacePane(
  root: Layout,
  id: string,
  replace: (node: LayoutNode) => Layout,
): Layout {
  if (!root) return null;
  if (root.id === id) return replace(root);
  return "tabs" in root
    ? root
    : join(root, replacePane(root.first, id, replace), replacePane(root.second, id, replace));
}
export function closePane(root: Layout, id: string): Layout {
  return replacePane(root, id, () => null);
}
export function closeWidget(root: Layout, paneId: string, tabId: string): Layout {
  return replacePane(root, paneId, (pane) => {
    if (!("tabs" in pane)) return pane;
    const index = pane.tabs.findIndex((item) => item.id === tabId);
    if (index < 0) return pane;
    const tabs = pane.tabs.filter((item) => item.id !== tabId);
    if (!tabs.length) return null;
    return {
      ...pane,
      tabs,
      activeTab:
        pane.activeTab === tabId
          ? (tabs[Math.min(index, tabs.length - 1)]?.id ?? null)
          : pane.activeTab,
    };
  });
}
export function openEditorTab(root: Layout, sourceTabId: string, reference: FileReference): Layout {
  if (!isFileReference(reference)) return root;
  // Resolve ownership from the current tree, not the pane where a host was
  // created: stable chat/explorer hosts can move between panes.
  const pane = layoutRegions(root).find(
    ({ node }) => "tabs" in node && node.tabs.some((item) => item.id === sourceTabId),
  )?.node;
  if (!pane || !("tabs" in pane)) return root;
  // Neovim runs in the worktree of the chat that referenced the file.
  const source = pane.tabs.find((item) => item.id === sourceTabId);
  if (!source?.taskId) return root;
  // Never restart an existing shell/editor: it may contain unsaved work.
  const opened: WidgetTab = { ...terminalTab(), file: { ...reference }, taskId: source.taskId };
  return replacePane(root, pane.id, () => ({
    ...pane,
    tabs: [...pane.tabs, opened],
    activeTab: opened.id,
  }));
}
export function moveTab(root: Layout, tabId: string, targetId: string, beforeId?: string): Layout {
  const panes = layoutRegions(root)
    .map((region) => region.node)
    .filter((node): node is Pane => "tabs" in node);
  const source = panes.find((pane) => pane.tabs.some((item) => item.id === tabId));
  const target = panes.find((pane) => pane.id === targetId);
  const moving = source?.tabs.find((item) => item.id === tabId);
  if (!source || !target || !moving || beforeId === tabId) return root;
  // Reordering a singleton within its own pane must not remove its destination.
  const removed =
    source === target
      ? replacePane(root, source.id, () => ({
          ...source,
          tabs: source.tabs.filter((item) => item.id !== tabId),
        }))
      : closeWidget(root, source.id, tabId);
  return replacePane(removed, targetId, (node) => {
    if (!("tabs" in node)) return node;
    const tabs = [...node.tabs];
    const index = beforeId ? tabs.findIndex((item) => item.id === beforeId) : -1;
    tabs.splice(index < 0 ? tabs.length : index, 0, moving);
    return { ...node, tabs, activeTab: moving.id };
  });
}
export type SplitEdge = "left" | "right" | "top" | "bottom";
export function splitTab(
  root: Layout,
  tabId: string,
  targetId: string,
  edge: SplitEdge,
  paneId: string = crypto.randomUUID(),
): Layout {
  const panes = layoutRegions(root)
    .map((region) => region.node)
    .filter((node): node is Pane => "tabs" in node);
  const source = panes.find((pane) => pane.tabs.some((item) => item.id === tabId));
  const target = panes.find((pane) => pane.id === targetId);
  const moving = source?.tabs.find((item) => item.id === tabId);
  // Splitting the only tab away from itself would create an empty pane.
  if (!source || !target || !moving || (source === target && source.tabs.length === 1)) return root;
  const removed = closeWidget(root, source.id, tabId);
  const opened: Pane = { id: paneId, tabs: [moving], activeTab: moving.id };
  const before = edge === "left" || edge === "top";
  return replacePane(removed, targetId, (current) => ({
    id: crypto.randomUUID(),
    axis: edge === "left" || edge === "right" ? "horizontal" : "vertical",
    ratio: 0.5,
    first: before ? opened : current,
    second: before ? current : opened,
  }));
}
// Moving a pane swaps its complete tab group with the destination, keeping the split geometry.
export function movePane(root: Layout, sourceId: string, targetId: string): Layout {
  const nodes = layoutRegions(root).map((region) => region.node);
  const source = nodes.find((node) => node.id === sourceId && "tabs" in node);
  const target = nodes.find((node) => node.id === targetId && "tabs" in node);
  if (!source || !target || source === target) return root;
  function swap(node: LayoutNode): LayoutNode {
    if (node === source) return target!;
    if (node === target) return source!;
    return "tabs" in node ? node : { ...node, first: swap(node.first), second: swap(node.second) };
  }
  return root ? swap(root) : null;
}
/** Every split shares its space equally. */
export function equalize(root: Layout): Layout {
  if (!root || "tabs" in root) return root;
  return { ...root, ratio: 0.5, first: equalize(root.first)!, second: equalize(root.second)! };
}
/** Gives a pane `ratio` of the split it is directly in. */
export function setRatio(root: Layout, paneId: string, ratio: number): Layout {
  if (!root || "tabs" in root) return root;
  if (root.first.id === paneId) return { ...root, ratio };
  if (root.second.id === paneId) return { ...root, ratio: 1 - ratio };
  return { ...root, first: setRatio(root.first, paneId, ratio)!, second: setRatio(root.second, paneId, ratio)! };
}
export function splitPane(
  root: Layout,
  paneId: string,
  edge: SplitEdge,
  id = crypto.randomUUID(),
  opened: WidgetTab = terminalTab(),
): Layout {
  return replacePane(root, paneId, (current) => {
    if (!("tabs" in current)) return current;
    const added: Pane = { id, tabs: [opened], activeTab: opened.id };
    const before = edge === "left" || edge === "top";
    return {
      id: crypto.randomUUID(),
      axis: edge === "left" || edge === "right" ? "horizontal" : "vertical",
      ratio: 0.5,
      first: before ? added : current,
      second: before ? current : added,
    };
  });
}

export type Region = { node: LayoutNode; x: number; y: number; width: number; height: number };
export function layoutRegions(node: Layout, x = 0, y = 0, width = 100, height = 100): Region[] {
  if (!node) return [];
  const region = { node, x, y, width, height };
  if ("tabs" in node) return [region];
  return [
    region,
    ...(node.axis === "horizontal"
      ? [
          ...layoutRegions(node.first, x, y, width * node.ratio, height),
          ...layoutRegions(
            node.second,
            x + width * node.ratio,
            y,
            width * (1 - node.ratio),
            height,
          ),
        ]
      : [
          ...layoutRegions(node.first, x, y, width, height * node.ratio),
          ...layoutRegions(
            node.second,
            x,
            y + height * node.ratio,
            width,
            height * (1 - node.ratio),
          ),
        ]),
  ];
}

export type PaneRegion = Region & { node: Pane };

/** The nearest pane in a direction from `from`, by the distance between their centres. */
export function nearestPane(panes: PaneRegion[], from: PaneRegion, edge: SplitEdge) {
  const centre = (region: Region) => ({
    x: region.x + region.width / 2,
    y: region.y + region.height / 2,
  });
  const origin = centre(from);
  const ahead = (region: Region) => {
    const point = centre(region);
    if (edge === "left") return point.x < origin.x;
    if (edge === "right") return point.x > origin.x;
    if (edge === "top") return point.y < origin.y;
    return point.y > origin.y;
  };
  const distance = (region: Region) => {
    const point = centre(region);
    return Math.hypot(point.x - origin.x, point.y - origin.y);
  };
  const candidates = panes.filter((item) => item.node.id !== from.node.id && ahead(item));
  return candidates.sort((a, b) => distance(a) - distance(b))[0]?.node;
}

/** The edge of a pane nearest a point, given as 0–1 across and down the pane. The
 *  diagonals divide the pane into four predictable drop zones. */
export function nearestEdge(x: number, y: number): SplitEdge {
  if (x < y) return x < 1 - y ? "left" : "bottom";
  return y < 1 - x ? "top" : "right";
}

/** The half of a region a split on `edge` would give the new pane. */
export function splitPreview(region: Region, edge: SplitEdge): Region {
  const sideways = edge === "left" || edge === "right";
  return {
    ...region,
    x: region.x + (edge === "right" ? region.width / 2 : 0),
    y: region.y + (edge === "bottom" ? region.height / 2 : 0),
    width: region.width / (sideways ? 2 : 1),
    height: region.height / (sideways ? 1 : 2),
  };
}

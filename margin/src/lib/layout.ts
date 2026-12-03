import type { FileReference } from "./fileReferences";

/** Pane layouts: a binary tree of splits whose leaves are panes of widget tabs. These
 *  functions never mutate a layout; each returns a new one. */

export type Widget = "conversation" | "evidence" | "diff" | "terminal" | "explorer";
export type WidgetTab = { id: string; widget: Widget | "empty"; file?: FileReference };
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
/** Every widget, with its tab name. */
export const widgets: [Widget, string][] = [
  ["conversation", "Chat"],
  ["evidence", "Evidence"],
  ["diff", "Full diff"],
  ["terminal", "Terminal"],
  ["explorer", "File explorer"],
];
/** The key that picks each widget in an empty tab. */
export const widgetKeys: Record<Widget, string> = {
  conversation: "c",
  evidence: "e",
  diff: "d",
  terminal: "t",
  explorer: "f",
};
/** A tab's name: the file for an editor tab, otherwise the widget. */
export const tabLabel = (item: WidgetTab) =>
  item.widget === "empty"
    ? "New tab"
    : item.widget === "terminal" && item.file
      ? item.file.path.split(/[\\/]/).at(-1)!
      : widgets.find(([key]) => key === item.widget)![1];
/** Widgets older layouts saved: "file" tabs became terminals, and the removed Change
 *  brief opens as the Full diff it explained. */
type LegacyWidget = "file" | "brief";
const isWidget = (value: unknown): value is WidgetTab["widget"] | LegacyWidget =>
  value === "empty" ||
  value === "file" ||
  value === "brief" ||
  widgets.some(([key]) => key === value);
const currentWidget = (widget: WidgetTab["widget"] | LegacyWidget): WidgetTab["widget"] =>
  widget === "file" ? "terminal" : widget === "brief" ? "diff" : widget;
export const tab = (widget: WidgetTab["widget"]): WidgetTab => ({
  id: crypto.randomUUID(),
  widget,
});
/** The layout of a new thread: one pane with a Chat tab. */
export const leaf = (): Pane => {
  const initial = tab("conversation");
  return { id: crypto.randomUUID(), tabs: [initial], activeTab: initial.id };
};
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

// Undefined is corrupt; null is an intentionally empty workspace. Prune old empty
// leaves only after validating them, so malformed siblings cannot silently disappear.
export function readLayout(value: unknown): Layout | undefined {
  const paneIds = new Set<string>();
  const tabIds = new Set<string>();
  function read(value: unknown, depth: number): Layout | undefined {
    if (value === null) return null;
    if (!value || typeof value !== "object" || depth > 12) return undefined;
    const node = value as Record<string, unknown>;
    if (typeof node.id !== "string" || !node.id || paneIds.has(node.id)) return undefined;
    paneIds.add(node.id);
    if ("widget" in node) {
      if (
        !isWidget(node.widget) ||
        tabIds.has(node.id) ||
        (node.file !== undefined && !isFileReference(node.file)) ||
        (node.widget === "file" && !isFileReference(node.file))
      )
        return undefined;
      tabIds.add(node.id);
      return {
        id: node.id,
        tabs: [
          {
            id: node.id,
            widget: currentWidget(node.widget),
            ...((node.widget === "file" || node.widget === "terminal") && node.file
              ? { file: node.file as FileReference }
              : {}),
          },
        ],
        activeTab: node.id,
      };
    }
    if (Array.isArray(node.tabs)) {
      const tabs: WidgetTab[] = [];
      for (const item of node.tabs) {
        if (
          !item ||
          typeof item.id !== "string" ||
          !item.id ||
          !isWidget(item.widget) ||
          tabIds.has(item.id) ||
          (item.file !== undefined && !isFileReference(item.file)) ||
          (item.widget === "file" && !isFileReference(item.file))
        )
          return undefined;
        tabIds.add(item.id);
        tabs.push({
          id: item.id,
          widget: currentWidget(item.widget),
          ...((item.widget === "file" || item.widget === "terminal") && item.file
            ? { file: item.file }
            : {}),
        });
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
export function openEmptyTab(root: Layout, paneId?: string): Layout {
  const item = tab("empty");
  if (!root) return { id: crypto.randomUUID(), tabs: [item], activeTab: item.id };
  const pane =
    layoutRegions(root).find(({ node }) => node.id === paneId && "tabs" in node)?.node ??
    layoutRegions(root).find(({ node }) => "tabs" in node)?.node;
  return pane
    ? replacePane(root, pane.id, (current) =>
        "tabs" in current
          ? { ...current, tabs: [...current.tabs, item], activeTab: item.id }
          : current,
      )
    : root;
}
// Unmodified chooser keys belong only to the focused empty tab/chooser, never to
// an editor, another widget, or a popup layered over this workspace.
export function emptyTabWidget(
  event: Pick<
    KeyboardEvent,
    | "key"
    | "altKey"
    | "shiftKey"
    | "metaKey"
    | "ctrlKey"
    | "repeat"
    | "isComposing"
    | "defaultPrevented"
  >,
  target: Element | null,
): Widget | undefined {
  if (
    event.defaultPrevented ||
    event.repeat ||
    event.isComposing ||
    event.altKey ||
    event.shiftKey ||
    event.metaKey ||
    event.ctrlKey ||
    !target?.closest("[data-empty-tab]") ||
    target.closest(
      'input, textarea, select, [contenteditable]:not([contenteditable="false"]), [role="textbox"], [role="menu"], [role="listbox"], [hidden], [inert]',
    )
  )
    return;
  return widgets.find(([widget]) => widgetKeys[widget] === event.key.toLowerCase())?.[0];
}
export function changeWidget(root: Layout, tabId: string, widget: Widget): Layout {
  const pane = layoutRegions(root).find(
    ({ node }) => "tabs" in node && node.tabs.some((item) => item.id === tabId),
  )?.node;
  return pane
    ? replacePane(root, pane.id, (current) =>
        "tabs" in current
          ? {
              ...current,
              tabs: current.tabs.map((item) =>
                item.id !== tabId || widget === item.widget ? item : { id: item.id, widget },
              ),
            }
          : current,
      )
    : root;
}
export function openEditorTab(root: Layout, sourceTabId: string, reference: FileReference): Layout {
  if (!isFileReference(reference)) return root;
  // Resolve ownership from the current tree, not the pane where a host was
  // created: stable chat/explorer hosts can move between panes.
  const pane = layoutRegions(root).find(
    ({ node }) => "tabs" in node && node.tabs.some((item) => item.id === sourceTabId),
  )?.node;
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
export function splitPane(
  root: Layout,
  paneId: string,
  edge: SplitEdge,
  id = crypto.randomUUID(),
): Layout {
  const empty = tab("empty");
  return replacePane(root, paneId, (current) => {
    if (!("tabs" in current)) return current;
    const added: Pane = { id, tabs: [empty], activeTab: empty.id };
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

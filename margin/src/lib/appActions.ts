import {
  addTab,
  browserTab,
  chatTab,
  closeWidget,
  findTab,
  layoutRegions,
  leaf,
  markdownTab,
  movePane,
  moveTab,
  panesOf,
  replacePane,
  selectTab,
  setRatio,
  splitPane,
  splitTab,
  terminalTab,
  type Layout,
  type Pane,
  type SplitEdge,
  type WidgetTab,
} from "./layout";
import type { Busy } from "./closeGuard";
import { HEFF_ID } from "./heff";
import type { Task } from "./types";
import { folderName, type Workspace, type Workspaces } from "./workspaces";

/** Changes to the window an agent asked for at the end of a turn, as the backend checked
 *  them (fields left out arrive as null): folders are absolute and existing, links are web addresses, a chat is a
 *  top-level thread, and typed text has no control characters. */
export type Open =
  | { terminal: { cwd?: string } }
  | { chat: string }
  | { browser: string }
  | { markdown: string }
  | { file: { path: string; line?: number } };
export type AppAction = { index: number; as?: string; focus?: boolean } & (
  | { action: "new_workspace"; folder: string; name?: string; open?: Open }
  | { action: "select_workspace"; workspace: string }
  | { action: "rename_workspace"; workspace: string; name: string }
  | { action: "close_workspace"; workspace: string }
  | { action: "open_tab"; workspace?: string; pane?: string; open: Open }
  | { action: "split"; pane?: string; tab?: string; edge: SplitEdge; open?: Open }
  | { action: "move_tab"; tab: string; pane: string; before?: string }
  | { action: "swap_panes"; pane: string; with: string }
  | { action: "focus"; tab?: string; pane?: string }
  | { action: "resize"; pane: string; ratio: number }
  | { action: "close_tab"; tab: string }
  | { action: "type"; tab: string; text: string; run?: boolean }
  | { action: "clear_heff_context" }
);
export interface AppActionBatch {
  id: string;
  taskId: string;
  actions: AppAction[];
}
export interface ActionResult {
  index: number;
  ok: boolean;
  summary: string;
  /** The terminal tab the action opened, which Heff may later type into. */
  terminal?: string;
  /** What the action made or acted on, and the thread whose chat it shows. */
  workspace?: string;
  pane?: string;
  tab?: string;
  thread?: string;
}
/** What applying a batch changes besides the workspaces. */
export interface Applied {
  state: Workspaces;
  results: ActionResult[];
  /** The tab to focus afterwards, if an action asked for focus. */
  focus: { workspaceId: string; tabId: string } | null;
  /** Text to type into terminal tabs once they are running, by result; with run, Enter
   *  is pressed after it (Heff only, in its own terminals, as the backend checked). */
  typing: { result: ActionResult; tabId: string; text: string; run: boolean }[];
  /** Heff asked to clear its context, which the user must confirm. */
  clearHeff: boolean;
  /** Panes the batch opened, changed or focused something in. */
  touched: string[];
  /** Tabs opened without focus, which must not take the keyboard when they start. */
  background: string[];
}

/** Where a reference points: a workspace, and maybe a pane and a tab in it. */
interface Place {
  workspace: string;
  pane?: string;
  tab?: string;
}

/** Applies a batch to a copy of the workspaces, in order. An action that fails is
 *  reported and skipped. `focusedPane` is the pane with keyboard focus, if any. A
 *  `trusted` batch is the user's own, from a palette command: it may close any tab or
 *  workspace, and what it opens is not marked as a thread's. Heff acts for the user, so
 *  it may close any tab or workspace too. No batch closes a tab `busy` reports, such as a
 *  terminal running a program: only the user can, after confirming. `home` is what actions that name nothing, or
 *  "here", act on, such as the tab of the terminal `ht2` ran in; null means nothing, so
 *  they must name something. Without it they act where the thread's chat is, else on the
 *  workspace on screen. Nothing changes the workspace on screen, the keyboard focus or the
 *  tab a visible pane shows unless an action asks for focus. */
export function applyAppActions(
  batch: AppActionBatch,
  start: Workspaces,
  focusedPane: string | undefined,
  {
    trusted = false,
    busy = () => [],
    home,
  }: { trusted?: boolean; busy?: (tabs: WidgetTab[] | Layout) => Busy[]; home?: string | null } = {},
): Applied {
  let { workspaces, active } = start;
  const labels = new Map<string, Place>();
  const results: ActionResult[] = [];
  const typing: Applied["typing"] = [];
  let focus: Applied["focus"] = null;
  let clearHeff = false;
  const touched = new Set<string>();
  const background: string[] = [];
  /** What the current action made or acted on, for its result. */
  let ids: Pick<ActionResult, "workspace" | "pane" | "tab" | "thread"> = {};
  /** The terminal tab the current action opened, if any. */
  let openedTerminal: string | undefined;
  /** Where the current action moved an open chat from, for its result. */
  let moved = "";
  const owner = batch.taskId;
  const closesAnything = trusted || owner === HEFF_ID;

  const space = (id: string) => workspaces.find((item) => item.id === id);
  const setLayout = (id: string, layout: Layout) => {
    workspaces = workspaces.map((item) => (item.id === id ? { ...item, layout } : item));
  };
  const paneOf = (item: Workspace, id: string) => panesOf(item.layout).find((pane) => pane.id === id);
  /** The pane on screen in a workspace: the focused one, else its first. */
  const shownPane = (item: Workspace) =>
    (focusedPane && item.id === active && paneOf(item, focusedPane)) || panesOf(item.layout)[0];
  const here = (): Place | undefined => {
    if (home) return place(home);
    if (trusted) return undefined;
    for (const item of workspaces) {
      for (const pane of panesOf(item.layout)) {
        const tab = pane.tabs.find((tab) => tab.widget === "chat" && tab.taskId === owner);
        if (tab) return { workspace: item.id, pane: pane.id, tab: tab.id };
      }
    }
  };
  function place(reference: string | null | undefined): Place {
    if (reference == null && home === null)
      throw new Error("it names no workspace, pane or tab to act on (ht2 workspace ls lists them)");
    if (reference == null) return here() ?? place("active");
    if (reference === "here") {
      const found = here();
      if (!found) throw new Error("this thread's chat is not open in any workspace");
      return found;
    }
    if (reference === "active") {
      const item = space(active);
      if (!item) throw new Error("no workspace is on screen");
      const pane = shownPane(item);
      return { workspace: item.id, pane: pane?.id, tab: pane?.activeTab ?? undefined };
    }
    if (reference.startsWith("@")) {
      const found = labels.get(reference.slice(1));
      if (!found) throw new Error(`${reference} was not made`);
      return found;
    }
    for (const item of workspaces) {
      if (item.id === reference) return { workspace: item.id };
      for (const pane of panesOf(item.layout)) {
        if (pane.id === reference)
          return { workspace: item.id, pane: pane.id, tab: pane.activeTab ?? undefined };
        if (pane.tabs.some((tab) => tab.id === reference))
          return { workspace: item.id, pane: pane.id, tab: reference };
      }
    }
    throw new Error(`there is no workspace, pane or tab ${reference}`);
  }
  function workspaceAt(reference: string | null | undefined) {
    const item = space(place(reference).workspace);
    if (!item) throw new Error(`workspace ${reference} is gone`);
    return item;
  }
  function paneAt(reference: string | null | undefined): { item: Workspace; pane: Pane } {
    const at = place(reference);
    const item = space(at.workspace);
    const pane = item && (at.pane ? paneOf(item, at.pane) : shownPane(item));
    if (!item || !pane) throw new Error(`${reference ?? "here"} has no pane`);
    return { item, pane };
  }
  function tabAt(reference: string | null | undefined) {
    const at = place(reference);
    const item = space(at.workspace);
    const id = at.tab ?? (item && shownPane(item)?.activeTab);
    const found = item && id ? findTab(item.layout, id) : undefined;
    if (!item || !found) throw new Error(`${reference ?? "here"} has no tab`);
    return { item, pane: found.pane, tab: found.item };
  }
  /** The tab an action opens. `target` is the pane it goes in, if it is known. */
  function tabFor(open: Open | null | undefined, fallback?: string, target?: string): WidgetTab {
    const opened = (tab: WidgetTab): WidgetTab => (trusted ? tab : { ...tab, openedBy: owner });
    const shell = (cwd?: string) => {
      const tab = opened(terminalTab(cwd));
      openedTerminal = tab.id;
      return tab;
    };
    if (!open) return shell(fallback);
    if ("terminal" in open) return shell(open.terminal.cwd);
    if ("browser" in open) return opened(browserTab(open.browser));
    if ("markdown" in open) return opened(markdownTab(open.markdown));
    if ("file" in open) {
      const { path, line } = open.file;
      const file = { path, ...(line ? { line } : {}) };
      // Heff opens files by their full path, from a terminal in their folder.
      const slash = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
      if (owner === HEFF_ID && /^(\/|[A-Za-z]:[\\/])/.test(path) && slash > 0) {
        return opened({ ...terminalTab(path.slice(0, slash)), file: { ...file, path: path.slice(slash + 1) } });
      }
      return opened(trusted ? { ...terminalTab(), file } : { ...terminalTab(), file, taskId: owner });
    }
    // A chat shows in one tab at a time, so opening it again moves its tab here.
    for (const item of workspaces) {
      for (const pane of panesOf(item.layout)) {
        const tab = pane.tabs.find((tab) => tab.widget === "chat" && tab.taskId === open.chat);
        if (!tab) continue;
        if (pane.id === target)
          throw new Error(`that chat is already open in tab ${tab.id} of this pane; use focus to show it`);
        const layout = closeWidget(item.layout, pane.id, tab.id);
        if (layout) setLayout(item.id, layout);
        else {
          // Its workspace had nothing else, so it goes, as with move_tab.
          const index = workspaces.indexOf(item);
          workspaces = workspaces.filter((space) => space.id !== item.id);
          if (active === item.id) active = workspaces[Math.min(index, workspaces.length - 1)]?.id ?? "";
        }
        moved = ` Moved the chat there from pane ${pane.id}.`;
        return tab;
      }
    }
    return opened(chatTab(open.chat));
  }
  const describe = (tab: WidgetTab) =>
    tab.widget === "chat"
      ? "chat"
      : tab.widget === "browser"
        ? `browser on ${tab.url}`
        : tab.widget === "markdown"
          ? `Markdown preview of ${tab.path}`
        : tab.file
          ? `Neovim on ${tab.file.path}`
          : "terminal";
  const label = (action: AppAction) => (action.as ? ` as @${action.as}` : "");
  /** Notes what an action made, for its result; a tab opened without focus stays in the
   *  background. */
  const made = (workspace: string, pane: string | undefined, tab: WidgetTab | undefined, focused = true) => {
    ids = {
      workspace,
      ...(pane ? { pane } : {}),
      ...(tab ? { tab: tab.id } : {}),
      ...(tab?.widget === "chat" && tab.taskId ? { thread: tab.taskId } : {}),
    };
    if (tab && !focused) background.push(tab.id);
  };
  const focusOn = (workspaceId: string, tabId: string) => {
    active = workspaceId;
    focus = { workspaceId, tabId };
  };
  /** A tab may be closed only by the thread that opened it, and never that thread's chat. */
  function closable(tab: WidgetTab) {
    if (!closesAnything) {
      if (tab.widget === "chat" && tab.taskId === owner) throw new Error("a thread cannot close its own chat");
      if (tab.openedBy !== owner) throw new Error("only tabs this thread's app actions opened can be closed");
    }
    notBusy([tab]);
  }
  /** Busy tabs close only when the user closes them and confirms. */
  function notBusy(tabs: WidgetTab[] | Layout) {
    const reasons = busy(tabs).map((reason) => reason.text);
    if (reasons.length)
      throw new Error(`${reasons.join("; ")}, so only the user can close it`);
  }

  function run(action: AppAction): string {
    switch (action.action) {
      case "new_workspace": {
        const tab = tabFor(action.open, action.folder);
        const pane = leaf(tab);
        const added: Workspace = {
          id: crypto.randomUUID(),
          name: action.name ?? folderName(action.folder),
          folder: action.folder,
          layout: pane,
          ...(trusted ? {} : { openedBy: owner }),
        };
        workspaces = [...workspaces, added];
        if (action.as) labels.set(action.as, { workspace: added.id, pane: pane.id, tab: tab.id });
        if (action.focus) focusOn(added.id, tab.id);
        made(added.id, pane.id, tab, !!action.focus);
        return `Made workspace ${added.id} "${added.name}" in ${added.folder}, with ${describe(tab)} tab ${tab.id} in pane ${pane.id}${label(action)}.`;
      }
      case "select_workspace": {
        const item = workspaceAt(action.workspace);
        const tab = shownPane(item)?.activeTab;
        active = item.id;
        if (tab) focus = { workspaceId: item.id, tabId: tab };
        made(item.id, undefined, undefined);
        return `Showed workspace ${item.id} "${item.name}".`;
      }
      case "rename_workspace": {
        const item = workspaceAt(action.workspace);
        workspaces = workspaces.map((space) =>
          space.id === item.id ? { ...space, name: action.name } : space,
        );
        made(item.id, undefined, undefined);
        return `Renamed workspace ${item.id} to "${action.name}".`;
      }
      case "close_workspace": {
        const item = workspaceAt(action.workspace);
        if (!closesAnything && item.openedBy !== owner)
          throw new Error("only workspaces this thread's app actions made can be closed");
        if (here()?.workspace === item.id) throw new Error("it holds this thread's chat");
        notBusy(item.layout);
        const index = workspaces.indexOf(item);
        workspaces = workspaces.filter((space) => space.id !== item.id);
        if (active === item.id) active = workspaces[Math.min(index, workspaces.length - 1)]?.id ?? "";
        made(item.id, undefined, undefined);
        return `Closed workspace ${item.id} "${item.name}".`;
      }
      case "open_tab": {
        const { item, pane } = action.workspace
          ? (() => {
              const item = workspaceAt(action.workspace);
              return { item, pane: shownPane(item) };
            })()
          : paneAt(action.pane);
        const tab = tabFor(action.open, undefined, pane?.id);
        const target = space(item.id);
        if (!target) throw new Error("its workspace was closed to move the chat out of it");
        // A pane on screen keeps showing its tab unless the action asks for focus.
        const layout = addTab(target.layout, tab, pane?.id, !!action.focus || item.id !== active);
        setLayout(item.id, layout);
        const holder = findTab(layout, tab.id)!.pane;
        if (action.as) labels.set(action.as, { workspace: item.id, pane: holder.id, tab: tab.id });
        if (action.focus) focusOn(item.id, tab.id);
        made(item.id, holder.id, tab, !!action.focus);
        return `Opened ${describe(tab)} tab ${tab.id} in pane ${holder.id} of workspace ${item.id}${label(action)}.`;
      }
      case "split": {
        const paneId = crypto.randomUUID();
        if (action.tab && !action.open) {
          const { item, pane, tab } = tabAt(action.tab);
          if (pane.tabs.length === 1) throw new Error("the tab is alone in its pane, so there is nothing to split it from");
          setLayout(item.id, splitTab(item.layout, tab.id, pane.id, action.edge, paneId));
          if (action.as) labels.set(action.as, { workspace: item.id, pane: paneId, tab: tab.id });
          if (action.focus) focusOn(item.id, tab.id);
          made(item.id, paneId, tab);
          return `Moved tab ${tab.id} to new pane ${paneId} on the ${action.edge} of pane ${pane.id}${label(action)}.`;
        }
        const { item, pane } = action.tab
          ? tabAt(action.tab)
          : paneAt(action.pane);
        const source = findTab(item.layout, pane.activeTab ?? "")?.item;
        const fallback = source?.widget === "terminal" && !source.file ? source.cwd : undefined;
        const tab = tabFor(action.open, fallback ?? item.folder, pane.id);
        const target = space(item.id);
        if (!target) throw new Error("its workspace was closed to move the chat out of it");
        setLayout(item.id, splitPane(target.layout, pane.id, action.edge, paneId, tab));
        if (action.as) labels.set(action.as, { workspace: item.id, pane: paneId, tab: tab.id });
        if (action.focus) focusOn(item.id, tab.id);
        made(item.id, paneId, tab, !!action.focus);
        return `Split pane ${pane.id}: new pane ${paneId} on its ${action.edge} with ${describe(tab)} tab ${tab.id}${label(action)}.`;
      }
      case "move_tab": {
        const from = tabAt(action.tab);
        const to = paneAt(action.pane);
        const before = action.before ? tabAt(action.before).tab.id : undefined;
        if (from.item.id === to.item.id) {
          setLayout(from.item.id, moveTab(from.item.layout, from.tab.id, to.pane.id, before));
        } else {
          setLayout(from.item.id, closeWidget(from.item.layout, from.pane.id, from.tab.id));
          const target = space(to.item.id)!;
          setLayout(
            target.id,
            replacePane(target.layout, to.pane.id, (node) => {
              if (!("tabs" in node)) return node;
              const tabs = [...node.tabs];
              const at = before ? tabs.findIndex((tab) => tab.id === before) : -1;
              tabs.splice(at < 0 ? tabs.length : at, 0, from.tab);
              return { ...node, tabs, activeTab: from.tab.id };
            }),
          );
          // A workspace left with no tabs goes, without removing any worktree.
          if (!space(from.item.id)?.layout)
            workspaces = workspaces.filter((item) => item.id !== from.item.id);
        }
        made(to.item.id, to.pane.id, from.tab);
        return `Moved tab ${from.tab.id} to pane ${to.pane.id}.`;
      }
      case "swap_panes": {
        const first = paneAt(action.pane);
        const second = paneAt(action.with);
        if (first.item.id !== second.item.id) throw new Error("both panes must be in the same workspace");
        setLayout(first.item.id, movePane(first.item.layout, first.pane.id, second.pane.id));
        made(first.item.id, undefined, undefined);
        return `Swapped panes ${first.pane.id} and ${second.pane.id}.`;
      }
      case "focus": {
        const { item, tab } = action.tab
          ? tabAt(action.tab)
          : (() => {
              const { item, pane } = paneAt(action.pane);
              const tab = pane.tabs.find((tab) => tab.id === pane.activeTab) ?? pane.tabs[0];
              return { item, tab };
            })();
        setLayout(item.id, selectTab(item.layout, tab.id));
        focusOn(item.id, tab.id);
        made(item.id, findTab(item.layout, tab.id)?.pane.id, tab);
        return `Focused ${describe(tab)} tab ${tab.id}.`;
      }
      case "resize": {
        const { item, pane } = paneAt(action.pane);
        if (item.layout === pane) throw new Error("the pane is not split, so there is nothing to resize");
        setLayout(item.id, setRatio(item.layout, pane.id, action.ratio));
        made(item.id, pane.id, undefined);
        return `Gave pane ${pane.id} ${Math.round(action.ratio * 100)}% of its split.`;
      }
      case "close_tab": {
        const { item, pane, tab } = tabAt(action.tab);
        closable(tab);
        made(item.id, pane.id, tab);
        const layout = closeWidget(item.layout, pane.id, tab.id);
        if (!layout) {
          // Closing the last tab closes its workspace, which only its maker may do.
          if (!closesAnything && item.openedBy !== owner)
            throw new Error("it is the last tab of a workspace this thread did not make");
          workspaces = workspaces.filter((space) => space.id !== item.id);
          if (active === item.id) active = workspaces[0]?.id ?? "";
          return `Closed tab ${tab.id} and its workspace ${item.id}.`;
        }
        setLayout(item.id, layout);
        return `Closed ${describe(tab)} tab ${tab.id}.`;
      }
      case "type": {
        const { tab } = tabAt(action.tab);
        if (tab.widget !== "terminal" || tab.file) throw new Error("text can only be typed into a shell's terminal tab");
        return tab.id;
      }
      case "clear_heff_context": {
        clearHeff = true;
        return "Asked the user to confirm clearing Heff's context; it is cleared only if they confirm.";
      }
    }
  }

  for (const action of batch.actions) {
    try {
      openedTerminal = undefined;
      moved = "";
      ids = {};
      const summary = run(action);
      if (action.action === "type") {
        typing.push({
          result: { index: action.index, ok: true, summary: "", tab: summary },
          tabId: summary,
          text: action.text,
          run: !!action.run,
        });
        touch(summary);
      } else {
        results.push({
          index: action.index,
          ok: true,
          summary: summary + moved,
          ...(openedTerminal ? { terminal: openedTerminal } : {}),
          ...ids,
        });
        if (action.as) {
          const made = labels.get(action.as);
          if (made?.pane) touched.add(made.pane);
        }
        if ("tab" in action && action.tab) touch(action.tab);
        if ("pane" in action && action.pane) touch(action.pane);
      }
    } catch (failure) {
      const reason = failure instanceof Error ? failure.message : String(failure);
      results.push({ index: action.index, ok: false, summary: `${action.action}: ${reason}.` });
    }
  }
  if (focus) touch((focus as { tabId: string }).tabId);
  // Panes that are new, or whose tabs changed.
  const before = new Map(
    start.workspaces.flatMap((item) =>
      panesOf(item.layout).map((pane) => [pane.id, `${pane.activeTab} ${pane.tabs.map((tab) => tab.id)}`]),
    ),
  );
  for (const item of workspaces)
    for (const pane of panesOf(item.layout))
      if (before.get(pane.id) !== `${pane.activeTab} ${pane.tabs.map((tab) => tab.id)}`) touched.add(pane.id);
  return {
    state: { workspaces, active },
    results,
    focus,
    typing,
    clearHeff,
    touched: [...touched],
    background,
  };

  /** Notes the pane a reference ends up in, for Heff's exit animation. */
  function touch(reference: string) {
    try {
      const at = place(reference);
      if (at.pane) touched.add(at.pane);
      else if (at.tab) {
        const item = space(at.workspace);
        const found = item && findTab(item.layout, at.tab);
        if (found) touched.add(found.pane.id);
      }
    } catch {
      /* Gone again, such as a closed tab: nothing to point at. */
    }
  }
}

/** The window as agents see it: each workspace's panes, where they sit, and their tabs. */
export function layoutReport(state: Workspaces, focusedPane: string | undefined, tasks: Task[]) {
  const percent = (value: number) => Math.round(value);
  return {
    active: state.active,
    focusedPane: focusedPane ?? null,
    workspaces: state.workspaces.slice(0, 20).map((item) => ({
      id: item.id,
      name: item.name,
      folder: item.folder,
      ...(item.openedBy ? { openedBy: item.openedBy } : {}),
      panes: layoutRegions(item.layout)
        .filter((region): region is typeof region & { node: Pane } => "tabs" in region.node)
        .map(({ node, x, y, width, height }) => ({
          id: node.id,
          area: `x ${percent(x)}–${percent(x + width)}%, y ${percent(y)}–${percent(y + height)}%`,
          tabs: node.tabs.slice(0, 30).map((tab) => ({
            id: tab.id,
            kind: tab.widget === "terminal" && tab.file ? "editor" : tab.widget,
            ...(tab.id === node.activeTab ? { active: true } : {}),
            ...(tab.widget === "chat"
              ? {
                  thread: tab.taskId,
                  title: tasks.find((task) => task.id === tab.taskId)?.title,
                }
              : {}),
            ...(tab.cwd ? { cwd: tab.cwd } : {}),
            ...(tab.url ? { url: tab.url } : {}),
            ...(tab.path ? { path: tab.path } : {}),
            ...(tab.file ? { file: tab.file.path } : {}),
            ...(tab.openedBy ? { openedBy: tab.openedBy } : {}),
          })),
        })),
    })),
  };
}

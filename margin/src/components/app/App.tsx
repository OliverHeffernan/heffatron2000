import { useEffect, useRef, useState } from "react";
import { homeDir } from "@tauri-apps/api/path";
import { FolderPlus, LoaderCircle, Minus, PanelLeft } from "lucide-react";
import { useAppState } from "../../hooks/useAppState";
import { useEntering } from "../../hooks/useEntering";
import { useCliRequests } from "../../hooks/useCliRequests";
import { useWorkspaceNavigation } from "../../hooks/useWorkspaceNavigation";
import { useWorkspaces } from "../../hooks/useWorkspaces";
import { AllTasks, SelectThread } from "../../lib/allTasks";
import { api, appActionsDone, desktop, followAppActions, reportLayout } from "../../lib/api";
import {
  applyAppActions,
  layoutReport,
  type ActionResult,
  type AppActionBatch,
} from "../../lib/appActions";
import { handleLinks, loadInBackground } from "../../lib/browser";
import { busyReasons, confirmClose } from "../../lib/closeGuard";
import { HEFF_ID, heffApplied, openHeff, requestHeffClear } from "../../lib/heff";
import { resetDemo, type DemoExample } from "../../lib/demo";
import { errorText } from "../../lib/format";
import {
  addTab,
  browserTab,
  chatTab,
  findTab,
  leaf,
  panesOf,
  replaceTab,
  selectTab,
} from "../../lib/layout";
import { useKeyAction, useKeymap, usePendingChord } from "../../lib/keymap";
import { renderUi, setUiHost, useRendered } from "../../lib/luaUi";
import { listen } from "@tauri-apps/api/event";
import { screenState } from "../../lib/screenState";
import { useTabInfoVersion } from "../../lib/tabInfo";
import { useThreadInfoVersion } from "../../lib/threadInfo";
import { backgroundTabs, terminalTabs } from "../../lib/terminalTabs";
import type { CliRequest } from "../../lib/types";
import { setSystemNotifications, watchThread } from "../../lib/systemNotifications";
import { sidebarOrder, workspaceFor } from "../../lib/workspaces";
import { useConfig } from "../ConfigProvider";
import { Heff } from "../heff/Heff";
import { Notifications } from "../notifications/Notifications";
import { DemoTools } from "../sidebar/DemoTools";
import { Sidebar, type SidebarState } from "../sidebar/Sidebar";
import { UpdateNotice } from "../sidebar/UpdateNotice";
import { WorkspaceList } from "../sidebar/WorkspaceList";
import { openSubThreadEvent } from "../workspace/ChatWidget";
import { WorkspaceView } from "../workspace/WorkspaceView";
import { CommandPalette } from "../palette/CommandPalette";
import { applyLuaRun, builtinCommands, openNewChat, userCommands, type PaletteContext } from "../palette/commands";
import { paletteApi } from "../../lib/paletteApi";
import type { PaletteLevel } from "../palette/types";
import { toast } from "./Toasts";
import { CloseConfirm } from "./CloseConfirm";
import { ConfigError } from "./ConfigError";
import { ErrorBanner } from "./ErrorBanner";
import { SidebarControl } from "./SidebarButton";
import { BarSegments } from "./Segments";
import { StatusBar, TitleBand } from "./StatusBar";
import { macTitlebar, TitlebarSpacer } from "./TitlebarSpacer";

/** The pane holding keyboard focus, if any. */
const focusedPaneId = () =>
  document.activeElement?.closest<HTMLElement>("[data-pane-id]")?.dataset.paneId;
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/** Types text at a terminal tab's prompt, without pressing Enter unless `run` (Heff's own
 *  terminals only), once its shell has started and while no program runs in front of it. */
async function typeInto(tabId: string, text: string, run = false): Promise<string | null> {
  const deadline = Date.now() + 10_000;
  let since = 0;
  let busy = false;
  while (Date.now() < deadline) {
    const session = terminalTabs.sessionOf(tabId);
    if (session) {
      since ||= Date.now();
      // A moment after it opens, so a new shell has read its startup files.
      if (Date.now() - since >= 600) {
        const state = await api.terminalState(session).catch(() => null);
        busy = !!state?.busy;
        if (state && !busy) {
          await api.writeTerminal(session, run ? `${text}\r` : text);
          return null;
        }
      }
    }
    await sleep(200);
  }
  return busy
    ? "a program is running in that terminal, so nothing was typed"
    : "the terminal has not started; a workspace starts its terminals once it is shown";
}

// The key predates workspaces; keeping it keeps everyone's open or closed choice.
const sidebarKey = "margin.threads-window";

/** A tab to focus once its workspace shows it; each new nonce focuses it once. */
interface FocusRequest {
  workspaceId: string;
  tabId: string;
  nonce: number;
}

const dialogOpen = () => !!document.querySelector('dialog[open], [role="dialog"][aria-modal="true"]');

export function App() {
  const { state, setState, update, loaded, error, setError, reconnect } = useAppState();
  const { keymap, error: configError, config, dir: configDir } = useConfig();
  const rendered = useRendered();
  // A reload may change how the status bar and cards are drawn.
  const configVersion = config;
  const spaces = useWorkspaces();
  const { workspaces, active } = spaces;
  const workspace = workspaces.find((item) => item.id === active);
  const newWorkspaces = useEntering(workspaces.map((item) => item.id), loaded);
  const [navMode, setNavMode] = useState("workspaces");
  const [sidebarOpen, setSidebarOpen] = useState(() => {
    try {
      return localStorage.getItem(sidebarKey) !== "hidden";
    } catch {
      return true;
    }
  });
  const [focusRequest, setFocusRequest] = useState<FocusRequest | null>(null);
  // A sub-thread to open over its top-level thread's chat once that chat is showing.
  const [reveal, setReveal] = useState<{ root: string; id: string } | null>(null);
  const sidebarRight = config?.sidebar === "right";

  useWorkspaceNavigation({
    enabled: loaded,
    panesMode: config?.panesMode ?? true,
    // In the sidebar's order, so next and previous go down and up the list.
    ids: sidebarOrder(workspaces, state.tasks).map((item) => item.id),
    selected: active,
    select: spaces.select,
  });
  useKeyAction("new_workspace", ({ event }) => {
    if (!loaded || dialogOpen()) return false;
    if (!event.repeat) void newWorkspace();
    return true;
  });
  // Every key press goes through the keymap; chords in progress show in the status bar.
  useKeymap({
    keymap,
    timeout: config?.chordTimeout ?? null,
    fallbackMode: () => navMode,
    runFunction: (binding) => {
      if (binding.function === null) return;
      const context = paletteContext();
      void paletteApi
        .runBinding(binding.function, context.layout(), workspace?.folder)
        .then((run) => applyLuaRun(context, run))
        .catch((failure) => toast(errorText(failure), "error"));
    },
  });
  useCliRequests(loaded, handleCliRequest);
  // Scheduled jobs from heffatron.schedule.add run like a key binding's function.
  const runJob = useRef<(job: { name: string; at: string }) => void>(() => {});
  runJob.current = ({ name, at }) => {
    const context = paletteContext();
    void paletteApi
      .runJob(name, at, context.layout(), workspace?.folder)
      .then((run) => applyLuaRun(context, run))
      .catch((failure) => toast(`Scheduled job "${name}": ${errorText(failure)}`, "error"));
  };
  useEffect(() => {
    if (!desktop) return;
    const stop = listen<{ name: string; at: string }>("margin://schedule", (event) => runJob.current(event.payload));
    return () => void stop.then((unlisten) => unlisten());
  }, []);
  // The system hears when a thread that is off screen finishes or needs the user.
  const showThread = useRef(selectThread);
  showThread.current = selectThread;
  const notifySystem = config?.systemNotifications ?? true;
  useEffect(() => {
    setSystemNotifications(notifySystem, (id) =>
      id === HEFF_ID ? openHeff() : showThread.current(id),
    );
  }, [notifySystem]);
  useEffect(() => {
    if (!loaded) return;
    const byId = new Map(state.tasks.map((task) => [task.id, task]));
    for (const task of state.tasks) {
      let root = task;
      for (let hops = 0; root.parentId && byId.has(root.parentId) && hops < 50; hops++) {
        root = byId.get(root.parentId)!;
      }
      watchThread(task, root.id);
    }
  }, [loaded, state.tasks]);

  // Agents change the window with app actions at the end of their turns, and see it
  // through the layout reported here.
  const [focusedPane, setFocusedPane] = useState<string>();
  useEffect(() => {
    const changed = () => setFocusedPane(focusedPaneId());
    document.addEventListener("focusin", changed);
    return () => document.removeEventListener("focusin", changed);
  }, []);
  const titles = state.tasks.map((task) => `${task.id} ${task.title}`).join("\n");
  useEffect(() => {
    if (!loaded) return;
    const timer = window.setTimeout(() => {
      void reportLayout(layoutReport({ workspaces, active }, focusedPane, state.tasks)).catch(
        () => undefined,
      );
    }, 250);
    return () => window.clearTimeout(timer);
    // Titles, not the threads: they change with every streamed word.
  }, [loaded, workspaces, active, focusedPane, titles]);
  /** The workspaces as last changed, so batches arriving together build on each other. */
  const latest = useRef({ workspaces, active });
  latest.current = { workspaces, active };
  const applyBatch = useRef<(batch: AppActionBatch, home?: string | null) => void>(() => {});
  /** Workspaces off screen whose terminals must start, to be typed into. */
  const [awake, setAwake] = useState<ReadonlySet<string>>(new Set());
  /** Applies app actions to the workspaces now; text to type follows once terminals run.
   *  `home` is what actions that name nothing act on, as for `ht2`. */
  function applyNow(batch: AppActionBatch, trusted: boolean, home?: string | null) {
    const busy = (tabs: Parameters<typeof busyReasons>[0]) => busyReasons(tabs, state.tasks);
    const applied = applyAppActions(batch, latest.current, focusedPaneId(), { trusted, busy, home });
    latest.current = applied.state;
    spaces.replace(applied.state);
    for (const tab of applied.background) backgroundTabs.add(tab);
    const typedIn = applied.typing.flatMap(
      ({ tabId }) => applied.state.workspaces.find((item) => findTab(item.layout, tabId))?.id ?? [],
    );
    if (typedIn.length) setAwake((current) => new Set([...current, ...typedIn]));
    if (applied.focus) show(applied.focus.workspaceId, applied.focus.tabId);
    if (batch.taskId === HEFF_ID) heffApplied({ panes: applied.touched });
    if (applied.clearHeff) requestHeffClear();
    return applied;
  }
  applyBatch.current = (batch, home) => {
    // ht2 acts for the user, like the palette; agents' and Heff's batches do not.
    const applied = applyNow(batch, home !== undefined, home);
    void Promise.all(
      applied.typing.map(async ({ result, tabId, text, run }): Promise<ActionResult> => {
        const failure = await typeInto(tabId, text, run).catch((error) => errorText(error));
        return failure
          ? { ...result, ok: false, summary: `type: ${failure}.` }
          : {
              ...result,
              summary: run
                ? `Ran "${text}" in terminal tab ${tabId}.`
                : `Typed "${text}" into terminal tab ${tabId}, without pressing Enter.`,
            };
      }),
    )
      .then((typed) =>
        appActionsDone(
          batch.id,
          [...applied.results, ...typed].sort((a, b) => a.index - b.index),
        ),
      )
      .catch((failure) => setError(errorText(failure)));
  };
  useEffect(() => {
    if (!loaded) return;
    let alive = true;
    let stop: (() => void) | undefined;
    void followAppActions((batch) => applyBatch.current(batch)).then((unlisten) => {
      if (alive) stop = unlisten;
      else unlisten();
    });
    return () => {
      alive = false;
      stop?.();
    };
  }, [loaded]);

  useEffect(() => {
    try {
      localStorage.setItem(sidebarKey, sidebarOpen ? "shown" : "hidden");
    } catch {
      /* The choice still holds for this session. */
    }
  }, [sidebarOpen]);
  // A closed sidebar pops out over the panes, without resizing them, while the pointer is
  // on its button or on it, and while WORKSPACES mode was entered from the panes.
  const [hoverPeek, setHoverPeek] = useState(false);
  const [modePeek, setModePeek] = useState(false);
  const hideTimer = useRef<number | undefined>(undefined);
  const sidebarState: SidebarState = sidebarOpen
    ? "open"
    : hoverPeek || modePeek
      ? "peek"
      : "closed";
  function peek() {
    window.clearTimeout(hideTimer.current);
    if (!sidebarOpen) setHoverPeek(true);
  }
  function unpeek() {
    window.clearTimeout(hideTimer.current);
    // A moment's grace, so the pointer can cross from the button to the sidebar.
    hideTimer.current = window.setTimeout(() => setHoverPeek(false), 250);
  }
  function toggleSidebar() {
    window.clearTimeout(hideTimer.current);
    setHoverPeek(false);
    setModePeek(false);
    setSidebarOpen((open) => !open);
  }
  function hideSidebar() {
    window.clearTimeout(hideTimer.current);
    setHoverPeek(false);
    setModePeek(false);
    setSidebarOpen(false);
  }
  useEffect(() => () => window.clearTimeout(hideTimer.current), []);
  // Going back into WORKSPACES mode shows the sidebar and focuses the selected workspace.
  const [focusSidebar, setFocusSidebar] = useState(0);
  useEffect(() => {
    const show = () => {
      setModePeek(true);
      setFocusSidebar((count) => count + 1);
    };
    window.addEventListener("margin:show-workspaces", show);
    return () => window.removeEventListener("margin:show-workspaces", show);
  }, []);
  useEffect(() => {
    // After the render that pops the sidebar out, so it is no longer inert.
    if (focusSidebar) document.querySelector<HTMLElement>('.sidebar [aria-current="page"]')?.focus();
  }, [focusSidebar]);
  useEffect(() => {
    // Leaving WORKSPACES mode puts a popped-out sidebar away again.
    if (navMode !== "workspaces") setModePeek(false);
  }, [navMode]);

  useEffect(() => {
    if (!reveal) return;
    setReveal(null);
    const chat = document.querySelector(
      `.workspace-view:not([hidden]) [data-chat-task="${CSS.escape(reveal.root)}"]`,
    );
    chat?.dispatchEvent(new CustomEvent(openSubThreadEvent, { detail: reveal.id }));
  }, [reveal]);

  /** Every folder a workspace is in: its own, its terminals' current folders, and its
   *  chats' worktrees. */
  async function foldersOf(id: string) {
    const item = workspaces.find((space) => space.id === id);
    if (!item) return [];
    const tabs = panesOf(item.layout).flatMap((pane) => pane.tabs);
    const cwds = await Promise.all(
      tabs.map(async (tab) => {
        if (tab.widget === "chat") {
          return state.tasks.find((task) => task.id === tab.taskId)?.worktreePath || null;
        }
        const session = terminalTabs.sessionOf(tab.id);
        const live = session ? await api.terminalState(session).catch(() => null) : null;
        return live?.cwd ?? tab.cwd ?? null;
      }),
    );
    return [item.folder, ...cwds].filter((folder): folder is string => !!folder);
  }

  /** Closes a workspace, once the user confirms when any of its tabs is busy, then removes
   *  any Git worktree it was in that has no uncommitted changes and that no other
   *  workspace or running thread is using. */
  async function closeWorkspace(id: string) {
    const layout = workspaces.find((item) => item.id === id)?.layout ?? null;
    if (!(await confirmClose("workspace", busyReasons(layout, state.tasks)))) return;
    const [folders, keep] = await Promise.all([
      foldersOf(id),
      Promise.all(workspaces.filter((item) => item.id !== id).map((item) => foldersOf(item.id))),
    ]);
    spaces.close(id);
    if (!desktop) return;
    // Give its shells a moment to stop, so none is still in the folder.
    await new Promise((resolve) => setTimeout(resolve, 400));
    try {
      await api.removeCleanWorktrees(folders, keep.flat());
    } catch (failure) {
      setError(errorText(failure));
    }
  }

  // Closing a workspace's last tab closes the workspace.
  const emptying = useRef(new Set<string>());
  useEffect(() => {
    if (!loaded) return;
    for (const item of workspaces) {
      if (item.layout || emptying.current.has(item.id)) continue;
      emptying.current.add(item.id);
      void closeWorkspace(item.id).finally(() => emptying.current.delete(item.id));
    }
  }, [loaded, workspaces]);

  // The command palette, opened with `command_palette` from any mode.
  const [paletteOpen, setPaletteOpen] = useState(false);
  const paletteRoot = useRef<() => PaletteLevel>(() => ({ kind: "list", title: "Commands", items: [] }));
  const openPalette = useRef<() => void>(() => {});
  openPalette.current = () => {
    const context = paletteContext();
    paletteRoot.current = () => ({
      kind: "list",
      title: "Commands",
      items: builtinCommands(context),
      more: () => userCommands(context),
    });
    setPaletteOpen(true);
  };
  useKeyAction("new_chat_tab", ({ event, target }) => {
    if (!loaded || dialogOpen()) return false;
    if (!event.repeat && !target?.closest(".pane-modal")) {
      openNewChat(paletteContext()).catch((failure) => toast(errorText(failure), "error"));
    }
    return true;
  });
  useKeyAction("command_palette", ({ event }) => {
    if (!loaded) return false;
    if (event.repeat) return true;
    if (paletteOpenRef.current) setPaletteOpen(false);
    else openPalette.current();
    return true;
  });
  /** Opens the palette at one level, such as a command's picker, for heffatron.app.command. */
  const openPaletteAt = (level: PaletteLevel) => {
    paletteRoot.current = () => level;
    setPaletteOpen(true);
  };
  const paletteOpenRef = useRef(paletteOpen);
  paletteOpenRef.current = paletteOpen;

  // What init.lua sees: everything on screen, whatever has the keyboard. The status bar,
  // chat cards and workspace tooltips are drawn again whenever it changes.
  const chord = usePendingChord();
  const tabsVersion = useTabInfoVersion();
  const gitVersion = useThreadInfoVersion();
  /** The window for init.lua, with `paneId` as the focused pane of the workspace on screen. */
  const screenOf = (paneId?: string) =>
    screenState({
      mode: navMode,
      chord,
      workspaces: latest.current.workspaces,
      active: latest.current.active,
      pane:
        paneId ??
        focusedPane ??
        document.querySelector<HTMLElement>(".workspace-view:not([hidden]) .pane-focused[data-pane-id]")?.dataset
          .paneId,
      tasks: state.tasks,
      sidebar: { open: sidebarOpen, side: sidebarRight ? "right" : "left" },
    });
  const screen = loaded ? JSON.stringify(screenOf()) : "";
  useEffect(() => {
    if (!screen) return;
    const parsed = JSON.parse(screen);
    const cards = [...new Set(parsed.state.workspaces.flatMap((item: { panes: { tabs: { thread: string | null }[] }[] }) =>
      item.panes.flatMap((pane) => pane.tabs.map((tab) => tab.thread).filter(Boolean)),
    ))] as string[];
    const tooltips = parsed.state.workspaces.map((item: { id: string }) => item.id);
    renderUi({ screen: parsed, cards, tooltips });
    // The versions are folded into the screen; listed so a change redraws.
  }, [screen, tabsVersion, gitVersion, configVersion]);

  // Clicks, menus and tooltips in the status bar and cards run like a key binding's function.
  setUiHost({
    layout: () => paletteContext().layout(),
    folder: () => workspace?.folder,
    apply: (run) => applyLuaRun(paletteContext(), run),
    fail: (message) => toast(errorText(message), "error"),
  });

  /** What the palette's commands act on: the workspace on screen and its focused pane. */
  function paletteContext(): PaletteContext {
    const paneId =
      focusedPaneId() ??
      document.querySelector<HTMLElement>(".workspace-view:not([hidden]) .pane-focused[data-pane-id]")?.dataset
        .paneId;
    const all = workspace ? panesOf(workspace.layout) : [];
    const pane = all.find((item) => item.id === paneId) ?? all[0];
    const tab = pane?.tabs.find((item) => item.id === pane.activeTab);
    return {
      keymap,
      config,
      configDir,
      workspaces: sidebarOrder(workspaces, state.tasks),
      workspace,
      pane,
      tab,
      tasks: state.tasks,
      sidebarOpen,
      async folder() {
        if (tab?.widget === "chat") {
          const path = state.tasks.find((task) => task.id === tab.taskId)?.worktreePath;
          if (path) return path;
        }
        if (tab?.widget === "terminal" && !tab.file) {
          const session = terminalTabs.sessionOf(tab.id);
          const live = session ? await api.terminalState(session).catch(() => null) : null;
          if (live?.cwd ?? tab.cwd) return (live?.cwd ?? tab.cwd)!;
        }
        return workspace?.folder ?? (desktop ? await homeDir() : "~");
      },
      layout: () => screenOf(pane?.id),
      selectWorkspace: (id) => {
        spaces.select(id);
        const item = workspaces.find((space) => space.id === id);
        const shown = item && panesOf(item.layout)[0]?.activeTab;
        if (item && shown) show(item.id, shown);
      },
      createWorkspace(folder, tab) {
        const added = spaces.create(folder);
        if (tab) {
          spaces.setLayout(added.id, leaf(tab));
          show(added.id, tab.id);
        }
      },
      renameWorkspace: spaces.rename,
      closeWorkspace: (id) => void closeWorkspace(id),
      toggleSidebar,
      hideSidebar,
      newWorkspace: () => void newWorkspace(),
      selectThread,
      update,
      openLevel: openPaletteAt,
      applyActions(actions) {
        const applied = applyNow({ id: crypto.randomUUID(), taskId: "", actions }, true);
        for (const result of applied.results) if (!result.ok) toast(result.summary, "error");
        for (const { tabId, text } of applied.typing) {
          void typeInto(tabId, text).then((failure) => failure && toast(`type: ${failure}.`, "error"));
        }
      },
    };
  }

  /** A workspace with a terminal in the home folder. */
  async function newWorkspace() {
    try {
      spaces.create(desktop ? await homeDir() : "~");
    } catch (failure) {
      setError(errorText(failure));
    }
  }

  function show(workspaceId: string, tabId: string) {
    spaces.select(workspaceId);
    setFocusRequest((previous) => ({ workspaceId, tabId, nonce: (previous?.nonce ?? 0) + 1 }));
  }

  /** Shows a thread as a chat tab: in place of the app terminal `ht2` ran in; else where
   *  it is already open; else in the workspace for `folder` (made if there is none), or
   *  the workspace on screen when no folder is given. */
  function openChat(
    taskId: string,
    where: { terminal?: string | null; folder?: string; background?: boolean },
  ) {
    if (where.background) {
      // Beside what is on screen, without switching to it or taking focus.
      const open = workspaces.some((item) =>
        panesOf(item.layout).some((pane) =>
          pane.tabs.some((tab) => tab.widget === "chat" && tab.taskId === taskId),
        ),
      );
      if (open) return;
      const item = chatTab(taskId);
      backgroundTabs.add(item.id);
      const target = where.folder ? workspaceFor(workspaces, where.folder) : undefined;
      if (target) {
        spaces.setLayout(target.id, (layout) => addTab(layout, item, undefined, target.id !== active));
      } else {
        const added = spaces.create(where.folder ?? "~", !workspace);
        spaces.setLayout(added.id, leaf(item));
      }
      return;
    }
    const tabId = where.terminal ? terminalTabs.tabOf(where.terminal) : undefined;
    const holder = tabId && workspaces.find((item) => findTab(item.layout, tabId));
    if (tabId && holder) {
      const item = chatTab(taskId);
      spaces.setLayout(holder.id, (layout) => replaceTab(layout, tabId, item));
      show(holder.id, item.id);
      return;
    }
    for (const item of workspaces) {
      const open = panesOf(item.layout)
        .flatMap((pane) => pane.tabs)
        .find((tab) => tab.widget === "chat" && tab.taskId === taskId);
      if (open) {
        spaces.setLayout(item.id, (layout) => selectTab(layout, open.id));
        show(item.id, open.id);
        return;
      }
    }
    const item = chatTab(taskId);
    const target = where.folder ? workspaceFor(workspaces, where.folder) : workspace;
    if (target) {
      spaces.setLayout(target.id, (layout) => addTab(layout, item));
      show(target.id, item.id);
    } else {
      const added = spaces.create(where.folder ?? "~");
      spaces.setLayout(added.id, leaf(item));
      show(added.id, item.id);
    }
  }

  /** Shows any thread, including a sub-thread, which lives in its top-level thread's chat. */
  function selectThread(id: string) {
    const target = state.tasks.find((item) => item.id === id);
    if (!target) return;
    const seen = new Set<string>();
    let root = target;
    while (root.parentId && !seen.has(root.id)) {
      seen.add(root.id);
      const parent = state.tasks.find((item) => item.id === root.parentId);
      if (!parent) return;
      root = parent;
    }
    openChat(root.id, {});
    setReveal(target.parentId ? { root: root.id, id: target.id } : null);
  }

  /** Shows a page in a browser tab: in place of the app terminal `ht2 browse` ran in, else
   *  in the workspace for `folder` (made if there is none). `tab` is the new tab's ID, when
   *  `ht2 browser open` chose it. */
  function openBrowser(
    url: string,
    where: { terminal?: string | null; folder: string; tab?: string | null },
  ) {
    const item = where.tab ? { ...browserTab(url), id: where.tab } : browserTab(url);
    if (where.tab) {
      // `ht2 browser open` works in the background: the tab opens in its folder's
      // workspace and loads there, without switching the screen to it.
      loadInBackground(item.id);
      const target = workspaceFor(workspaces, where.folder);
      if (target) {
        spaces.setLayout(target.id, (layout) => addTab(layout, item));
      } else {
        const added = spaces.create(where.folder, !workspace);
        spaces.setLayout(added.id, leaf(item));
      }
      return;
    }
    const tabId = where.terminal ? terminalTabs.tabOf(where.terminal) : undefined;
    const holder = tabId && workspaces.find((space) => findTab(space.layout, tabId));
    if (tabId && holder) {
      spaces.setLayout(holder.id, (layout) => replaceTab(layout, tabId, item));
      show(holder.id, item.id);
      return;
    }
    const target = workspaceFor(workspaces, where.folder);
    if (target) {
      spaces.setLayout(target.id, (layout) => addTab(layout, item));
      show(target.id, item.id);
    } else {
      const added = spaces.create(where.folder);
      spaces.setLayout(added.id, leaf(item));
      show(added.id, item.id);
    }
  }
  // Links clicked in chats and terminals open as browser tabs in the workspace on screen.
  const showPage = useRef<(url: string, paneId?: string) => void>(() => {});
  showPage.current = (url, paneId) => {
    if (!workspace) return openBrowser(url, { folder: "~" });
    const item = browserTab(url);
    spaces.setLayout(workspace.id, (layout) => addTab(layout, item, paneId));
    show(workspace.id, item.id);
  };
  useEffect(() => handleLinks((url, paneId) => showPage.current(url, paneId)), []);

  function handleCliRequest(request: CliRequest) {
    if (request.command === "showBrowser") {
      openBrowser(request.url, request);
      return;
    }
    if (request.command === "loadBrowser") {
      loadInBackground(request.tab);
      return;
    }
    if (request.command === "appActions") {
      // What names nothing is the tab of the terminal ht2 ran in, else its folder's
      // workspace; never what happens to be on screen.
      const tab = request.terminal ? terminalTabs.tabOf(request.terminal) : undefined;
      const home = tab ?? workspaceFor(latest.current.workspaces, request.folder)?.id ?? null;
      applyBatch.current(request.batch, home);
      return;
    }
    // Reload first: the thread is newer than this list.
    void api
      .getState()
      .then((next) => {
        setState(next);
        openChat(request.taskId, {
          terminal: request.terminal,
          folder: request.folder,
          background: request.background,
        });
      })
      .catch((failure) => setError(errorText(failure)));
  }
  async function restore(taskId: string) {
    try {
      update(await api.setTaskArchived(taskId, false));
    } catch (failure) {
      setError(errorText(failure));
    }
  }
  function loadDemo(example: DemoExample) {
    const next = resetDemo(example);
    setState(next);
    setError(null);
    const first = next.tasks.find((task) => !task.parentId);
    if (first) openChat(first.id, {});
  }

  const titlebar = macTitlebar ? (config?.titlebar ?? "align") : "native";
  const sidebarControl = { open: sidebarOpen, toggle: toggleSidebar, peek, unpeek };
  return (
    <SidebarControl.Provider value={sidebarControl}>
    <div className="app-shell">
      {titlebar === "band" && <TitleBand />}
      <div className={`app-layout${sidebarRight ? " sidebar-right" : ""}`}>
        <nav
          className="tool-stripe"
          aria-label="Tool windows"
          data-tauri-drag-region={macTitlebar || undefined}
        >
          <TitlebarSpacer vertical />
          <button
            type="button"
            className="stripe-button"
            aria-label="Workspaces"
            aria-pressed={sidebarOpen}
            title={sidebarOpen ? "Hide workspaces" : "Show workspaces"}
            onClick={toggleSidebar}
            onMouseEnter={peek}
            onMouseLeave={unpeek}
          >
            <PanelLeft size={18} aria-hidden="true" />
          </button>
        </nav>
        <Sidebar
          right={sidebarRight}
          state={sidebarState}
          onMouseEnter={() => sidebarState === "peek" && peek()}
          onMouseLeave={() => hoverPeek && unpeek()}
        >
          <header className="tool-window-header" data-tauri-drag-region={macTitlebar || undefined}>
            <TitlebarSpacer />
            {rendered && <BarSegments segments={rendered.sidebarHeader.left} side="left" select={selectThread} />}
            <span className="tool-window-title" data-tauri-drag-region={macTitlebar || undefined} />
            {/* init.lua's heffatron.sidebar_header draws its buttons; these show until it has. */}
            {rendered ? (
              <BarSegments segments={rendered.sidebarHeader.right} side="right" select={selectThread} />
            ) : (
              <>
                <button
                  type="button"
                  className="icon"
                  aria-label="New workspace"
                  title="New workspace (Ctrl+N)"
                  disabled={!loaded}
                  onClick={() => void newWorkspace()}
                >
                  <FolderPlus size={16} aria-hidden="true" />
                </button>
                <button
                  type="button"
                  className="icon"
                  aria-label="Hide workspaces"
                  title="Hide workspaces"
                  onClick={hideSidebar}
                >
                  <Minus size={16} aria-hidden="true" />
                </button>
              </>
            )}
          </header>
          {!desktop && <DemoTools load={loadDemo} />}
          <div className="task-list">
            <WorkspaceList
              workspaces={workspaces}
              tasks={state.tasks}
              selected={active}
              select={spaces.select}
              rename={spaces.rename}
              close={(id) => void closeWorkspace(id)}
              entering={newWorkspaces}
            />
            {loaded && !workspaces.length && (
              <p className="sidebar-empty">Open a folder to start a workspace.</p>
            )}
          </div>
          <UpdateNotice />
        </Sidebar>
        <AllTasks.Provider value={state.tasks}>
          <SelectThread.Provider value={selectThread}>
            <main id="main" tabIndex={-1}>
              {configError && <ConfigError error={configError} />}
              {error && (
                <ErrorBanner error={error} reconnect={reconnect} dismiss={() => setError(null)} />
              )}
              {!loaded && (
                <div className="empty">
                  <LoaderCircle className="spin" size={22} />
                  <p>Opening your workspaces…</p>
                </div>
              )}
              {loaded &&
                workspaces.map((item) => (
                  <WorkspaceView
                    key={item.id}
                    workspace={item}
                    setLayout={(action) => spaces.setLayout(item.id, action)}
                    setFolder={(folder) => spaces.setFolder(item.id, folder)}
                    tasks={state.tasks}
                    active={item.id === active}
                    entering={newWorkspaces.has(item.id)}
                    update={update}
                    restore={(taskId) => void restore(taskId)}
                    mode={navMode}
                    setMode={setNavMode}
                    focusRequest={focusRequest?.workspaceId === item.id ? focusRequest : undefined}
                    awake={awake.has(item.id)}
                  />
                ))}
            </main>
          </SelectThread.Provider>
        </AllTasks.Provider>
      </div>
      <StatusBar mode={navMode} workspace={workspace} />
      <CommandPalette open={paletteOpen} root={paletteRoot.current} onClose={() => setPaletteOpen(false)} />
      {loaded && <Heff />}
      <CloseConfirm />
      <Notifications corner={config?.notifications ?? "bottom-right"} />
    </div>
    </SidebarControl.Provider>
  );
}

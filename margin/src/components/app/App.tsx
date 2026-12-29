import { useEffect, useRef, useState, type SetStateAction } from "react";
import { Command, FolderPlus, LoaderCircle, Minus, PanelLeft, Sparkles } from "lucide-react";
import { useCompact } from "../../hooks/useCompact";
import { useAppState } from "../../hooks/useAppState";
import { useEntering } from "../../hooks/useEntering";
import { useCliRequests } from "../../hooks/useCliRequests";
import { useWorkspaceNavigation } from "../../hooks/useWorkspaceNavigation";
import { useWorkspaces } from "../../hooks/useWorkspaces";
import { AllTasks, SelectThread } from "../../lib/allTasks";
import { api, desktop, homeFolder, mobile, workspacesApi } from "../../lib/api";
import { handleLinks, loadInBackground, openInSafari } from "../../lib/browser";
import { busyReasons, confirmClose } from "../../lib/closeGuard";
import { HEFF_ID, heffApplied, openHeff, requestHeffClear, toggleHeff } from "../../lib/heff";
import { resetDemo, type DemoExample } from "../../lib/demo";
import { errorText } from "../../lib/format";
import {
  addTab,
  browserTab,
  chatTab,
  leaf,
  panesOf,
  selectTab,
} from "../../lib/layout";
import { useKeyAction, useKeymap, usePendingChord } from "../../lib/keymap";
import { renderUi, setUiHost, useRendered } from "../../lib/luaUi";
import { preference, usePreference } from "../../lib/preferences";
import { listen } from "@tauri-apps/api/event";
import { screenState } from "../../lib/screenState";
import { useTabInfoVersion } from "../../lib/tabInfo";
import { useThreadInfoVersion } from "../../lib/threadInfo";
import { backgroundTabs, terminalTabs } from "../../lib/terminalTabs";
import type { CliRequest } from "../../lib/types";
import { setSystemNotifications, watchThread } from "../../lib/systemNotifications";
import { sidebarOrder } from "../../lib/workspaces";
import { WorkspaceDevice } from "../../lib/device";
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
/** Whether this device shows the sidebar beside the panes. */
const sidebarShown = preference<boolean>({
  key: "sidebar.shown",
  shared: false,
  fallback: true,
  legacy: { key: "margin.threads-window", read: (raw) => raw !== "hidden" },
});

/** A tab to focus once its workspace shows it; each new nonce focuses it once. */
interface FocusRequest {
  workspaceId: string;
  tabId: string;
  nonce: number;
}

const dialogOpen = () => !!document.querySelector('dialog[open], [role="dialog"][aria-modal="true"]');

export function App() {
  const { state, setState, update, loaded: stateLoaded, error, setError, reconnect } = useAppState();
  const { keymap, error: configError, config, dir: configDir } = useConfig();
  const rendered = useRendered();
  // A reload may change how the status bar and cards are drawn.
  const configVersion = config;
  const spaces = useWorkspaces();
  const loaded = stateLoaded && spaces.ready;
  const { workspaces, active, devices } = spaces;
  const workspace = workspaces.find((item) => item.id === active);
  const newWorkspaces = useEntering(workspaces.map((item) => item.id), loaded);
  const [navMode, setNavMode] = useState("workspaces");
  const [sidebarOpen, saveSidebarOpen] = usePreference(sidebarShown);
  const sidebarOpenNow = useRef(sidebarOpen);
  sidebarOpenNow.current = sidebarOpen;
  const setSidebarOpen = (action: SetStateAction<boolean>) =>
    saveSidebarOpen(typeof action === "function" ? action(sidebarOpenNow.current) : action);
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
        .runBinding(binding.function, context.layout(), workspace?.folder, workspace?.device)
        .then((run) => applyLuaRun(context, run))
        .catch((failure) => toast(errorText(failure), "error"));
    },
  });
  useCliRequests(loaded, handleCliRequest);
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
  // "active" app actions act on the pane with the keyboard, on its workspace's device.
  const shownDevice = workspace?.device;
  useEffect(() => {
    if (loaded) void workspacesApi.focus(focusedPane, shownDevice).catch(() => undefined);
  }, [loaded, focusedPane, shownDevice]);
  /** The workspaces as last changed, for the screen init.lua sees. */
  const latest = useRef({ workspaces, active });
  latest.current = { workspaces, active };
  /** Workspaces off screen whose terminals must start, to be typed into. */
  const [awake, setAwake] = useState<ReadonlySet<string>>(new Set());

  // A closed sidebar pops out over the panes, without resizing them, while the pointer is
  // on its button or on it, and while WORKSPACES mode was entered from the panes.
  const [hoverPeek, setHoverPeek] = useState(false);
  const [modePeek, setModePeek] = useState(false);
  const hideTimer = useRef<number | undefined>(undefined);
  // On a narrow screen the list is a drawer over the one pane shown: closed at launch, and
  // put away once a workspace is picked or the pane is touched. It is not remembered.
  const compact = useCompact();
  const [drawerOpen, setDrawerOpen] = useState(false);
  const sidebarState: SidebarState = compact
    ? drawerOpen
      ? "peek"
      : "closed"
    : sidebarOpen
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
    if (compact) return setDrawerOpen((open) => !open);
    window.clearTimeout(hideTimer.current);
    setHoverPeek(false);
    setModePeek(false);
    setSidebarOpen((open) => !open);
  }
  function hideSidebar() {
    if (compact) return setDrawerOpen(false);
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
    const closing = workspaces.find((item) => item.id === id);
    const layout = closing?.layout ?? null;
    if (!(await confirmClose("workspace", busyReasons(layout, state.tasks)))) return;
    // Worktrees are on the workspace's own device; only its other workspaces keep one.
    const others = workspaces.filter((item) => item.id !== id && item.device === closing?.device);
    const [folders, keep] = await Promise.all([
      foldersOf(id),
      Promise.all(others.map((item) => foldersOf(item.id))),
    ]);
    spaces.close(id);
    if (!desktop) return;
    // Give its shells a moment to stop, so none is still in the folder.
    await new Promise((resolve) => setTimeout(resolve, 400));
    try {
      await api.removeCleanWorktrees(folders, keep.flat(), closing?.device);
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
      // heffatron.palette.remove hides a command here; heffatron.app.command still runs it.
      items: builtinCommands(context).filter((item) => !context.config?.paletteRemoved?.includes(item.id)),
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
      devices,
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
    device: () => workspace?.device,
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
      devices,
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
        return workspace?.folder ?? (await homeFolder());
      },
      layout: () => screenOf(pane?.id),
      selectWorkspace: (id) => {
        spaces.select(id);
        const item = workspaces.find((space) => space.id === id);
        const shown = item && panesOf(item.layout)[0]?.activeTab;
        if (item && shown) show(item.id, shown);
      },
      createWorkspace(folder, tab, device = workspace?.device) {
        const added = spaces.create(folder, true, device);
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
      async applyActions(actions) {
        const results = await workspacesApi.apply(actions, workspace?.device);
        for (const result of results) if (!result.ok) toast(result.summary, "error");
      },
    };
  }

  /** A workspace with a terminal in the home folder. */
  async function newWorkspace() {
    try {
      spaces.create(await homeFolder());
    } catch (failure) {
      setError(errorText(failure));
    }
  }

  function show(workspaceId: string, tabId: string) {
    spaces.select(workspaceId);
    setFocusRequest((previous) => ({ workspaceId, tabId, nonce: (previous?.nonce ?? 0) + 1 }));
  }

  /** Shows a thread as a chat tab: where it is already open, else in the workspace on
   *  screen, else in another on the thread's device, else in a new workspace there. */
  function openChat(taskId: string) {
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
    const device = state.tasks.find((task) => task.id === taskId)?.device;
    const onDevice = (space: { device?: string }) => !device || space.device === device;
    const target = workspace && onDevice(workspace) ? workspace : workspaces.find(onDevice);
    if (target) {
      spaces.setLayout(target.id, (layout) => addTab(layout, item));
      show(target.id, item.id);
    } else {
      const added = spaces.create("~", true, device);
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
    openChat(root.id);
    setReveal(target.parentId ? { root: root.id, id: target.id } : null);
  }

  // Links clicked in chats and terminals open as browser tabs in the workspace on screen.
  const showPage = useRef<(url: string, paneId?: string) => void>(() => {});
  showPage.current = (url, paneId) => {
    // A phone shows pages in a Safari sheet straight away, not in a tab first.
    if (mobile) {
      openInSafari(url, workspace?.device).catch((failure) => toast(errorText(failure), "error"));
      return;
    }
    const item = browserTab(url);
    if (!workspace) {
      const added = spaces.create("~");
      spaces.setLayout(added.id, leaf(item));
      return show(added.id, item.id);
    }
    spaces.setLayout(workspace.id, (layout) => addTab(layout, item, paneId));
    show(workspace.id, item.id);
  };
  useEffect(() => handleLinks((url, paneId) => showPage.current(url, paneId)), []);

  function handleCliRequest(request: CliRequest) {
    switch (request.command) {
      case "applied":
        for (const tab of request.background) backgroundTabs.add(tab);
        if (request.wake.length) setAwake((current) => new Set([...current, ...request.wake]));
        if (request.focus) show(request.focus.workspaceId, request.focus.tabId);
        if (request.heffPanes) heffApplied({ panes: request.heffPanes });
        if (request.clearHeff) requestHeffClear();
        return;
      case "loadBrowser":
        loadInBackground(request.tab);
        return;
      case "commands":
        void applyLuaRun(paletteContext(), {
          actions: [],
          commands: request.ids.map((id) => ({ after: 0, id })),
          ask: null,
          copy: null,
        });
        return;
      case "notice":
        toast(request.text, "error");
    }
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
    if (first) openChat(first.id);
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
            aria-pressed={compact ? drawerOpen : sidebarOpen}
            title={sidebarOpen ? "Hide workspaces" : "Show workspaces"}
            onClick={toggleSidebar}
            onMouseEnter={peek}
            onMouseLeave={unpeek}
          >
            <PanelLeft size={18} aria-hidden="true" />
          </button>
          {/* A touch screen has no shortcuts for these. */}
          {(mobile || compact) && loaded && (
            <>
              <button
                type="button"
                className="stripe-button"
                aria-label="Command palette"
                aria-pressed={paletteOpen}
                onClick={() => (paletteOpen ? setPaletteOpen(false) : openPalette.current())}
              >
                <Command size={18} aria-hidden="true" />
              </button>
              <button type="button" className="stripe-button" aria-label="Heff" onClick={toggleHeff}>
                <Sparkles size={18} aria-hidden="true" />
              </button>
            </>
          )}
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
              select={(id) => {
                spaces.select(id);
                if (compact) setDrawerOpen(false);
              }}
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
            <main
              id="main"
              tabIndex={-1}
              onPointerDown={compact && drawerOpen ? () => setDrawerOpen(false) : undefined}
            >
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
                  <WorkspaceDevice.Provider key={item.id} value={item.device}>
                  <WorkspaceView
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
                  </WorkspaceDevice.Provider>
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

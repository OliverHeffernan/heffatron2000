import { useEffect, useRef, useState } from "react";
import { Archive, LoaderCircle, Minus, MessagesSquare, Plus } from "lucide-react";
import { useAppState } from "../../hooks/useAppState";
import { useCliRequests } from "../../hooks/useCliRequests";
import { loadModels } from "../../hooks/useModelOptions";
import { useNewTaskShortcut } from "../../hooks/useNewTaskShortcut";
import { useTaskRefresh } from "../../hooks/useTaskRefresh";
import { useThreadNavigation } from "../../hooks/useThreadNavigation";
import { AllTasks, SelectThread } from "../../lib/allTasks";
import { api, desktop } from "../../lib/api";
import { resetDemo, type DemoExample } from "../../lib/demo";
import type { FileReference } from "../../lib/fileReferences";
import { errorText, statusText } from "../../lib/format";
import type { CliRequest, Task } from "../../lib/types";
import { useConfig } from "../ConfigProvider";
import { NewTask } from "../new-task/NewTask";
import { MainToolbar } from "./MainToolbar";
import { StatusBar } from "./StatusBar";
import { DemoTools } from "../sidebar/DemoTools";
import { UpdateNotice } from "../sidebar/UpdateNotice";
import { Sidebar } from "../sidebar/Sidebar";
import { TaskList } from "../sidebar/TaskList";
import type { TaskRowActions } from "../sidebar/TaskRow";
import { ThreadWorkspace } from "../workspace/ThreadWorkspace";
import { ArchivedNotice } from "./ArchivedNotice";
import { ConfigError } from "./ConfigError";
import { ErrorBanner } from "./ErrorBanner";
import { Welcome } from "./Welcome";

/** What the new-task popup starts with. `ht2` fills it in; the key remounts an open popup. */
interface Draft {
  project: string | null;
  prompt: string;
  branch: string | null;
  key: number;
}
const blankDraft = { project: null, prompt: "", branch: null };
const threadsKey = "margin.threads-window";

/** A file `ht2 open` asked to show; each new nonce opens it once. */
interface FileRequest {
  taskId: string;
  file: FileReference;
  nonce: number;
}

export function App() {
  const { state, setState, update, loaded, error, setError, reconnect } = useAppState();
  const { shortcuts, error: configError, config } = useConfig();
  const [selected, setSelected] = useState("");
  const [navMode, setNavMode] = useState("threads");
  const [showArchived, setShowArchived] = useState(false);
  const [threadsOpen, setThreadsOpen] = useState(() => {
    try {
      return localStorage.getItem(threadsKey) !== "hidden";
    } catch {
      return true;
    }
  });
  const [newTaskOpen, setNewTaskOpen] = useState(false);
  const [draft, setDraft] = useState<Draft>({ ...blankDraft, key: 0 });
  const [fileRequest, setFileRequest] = useState<FileRequest | null>(null);
  // A sub-thread to reveal in its parent's chat once that thread is showing.
  const [reveal, setReveal] = useState<string | null>(null);
  const [icons, setIcons] = useState<Record<string, string>>({});
  // The thread just archived, with Undo, until it times out or another takes its place.
  const [archivedToast, setArchivedToast] = useState<Task | null>(null);
  const sidebarRight = config?.sidebar === "right";
  const task = state.tasks.find((item) => item.id === selected);
  // Sub-threads live inside their parent's chat, never in the sidebar.
  const threads = state.tasks.filter((item) => !item.parentId);
  const visibleTasks = threads.filter((item) => Boolean(item.archived) === showArchived);

  useThreadNavigation({
    shortcuts,
    enabled: loaded && !newTaskOpen,
    mode: navMode,
    threads: visibleTasks,
    selected,
    select: setSelected,
  });
  useTaskRefresh(task, update, setError);
  useNewTaskShortcut(loaded, () => setNewTaskOpen(true));
  useCliRequests(loaded, handleCliRequest);
  const defaultHarness = config?.agent ?? state.settings.harness;
  useEffect(() => {
    // Warm the model list so the new thread popup has it on first open.
    if (loaded && defaultHarness) void loadModels(defaultHarness).catch(() => {});
  }, [loaded, defaultHarness]);
  useEffect(() => {
    // Keep a visible thread selected as threads arrive, are archived, or the view changes.
    if (loaded && !visibleTasks.some((item) => item.id === selected)) {
      setSelected(visibleTasks[0]?.id ?? "");
    }
  }, [loaded, state.tasks, showArchived, selected]);

  const projects = [...new Set(state.tasks.map((item) => item.repoPath).filter(Boolean))];
  const projectKey = projects.join("\n");
  function loadIcons() {
    api
      .projectIcons(projects)
      .then(setIcons)
      .catch(() => {});
  }
  useEffect(() => {
    if (loaded) loadIcons();
  }, [loaded, projectKey]);
  useEffect(() => {
    if (!archivedToast) return;
    const timer = window.setTimeout(() => setArchivedToast(null), 6000);
    return () => window.clearTimeout(timer);
  }, [archivedToast]);

  useEffect(() => {
    try {
      localStorage.setItem(threadsKey, threadsOpen ? "shown" : "hidden");
    } catch {
      /* The choice still holds for this session. */
    }
  }, [threadsOpen]);
  // THREADS mode reopens a hidden Threads window, then focuses the selected thread.
  const focusThreads = useRef(false);
  useEffect(() => {
    const show = () => {
      focusThreads.current = true;
      setThreadsOpen(true);
    };
    window.addEventListener("margin:show-threads", show);
    return () => window.removeEventListener("margin:show-threads", show);
  }, []);
  useEffect(() => {
    if (!threadsOpen || !focusThreads.current) return;
    focusThreads.current = false;
    document.querySelector<HTMLElement>('.sidebar [aria-current="page"]')?.focus();
  }, [threadsOpen]);

  useEffect(() => {
    if (!reveal) return;
    setReveal(null);
    const card = document.querySelector<HTMLDetailsElement>(
      `.thread-workspace:not([hidden]) details[data-thread-id="${CSS.escape(reveal)}"]`,
    );
    if (!card) return;
    // Open every card on the way, for a sub-thread nested in another sub-thread.
    let item: HTMLDetailsElement | null = card;
    while (item) {
      item.open = true;
      item = item.parentElement?.closest("details") ?? null;
    }
    card.scrollIntoView({ block: "nearest" });
    card.querySelector("summary")?.focus();
  }, [reveal]);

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
    // Both updates render together, so the effect keeping a visible thread selected keeps this one.
    setShowArchived(Boolean(root.archived));
    setSelected(root.id);
    setReveal(target.parentId ? target.id : null);
  }

  function handleCliRequest(request: CliRequest) {
    if (request.command === "newPrompt") {
      const { project, prompt, branch } = request;
      setDraft((previous) => ({ project, prompt, branch, key: previous.key + 1 }));
      setNewTaskOpen(true);
      return;
    }
    // The backend validated the thread and file; reload in case the thread is newer than this list.
    void api
      .getState()
      .then((next) => {
        setState(next);
        const target = next.tasks.find((item) => item.id === request.taskId);
        if (!target) return;
        setNewTaskOpen(false);
        setShowArchived(Boolean(target.archived));
        setSelected(target.id);
        if (!request.file) return;
        const file = { path: request.file, ...(request.line ? { line: request.line } : {}) };
        setFileRequest((previous) => ({
          taskId: target.id,
          file,
          nonce: (previous?.nonce ?? 0) + 1,
        }));
      })
      .catch((failure) => setError(errorText(failure)));
  }
  async function changeArchive(id: string, archived: boolean) {
    try {
      const changed = await api.setTaskArchived(id, archived);
      update(changed);
      setArchivedToast(archived ? changed : null);
    } catch (failure) {
      setError(errorText(failure));
    }
  }
  /** Runs a sidebar action, showing its failure in the error banner. */
  async function attempt(action: () => Promise<unknown>) {
    try {
      await action();
    } catch (failure) {
      setError(errorText(failure));
      throw failure;
    }
  }
  function rowActions(item: Task): TaskRowActions {
    const quietly = (action: () => Promise<unknown>) => () => void attempt(action).catch(() => {});
    return {
      rename: (title) => attempt(async () => update(await api.renameTask(item.id, title))),
      archive: (archived) => void changeArchive(item.id, archived),
      reveal: quietly(() => api.revealWorktree(item.id)),
      terminal: quietly(() => api.openWorktreeTerminal(item.id)),
      changeIcon: quietly(async () => {
        if (await api.pickProjectIcon(item.repoPath)) loadIcons();
      }),
      resetIcon: quietly(async () => {
        await api.resetProjectIcon(item.repoPath);
        loadIcons();
      }),
    };
  }
  function loadDemo(example: DemoExample) {
    const next = resetDemo(example);
    setState(next);
    setSelected(next.tasks[0]?.id ?? "");
    setError(null);
  }
  function newThread(project: string | null) {
    setDraft((previous) => ({ ...blankDraft, project, key: previous.key + 1 }));
    setNewTaskOpen(true);
  }
  function closeNewTask(created?: Task) {
    setDraft((previous) => ({ ...previous, ...blankDraft }));
    setNewTaskOpen(false);
    if (!created) return;
    update(created);
    setShowArchived(false);
    setSelected(created.id);
  }

  return (
    <>
      <div className="app-shell">
        <MainToolbar task={task} newThread={newThread} disabled={!loaded} />
        <div className={`app-layout${sidebarRight ? " sidebar-right" : ""}`}>
          <nav className="tool-stripe" aria-label="Tool windows">
            <button
              type="button"
              className="stripe-button"
              aria-label="Threads"
              aria-pressed={threadsOpen}
              title={threadsOpen ? "Hide threads" : "Show threads"}
              onClick={() => setThreadsOpen((open) => !open)}
            >
              <MessagesSquare size={18} aria-hidden="true" />
            </button>
            <button
              type="button"
              className="stripe-button"
              aria-label="Archived threads"
              aria-pressed={showArchived}
              title={showArchived ? "Show active threads" : "Show archived threads"}
              onClick={() => {
                setThreadsOpen(true);
                setShowArchived((value) => !value);
              }}
            >
              <Archive size={17} aria-hidden="true" />
            </button>
          </nav>
          <Sidebar right={sidebarRight} hidden={!threadsOpen}>
            <header className="tool-window-header">
              <span className="tool-window-title">
                {showArchived ? "Archived threads" : "Threads"}
              </span>
              <button
                type="button"
                className="icon"
                aria-label="New thread"
                title="New thread (Ctrl+N)"
                disabled={!loaded}
                onClick={() => setNewTaskOpen(true)}
              >
                <Plus size={16} aria-hidden="true" />
              </button>
              <button
                type="button"
                className="icon"
                aria-label="Hide threads"
                title="Hide threads"
                onClick={() => setThreadsOpen(false)}
              >
                <Minus size={16} aria-hidden="true" />
              </button>
            </header>
            {!desktop && <DemoTools load={loadDemo} />}
            <div className="task-list">
              <TaskList
                tasks={threads}
                allTasks={state.tasks}
                selected={selected}
                select={setSelected}
                viewing={loaded && !newTaskOpen}
                labels={statusText}
                icons={icons}
                right={sidebarRight}
                archivedView={showArchived}
                actions={rowActions}
              />
              {loaded && !visibleTasks.length && (
                <p className="sidebar-empty">
                  {showArchived
                    ? "No archived threads."
                    : "Start a conversation with a project or a private scratch folder."}
                </p>
              )}
            </div>
            {archivedToast && (
              <div className="sidebar-toast" role="status">
                <span>
                  Archived <strong>{archivedToast.title}</strong>
                </span>
                <button
                  type="button"
                  className="text-button"
                  onClick={() => {
                    const id = archivedToast.id;
                    setArchivedToast(null);
                    void changeArchive(id, false);
                  }}
                >
                  Undo
                </button>
              </div>
            )}
            <UpdateNotice />
          </Sidebar>
          <AllTasks.Provider value={state.tasks}>
            <SelectThread.Provider value={selectThread}>
              <main id="main" tabIndex={-1}>
                {configError && <ConfigError error={configError} />}
                {task?.archived && (
                  <ArchivedNotice restore={() => void changeArchive(task.id, false)} />
                )}
                {error && (
                  <ErrorBanner error={error} reconnect={reconnect} dismiss={() => setError(null)} />
                )}
                {!loaded && (
                  <div className="empty">
                    <LoaderCircle className="spin" size={22} />
                    <p>Opening your workspace…</p>
                  </div>
                )}
                {loaded && (
                  <>
                    {threads.map((item) => (
                      <ThreadWorkspace
                        key={item.id}
                        task={item}
                        active={item.id === selected}
                        update={update}
                        mode={navMode}
                        setMode={setNavMode}
                        shortcuts={shortcuts}
                        openRequest={fileRequest?.taskId === item.id ? fileRequest : undefined}
                      />
                    ))}
                    {!visibleTasks.length && <Welcome archived={showArchived} />}
                  </>
                )}
              </main>
            </SelectThread.Provider>
          </AllTasks.Provider>
        </div>
        <StatusBar mode={navMode} task={task} />
      </div>
      {newTaskOpen && (
        <NewTask
          key={draft.key}
          initialProject={draft.project}
          initialPrompt={draft.prompt}
          initialBranch={draft.branch}
          tasks={state.tasks}
          defaultModel={config ? config.model : state.settings.model}
          defaultHarness={defaultHarness}
          close={() => closeNewTask()}
          created={closeNewTask}
        />
      )}
    </>
  );
}

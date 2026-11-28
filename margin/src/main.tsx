import React, { lazy, Suspense, useCallback, useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import {
  ArrowRight,
  ArrowUp,
  Archive,
  Bot,
  Check,
  CircleAlert,
  Cpu,
  FileText,
  Folder,
  FolderOpen,
  GitBranch,
  LoaderCircle,
  RefreshCw,
  Send,
  Settings2,
  ShieldAlert,
  Square,
  X,
} from "lucide-react";
import { api, desktop, loadShortcutMap } from "./api";
import { matchesShortcut, type ShortcutMap } from "./shortcuts";
import { resetDemo, type DemoExample } from "./demo";
import { EvidencePanel } from "./EvidencePanel";
import { TaskList, working } from "./TaskList";
import { ThemeProvider, ThemeSettings } from "./ThemeSettings";
import { PaneLayout, type Widget } from "./PaneLayout";
import { FullDiffPane } from "./FullDiffPane";
import { Messages, RichText } from "./Messages";
import { SearchSelect } from "./SearchSelect";
import { Sidebar } from "./Sidebar";
import { AllTasks } from "./SubThreads";
import { harnessName, useHarnesses, useHarnessName } from "./harnesses";
import type { FileReference } from "./fileReferences";
import type {
  AppState,
  Diagnostics,
  Hunk,
  ModelOption,
  ProjectBranch,
  Settings,
  Snapshot,
  Task,
} from "./types";
import "./styles.css";

const TerminalPane = lazy(() => import("./TerminalPane"));
const FileExplorerPane = lazy(() => import("./FileExplorerPane").then(module => ({ default: module.FileExplorerPane })));
const statusText: Record<Task["status"], string> = {
  idle: "Ready",
  running: "Working",
  reviewing: "Preparing review",
  asking: "Answering question",
  needsApproval: "Approval needed",
  error: "Needs attention",
  interrupted: "Interrupted",
};
const statusLabel = (status: Task["status"], agent: string) =>
  status === "running" ? `${agent} is working` : statusText[status];
const time = (value: string) => {
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? value : date.toLocaleString();
};
const errorText = (error: unknown) =>
  error instanceof Error ? error.message : String(error);
function Patch({ hunk, open }: { hunk: Hunk; open: (path: string) => void }) {
  return (
    <section className="patch" aria-label={`Change in ${hunk.file}`}>
      <div className="patch-head">
        {desktop ? (
          <button
            className="file-button"
            onClick={() => open(hunk.file)}
            title="Reveal current worktree file in Finder or Explorer (not this saved snapshot)"
          >
            {hunk.file} ↗
          </button>
        ) : (
          <span>{hunk.file}</span>
        )}
        <span>{hunk.header}</span>
      </div>
      <pre tabIndex={0} aria-label={`Diff excerpt: ${hunk.file}`}>
        {hunk.diff.split("\n").map((line, i) => (
          <span
            key={i}
            className={`code-line ${line.startsWith("+") && !line.startsWith("+++") ? "addition" : line.startsWith("-") && !line.startsWith("---") ? "deletion" : "context"}`}
          >
            {line || " "}
          </span>
        ))}
      </pre>
    </section>
  );
}
function Modal({
  title,
  close,
  children,
  className,
  minimal = false,
}: {
  title: string;
  close: () => void;
  children: React.ReactNode;
  className?: string;
  minimal?: boolean;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    ref.current?.showModal();
    ref.current?.querySelector<HTMLElement>("textarea, input")?.focus();
  }, []);
  return (
    <dialog
      ref={ref}
      className={className}
      aria-label={title}
      onCancel={(event) => {
        event.preventDefault();
        close();
      }}
      onClick={(event) => {
        if (event.target === event.currentTarget) close();
      }}
    >
      <div className="modal-body">
        {!minimal && <header className="row between">
          <h2>{title}</h2>
          <button className="icon" aria-label="Close dialog" onClick={close}>
            <X size={17} />
          </button>
        </header>}
        {children}
      </div>
    </dialog>
  );
}
function Composer({
  value,
  change,
  submit,
  disabled,
  label,
  action,
  sendShortcut = "enter",
}: {
  value: string;
  change: (value: string) => void;
  submit: () => void;
  disabled: boolean;
  label: string;
  action: string;
  sendShortcut?: string;
}) {
  const inputId = React.useId();
  return (
    <form
      className="composer"
      onSubmit={(event) => {
        event.preventDefault();
        if (!disabled && value.trim()) submit();
      }}
    >
      <label className="sr-only" htmlFor={inputId}>
        {label}
      </label>
      <textarea
        id={inputId}
        placeholder={label}
        value={value}
        onChange={(event) => change(event.target.value)}
        onKeyDown={(event) => {
          if (matchesShortcut(event.nativeEvent, sendShortcut) && !event.nativeEvent.isComposing) {
            event.preventDefault();
            if (!event.repeat && !disabled && value.trim()) submit();
          }
        }}
        rows={3}
      />
      <div className="row composer-actions">
        <button
          className="primary"
          disabled={disabled || !value.trim()}
          type="submit"
        >
          <Send size={13} />
          {action}
        </button>
      </div>
    </form>
  );
}

function Workspace({
  task,
  update,
  tab,
  setTab,
  openReference,
  shortcuts,
}: {
  task: Task;
  update: (task: Task) => void;
  tab: Widget;
  setTab: (widget: Widget) => void;
  openReference: (reference: FileReference) => void;
  shortcuts?: ShortcutMap;
}) {
  const agent = useHarnessName(task.harness);
  const [codingDraft, setCodingDraft] = useState("");
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const snapshot = task.snapshots.at(-1);
  const sections = snapshot?.review?.steps ?? [];
  const busy = task.archived || working(task) || pending || task.approvals.length > 0;
  const open = (path: string) => {
    openReference({ path });
  };
  async function run(action: () => Promise<unknown>, success?: () => void) {
    setPending(true);
    setError(null);
    setNotice(null);
    try {
      await action();
      success?.();
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setPending(false);
    }
  }
  async function capture() {
    if (!task.repoPath) return;
    await run(
      () => api.captureReview(task.id),
      () => {
        setNotice(
          "Review refresh requested. This brief will update when the explanation is ready.",
        );
      },
    );
  }
  const covered = new Set(sections.flatMap((section) => section.hunkIds));
  const unexplained = snapshot?.hunks.filter((h) => !covered.has(h.id)) ?? [];
  return (
    <section className={`workspace widget-${tab}`} aria-label={tab === "conversation" ? "Chat" : "Review"}>
      <div className="workspace-scroll">
      {(tab === "brief" || working(task)) && <header className="widget-actions">
        <div className="row between">
          <span className={`status ${task.status}`}>
            {working(task) && <LoaderCircle className="spin" size={12} />}
            {statusLabel(task.status, agent)}
          </span>
          <div className="row task-actions">
          {tab === "brief" && !!task.repoPath && <>
          <button onClick={capture} disabled={busy}>
            <RefreshCw size={13} />
            {task.status === "reviewing"
              ? "Preparing review…"
              : "Capture change review"}
          </button>
          <button
            className="quiet"
            disabled={pending}
            onClick={() => {
              void run(async () => update(await api.refreshTask(task.id)));
            }}
          >
            Refresh task
          </button>
          </>}
          {working(task) && (
            <button
              className="danger"
              onClick={() => {
                void run(() => api.interrupt(task.id));
              }}
            >
              <Square size={12} />
              Interrupt
            </button>
          )}
          </div>
        </div>
      </header>}
      {(error || task.error) && (
        <div className="banner error" role="alert">
          <CircleAlert size={16} />
          <div>
            {error || task.error}
            <div className="caption">
              Your drafts and saved reviews are kept. Retry the action or
              inspect the coding conversation.
            </div>
          </div>
        </div>
      )}
      {notice && (
        <div className="banner" role="status">
          {notice}
        </div>
      )}
      {task.approvals.map((approval) => (
        <section className="approval" key={approval.id}>
          <h3>
            <ShieldAlert size={17} />
            Permission requested · {approval.method}
          </h3>
          <p>{approval.reason}</p>
          <pre>{approval.command}</pre>
          <div className="caption">Working directory: {approval.cwd}</div>
          <pre className="approval-details">{approval.details}</pre>
          <div className="row">
            <button
              className="primary"
              disabled={pending}
              onClick={() => {
                void run(() => api.approve(task.id, approval.id, "accept"));
              }}
            >
              Accept this request
            </button>
            <button
              disabled={pending}
              onClick={() => {
                void run(() => api.approve(task.id, approval.id, "decline"));
              }}
            >
              Decline
            </button>
          </div>
        </section>
      ))}
      <div className="content">
        {snapshot && tab !== "conversation" && (
          <p className="caption saved-identity">Saved review {task.snapshots.length} · {time(snapshot.createdAt)} · base {snapshot.baseCommit.slice(0, 12)} · not live files</p>
        )}
        {snapshot?.stale && tab !== "conversation" && (
          <div className="banner warning">
            <CircleAlert size={16} />
            <div>
              Files changed after this snapshot. This review is preserved, not
              current verification.
              <div className="caption">
                Refresh the review in Change brief when {agent} is idle.
              </div>
            </div>
          </div>
        )}
        {snapshot?.reviewError && tab !== "conversation" && (
          <div className="banner error" role="alert">
            Review generation failed: {snapshot.reviewError}. The saved diff is
            still available. Refresh it in Change brief to retry.
          </div>
        )}
        {tab === "evidence" ? (
          <>
            <EvidencePanel task={task} snapshot={snapshot} demo={!desktop} />
            {snapshot && <Limitations snapshot={snapshot} />}
          </>
        ) : tab === "brief" && !task.repoPath ? (
          <div className="empty">
            <h2>Change brief unavailable</h2>
            <p>No project is connected. Git change reviews require a project repository. Chat, files, and terminal remain available in this thread’s private scratch folder.</p>
          </div>
        ) : !snapshot && tab !== "conversation" ? (
          <div className="empty">
            <div className="empty-mark">/h</div>
            <h2>A review starts with a real change.</h2>
            <p>
              Work with {agent}, then capture the worktree diff. heffatron2000 will save
              a change brief and the execution evidence separately.
            </p>
            <button onClick={() => setTab("conversation")}>
              Open coding conversation <ArrowRight size={14} />
            </button>
          </div>
        ) : tab === "brief" && snapshot ? (
          <>
            <div className="row between section-heading">
              <span className="eyebrow">The change, in context</span>
            </div>
            {snapshot.review ? (
              <div className="brief-intro">
                <RichText text={snapshot.review.summary} />
              </div>
            ) : (
              <div className="empty compact">
                <h2>
                  {snapshot.files.length || snapshot.hunks.length
                    ? "The patch is saved. No review yet."
                    : "No changes in this snapshot."}
                </h2>
                <p>
                  {snapshot.files.length || snapshot.hunks.length
                    ? "You can inspect the full diff and evidence, or capture again to generate the change brief."
                    : "There is nothing to explain. Continue the task to make a change."}
                </p>
              </div>
            )}
            <div className="brief-map">
              {sections.map((item) => (
                <article className="brief-section" key={item.id}>
                    <h3>{item.title}</h3>
                    <RichText text={item.explanation} />
                    {item.hunkIds
                      .flatMap((id) =>
                        snapshot.hunks.filter((h) => h.id === id),
                      )
                      .map((h) => (
                        <Patch key={h.id} hunk={h} open={open} />
                      ))}
                    {item.risks.length > 0 && <aside className="risks">
                      <span className="eyebrow">Keep in mind</span>
                      {item.risks.map((risk, index) => <RichText text={risk} key={index} />)}
                    </aside>}
                </article>
              ))}
            </div>
            <div className="coverage">
              {snapshot.files.length} files · {snapshot.hunks.length} hunks ·{" "}
              {unexplained.length
                ? `${unexplained.length} unexplained`
                : "all saved hunks mapped"}
              <button className="text-button" onClick={() => setTab("diff")}>
                Inspect full patch
              </button>
            </div>
            {snapshot.review && <Limitations snapshot={snapshot} />}
          </>
        ) : tab === "conversation" ? (
          <div className="coding">
            {!task.messages.length && (
              <div className="empty compact">
                What would you like to change? Give {agent} a goal and how you
                will know it works.
              </div>
            )}
            <Messages messages={task.messages} label="Coding conversation" demo={!desktop} agent={agent} worktreePath={task.worktreePath} openFile={openReference} />
            {working(task) && (
              <p className="activity" role="status">
                <LoaderCircle className="spin" size={14} />
                {statusLabel(task.status, agent)} — updates appear here.
              </p>
            )}
          </div>
        ) : null}
      </div>
      </div>
      {tab === "conversation" && <Composer
          value={codingDraft}
          change={setCodingDraft}
          disabled={busy}
          label={`Message ${agent}…`}
          action={desktop ? `Send to ${agent}` : "Send demo message"}
          sendShortcut={shortcuts?.prompt_send}
          submit={() => {
            const text = codingDraft.trim();
            void run(() => api.sendMessage(task.id, text), () => setCodingDraft(current => current.trim() === text ? "" : current));
          }}
        />}
      {tab !== "conversation" && <footer className="task-footer">
        <span>
          {!desktop
            ? "Demo · nothing executed"
            : task.repoPath ? `Local ${agent} CLI · task worktree` : `Local ${agent} CLI · scratch folder`}{" "}
          · Reading is not approval
        </span>
        <button
          className="text-button"
          onClick={() => setTab(tab === "evidence" ? "brief" : "evidence")}
        >
          {tab === "evidence" ? "Back to brief" : "Inspect evidence"}
        </button>
      </footer>}
    </section>
  );
}

function Limitations({ snapshot }: { snapshot: Snapshot }) {
  return snapshot.review?.limitations.length ? (
    <aside className="limitations">
      <h3>What this review does not establish</h3>
      {snapshot.review.limitations.map((item, index) => (
        <RichText text={item} key={index} />
      ))}
    </aside>
  ) : null;
}

function ThreadWorkspace({ task, active, update, mode, setMode, shortcuts }: { task: Task; active: boolean; update: (task: Task) => void; mode: string; setMode: (mode: string) => void; shortcuts?: ShortcutMap }) {
  const [visited, setVisited] = useState(active);
  useEffect(() => { if (active) setVisited(true); }, [active]);
  return <div className="thread-workspace" hidden={!active}>
    {(visited || active) && <PaneLayout taskId={task.id} active={active} mode={mode} setMode={setMode} shortcuts={shortcuts} render={(widget, change, _id, file, openFile) =>
      <>
        {!["conversation", "brief", "evidence"].includes(widget) && (task.approvals.length > 0 || task.error || task.status === "error") && (
          <button className="widget-attention" onClick={() => change("conversation")}>
            <CircleAlert size={13} />{task.approvals.length ? "Approval needed" : "Task needs attention"} · open chat
          </button>
        )}
        {["conversation", "brief", "evidence"].includes(widget) && <div className="review-widget">
          <Workspace task={task} update={update} tab={widget} setTab={change} openReference={openFile} shortcuts={shortcuts} />
        </div>}
        {widget === "terminal" && <Suspense fallback={<p className="caption">Loading terminal…</p>}><TerminalPane taskId={task.id} file={file} /></Suspense>}
        {widget === "diff" && <FullDiffPane task={task} />}
        {widget === "explorer" && <Suspense fallback={<p className="caption">Loading files…</p>}><FileExplorerPane task={task} openFile={openFile} /></Suspense>}
      </>
    } />}
  </div>;
}

function App() {
  const [state, setState] = useState<AppState>({
    tasks: [],
    settings: { harness: "", executables: {}, model: null },
  });
  const [selected, setSelected] = useState("");
  const [navMode, setNavMode] = useState("off");
  const [shortcuts, setShortcuts] = useState<ShortcutMap>();
  const [showArchived, setShowArchived] = useState(false);
  const [loaded, setLoaded] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [dialog, setDialog] = useState<"new" | "settings" | null>(null);
  const [sidebarRight, setSidebarRight] = useState(() => {
    try { return localStorage.getItem("margin.sidebar-side") === "right"; } catch { return false; }
  });
  const [demoExample, setDemoExample] = useState<DemoExample>("review");
  const [boot, setBoot] = useState(0);
  const update = useCallback(
    (task: Task) =>
      setState((previous) => ({
        ...previous,
        tasks: previous.tasks.some((t) => t.id === task.id)
          ? previous.tasks.map((t) => (t.id === task.id ? task : t))
          : [task, ...previous.tasks],
      })),
    [],
  );
  useEffect(() => {
    let alive = true;
    let unlisten: (() => void) | undefined;
    const incoming = new Map<string, Task>();
    let initialized = false;
    setError(null);
    setLoaded(false);
    void (async () => {
      try {
        unlisten = await api.subscribe((task) => {
          if (!alive) return;
          if (!initialized) incoming.set(task.id, task);
          else update(task);
        });
        if (!alive) {
          unlisten();
          return;
        }
        const initial = await api.getState();
        if (alive) {
          const tasks = initial.tasks.map(
            (task) => incoming.get(task.id) ?? task,
          );
          incoming.forEach((task) => {
            if (!tasks.some((t) => t.id === task.id)) tasks.unshift(task);
          });
          setState({ ...initial, tasks });
          setSelected((current) => current || tasks[0]?.id || "");
          initialized = true;
          setLoaded(true);
        }
      } catch (failure) {
        if (alive) {
          setError(errorText(failure));
          setLoaded(true);
        }
      }
    })();
    return () => {
      alive = false;
      unlisten?.();
    };
  }, [update, boot]);
  const task = state.tasks.find((t) => t.id === selected);
  // Sub-threads live inside their parent's chat, never in the sidebar.
  const threads = state.tasks.filter(item => !item.parentId);
  const visibleTasks = threads.filter(item => Boolean(item.archived) === showArchived);
  useEffect(() => { void loadShortcutMap().then(setShortcuts).catch(failure => setError(`Could not load shortcuts.lua: ${errorText(failure)}`)); }, []);
  useEffect(() => {
    if (!shortcuts || !loaded || dialog) return;
    const keydown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing || document.querySelector('dialog[open]')) return;
      const target = event.target instanceof Element ? event.target : null;
      const typing = !!target?.closest('input, textarea, select, [contenteditable="true"]');
      const match = (name: keyof ShortcutMap) => matchesShortcut(event, shortcuts[name]);
      if (navMode === "off") {
        if (!typing && match("activate")) { event.preventDefault(); event.stopPropagation(); setNavMode("threads"); document.querySelector<HTMLElement>(`[aria-current="page"]`)?.focus(); }
        return;
      }
      if (navMode === "threads") {
        if (match("back")) { event.preventDefault(); event.stopPropagation(); setNavMode("off"); return; }
        const index = visibleTasks.findIndex(item => item.id === selected);
        if (match("next_thread") || match("previous_thread")) {
          event.preventDefault(); event.stopPropagation();
          const delta = match("next_thread") ? 1 : -1;
          const next = visibleTasks[Math.max(0, Math.min(visibleTasks.length - 1, index + delta))];
          if (next) { setSelected(next.id); requestAnimationFrame(() => document.querySelector<HTMLElement>(`[aria-current="page"]`)?.focus()); }
        } else if (match("enter") && selected) { event.preventDefault(); event.stopPropagation(); setNavMode("panes"); }
      }
    };
    document.addEventListener("keydown", keydown, true);
    return () => document.removeEventListener("keydown", keydown, true);
  }, [shortcuts, loaded, dialog, navMode, visibleTasks, selected]);
  useEffect(() => {
    if (loaded && !visibleTasks.some(item => item.id === selected)) setSelected(visibleTasks[0]?.id ?? "");
  }, [loaded, state.tasks, showArchived, selected]);
  async function changeArchive(id: string, archived: boolean) {
    try { update(await api.setTaskArchived(id, archived)); }
    catch (failure) { setError(errorText(failure)); }
  }
  useEffect(() => {
    if (!task || working(task) || task.approvals.length) return;
    let live = true;
    let inFlight = false;
    const interval = window.setInterval(() => {
      if (inFlight || document.visibilityState === "hidden") return;
      inFlight = true;
      void api
        .refreshTask(task.id)
        .then((result) => {
          if (live) update(result);
        })
        .catch((failure) => {
          if (live) setError(`Could not refresh task: ${errorText(failure)}`);
        })
        .finally(() => {
          inFlight = false;
        });
    }, 6000);
    return () => {
      live = false;
      window.clearInterval(interval);
    };
  }, [task?.id, task?.status, task?.approvals.length, update]);
  useEffect(() => {
    try { localStorage.setItem("margin.sidebar-side", sidebarRight ? "right" : "left"); } catch { /* Session preference still works. */ }
  }, [sidebarRight]);
  useEffect(() => {
    const shortcut = (event: KeyboardEvent) => {
      if (!(event.metaKey || event.ctrlKey) || event.altKey || event.shiftKey || event.key.toLowerCase() !== "n") return;
      event.preventDefault();
      if (!event.repeat && loaded && !document.querySelector("dialog[open]")) setDialog("new");
    };
    window.addEventListener("keydown", shortcut, true);
    return () => window.removeEventListener("keydown", shortcut, true);
  }, [loaded]);
  return (
    <>
      <div className={`app-layout${sidebarRight ? " sidebar-right" : ""}`}>
      <Sidebar right={sidebarRight}>
      <div className="sidebar-brand">
        <a className="wordmark" href="#main">
          heffatron2000
        </a>
          <button className="icon" aria-label={showArchived ? "Show active threads" : "Show archived threads"} aria-pressed={showArchived} title={showArchived ? "Show active threads" : "Archived threads"} onClick={() => setShowArchived(value => !value)}><Archive size={15} /></button>
          <button
            className="icon"
            aria-label="Settings"
            onClick={() => setDialog("settings")}
          >
            <Settings2 size={16} />
          </button>
      </div>
      {!desktop && (
        <details className="demo-tools"><summary>Browser demo · examples</summary><div className="demo-toolbar">
          <span>
            <strong>Browser demo.</strong> Illustrative patches and simulated
            answers. No model, CLI, or local files connected.
          </span>
          <label>
            Explore
            <select
              value={demoExample}
              onChange={(event) => {
                const example = event.target.value as DemoExample;
                setDemoExample(example);
                const next = resetDemo(example);
                setState(next);
                setSelected(next.tasks[0]?.id ?? "");
                setError(null);
              }}
            >
              <option value="review">Finished-task review</option>
              <option value="artifacts">Inline HTML artifact</option>
              <option value="threads">Thread activity</option>
              <option value="subthreads">Sub-threads</option>
              <option value="failed">Failed check</option>
              <option value="stale">Stale snapshot</option>
              <option value="approval">Approval requested</option>
              <option value="empty">Fresh empty state</option>
            </select>
          </label>
          <button
            onClick={() => {
              const next = resetDemo(demoExample);
              setState(next);
              setSelected(next.tasks[0]?.id ?? "");
            }}
          >
            Reset demo
          </button>
        </div></details>
      )}
          <div className="task-list">
            <TaskList
              tasks={threads}
              selected={selected}
              select={setSelected}
              viewing={loaded && dialog === null}
              labels={statusText}
              archivedView={showArchived}
              onArchive={(id, archived) => { void changeArchive(id, archived); }}
            />
            {loaded && !visibleTasks.length && (
              <p className="sidebar-empty">
                {showArchived ? "No archived threads." : "Start a conversation with a project or a private scratch folder."}
              </p>
            )}
          </div>
        </Sidebar>
        <AllTasks.Provider value={state.tasks}>
        <main id="main" tabIndex={-1}>
          {task?.archived && <div className="banner archived-notice"><Archive size={14} /><span>Archived thread · restore to send messages or capture a review.</span><button onClick={() => { void changeArchive(task.id, false); }}>Restore thread</button></div>}
          {error && (
            <div className="banner error" role="alert">
              <CircleAlert size={16} />
              <span>{error}</span>
              <button onClick={() => setBoot((value) => value + 1)}>
                Reconnect
              </button>
              <button
                className="icon"
                aria-label="Dismiss error"
                onClick={() => setError(null)}
              >
                <X size={14} />
              </button>
            </div>
          )}
          {!loaded ? (
            <div className="empty">
              <LoaderCircle className="spin" size={22} />
              <p>Opening your workspace…</p>
            </div>
          ) : <>
            {threads.map((item) => (
              <ThreadWorkspace key={item.id} task={item} active={item.id === selected} update={update} mode={navMode} setMode={setNavMode} shortcuts={shortcuts} />
            ))}
            {!visibleTasks.length && (
            <div className="welcome empty">
              <div className="empty-mark">/h</div>
              <span className="eyebrow">Make a change. Understand it.</span>
              {showArchived ? <h1>No archived threads</h1> : <h1>
                Your work, with room
                <br />
                for the reasoning.
              </h1>}
              <p>
                Point heffatron2000 at a Git project and start a task with your
                existing local agent CLI. Come back to a change brief, a conversation
                beside the diff, and evidence you can inspect.
              </p>
              <p className="start-shortcut">Press <kbd>⌘ N</kbd> or <kbd>Ctrl N</kbd> to start a task.</p>
              <p className="caption">
                Local worktrees · Windows & macOS · No new agent harness
              </p>
            </div>
          )}</>}
        </main>
        </AllTasks.Provider>
      </div>
      {dialog === "new" && (
        <NewTask
          tasks={state.tasks}
          defaultModel={state.settings.model}
          defaultHarness={state.settings.harness}
          close={() => setDialog(null)}
          created={(newTask) => {
            update(newTask);
            setShowArchived(false);
            setSelected(newTask.id);
            setDialog(null);
          }}
        />
      )}
      {dialog === "settings" && (
        <SettingsPanel
          settings={state.settings}
          sidebarRight={sidebarRight}
          setSidebarRight={setSidebarRight}
          close={() => setDialog(null)}
          saved={(settings) =>
            setState((previous) => ({ ...previous, settings }))
          }
        />
      )}
    </>
  );
}

const noProjectValue = "\u0000no-project";
function NewTask({
  close,
  created,
  tasks,
  defaultModel,
  defaultHarness,
}: {
  close: () => void;
  created: (task: Task) => void;
  tasks: Task[];
  /** Default model for defaultHarness only. */
  defaultModel: string | null;
  defaultHarness: string;
}) {
  const projects = [...new Set(tasks.map(task => task.repoPath).filter(Boolean))];
  const { harnesses, error: harnessError } = useHarnesses();
  const [harness, setHarness] = useState(defaultHarness);
  const recentModels = [...new Set([harness === defaultHarness ? defaultModel : null, ...tasks.filter(task => task.harness === harness).map(task => task.model)].filter((model): model is string => !!model))];
  const [models, setModels] = useState<ModelOption[]>([]);
  const [modelError, setModelError] = useState("");
  const [loadingModels, setLoadingModels] = useState(true);
  const [modelRefresh, setModelRefresh] = useState(0);
  const [path, setPath] = useState(projects[0] ?? (desktop ? "" : "/demo/my-project"));
  const [noProject, setNoProject] = useState(false);
  const [branches, setBranches] = useState<ProjectBranch[]>([]);
  const [branchRef, setBranchRef] = useState("");
  const [checkoutMode, setCheckoutMode] = useState<"new" | "reuse">("new");
  const [loadingBranches, setLoadingBranches] = useState(true);
  const [branchError, setBranchError] = useState("");
  const [branchRefresh, setBranchRefresh] = useState(0);
  const [model, setModel] = useState(defaultModel ?? "");
  useEffect(() => {
    // Fall back to the first available harness if the saved default is no longer offered.
    if (harnesses.length && !harnesses.some(item => item.id === harness)) chooseHarness(harnesses[0].id);
  }, [harnesses]);
  function chooseHarness(next: string) {
    setHarness(next);
    setModel(next === defaultHarness ? defaultModel ?? "" : "");
  }
  const [prompt, setPrompt] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [newTask, setNewTask] = useState<Task | null>(null);
  const promptSent = useRef(false);
  useEffect(() => {
    let alive = true;
    setBranches([]); setBranchRef(""); setCheckoutMode("new"); setBranchError(""); setLoadingBranches(true);
    if (noProject) { setLoadingBranches(false); return; }
    const timer = window.setTimeout(() => {
      if (!path.trim()) { setLoadingBranches(false); return; }
      void api.listProjectBranches(path.trim()).then(result => { if (alive) setBranches(result); })
        .catch(reason => { if (alive) setBranchError(errorText(reason)); })
        .finally(() => { if (alive) setLoadingBranches(false); });
    }, 250);
    return () => { alive = false; window.clearTimeout(timer); };
  }, [path, branchRefresh, noProject]);
  useEffect(() => {
    let alive = true;
    setModels([]);
    setModelError("");
    if (!harness) { setLoadingModels(false); return; }
    setLoadingModels(true);
    void api.listModels(harness).then(result => { if (alive) setModels(result); })
      .catch(reason => { if (alive) setModelError(errorText(reason)); })
      .finally(() => { if (alive) setLoadingModels(false); });
    return () => { alive = false; };
  }, [harness, modelRefresh]);
  const modelOptions = [
    { value: "", label: "CLI default", description: "Use your CLI configuration" },
    ...models.map(option => ({ value: option.id, label: option.name, description: `${option.description}${option.isDefault ? " · CLI default" : ""}` })),
    ...recentModels.filter(id => !models.some(option => option.id === id)).map(id => ({ value: id, label: id, description: "Previously configured model" })),
  ];
  const chosenBranch = branches.find(branch => branch.ref === branchRef);
  const reuseUnavailable = checkoutMode === "reuse" && !chosenBranch?.checkoutPath;
  const projectBlocked = !noProject && (!path.trim() || loadingBranches || reuseUnavailable || !!branchError);
  async function submit(event: React.FormEvent) {
    event.preventDefault();
    if (busy || !prompt.trim() || projectBlocked) return;
    setBusy(true);
    setError(null);
    try {
      const title = prompt.trim().split(/\r?\n/, 1)[0].slice(0, 64);
      const task = newTask ?? (await api.createTask(noProject ? "" : path.trim(), title, model.trim() || null, !noProject && branchRef ? { branchRef, checkoutMode } : undefined, harness || undefined));
      setNewTask(task);
      if (prompt.trim() && !promptSent.current) {
        await api.sendMessage(task.id, prompt.trim());
        promptSent.current = true;
      }
      created(await api.refreshTask(task.id));
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Modal
      title="Start a task"
      className="new-task-dialog"
      minimal
      close={() => {
        if (!busy) {
          if (newTask) created(newTask);
          else close();
        }
      }}
    >
      <form className="task-prompt-form" onSubmit={submit} onKeyDown={event => {
        if (event.defaultPrevented || event.nativeEvent.isComposing) return;
        if (event.key === "Enter" && !event.shiftKey && (event.target instanceof HTMLTextAreaElement || event.metaKey || event.ctrlKey)) {
          event.preventDefault();
          if (!event.repeat && !busy) event.currentTarget.requestSubmit();
        }
      }}>
        <label className="task-prompt-label">
          <span className="sr-only">Prompt</span>
          <textarea
            autoFocus
            required
            rows={7}
            value={prompt}
            disabled={busy}
            onChange={(event) => setPrompt(event.target.value)}
            placeholder="Describe a change, ask a question, or explain what you want to build…"
          />
        </label>
        {error && (
          <div role="alert" className="banner error">
            {error}
            {newTask &&
              " Your task was created. Retry sending the prompt or open the task below."}
          </div>
        )}
        <div className="task-prompt-toolbar">
          <SearchSelect label="Project" icon={noProject ? <FileText size={14} aria-hidden="true" /> : <Folder size={14} aria-hidden="true" />} value={noProject ? noProjectValue : path.trim()} options={[
            ...[...new Set([...projects, path.trim()].filter(Boolean))].map(project => ({ value: project, label: project.split(/[\\/]/).filter(Boolean).at(-1) || project, description: project })),
            { value: noProjectValue, label: "No project", description: "Private scratch folder · no Git branch, reviews or diffs" },
          ]} onChange={value => { setNoProject(value === noProjectValue); if (value !== noProjectValue) setPath(value); }} disabled={!!newTask || busy} placeholder="Choose project" footer={desktop && <button type="button" className="quiet search-select-action" disabled={!!newTask || busy} onClick={() => {
            setBusy(true);
            void api.pickProject().then(value => { if (value) { setPath(value); setNoProject(false); } }).catch(failure => setError(errorText(failure))).finally(() => setBusy(false));
          }}><FolderOpen size={14} />Choose another folder…</button>} />
          {!noProject && <SearchSelect label="Branch and checkout" icon={<GitBranch size={14} aria-hidden="true" />} detail={checkoutMode === "reuse" ? "Last checkout" : "New worktree"} value={branchRef} options={[
            { value: "", label: "Current HEAD", description: "Start from the project’s current commit" },
            ...branches.map(branch => ({ value: branch.ref, label: branch.name, description: branch.checkoutPath ? `Existing checkout · ${branch.checkoutPath}` : branch.ref.startsWith("refs/remotes/") ? "Remote-tracking branch · available locally" : "Local branch · no existing checkout" })),
          ]} onChange={value => { setBranchRef(value); setCheckoutMode("new"); }} disabled={!!newTask || busy || loadingBranches || !!branchError || !path.trim()} placeholder={loadingBranches ? "Reading branches…" : branchError ? "Branches unavailable" : "Search branches…"} footer={<>
            <div className="checkout-toggle" role="group" aria-label="Checkout">
              <button type="button" aria-pressed={checkoutMode === "new"} onClick={() => setCheckoutMode("new")}>New worktree</button>
              <button type="button" aria-pressed={checkoutMode === "reuse"} disabled={!chosenBranch?.checkoutPath} onClick={() => setCheckoutMode("reuse")}>Last checkout</button>
            </div>
          </>} />}
          <span className="toolbar-spacer" />
          <SearchSelect label="Agent" icon={<Bot size={14} aria-hidden="true" />} value={harness} options={harnesses.map(item => ({ value: item.id, label: item.name }))} onChange={chooseHarness} disabled={!!newTask || busy || !harnesses.length} placeholder={harnessError ? "Agents unavailable" : "Loading agents…"} />
          <SearchSelect label="Model" icon={<Cpu size={14} aria-hidden="true" />} value={model} options={modelOptions} onChange={setModel} disabled={!!newTask || busy} />
          <button
            className="primary task-send"
            aria-label={newTask ? "Retry prompt" : desktop ? "Start task" : "Start demo task"}
            title={newTask ? "Retry prompt" : "Start task"}
            disabled={busy || !prompt.trim() || projectBlocked}
            type="submit"
          >
            {busy ? <LoaderCircle className="spin" size={15} /> : <ArrowUp size={15} />}
          </button>
        </div>
        {branchError && !noProject && <div className="model-load-error" role="alert"><span>Could not read branches: {branchError}</span><button type="button" className="text-button" onClick={() => setBranchRefresh(value => value + 1)}>Retry branches</button></div>}
        {harnessError && <div className="model-load-error" role="alert"><span>Could not list agents: {harnessError}</span></div>}
        {modelError && <div className="model-load-error" role="status"><span>Could not load models: {modelError}. CLI default and previously configured choices remain available.</span><button type="button" className="text-button" onClick={() => setModelRefresh(value => value + 1)}>Retry models</button></div>}
        <div className="task-prompt-footnote">
          {!desktop && <span>Browser demo · no model or local files connected</span>}
        </div>
        {newTask && <button type="button" className="text-button" disabled={busy} onClick={() => created(newTask)}>Open task without resending</button>}
      </form>
    </Modal>
  );
}

function SettingsPanel({
  settings,
  close,
  saved,
  sidebarRight,
  setSidebarRight,
}: {
  settings: Settings;
  close: () => void;
  saved: (settings: Settings) => void;
  sidebarRight: boolean;
  setSidebarRight: (right: boolean) => void;
}) {
  const { harnesses, error: harnessError } = useHarnesses();
  const [harness, setHarness] = useState(settings.harness);
  const [executables, setExecutables] = useState<Record<string, string>>(settings.executables);
  const [model, setModel] = useState(settings.model ?? "");
  const [diagnostics, setDiagnostics] = useState<Diagnostics | null>(null);
  const [checking, setChecking] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState("");
  useEffect(() => {
    if (harnesses.length && !harnesses.some(item => item.id === harness)) chooseHarness(harnesses[0].id);
  }, [harnesses]);
  function chooseHarness(next: string) {
    setHarness(next);
    // The saved default model belongs to the saved default harness only.
    setModel(next === settings.harness ? settings.model ?? "" : "");
  }
  const check = useCallback(async () => {
    setChecking(true);
    try {
      setDiagnostics(await api.diagnostics());
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setChecking(false);
    }
  }, []);
  useEffect(() => {
    void check();
  }, [check]);
  return (
    <Modal title="Settings" close={close}>
      <ThemeSettings />
      <section className="appearance-settings">
        <label>Sidebar position<select aria-label="Sidebar position" value={sidebarRight ? "right" : "left"} onChange={event => setSidebarRight(event.target.value === "right")}><option value="left">Left</option><option value="right">Right</option></select></label>
      </section>
      <p className="muted">
        heffatron2000 uses the agent CLIs already installed on your machine. No API key
        or hosted runner is added here.
      </p>
      <form
        className="stack"
        onSubmit={(event) => {
          event.preventDefault();
          setSaving(true);
          setError(null);
          setNotice("");
          const paths = Object.fromEntries(Object.entries(executables).map(([id, value]) => [id, value.trim()] as const).filter(([, value]) => value));
          const next: Settings = { harness, executables: paths, model: model.trim() || null };
          void api
            .saveSettings(next)
            .then(async () => {
              saved(next);
              setExecutables(paths);
              setNotice(
                desktop
                  ? "Settings saved."
                  : "Demo settings saved in memory only.",
              );
              await check();
            })
            .catch((failure) => setError(errorText(failure)))
            .finally(() => setSaving(false));
        }}
      >
        <label>
          Default agent
          <select value={harness} onChange={event => chooseHarness(event.target.value)} disabled={!harnesses.length}>
            {!harnesses.length && <option value={harness}>{harnessError ? "Agents unavailable" : "Loading agents…"}</option>}
            {harnesses.map(item => <option key={item.id} value={item.id}>{item.name}</option>)}
          </select>
          {harnessError && <span className="caption warning-text">Could not list agents: {harnessError}</span>}
        </label>
        {harnesses.map(item => (
          <label key={item.id}>
            {item.name} executable <span className="muted">(optional)</span>
            <input
              value={executables[item.id] ?? ""}
              onChange={(event) => setExecutables(current => ({ ...current, [item.id]: event.target.value }))}
              placeholder={item.defaultExecutable}
            />
          </label>
        ))}
        {harnesses.length > 0 && <span className="caption">
          Leave empty to find the CLI on PATH. Use an absolute path if your desktop app cannot find it.
        </span>}
        <label>
          Default model for {harnessName(harnesses, harness)} <span className="muted">(optional)</span>
          <input
            value={model}
            onChange={(event) => setModel(event.target.value)}
            placeholder="Use the CLI default"
          />
        </label>
        <div className="row">
          <button className="primary" disabled={saving || !harness}>
            {saving ? "Saving…" : "Save settings"}
          </button>
          <span className="caption" role="status">
            {notice}
          </span>
        </div>
      </form>
      {error && (
        <p role="alert" className="banner error">
          {error}
        </p>
      )}
      <section className="diagnostics">
        <div className="row between">
          <h3>CLI diagnostics</h3>
          <button
            onClick={() => {
              setError(null);
              void check();
            }}
            disabled={checking}
          >
            <RefreshCw size={13} className={checking ? "spin" : ""} />
            {checking ? "Checking…" : "Check again"}
          </button>
        </div>
        {diagnostics && (
          <>
            <dl>
              <dt>Platform</dt>
              <dd>{diagnostics.platform}</dd>
              <dt>Git</dt>
              <dd>{diagnostics.gitVersion ?? "Not found / unavailable"}</dd>
            </dl>
            {diagnostics.error && (
              <p className="warning-text">{diagnostics.error}</p>
            )}
            {desktop && !diagnostics.gitVersion && (
              <div className="setup-help">
                <p>
                  Install Git, then reopen heffatron2000 so the desktop app picks up
                  your PATH.
                </p>
              </div>
            )}
            {diagnostics.harnesses.map(item => {
              const hint = harnesses.find(info => info.id === item.id)?.setupHint;
              return (
                <section className="harness-diagnostics" key={item.id} aria-label={`${item.name} diagnostics`}>
                  <h4>{item.name}</h4>
                  <dl>
                    <dt>Version</dt>
                    <dd>{item.version ?? "Not found / unavailable"}</dd>
                    <dt>Authentication</dt>
                    <dd>
                      {item.authenticated === true ? (
                        <>
                          <Check size={13} />
                          Signed in {item.accountLabel}
                        </>
                      ) : item.authenticated === false ? (
                        "Not signed in"
                      ) : (
                        "Could not verify"
                      )}
                    </dd>
                  </dl>
                  {item.error && <p className="warning-text">{item.error}</p>}
                  {(item.error || !item.version) && hint && (
                    <div className="setup-help"><p>{hint}</p></div>
                  )}
                </section>
              );
            })}
          </>
        )}
      </section>
    </Modal>
  );
}

createRoot(document.getElementById("root")!).render(<ThemeProvider><App /></ThemeProvider>);

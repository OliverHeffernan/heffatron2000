import {
  lazy,
  Suspense,
  useEffect,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
} from "react";
import { MessageSquareOff } from "lucide-react";
import { api } from "../../lib/api";
import { backgroundEvent, inBackground } from "../../lib/browser";
import { busyReasons } from "../../lib/closeGuard";
import { needsYou, working } from "../../lib/format";
import {
  addTab,
  chatTab,
  findTab,
  panesOf,
  replaceTab,
  selectTab,
  splitPane,
  terminalTab,
  type Layout,
  type WidgetTab,
} from "../../lib/layout";
import type { TabMark, TabStatus } from "../../lib/tabStatus";
import { forgetTabs, publishTabs, type TabInfo } from "../../lib/tabInfo";
import { rememberShell, shellName } from "../../lib/shellName";
import { terminalTabs } from "../../lib/terminalTabs";
import type { Task } from "../../lib/types";
import type { Workspace } from "../../lib/workspaces";
import { ArchivedNotice } from "../app/ArchivedNotice";
import { PaneLayout } from "../panes/PaneLayout";
import { ChatWidget, type OpenThread } from "./ChatWidget";

const TerminalPane = lazy(() => import("../widgets/TerminalPane"));
const BrowserPane = lazy(() => import("../widgets/BrowserPane"));
const MarkdownPane = lazy(() => import("../widgets/MarkdownPane"));

interface WorkspaceViewProps {
  workspace: Workspace;
  setLayout: Dispatch<SetStateAction<Layout>>;
  /** Moves the workspace to the folder one of its terminals went to. */
  setFolder: (folder: string) => void;
  tasks: Task[];
  active: boolean;
  /** Start its tabs even while it is off screen, such as a terminal to type into. */
  awake?: boolean;
  /** Just made: it rises and fades in. */
  entering?: boolean;
  update: (task: Task) => void;
  restore: (taskId: string) => void;
  mode: string;
  setMode: (mode: string) => void;
  focusRequest?: { tabId: string; nonce: number };
}

/** One workspace's panes of terminal and chat tabs. It mounts on first view and stays
 *  mounted, so its terminals keep running while another workspace is on screen. */
export function WorkspaceView(props: WorkspaceViewProps) {
  const { workspace, setLayout, tasks, active, update, restore } = props;
  const [visited, setVisited] = useState(active || !!props.awake);
  useEffect(() => {
    if (active || props.awake) setVisited(true);
  }, [active, props.awake]);
  // A browser tab `ht2 browser` needs mounts the workspace off screen, so its page loads.
  const [backgroundAsks, setBackgroundAsks] = useState(0);
  useEffect(() => {
    const asked = () => setBackgroundAsks((count) => count + 1);
    window.addEventListener(backgroundEvent, asked);
    return () => window.removeEventListener(backgroundEvent, asked);
  }, []);
  useEffect(() => {
    const tabs = panesOf(workspace.layout).flatMap((pane) => pane.tabs);
    if (!visited && tabs.some((tab) => inBackground(tab.id))) setVisited(true);
  }, [workspace.layout, backgroundAsks]);
  const taskOf = (item: WidgetTab) => tasks.find((task) => task.id === item.taskId);
  /** Each terminal tab's foreground program, such as zsh or nvim. */
  const [programs, setPrograms] = useState<Record<string, string>>({});
  /** Each browser tab's page title. */
  const [titles, setTitles] = useState<Record<string, string>>({});
  /** Terminal tabs whose program is producing output by itself. */
  const [busy, setBusy] = useState<Record<string, boolean>>({});
  /** Outcomes and requests each tab shows until it is on screen. */
  const [marks, setMarks] = useState<Record<string, TabMark>>({});
  const mark = (tabId: string, next: TabMark) =>
    setMarks((current) => (current[tabId] === next ? current : { ...current, [tabId]: next }));

  // Tabs on screen: each pane's open tab, while this workspace is showing.
  const onScreen = new Set(
    active ? panesOf(workspace.layout).map((pane) => pane.activeTab) : [],
  );
  const onScreenKey = [...onScreen].join();
  useEffect(() => {
    // Seeing a tab clears what it was showing.
    setMarks((current) => {
      const seen = Object.keys(current).filter((id) => onScreen.has(id));
      if (!seen.length) return current;
      const next = { ...current };
      for (const id of seen) delete next[id];
      return next;
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [onScreenKey, marks]);

  // A chat's turn that ends while it is not on screen marks its tab done, or failed.
  const chatTabs = panesOf(workspace.layout)
    .flatMap((pane) => pane.tabs)
    .filter((item) => item.widget === "chat");
  const previous = useRef(new Map<string, string>());
  useEffect(() => {
    for (const item of chatTabs) {
      const task = taskOf(item);
      if (!task) continue;
      const before = previous.current.get(task.id);
      previous.current.set(task.id, task.status);
      if (!before || !["running", "needsApproval"].includes(before)) continue;
      if (task.status === "idle") mark(item.id, "done");
      if (task.status === "error") mark(item.id, "failed");
    }
  });

  function status(item: WidgetTab): TabStatus | undefined {
    if (item.widget === "chat") {
      const task = taskOf(item);
      // Errors show as "failed" through marks; a question or an approval needs you.
      if (task && task.status !== "error" && needsYou(task)) return "attention";
      if (task && working(task)) return "working";
      return marks[item.id];
    }
    // Something that needs you outranks work that carries on.
    if (marks[item.id] === "attention") return "attention";
    return busy[item.id] ? "working" : marks[item.id];
  }

  /** A terminal starting where tab `from` is: a shell's current folder, or a chat's or
   *  editor's worktree. Without one, it starts in the workspace's folder. */
  async function newTerminal(from?: string | null) {
    const source = from ? findTab(workspace.layout, from)?.item : undefined;
    if (!source) return terminalTab();
    if (source.widget === "terminal" && !source.file) {
      const session = terminalTabs.sessionOf(source.id);
      const state = session ? await api.terminalState(session).catch(() => null) : null;
      return terminalTab(state?.cwd ?? source.cwd);
    }
    return terminalTab(taskOf(source)?.worktreePath || undefined);
  }

  /** Places threads beside chat tab `fromTab`: a tab in its pane, a split to its right,
   *  or a file in Neovim. A thread already open here is shown instead of opened again. */
  function openThreadFrom(fromTab: string): OpenThread {
    const focusTab = (tabId: string) =>
      // After the panes render the tab.
      requestAnimationFrame(() =>
        requestAnimationFrame(() =>
          document
            .getElementById(`widget-${tabId}`)
            ?.querySelector<HTMLElement>(".composer textarea, .messages, [tabindex]")
            ?.focus({ preventScroll: true }),
        ),
      );
    return {
      place(taskId, where) {
        const open = panesOf(workspace.layout)
          .flatMap((pane) => pane.tabs)
          .find((tab) => tab.widget === "chat" && tab.taskId === taskId);
        const item = open ?? chatTab(taskId);
        setLayout((current) => {
          if (open) return selectTab(current, open.id);
          const pane = findTab(current, fromTab)?.pane;
          if (!pane) return addTab(current, item);
          return where === "split"
            ? splitPane(current, pane.id, "right", undefined, item)
            : addTab(current, item, pane.id);
        });
        focusTab(item.id);
      },
      file(taskId, reference) {
        const item: WidgetTab = { ...terminalTab(), file: { ...reference }, taskId };
        setLayout((current) => addTab(current, item, findTab(current, fromTab)?.pane.id));
        focusTab(item.id);
      },
    };
  }

  function label(item: WidgetTab) {
    if (item.widget === "chat") return taskOf(item)?.title ?? "Chat";
    if (item.widget === "browser") return titles[item.id] || hostOf(item.url);
    if (item.widget === "markdown") return item.path!.split(/[\\/]/).at(-1)!;
    if (item.file) return item.file.path.split(/[\\/]/).at(-1)!;
    return programs[item.id] ?? shellName();
  }

  // init.lua sees every tab's name, program and status dot, whatever is on screen.
  useEffect(() => {
    const tabs: Record<string, TabInfo> = {};
    for (const item of panesOf(workspace.layout).flatMap((pane) => pane.tabs)) {
      tabs[item.id] = {
        title: item.name || label(item),
        ...(item.widget === "terminal" && programs[item.id] ? { program: programs[item.id] } : {}),
        ...(status(item) ? { status: status(item) } : {}),
      };
    }
    publishTabs(workspace.id, tabs);
  });
  useEffect(() => () => forgetTabs(workspace.id), [workspace.id]);

  return (
    <div
      className={`workspace-view thread-workspace${props.entering ? " workspace-view-entering" : ""}`}
      hidden={!active}
    >
      {(visited || active) && (
        <PaneLayout
          workspaceId={workspace.id}
          layout={workspace.layout}
          setLayout={setLayout}
          active={active}
          mode={props.mode}
          setMode={props.setMode}
          focusRequest={props.focusRequest}
          label={label}
          status={status}
          busy={(tabs) => busyReasons(tabs, tasks)}
          newTerminal={newTerminal}
          render={(item, openFile, close) => {
            if (item.widget === "browser") {
              return (
                <Suspense fallback={null}>
                  <BrowserPane
                    tabId={item.id}
                    url={item.url!}
                    retitle={(title) =>
                      setTitles((current) =>
                        current[item.id] === title ? current : { ...current, [item.id]: title },
                      )
                    }
                    navigated={(url) =>
                      setLayout((current) => {
                        const found = findTab(current, item.id);
                        if (!found || found.item.url === url) return current;
                        return replaceTab(current, item.id, { ...found.item, url });
                      })
                    }
                  />
                </Suspense>
              );
            }
            if (item.widget === "markdown") {
              return (
                <Suspense fallback={null}>
                  <MarkdownPane
                    path={item.path!}
                    openFile={(reference, folder) => {
                      const path = `${folder}/${reference.path}`;
                      // Another Markdown file replaces this one; anything else opens in Neovim.
                      if (/\.(md|markdown|mdx)$/i.test(reference.path)) {
                        setLayout((current) => replaceTab(current, item.id, { ...item, path }));
                        return;
                      }
                      const file = path.replace(/^.*[\\/]/, "");
                      const tab: WidgetTab = {
                        ...terminalTab(path.slice(0, path.length - file.length - 1)),
                        file: { path: file, ...(reference.line ? { line: reference.line } : {}) },
                      };
                      setLayout((current) => addTab(current, tab, findTab(current, item.id)?.pane.id));
                    }}
                  />
                </Suspense>
              );
            }
            if (item.widget === "terminal") {
              return (
                <Suspense fallback={<p className="caption">Loading terminal…</p>}>
                  <TerminalPane
                    tabId={item.id}
                    root={
                      item.file && item.taskId
                        ? { taskId: item.taskId }
                        : { folder: item.cwd ?? workspace.folder }
                    }
                    file={item.file}
                    exited={close}
                    working={(next) =>
                      setBusy((current) =>
                        !!current[item.id] === next ? current : { ...current, [item.id]: next },
                      )
                    }
                    mark={(next) => mark(item.id, next)}
                    moved={(cwd) => {
                      props.setFolder(cwd);
                      // Saved on the tab so it reopens here; its running shell is kept.
                      setLayout((current) => {
                        const found = findTab(current, item.id);
                        if (!found || found.item.cwd === cwd) return current;
                        return replaceTab(current, item.id, { ...found.item, cwd });
                      });
                    }}
                    rename={(program) =>
                      setPrograms((current) => {
                        if (current[item.id] === program) return current;
                        // A terminal's first program is its shell; new tabs start named after it.
                        if (!(item.id in current) && !item.file) rememberShell(program);
                        return { ...current, [item.id]: program };
                      })
                    }
                  />
                </Suspense>
              );
            }
            const task = taskOf(item);
            if (!task) {
              return (
                <div className="empty">
                  <MessageSquareOff size={20} aria-hidden="true" />
                  <p>This chat's thread is no longer in your history.</p>
                </div>
              );
            }
            return (
              <div className="thread-widget">
                {task.archived && <ArchivedNotice restore={() => restore(task.id)} />}
                <ChatWidget
                  task={task}
                  update={update}
                  openReference={openFile}
                  openThread={openThreadFrom(item.id)}
                />
              </div>
            );
          }}
        />
      )}
    </div>
  );
}

/** A page's host, as a browser tab's name until its title is known. */
function hostOf(url?: string) {
  try {
    return new URL(url ?? "").host || "Browser";
  } catch {
    return "Browser";
  }
}

import { useContext, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { ChevronUp, GitBranch, GitCommitHorizontal, GitPullRequest, Info } from "lucide-react";
import { AllTasks, OpenSubThread, SelectThread } from "../../lib/allTasks";
import { openLink } from "../../lib/browser";
import { interruptible, needsYou, working } from "../../lib/format";
import { useRendered } from "../../lib/luaUi";
import { motionMs } from "../../lib/motion";
import { preference, usePreference } from "../../lib/preferences";
import { useThreadInfo, type ThreadInfo } from "../../lib/threadInfo";
import { CardRows } from "../app/Segments";
import type { Task } from "../../lib/types";
import { subThreadStatus, SubThreadStatusIcon } from "../messages/SubThreadMessage";
import "./ThreadInfoPanel.css";

/** Remembers, for every chat, whether the panel is folded to its chip. */
/** Whether this device folds thread info to a chip. */
const foldedPreference = preference<boolean>({
  key: "thread-info.folded",
  shared: false,
  fallback: false,
  legacy: { key: "thread-info-collapsed", read: (raw) => raw === "1" },
});
/** Narrower panes than this show only the chip. */
const narrowWidth = 560;
/** How long the panel takes to fade out once there is nothing to show; matches the CSS. */
const leaveMs = 180;

const prState: Record<NonNullable<ThreadInfo["pr"]>["state"], string> = {
  open: "Open",
  draft: "Draft",
  merged: "Merged",
  closed: "Closed",
};

const plural = (count: number, word: string) => `${count} ${word}${count === 1 ? "" : "s"}`;

/** A folder's branch, its changes since the default branch and its pull request, as
 *  rows of the thread info panel. Nothing outside a Git repository or before the info
 *  arrives. Also shown for a workspace's folder when its sidebar row is hovered. */
export function ThreadInfoRows({ info }: { info: ThreadInfo | null }) {
  const branch = info?.branch ?? null;
  if (!info || !branch) return null;
  const notes = [
    info.ahead ? `${plural(info.ahead, "commit")} ahead` : "",
    info.untracked ? `${info.untracked} untracked` : "",
  ].filter(Boolean);
  const changed = info.filesChanged > 0 || notes.length > 0;
  const pr = info.pr;
  return (
    <>
      <div className="thread-info-row" title={info.detached ? "Detached HEAD" : branch}>
        {info.detached ? (
          <GitCommitHorizontal size={13} aria-hidden="true" />
        ) : (
          <GitBranch size={13} aria-hidden="true" />
        )}
        <span className="thread-info-branch">{branch}</span>
        {info.detached && <span className="thread-info-faint">detached</span>}
      </div>
      {changed && (
        <div
          className="thread-info-row thread-info-delta"
          title={info.base ? `Compared with ${info.base}, including uncommitted changes` : "Uncommitted changes"}
        >
          {info.filesChanged > 0 && (
            <span>
              <span className="thread-info-added">+{info.added}</span>{" "}
              <span className="thread-info-removed">−{info.removed}</span>
              <span className="thread-info-faint">
                {" · "}
                {plural(info.filesChanged, "file")}
              </span>
            </span>
          )}
          {notes.length > 0 && (
            <span className="thread-info-faint">{notes.join(" · ")}</span>
          )}
        </div>
      )}
      {pr && (
        <div className="thread-info-row">
          <GitPullRequest size={13} aria-hidden="true" />
          <a
            href={pr.url}
            className="thread-info-pr"
            title={`Open pull request #${pr.number}`}
            onClick={(event) => {
              event.preventDefault();
              openLink(pr.url, event);
            }}
          >
            #{pr.number}
          </a>
          <span className={`thread-info-pr-state ${pr.state}`}>{prState[pr.state]}</span>
        </div>
      )}
    </>
  );
}

/** A compact card at the top right of a chat pane with the thread's branch, its changes
 *  since the default branch, its pull request and its sub-threads. Hidden when it has
 *  nothing to show; folded to a chip on request or when the pane is narrow. */
export function ThreadInfoPanel({ task }: { task: Task }) {
  const tasks = useContext(AllTasks);
  const openInModal = useContext(OpenSubThread);
  const selectThread = useContext(SelectThread);
  const openSubThread = openInModal ?? selectThread;
  const busy = interruptible(task);
  const info = useThreadInfo(task.archived ? "" : task.worktreePath, busy, task.device);
  const [folded, fold] = usePreference(foldedPreference);

  const host = useRef<HTMLDivElement>(null);
  const [narrow, setNarrow] = useState(false);
  /** Unfolded by hand while the pane is narrow; the pane's width no longer folds it. */
  const [opened, setOpened] = useState(false);
  useEffect(() => {
    // The layer fills the conversation area; its size is the pane's.
    const layer = host.current?.parentElement;
    if (!layer) return;
    const observer = new ResizeObserver(([entry]) => {
      const { width, height } = entry.contentRect;
      setNarrow(width < narrowWidth);
      // The panel is positioned inside a shell sized to it, so its limits come from here.
      host.current?.style.setProperty("--thread-info-max-width", `${Math.max(0, width - 30)}px`);
      host.current?.style.setProperty("--thread-info-max-height", `${Math.max(0, height - 18)}px`);
    });
    observer.observe(layer);
    return () => observer.disconnect();
  }, []);

  const children = tasks.filter((item) => item.parentId === task.id && !item.archived);
  const workingCount = children.filter((item) => working(item)).length;
  // Failed sub-threads show as failed in the list, not as waiting.
  const waitingCount = children.filter((item) => item.status !== "error" && needsYou(item)).length;
  const branch = info?.branch ?? null;
  /** The rows init.lua's heffatron.ui.chat_card drew; the built-in card until it has. */
  const rows = useRendered()?.chatCards[task.id];

  const present = rows ? rows.length > 0 : !!branch || children.length > 0;
  const collapsed = folded || (narrow && !opened);

  // Stays mounted while it fades out after there stops being anything to show.
  const [lingering, setLingering] = useState(present);
  useEffect(() => {
    if (present) {
      setLingering(true);
      return;
    }
    const timer = window.setTimeout(() => setLingering(false), motionMs(leaveMs));
    return () => window.clearTimeout(timer);
  }, [present]);
  const rendered = present || lingering;

  // Both faces stay rendered, positioned at the shell's top right, and the shell is
  // sized to whichever is showing, so switching animates the size from one to the other.
  const panelRef = useRef<HTMLElement>(null);
  const chipRef = useRef<HTMLButtonElement>(null);
  const [size, setSize] = useState<{ width: number; height: number } | null>(null);
  useLayoutEffect(() => {
    if (!rendered) {
      setSize(null);
      return;
    }
    const measure = () => {
      const face = collapsed ? chipRef.current : panelRef.current;
      if (!face) return;
      const width = face.offsetWidth;
      const height = face.offsetHeight;
      setSize((last) => (last && last.width === width && last.height === height ? last : { width, height }));
    };
    measure();
    const observer = new ResizeObserver(measure);
    if (panelRef.current) observer.observe(panelRef.current);
    if (chipRef.current) observer.observe(chipRef.current);
    return () => observer.disconnect();
  }, [rendered, collapsed]);

  // While fading out, the last contents stay so it never shrinks to an empty box.
  const lastPanel = useRef<ReactNode>(null);
  const lastChip = useRef<ReactNode>(null);

  if (!rendered) return <div ref={host} className="thread-info-host" />;

  if (present) {
    const summary = [
      workingCount ? `${workingCount} working` : "",
      waitingCount ? `${waitingCount} waiting` : "",
    ].filter(Boolean);
    lastChip.current = (
      <>
        {branch ? <GitBranch size={12} aria-hidden="true" /> : <Info size={12} aria-hidden="true" />}
        {workingCount > 0 && <SubThreadStatusIcon status="running" />}
        {summary.length > 0 && <span>{summary.join(" · ")}</span>}
      </>
    );
    lastPanel.current = (
      <>
        <button
          type="button"
          className="icon thread-info-fold"
          aria-label="Hide thread info"
          title="Hide thread info"
          aria-expanded={true}
          onClick={() => {
            fold(true);
            setOpened(false);
            // The panel goes inert, so keep keyboard focus on the chip that replaces it.
            requestAnimationFrame(() => chipRef.current?.focus({ preventScroll: true }));
          }}
        >
          <ChevronUp size={13} aria-hidden="true" />
        </button>
        {rows ? <CardRows rows={rows} select={openSubThread} /> : <ThreadInfoRows info={info} />}
        {!rows && children.length > 0 && (
          <div className="thread-info-subs">
            <div className="thread-info-heading">
              Sub-threads
              <span className="thread-info-faint">
                {workingCount ? `${workingCount} of ${children.length} working` : children.length}
              </span>
            </div>
            <ul>
              {children.map((child) => {
                const { status, text } = subThreadStatus(child);
                return (
                  <li key={child.id}>
                    <button
                      type="button"
                      className="thread-info-sub"
                      title={`Open ${child.title}`}
                      onClick={() => openSubThread(child.id)}
                    >
                      <span className="thread-info-sub-title">{child.title}</span>
                      <span className={`sub-thread-status ${status}`}>
                        <SubThreadStatusIcon status={status} />
                        {text}
                      </span>
                    </button>
                  </li>
                );
              })}
            </ul>
          </div>
        )}
      </>
    );
  }

  const shellClass = [
    "thread-info-shell",
    collapsed ? "folded" : "open",
    present ? "" : "leaving",
  ].filter(Boolean).join(" ");
  return (
    <div ref={host} className="thread-info-host">
      <div
        className={shellClass}
        style={size ? { width: size.width, height: size.height } : undefined}
      >
        <aside ref={panelRef} className="thread-info" aria-label="Thread info" inert={collapsed || !present}>
          {lastPanel.current}
        </aside>
        <button
          ref={chipRef}
          type="button"
          className="thread-info-chip"
          title="Show thread info"
          aria-label="Show thread info"
          aria-expanded={false}
          inert={!collapsed || !present}
          onClick={() => {
            fold(false);
            setOpened(true);
          }}
        >
          {lastChip.current}
        </button>
      </div>
    </div>
  );
}

import type { DeviceState } from "./api";
import { subThreadStatus } from "../components/messages/SubThreadMessage";
import { needsYou, working } from "./format";
import { layoutRegions, type Pane } from "./layout";
import { formatKeys } from "./shortcuts";
import { tabInfo } from "./tabInfo";
import { knownThreadInfo, type ThreadInfo } from "./threadInfo";
import type { Task } from "./types";
import { sidebarOrder, workspaceSummary, type Workspace } from "./workspaces";

/** What init.lua sees of the window, built from what it shows and never from where the
 *  keyboard is: `state` for `heffatron.app.state()` and the status bar's functions, and
 *  `focused` for `heffatron.app.focused()`. */
export interface Screen {
  state: Record<string, unknown>;
  focused: { workspace: string | null; pane: string | null; tab: string | null };
}

interface ScreenInput {
  mode: string;
  chord: string[];
  workspaces: Workspace[];
  active: string;
  /** The focused pane of the workspace on screen, if any. */
  pane?: string;
  tasks: Task[];
  devices: DeviceState[];
  sidebar: { open: boolean; side: string };
}

/** A folder's Git state in snake case, or null before it is known. */
function git(info: ThreadInfo | null) {
  if (!info?.branch) return null;
  return {
    branch: info.branch,
    detached: info.detached,
    base: info.base,
    ahead: info.ahead,
    files_changed: info.filesChanged,
    added: info.added,
    removed: info.removed,
    untracked: info.untracked,
    pr: info.pr,
  };
}

function thread(task: Task, tasks: Task[]) {
  return {
    id: task.id,
    title: task.title,
    status: task.status,
    // As a sub-thread's card shows it, such as "Done" or "Needs approval".
    status_text: subThreadStatus(task).text,
    working: working(task),
    needs_you: needsYou(task),
    approvals: task.approvals.length,
    agent: task.harness,
    model: task.model ?? null,
    effort: task.effort ?? null,
    branch: task.branch,
    worktree: task.worktreePath,
    repo: task.repoPath,
    archived: task.archived,
    parent: task.parentId ?? null,
    subthreads: tasks.filter((item) => item.parentId === task.id).map((item) => item.id),
    created: task.createdAt,
    status_since: task.statusSince ?? null,
    error: task.error,
    git: task.archived ? null : git(knownThreadInfo(task.worktreePath, task.device)),
  };
}

export function screenState(input: ScreenInput): Screen {
  const { workspaces, tasks } = input;
  const order = sidebarOrder(workspaces, tasks).map((item) => item.id);
  const space = workspaces.find((item) => item.id === input.active);
  const panes = space ? layoutRegions(space.layout).filter((region) => "tabs" in region.node) : [];
  const pane = (panes.find((region) => region.node.id === input.pane) ?? panes[0])?.node as Pane | undefined;
  return {
    state: {
      mode: input.mode.toUpperCase(),
      chord: input.chord,
      chord_text: formatKeys(input.chord),
      active: space?.id ?? null,
      sidebar: input.sidebar,
      workspaces: workspaces.map((item) => {
        const summary = workspaceSummary(item, tasks);
        const device = input.devices.find((entry) => entry.key === item.device);
        return {
          id: item.id,
          name: item.name,
          folder: item.folder,
          // The browser demo keeps every workspace on this device, with no key.
          device: device?.name ?? null,
          this_device: item.device === undefined || device?.this === true,
          active: item.id === space?.id,
          order: order.indexOf(item.id) + 1,
          status: summary.status,
          label: summary.label,
          detail: summary.detail,
          git: git(knownThreadInfo(item.folder, item.device)),
          panes: layoutRegions(item.layout)
            .filter((region): region is typeof region & { node: Pane } => "tabs" in region.node)
            .map(({ node, x, y, width, height }) => ({
              id: node.id,
              area: { x, y, width, height },
              active_tab: node.activeTab,
              tabs: node.tabs.map((tab) => {
                const info = tabInfo(item.id, tab.id);
                return {
                  id: tab.id,
                  kind: tab.widget === "terminal" && tab.file ? "editor" : tab.widget,
                  active: tab.id === node.activeTab,
                  title: info?.title ?? null,
                  name: tab.name ?? null,
                  status: info?.status ?? null,
                  program: info?.program ?? null,
                  thread: tab.widget === "chat" ? (tab.taskId ?? null) : null,
                  cwd: tab.widget === "terminal" && !tab.file ? (tab.cwd ?? item.folder) : null,
                  url: tab.url ?? null,
                  file: tab.file?.path ?? null,
                };
              }),
            })),
        };
      }),
      threads: tasks.map((task) => thread(task, tasks)),
    },
    focused: {
      workspace: space?.id ?? null,
      pane: pane?.id ?? null,
      tab: pane?.activeTab ?? null,
    },
  };
}

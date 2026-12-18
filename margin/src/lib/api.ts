import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  AppState,
  Branch,
  CliRequest,
  FileEntry,
  MarkdownFile,
  HarnessInfo,
  MarginApi,
  ModelOption,
  ProjectBranch,
  Snapshot,
  StreamedText,
  Task,
  TerminalEvent,
  ThreadDetails,
} from "./types";
import { demoApi } from "./demo";
import type { ActionResult, AppAction } from "./appActions";
import type { Workspaces } from "./workspaces";

export const desktop = isTauri();
export const desktopApi: MarginApi = {
  getState: () => invoke<AppState>("get_state"),
  listHarnesses: () => invoke<HarnessInfo[]>("list_harnesses"),
  listModels: (harness) => invoke<ModelOption[]>("list_models", { harness }),
  pickProject: () => invoke<string | null>("pick_project"),
  listProjectBranches: (repoPath) => invoke<ProjectBranch[]>("list_project_branches", { repoPath }),
  createTask: (repoPath, title, model = null, options, harness, effort = null) =>
    invoke<Task>("create_task", {
      repoPath,
      title,
      model,
      effort,
      ...(options ? { options } : {}),
      ...(harness ? { harness } : {}),
    }),
  setTaskArchived: (taskId, archived) => invoke<Task>("set_task_archived", { taskId, archived }),
  renameTask: (taskId, title) => invoke<Task>("rename_task", { taskId, title }),
  revealWorktree: (taskId) => invoke("reveal_worktree", { taskId }),
  openWorktreeTerminal: (taskId) => invoke("open_worktree_terminal", { taskId }),
  projectIcons: (repoPaths) => invoke<Record<string, string>>("project_icons", { repoPaths }),
  pickProjectIcon: (repoPath) => invoke<boolean>("pick_project_icon", { repoPath }),
  resetProjectIcon: (repoPath) => invoke("reset_project_icon", { repoPath }),
  threadDetails: (taskId) => invoke<ThreadDetails>("thread_details", { taskId }),
  sendMessage: (taskId, text, attachments = []) =>
    invoke("send_message", { taskId, text, attachments }),
  steerMessage: (taskId, text, attachments = []) =>
    invoke("steer_message", { taskId, text, attachments }),
  provideSecrets: (taskId, values) => invoke("provide_secrets", { taskId, values }),
  setTaskModel: (taskId, model) => invoke<Task>("set_task_model", { taskId, model }),
  captureDiff: (taskId) => invoke("capture_diff", { taskId }),
  interrupt: (taskId) => invoke("interrupt", { taskId }),
  approve: (taskId, approvalId, decision) => invoke("approve", { taskId, approvalId, decision }),
  refreshTask: (taskId) => invoke<Task>("refresh_task", { taskId }),
  listFiles: (taskId, path) => invoke<FileEntry[]>("list_files", { taskId, path }),
  readMarkdown: (path, since) => invoke<MarkdownFile | null>("read_markdown", { path, since }),
  listBranches: (taskId) => invoke<Branch[]>("list_branches", { taskId }),
  compareBranch: (taskId, baseRef) => invoke<Snapshot>("compare_branch", { taskId, baseRef }),
  openTerminal: (root, cols, rows, file, tabId) =>
    invoke<string>("open_terminal", {
      ...root,
      cols,
      rows,
      ...(tabId ? { tabId } : {}),
      ...(file ? { path: file.path, line: file.line ?? 1 } : {}),
    }),
  writeTerminal: (sessionId, data) => invoke("write_terminal", { sessionId, data }),
  terminalState: (sessionId) => invoke("terminal_state", { sessionId }),
  removeCleanWorktrees: (folders, keep) => invoke("remove_clean_worktrees", { folders, keep }),
  resizeTerminal: (sessionId, cols, rows) => invoke("resize_terminal", { sessionId, cols, rows }),
  closeTerminal: (sessionId) => invoke("close_terminal", { sessionId }),
  attachTerminal: (sessionId, cols, rows) => invoke("attach_terminal", { sessionId, cols, rows }),
  detachTerminal: (sessionId) => invoke("detach_terminal", { sessionId }),
  addInlineTerminal: (taskId) => invoke<Task>("add_inline_terminal", { taskId }),
  saveTerminalTranscript: (taskId, messageId, text, styled) =>
    invoke("save_terminal_transcript", { taskId, messageId, text, styled }),
  subscribeTerminal: (listener) =>
    listen<TerminalEvent>("margin://terminal", (event) => listener(event.payload)),
  subscribe: (listener) => listen<Task>("margin://task", (event) => listener(event.payload)),
  subscribeText: (listener) =>
    listen<StreamedText>("margin://text", (event) => listener(event.payload)),
};
export const api = desktop ? desktopApi : demoApi;

/** Delivers `ht2` window requests, including any that arrived before the UI loaded. */
export async function followCliRequests(
  listener: (request: CliRequest) => void,
): Promise<() => void> {
  if (!desktop) return () => {};
  const take = () =>
    invoke<CliRequest[]>("take_cli_requests").then((requests) => requests.forEach(listener));
  const unlisten = await listen("margin://cli", () => {
    void take();
  });
  await take();
  return unlisten;
}

export interface AvailableUpdate {
  version: string;
  currentVersion: string;
}
/** The newer published release, or null when up to date or a development build. */
export const checkForUpdate = () => invoke<AvailableUpdate | null>("check_for_update");
/** Installs the checked update and restarts; false when the user keeps active turns running. */
export const installUpdate = () => invoke<boolean>("install_update");

/** The workspaces as the daemon keeps them, numbered by every change. */
export interface VersionedWorkspaces {
  version: number;
  state: Workspaces;
}
/** The workspaces, which the daemon owns: the window shows them and sends its edits. */
export const workspacesApi = {
  get: () => invoke<VersionedWorkspaces>("workspaces"),
  /** Saves an edit made from version `base`; refused, with the current workspaces, when
   *  another change came first. */
  set: (base: number, state: Workspaces) =>
    invoke<{ accepted: boolean; version: number; state?: Workspaces }>("set_workspaces", {
      base,
      state,
    }),
  follow: (listener: (spaces: VersionedWorkspaces) => void) =>
    listen<VersionedWorkspaces>("margin://workspaces", (event) => listener(event.payload)),
  /** The pane with keyboard focus, which "active" app actions act on. */
  focus: (pane: string | undefined) =>
    desktop ? invoke("focus_pane", { pane: pane ?? null }) : Promise.resolve(),
  /** Applies app actions a Lua function asked for, as checked; answers their results. */
  apply: (actions: AppAction[]) => invoke<ActionResult[]>("apply_actions", { actions }),
};
/** A device in the group and whether it answered, as `ht2 devices` shows it. */
export interface DeviceStatus {
  member: { key: string; name: string; kind: string; address?: string | null; scope: string };
  this: boolean;
  home: boolean;
  welcome?: { version?: string; capabilities: string[] } | null;
  error?: string | null;
}
/** Which computer's daemon the window shows. Another computer's threads, workspaces and
 *  terminals show as this one's do; its files, pages and dialogs are not this window's. */
export const devicesApi = {
  list: () => invoke<DeviceStatus[]>("devices"),
  /** The other computer shown, or null for this one. */
  shown: () =>
    desktop ? invoke<{ key: string; name: string } | null>("shown_device") : Promise.resolve(null),
  /** Shows another computer's daemon, or with null this computer's, then reloads the
   *  window, which fetches everything from it. */
  show: async (key: string | null) => {
    await invoke("show_device", { key });
    window.location.reload();
  },
};
/** Heff, the floating meta-agent: one conversation, outside the thread list. */
export const heffApi = {
  state: () => invoke<Task>("heff_state"),
  send: (text: string) => invoke("send_heff", { text }),
  clear: () => invoke<Task>("clear_heff"),
  /** Heff's saves, including its approval requests. */
  follow: (listener: (task: Task) => void) =>
    listen<Task>("margin://heff", (event) => listener(event.payload)),
};
const attachmentUrls = new Map<string, Promise<string | null>>();
/**
 * A blob URL for an attached image, read once per path and kept for the session. Null in the
 * browser demo, which saves nothing, or when the file is gone.
 */
export function attachmentImageUrl(path: string, mimeType: string): Promise<string | null> {
  if (!desktop) return Promise.resolve(null);
  let url = attachmentUrls.get(path);
  if (!url) {
    url = invoke<ArrayBuffer>("read_attachment", { path }).then(
      (bytes) => URL.createObjectURL(new Blob([bytes], { type: mimeType })),
      () => {
        attachmentUrls.delete(path);
        return null;
      },
    );
    attachmentUrls.set(path, url);
  }
  return url;
}
const imageTypes: Record<string, string> = {
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  gif: "image/gif",
  webp: "image/webp",
  svg: "image/svg+xml",
};
/** The local file an image source in a message names: a file:// URL or an absolute path
 *  to an image the app shows, else null, such as for a web address. */
export function localImagePath(src: string): string | null {
  let path = src;
  if (/^file:\/\//i.test(src)) {
    try {
      path = decodeURIComponent(new URL(src).pathname);
    } catch {
      return null;
    }
    // file:///C:/x.png has the path /C:/x.png.
    if (/^\/[A-Za-z]:\//.test(path)) path = path.slice(1);
  } else if (!src.startsWith("/") && !/^[A-Za-z]:[\\/]/.test(src)) {
    return null;
  }
  const extension = path.split(".").pop()?.toLowerCase() ?? "";
  return imageTypes[extension] ? path : null;
}
const localUrls = new Map<string, Promise<string | null>>();
/** A blob URL for an image file anywhere on disk, read once per path and kept for the
 *  session. Null in the browser demo, or when it is gone or not an image. */
export function localImageUrl(path: string): Promise<string | null> {
  if (!desktop) return Promise.resolve(null);
  let url = localUrls.get(path);
  if (!url) {
    const type = imageTypes[path.split(".").pop()?.toLowerCase() ?? ""];
    url = invoke<ArrayBuffer>("read_local_image", { path }).then(
      (bytes) => URL.createObjectURL(new Blob([bytes], { type })),
      () => {
        localUrls.delete(path);
        return null;
      },
    );
    localUrls.set(path, url);
  }
  return url;
}

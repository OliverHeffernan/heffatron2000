import { invoke, isTauri } from "@tauri-apps/api/core";
import { homeDir } from "@tauri-apps/api/path";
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
/** The app on an iPhone or iPad, which runs no daemon: it pairs into the group and
 *  reaches the computers' daemons over the tailnet. iPadOS reports itself as a Mac, so
 *  touch support tells them apart. */
export const mobile =
  desktop &&
  (/iPhone|iPad|iPod/.test(navigator.userAgent) ||
    (navigator.userAgent.includes("Macintosh") && navigator.maxTouchPoints > 1));
/** The folder new workspaces start in: this computer's home, or on a phone, which has no
 *  folders of its own, the home folder on the daemon's computer. */
export const homeFolder = () => (desktop && !mobile ? homeDir() : Promise.resolve("~"));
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
  readMarkdown: (path, since, device) =>
    invoke<MarkdownFile | null>("read_markdown", { path, since, device }),
  listBranches: (taskId) => invoke<Branch[]>("list_branches", { taskId }),
  compareBranch: (taskId, baseRef) => invoke<Snapshot>("compare_branch", { taskId, baseRef }),
  openTerminal: (root, cols, rows, file, tabId, device) =>
    invoke<string>("open_terminal", {
      ...root,
      cols,
      rows,
      device,
      ...(tabId ? { tabId } : {}),
      ...(file ? { path: file.path, line: file.line ?? 1 } : {}),
    }),
  writeTerminal: (sessionId, data) => invoke("write_terminal", { sessionId, data }),
  terminalState: (sessionId) => invoke("terminal_state", { sessionId }),
  removeCleanWorktrees: (folders, keep, device) =>
    invoke("remove_clean_worktrees", { folders, keep, device }),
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

/** One device's workspaces as its daemon keeps them, numbered by every change. */
export interface DeviceWorkspaces {
  device: string;
  version: number;
  state: Workspaces;
}
/** The workspaces, which each device's daemon owns: the window shows every device's and
 *  sends its edits to the device they belong to. */
export const workspacesApi = {
  /** Every reachable device's, this computer's first. */
  get: () => invoke<DeviceWorkspaces[]>("workspaces"),
  /** Saves an edit to `device`'s, made from version `base`; refused, with the current
   *  workspaces, when another change came first. */
  set: (device: string, base: number, state: Workspaces) =>
    invoke<{ accepted: boolean; version: number; state?: Workspaces }>("set_workspaces", {
      device,
      base,
      state,
    }),
  follow: (listener: (spaces: DeviceWorkspaces) => void) =>
    listen<DeviceWorkspaces>("margin://workspaces", (event) => listener(event.payload)),
  /** The pane with keyboard focus, on `device`, which "active" app actions act on. */
  focus: (pane: string | undefined, device: string | undefined) =>
    desktop ? invoke("focus_pane", { pane: pane ?? null, device }) : Promise.resolve(),
  /** Applies app actions a Lua function asked for, as `device` checked them; answers
   *  their results. */
  apply: (actions: AppAction[], device: string | undefined) =>
    invoke<ActionResult[]>("apply_actions", { actions, device }),
};
/** A daemon in the group (`ht2 pair`), as the window reaches it. */
export interface DeviceState {
  key: string;
  name: string;
  /** This computer's daemon. */
  this: boolean;
  connected: boolean;
  /** Why it cannot be reached, while it cannot. */
  error: string | null;
}
/** Every computer's daemon the window shows workspaces from: this computer's first. */
export const devicesApi = {
  list: () => (desktop ? invoke<DeviceState[]>("devices") : Promise.resolve<DeviceState[]>([])),
  /** Joins the group with a code from `ht2 pair`, on a phone or tablet, as `name`. */
  pair: (code: string, name: string) => invoke("pair_device", { code, name }),
  /** Told when a device connects, loses its connection, or joins or leaves the group. */
  follow: (listener: () => void) => listen("margin://devices", () => listener()),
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
export function attachmentImageUrl(
  path: string,
  mimeType: string,
  device?: string,
): Promise<string | null> {
  if (!desktop) return Promise.resolve(null);
  const key = `${device ?? ""}\n${path}`;
  let url = attachmentUrls.get(key);
  if (!url) {
    url = invoke<ArrayBuffer>("read_attachment", { path, device }).then(
      (bytes) => URL.createObjectURL(new Blob([bytes], { type: mimeType })),
      () => {
        attachmentUrls.delete(key);
        return null;
      },
    );
    attachmentUrls.set(key, url);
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
export function localImageUrl(path: string, device?: string): Promise<string | null> {
  if (!desktop) return Promise.resolve(null);
  const key = `${device ?? ""}\n${path}`;
  let url = localUrls.get(key);
  if (!url) {
    const type = imageTypes[path.split(".").pop()?.toLowerCase() ?? ""];
    url = invoke<ArrayBuffer>("read_local_image", { path, device }).then(
      (bytes) => URL.createObjectURL(new Blob([bytes], { type })),
      () => {
        localUrls.delete(key);
        return null;
      },
    );
    localUrls.set(key, url);
  }
  return url;
}

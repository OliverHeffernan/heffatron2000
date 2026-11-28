import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { AppState, Branch, Diagnostics, FileEntry, HarnessInfo, MarginApi, ModelOption, ProjectBranch, Snapshot, Task, TerminalEvent } from "./types";
import { demoApi } from "./demo";
import { defaultShortcuts, parseShortcuts, type ShortcutMap } from "./shortcuts";

export const desktop = isTauri();
export const desktopApi: MarginApi = {
  getState: () => invoke<AppState>("get_state"),
  diagnostics: () => invoke<Diagnostics>("diagnostics"),
  listHarnesses: () => invoke<HarnessInfo[]>("list_harnesses"),
  listModels: (harness) => invoke<ModelOption[]>("list_models", { harness }),
  pickProject: () => invoke<string | null>("pick_project"),
  saveSettings: (settings) => invoke("save_settings", { settings }),
  listProjectBranches: (repoPath) => invoke<ProjectBranch[]>("list_project_branches", { repoPath }),
  createTask: (repoPath, title, model = null, options, harness) =>
    invoke<Task>("create_task", { repoPath, title, model, ...(options ? { options } : {}), ...(harness ? { harness } : {}) }),
  setTaskArchived: (taskId, archived) => invoke<Task>("set_task_archived", { taskId, archived }),
  sendMessage: (taskId, text) => invoke("send_message", { taskId, text }),
  captureReview: (taskId) => invoke("capture_review", { taskId }),
  interrupt: (taskId) => invoke("interrupt", { taskId }),
  approve: (taskId, approvalId, decision) =>
    invoke("approve", { taskId, approvalId, decision }),
  refreshTask: (taskId) => invoke<Task>("refresh_task", { taskId }),
  listFiles: (taskId, path) => invoke<FileEntry[]>("list_files", { taskId, path }),
  listBranches: (taskId) => invoke<Branch[]>("list_branches", { taskId }),
  compareBranch: (taskId, baseRef) => invoke<Snapshot>("compare_branch", { taskId, baseRef }),
  openTerminal: (taskId, cols, rows, file) => invoke<string>("open_terminal", { taskId, cols, rows, ...(file ? { path: file.path, line: file.line ?? 1 } : {}) }),
  writeTerminal: (sessionId, data) => invoke("write_terminal", { sessionId, data }),
  resizeTerminal: (sessionId, cols, rows) => invoke("resize_terminal", { sessionId, cols, rows }),
  closeTerminal: (sessionId) => invoke("close_terminal", { sessionId }),
  subscribeTerminal: (listener) => listen<TerminalEvent>("margin://terminal", (event) => listener(event.payload)),
  subscribe: (listener) =>
    listen<Task>("margin://task", (event) => listener(event.payload)),
};
export const api = desktop ? desktopApi : demoApi;

export async function loadShortcutMap(): Promise<ShortcutMap> {
  if (!desktop) return defaultShortcuts;
  return parseShortcuts(await invoke<string>("load_shortcuts"));
}

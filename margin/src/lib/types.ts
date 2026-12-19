export type TaskStatus =
  "idle" | "running" | "asking" | "needsApproval" | "error" | "interrupted";
export interface Message {
  id: string;
  role: "user" | "assistant" | "tool" | "system" | "subthread" | "thread" | "terminal";
  /** For role "terminal": the inline terminal's transcript, commands and output as shown. */
  text: string;
  /** For role "terminal": the transcript with its colours and attributes as SGR escape
   * sequences, shown when a reopened chat restores the terminal. */
  styled?: string;
  /** For role "terminal": how many UTF-8 bytes of the transcript the agent already has. */
  delivered?: number;
  /** For role "thread": the ID of the thread that sent this message. */
  from?: string;
  createdAt: string;
  /** Files the user attached to this message. */
  attachments?: Attachment[];
}
/** A file attached to a message, saved in the app's data folder outside the checkout. */
export interface Attachment {
  name: string;
  path: string;
  mimeType: string;
  size: number;
}
/** A file being attached to a new message. `data` is its contents in base64. */
export interface NewAttachment {
  name: string;
  mimeType: string;
  data: string;
}
export interface Hunk {
  id: string;
  file: string;
  header: string;
  diff: string;
}
export interface ChangedFile {
  path: string;
  status: string;
  untracked: boolean;
  binary: boolean;
  omitted: boolean;
}
export interface MarkdownFile {
  text: string;
  /** When the file last changed, in milliseconds since the Unix epoch. */
  modified: number;
}
export interface Snapshot {
  id: string;
  createdAt: string;
  fingerprint: string;
  baseCommit: string;
  diff: string;
  hunks: Hunk[];
  files: ChangedFile[];
  stale: boolean;
}
export interface Evidence {
  id: string;
  command: string;
  cwd: string;
  exitCode: number | null;
  output: string;
  startedAt: string;
  finishedAt: string | null;
  snapshotId: string | null;
  stale: boolean;
}
export interface Approval {
  id: string;
  method: string;
  command: string;
  cwd: string;
  reason: string;
  details: string;
}
export interface Task {
  id: string;
  title: string;
  archived: boolean;
  model?: string | null;
  /** Reasoning level; missing or null uses the CLI default. */
  effort?: string | null;
  harness: string;
  /** Set on sub-threads, which appear inside their parent's chat instead of the sidebar. */ parentId?:
    string | null;
  repoPath: string;
  worktreePath: string;
  branch: string;
  threadId: string | null;
  status: TaskStatus;
  /** When the thread entered its current status; missing for older threads. */
  statusSince?: string | null;
  messages: Message[];
  /** Empty in the desktop app, which keeps saved diffs and command output out of the window. */
  snapshots: Snapshot[];
  evidence: Evidence[];
  approvals: Approval[];
  error: string | null;
  createdAt: string;
  /** Heff only: the terminal tabs Heff opened, the only ones it may type into. */
  ownedTerminals?: string[];
  /** The key of the device whose daemon runs the thread; missing in the browser demo. */
  device?: string;
}
/** A local agent CLI the backend can drive. The frontend treats ids as opaque. */
export interface HarnessInfo {
  id: string;
  name: string;
  defaultExecutable: string;
  setupHint: string;
  /** Standalone SVG markup for the provider's mark. */ icon: string;
}
/** harness is the default for new threads; executables maps harness id to a path (missing key = defaultExecutable); model applies to the default harness. */
export interface Settings {
  harness: string;
  executables: Record<string, string>;
  model: string | null;
}
export interface AppState {
  tasks: Task[];
  settings: Settings;
}
export interface Branch {
  name: string;
  ref: string;
}
export interface ProjectBranch extends Branch {
  checkoutPath: string | null;
}
export interface CreateTaskOptions {
  branchRef: string;
  checkoutMode: "new" | "reuse";
}
export interface FileEntry {
  name: string;
  path: string;
  directory: boolean;
}
/** id is the CLI's selectable model slug, not its internal catalog identifier. */
export interface ModelOption {
  id: string;
  name: string;
  description: string;
  isDefault: boolean;
  /** Reasoning levels the model accepts; empty when it has none. */
  efforts: string[];
  defaultEffort: string | null;
}
/** A window request from the `ht2` command. A newPrompt project of "" means no project. */
/** Asked of the window by `ht2`: show a thread as a chat tab, in place of the app terminal
 *  `ht2` ran in, or else in the workspace for `folder`. */
/** What the daemon asks of the window, which only a window can do. */
export type CliRequest =
  /** Workspaces changed by app actions: show `focus`, keep `background` tabs from taking
   *  the keyboard, and start the terminals of the `wake` workspaces to type into them. */
  | {
      command: "applied";
      focus: { workspaceId: string; tabId: string } | null;
      background: string[];
      wake: string[];
      /** The panes a batch of Heff's touched. */
      heffPanes: string[] | null;
      clearHeff: boolean;
      raise: boolean;
    }
  /** `ht2 browser` needs tab `tab`'s page: load it, hidden if it is off screen. */
  | { command: "loadBrowser"; tab: string }
  /** Built-in palette commands a scheduled job asked for. */
  | { command: "commands"; ids: string[] }
  /** Something went wrong with no one watching, such as a scheduled job failing. */
  | { command: "notice"; text: string };
/** Where a terminal runs: a thread's worktree, or a workspace folder. */
export type TerminalRoot = { taskId: string } | { folder: string };
/** Reply text a running turn streamed into one of a thread's messages. */
export interface StreamedText {
  taskId: string;
  messageId: string;
  text: string;
}
export interface TerminalScreen {
  data: number[];
  offset: number;
  cols: number;
  rows: number;
}

export interface TerminalEvent {
  sessionId: string;
  /** Bytes of output before `data`. */
  offset: number;
  data: number[];
  exited: boolean;
  exitCode: number | null;
}

/** A thread's Git and pull request state, for the sidebar's hover card. */
export interface ThreadDetails {
  ahead: number | null;
  behind: number | null;
  upstream: string | null;
  staged: number;
  unstaged: number;
  untracked: number;
  pullRequest: {
    number: number;
    state: string;
    url: string;
    checks: "passing" | "failing" | "pending" | null;
  } | null;
  error: string | null;
}
/** Desktop commands are implemented by the Rust host. Browser preview uses explicit demo data. */
export interface MarginApi {
  getState(): Promise<AppState>;
  listHarnesses(): Promise<HarnessInfo[]>;
  listModels(harness: string): Promise<ModelOption[]>;
  pickProject(): Promise<string | null>;
  listProjectBranches(repoPath: string): Promise<ProjectBranch[]>;
  createTask(
    repoPath: string,
    title: string,
    model?: string | null,
    options?: CreateTaskOptions,
    harness?: string,
    effort?: string | null,
  ): Promise<Task>;
  setTaskArchived(taskId: string, archived: boolean): Promise<Task>;
  renameTask(taskId: string, title: string): Promise<Task>;
  /** Shows the thread's worktree in Finder, Explorer or the file manager. */
  revealWorktree(taskId: string): Promise<void>;
  /** Opens the thread's worktree in the user's terminal app. */
  openWorktreeTerminal(taskId: string): Promise<void>;
  /** Custom icons by project path; projects without one are left out. */
  projectIcons(repoPaths: string[]): Promise<Record<string, string>>;
  /** Asks for an image to use as the project's icon; false when cancelled. */
  pickProjectIcon(repoPath: string): Promise<boolean>;
  resetProjectIcon(repoPath: string): Promise<void>;
  threadDetails(taskId: string): Promise<ThreadDetails>;
  sendMessage(taskId: string, text: string, attachments?: NewAttachment[]): Promise<void>;
  /** Saves the secrets the latest reply asked for and starts a turn with their file paths. */
  provideSecrets(taskId: string, values: Record<string, string>): Promise<void>;
  /** Adds a message to the thread's running turn, which reads it as soon as it can. */
  steerMessage(taskId: string, text: string, attachments?: NewAttachment[]): Promise<void>;
  /** Chooses the model for the thread's next turns; null uses the CLI default. */
  setTaskModel(taskId: string, model: string | null): Promise<Task>;
  /** Saves the worktree's current changes as the thread's latest diff. */
  captureDiff(taskId: string): Promise<void>;
  interrupt(taskId: string): Promise<void>;
  approve(taskId: string, approvalId: string, decision: "accept" | "decline"): Promise<void>;
  refreshTask(taskId: string): Promise<Task>;
  listFiles(taskId: string, path: string): Promise<FileEntry[]>;
  /** A Markdown file's text, or null when it has not changed since `since`, the
   *  `modified` of the last read. */
  readMarkdown(path: string, since?: number | null, device?: string): Promise<MarkdownFile | null>;
  listBranches(taskId: string): Promise<Branch[]>;
  compareBranch(taskId: string, baseRef: string): Promise<Snapshot>;
  openTerminal(
    root: TerminalRoot,
    cols: number,
    rows: number,
    file?: { path: string; line?: number },
    /** The tab showing it, so app actions can type into it. */
    tabId?: string,
    /** The device of the workspace it opens in. */
    device?: string,
  ): Promise<string>;
  writeTerminal(sessionId: string, data: string): Promise<void>;
  /** Removes the clean Git worktrees `folders` are in, except ones holding a `keep`
   *  folder or a running thread; returns the worktrees removed. */
  removeCleanWorktrees(folders: string[], keep: string[], device?: string): Promise<string[]>;
  /** The shell's current folder, whether a command runs in its foreground, and that
   *  foreground program's name, such as zsh or nvim. */
  terminalState(
    sessionId: string,
  ): Promise<{ cwd: string | null; busy: boolean; program: string | null }>;
  resizeTerminal(sessionId: string, cols: number, rows: number): Promise<void>;
  closeTerminal(sessionId: string): Promise<void>;
  /** Shows a running terminal at this size: its screen as bytes that redraw it, and the
   *  output offset they cover. Later output follows as terminal events. */
  attachTerminal(sessionId: string, cols: number, rows: number): Promise<TerminalScreen>;
  /** Stops showing a terminal, which keeps running. */
  detachTerminal(sessionId: string): Promise<void>;
  /** Adds an inline terminal to the chat; its transcript reaches the agent with the next turn. */
  addInlineTerminal(taskId: string): Promise<Task>;
  saveTerminalTranscript(taskId: string, messageId: string, text: string, styled?: string): Promise<void>;
  subscribeTerminal(listener: (event: TerminalEvent) => void): Promise<() => void>;
  subscribe(listener: (task: Task) => void): Promise<() => void>;
  /** Reply text as it streams, between the thread's saved copies. */
  subscribeText(listener: (text: StreamedText) => void): Promise<() => void>;
}

export type TaskStatus =
  "idle" | "running" | "reviewing" | "asking" | "needsApproval" | "error" | "interrupted";
export interface Message {
  id: string;
  role: "user" | "assistant" | "tool" | "system" | "subthread" | "thread" | "terminal";
  /** For role "terminal": the inline terminal's transcript, commands and output as shown. */
  text: string;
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
export interface ReviewStep {
  id: string;
  title: string;
  explanation: string;
  hunkIds: string[];
  risks: string[];
}
export interface Review {
  summary: string;
  steps: ReviewStep[];
  limitations: string[];
}
export interface Snapshot {
  id: string;
  createdAt: string;
  fingerprint: string;
  baseCommit: string;
  diff: string;
  hunks: Hunk[];
  files: ChangedFile[];
  review: Review | null;
  stale: boolean;
  reviewError: string | null;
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
export interface StepConversation {
  snapshotId: string;
  stepId: string;
  messages: Message[];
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
  messages: Message[];
  snapshots: Snapshot[];
  conversations: StepConversation[];
  evidence: Evidence[];
  approvals: Approval[];
  error: string | null;
  createdAt: string;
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
export type CliRequest =
  | {
      command: "newPrompt";
      project: string | null;
      prompt: string;
      /** Preselect this branch's existing checkout. */ branch: string | null;
    }
  | { command: "open"; taskId: string; file: string | null; line: number | null };
export interface TerminalEvent {
  sessionId: string;
  data: number[];
  exited: boolean;
  exitCode: number | null;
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
  sendMessage(taskId: string, text: string, attachments?: NewAttachment[]): Promise<void>;
  /** Adds a message to the thread's running turn, which reads it as soon as it can. */
  steerMessage(taskId: string, text: string, attachments?: NewAttachment[]): Promise<void>;
  /** Chooses the model for the thread's next turns; null uses the CLI default. */
  setTaskModel(taskId: string, model: string | null): Promise<Task>;
  captureReview(taskId: string): Promise<void>;
  interrupt(taskId: string): Promise<void>;
  approve(taskId: string, approvalId: string, decision: "accept" | "decline"): Promise<void>;
  refreshTask(taskId: string): Promise<Task>;
  listFiles(taskId: string, path: string): Promise<FileEntry[]>;
  listBranches(taskId: string): Promise<Branch[]>;
  compareBranch(taskId: string, baseRef: string): Promise<Snapshot>;
  openTerminal(
    taskId: string,
    cols: number,
    rows: number,
    file?: { path: string; line?: number },
  ): Promise<string>;
  writeTerminal(sessionId: string, data: string): Promise<void>;
  resizeTerminal(sessionId: string, cols: number, rows: number): Promise<void>;
  closeTerminal(sessionId: string): Promise<void>;
  /** Adds an inline terminal to the chat; its transcript reaches the agent with the next turn. */
  addInlineTerminal(taskId: string): Promise<Task>;
  saveTerminalTranscript(taskId: string, messageId: string, text: string): Promise<void>;
  subscribeTerminal(listener: (event: TerminalEvent) => void): Promise<() => void>;
  subscribe(listener: (task: Task) => void): Promise<() => void>;
}

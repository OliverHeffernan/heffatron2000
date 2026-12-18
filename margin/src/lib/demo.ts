import type {
  AppState,
  HarnessInfo,
  MarginApi,
  Message,
  ModelOption,
  NewAttachment,
  ProjectBranch,
  Snapshot,
  Task,
} from "./types";
import type { ThreadInfo } from "./threadInfo";

// Illustrative harnesses only: the browser demo never queries an installed CLI.
import codexIcon from "../../src-tauri/icons/agents/codex.svg?raw";
import claudeIcon from "../../src-tauri/icons/agents/claude.svg?raw";

const demoHarnesses: HarnessInfo[] = [
  {
    id: "demo-codex",
    name: "Codex (demo)",
    defaultExecutable: "codex",
    setupHint:
      "Browser demo only. In the desktop app, install this CLI and sign in from your terminal.",
    icon: codexIcon,
  },
  {
    id: "demo-claude",
    name: "Claude Code (demo)",
    defaultExecutable: "claude",
    setupHint:
      "Browser demo only. In the desktop app, install this CLI and sign in from your terminal.",
    icon: claudeIcon,
  },
];
const demoModels: Record<string, ModelOption[]> = {
  "demo-codex": [
    {
      id: "demo/simulated-default",
      name: "Simulated default model",
      description: "Browser demo only. No installed CLI or model is queried.",
      isDefault: true,
      efforts: ["low", "medium", "high"],
      defaultEffort: "medium",
    },
    {
      id: "demo/simulated-alternative",
      name: "Simulated alternative model",
      description: "Illustrative choice only. No model calls run in this demo.",
      isDefault: false,
      efforts: ["low", "medium", "high", "xhigh"],
      defaultEffort: null,
    },
  ],
  "demo-claude": [
    {
      id: "demo/simulated-balanced",
      name: "Simulated balanced model",
      description: "Browser demo only. No installed CLI or model is queried.",
      isDefault: true,
      efforts: ["low", "medium", "high"],
      defaultEffort: "medium",
    },
    {
      id: "demo/simulated-fast",
      name: "Simulated fast model",
      description: "Illustrative choice only. No model calls run in this demo.",
      isDefault: false,
      efforts: [],
      defaultEffort: null,
    },
    {
      id: "demo/simulated-deep",
      name: "Simulated deep model",
      description: "Illustrative choice only. No model calls run in this demo.",
      isDefault: false,
      efforts: ["low", "medium", "high", "xhigh"],
      defaultEffort: null,
    },
  ],
};
const defaultHarness = demoHarnesses[0].id;
const demoHarnessName = (harness: string) =>
  demoHarnesses.find((item) => item.id === harness)?.name ?? harness;

export type DemoExample =
  "finished" | "artifacts" | "diagrams" | "secrets" | "threads" | "subthreads" | "failed" | "stale" | "approval" | "empty";
const now = () => new Date().toISOString();
let sequence = 0;
const id = () => `demo-${++sequence}`;
/** Attachments as the demo pretends to save them; nothing is written anywhere. */
const demoAttachments = (attachments: NewAttachment[]) =>
  attachments.map((file) => ({
    name: file.name,
    path: `/demo/attachments/${file.name}`,
    mimeType: file.mimeType,
    size: Math.floor((file.data.length * 3) / 4),
  }));
/** `from` is the sending thread's ID, for messages delivered from another thread. */
const message = (role: Message["role"], text: string, from?: string): Message => ({
  id: id(),
  role,
  text,
  createdAt: now(),
  ...(from ? { from } : {}),
});
const hunks = [
  {
    id: "policy",
    file: "src/http/retry-policy.ts",
    header: "@@ -8,3 +8,4 @@",
    diff: ' export function canRetry(method: string, status: number) {\n-  return status >= 500;\n+  return ["GET", "HEAD"].includes(method.toUpperCase())\n+    && [429, 502, 503, 504].includes(status);\n }',
  },
  {
    id: "request",
    file: "src/http/request.ts",
    header: "@@ -27,3 +27,3 @@",
    diff: ' const response = await fetch(url, options);\n-if (response.status >= 500) {\n+if (canRetry(options.method ?? "GET", response.status)) {\n   return retryWithinBudget(url, options, attempt + 1);',
  },
  {
    id: "tests",
    file: "src/http/retry-policy.test.ts",
    header: "@@ -14,0 +14,6 @@",
    diff: '+it("retries GET on 503", () => {\n+  expect(canRetry("GET", 503)).toBe(true);\n+});\n+it("does not retry POST on 503", () => {\n+  expect(canRetry("POST", 503)).toBe(false);\n+});',
  },
  {
    id: "negative",
    file: "src/http/retry-policy.test.ts",
    header: "@@ -20,0 +20,3 @@",
    diff: '+it("does not retry GET on 400", () => {\n+  expect(canRetry("GET", 400)).toBe(false);\n+});',
  },
];
function snapshot(): Snapshot {
  return {
    id: id(),
    createdAt: now(),
    fingerprint: "illustrative-retry-patch",
    baseCommit: "demo-base",
    stale: false,
    hunks: structuredClone(hunks),
    files: [...new Set(hunks.map((h) => h.file))].map((path) => ({
      path,
      status: "modified",
      untracked: false,
      binary: false,
      omitted: false,
    })),
    diff: hunks.map((h) => `diff --git a/${h.file} b/${h.file}\n${h.header}\n${h.diff}`).join("\n"),
  };
}
function example(kind: DemoExample): Task[] {
  if (kind === "empty") return [];
  if (kind === "artifacts") {
    const task = example("finished")[0];
    task.messages = [
      message("user", "Show the retry rules as an inline HTML artifact."),
      message(
        "assistant",
        `Here is an **illustrative HTML artifact**, not a live model result. Reads retry within the existing budget; writes are never automatically replayed.\n\n\`\`\`html-artifact
<style>
main{max-width:720px}
small{color:var(--accent);letter-spacing:.12em;text-transform:uppercase}
h1{font-size:26px;letter-spacing:-.04em;margin:8px 0 6px}
p{color:var(--muted);margin:0 0 20px;line-height:1.6}
table{width:100%;border-collapse:collapse;text-align:left;font-size:13px}
th{color:var(--muted);font-weight:500}td,th{padding:11px 8px;border-bottom:1px solid var(--border)}
td:last-child{color:var(--accent)}tr:last-child td:last-child{color:#efbc98}
</style>
<main>
<small>Illustrative policy · not execution evidence</small>
<h1>Retry reads. Never replay writes.</h1>
<p>One explicit boundary, with the existing backoff budget unchanged.</p>
<table><thead><tr><th>Request</th><th>Response</th><th>Decision</th></tr></thead>
<tbody><tr><td>GET / HEAD</td><td>429, 502, 503, 504</td><td>Retry within budget</td></tr>
<tr><td>GET / HEAD</td><td>Other status</td><td>No automatic retry</td></tr>
<tr><td>POST / PUT / DELETE</td><td>Any status</td><td>Do not replay</td></tr></tbody></table>
</main>
\`\`\`\n\nUse **Source** to inspect the HTML. The preview cannot run scripts, load external resources, or access your files.`,
      ),
    ];
    return [task];
  }
  if (kind === "diagrams") {
    const task = example("finished")[0];
    task.messages = [
      message("user", "How does a retried request flow through the client?"),
      message(
        "assistant",
        `**Illustrative reply**, not a live model result. A read is retried within the budget; a write is never replayed.

\`\`\`mermaid
flowchart LR
  Request[Send request] --> Ok{2xx?}
  Ok -->|yes| Done([Return response])
  Ok -->|no| Read{GET or HEAD?}
  Read -->|yes| Budget{Budget left?}
  Budget -->|yes| Wait[Back off] --> Request
  Read -->|no| Fail([Surface error])
  Budget -->|no| Fail
\`\`\`

The decision lives in one function:

\`\`\`ts
// Only idempotent reads are retried, and only for transient statuses.
export function shouldRetry(method: string, status: number, attempt: number): boolean {
  const transient = [429, 502, 503, 504].includes(status);
  return ["GET", "HEAD"].includes(method) && transient && attempt < MAX_ATTEMPTS;
}
\`\`\`

Its limits are configurable:

\`\`\`yaml
retry:
  max_attempts: 3 # including the first request
  backoff_ms: [200, 800]
\`\`\`

This sketch has a syntax error, so it stays as code:

\`\`\`mermaid
flowchart TD
  Request --> 
\`\`\``,
      ),
    ];
    return [task];
  }
  if (kind === "secrets") {
    const task = example("finished")[0];
    task.messages = [
      message("user", "Deploy the preview build to Vercel."),
      message(
        "assistant",
        "**Illustrative request.** I need a Vercel token to deploy. Enter it below; I will only see the path of the file it is saved in.\n\n```request-secret\n" +
          JSON.stringify([
            {
              name: "VERCEL_TOKEN",
              description: "Create one at vercel.com/account/tokens with access to this project.",
            },
          ]) +
          "\n```",
      ),
    ];
    return [task];
  }
  if (kind === "subthreads") {
    const parent = example("finished")[0];
    const children = [
      {
        title: "Add retry tests for idempotent reads",
        status: "running",
        harness: "demo-codex",
        reply: null,
      },
      {
        title: "Document the write-replay policy",
        status: "idle",
        harness: "demo-claude",
        reply:
          "**Illustrative result.** Added a section to `docs/http.md` and committed it on my branch. No command ran.",
      },
      {
        title: "Audit callers that retry POST requests",
        status: "needsApproval",
        harness: "demo-claude",
        reply: null,
      },
      { title: "Benchmark backoff timings", status: "error", harness: "demo-codex", reply: null },
    ].map((item, index): Task => ({
      ...structuredClone(parent),
      id: id(),
      parentId: parent.id,
      title: item.title,
      harness: item.harness,
      status: item.status as Task["status"],
      branch: `margin/task-sub${index + 1}`,
      worktreePath: `/demo/worktrees/sub-${index + 1}`,
      snapshots: [],
      evidence: [],
      error:
        item.status === "error" ? "Illustrative failure: the benchmark script is missing." : null,
      approvals:
        item.status === "needsApproval"
          ? [
              {
                id: id(),
                method: "Bash",
                command: 'rg -n "retry\\(" src',
                cwd: `/demo/worktrees/sub-${index + 1}`,
                reason: "Illustrative permission request. Nothing will run.",
                details: "{}",
              },
            ]
          : [],
      messages: [
        message("thread", `${item.title}. Illustrative sub-thread prompt.`, parent.id),
        message("tool", "SIMULATED COMMAND: rg -n retry src/http\nNo command ran."),
        ...(item.reply ? [message("assistant", item.reply)] : []),
      ],
    }));
    parent.messages = [
      message(
        "user",
        "Do these in parallel: retry tests, document the policy, audit POST callers, and benchmark backoff.",
      ),
      message(
        "assistant",
        "**Illustrative reply.** These are independent, so I started a sub-thread for each. Their branches and results will be in my context next turn.\n\n```sub-threads\n[]\n```",
      ),
      ...children.map((child) => message("subthread", child.id)),
      message("thread", `Finished.\n\n${children[1].messages.at(-1)?.text}`, children[1].id),
      message(
        "thread",
        "Should I include internal admin endpoints in the audit? **Illustrative question.**",
        children[2].id,
      ),
    ];
    children[0].messages.push(
      message(
        "thread",
        "**Illustrative note.** The policy doc says `HEAD` is retried too, so please cover it in the tests.",
        children[1].id,
      ),
    );
    children[3].messages.push(
      message(
        "system",
        `Your message to "${children[0].title}" was not delivered: illustrative failure, the thread was stopped.`,
      ),
    );
    return [parent, ...children];
  }
  if (kind === "threads") {
    const base = example("finished")[0];
    return [
      { title: "Refine search results", status: "running" },
      { title: "Safer request retries", status: "idle" },
      { title: "Review cache boundaries", status: "running" },
      { title: "Add keyboard shortcuts", status: "idle" },
      { title: "Explain pagination", status: "asking" },
      { title: "New thread", status: "idle" },
    ].map((item, index) => ({
      ...structuredClone(base),
      id: id(),
      title: item.title,
      status: item.status as Task["status"],
      branch: `demo/thread-${index + 1}`,
      worktreePath: `/demo/worktrees/thread-${index + 1}`,
      messages: index === 5 ? [] : structuredClone(base.messages),
      snapshots: index === 5 ? [] : structuredClone(base.snapshots),
      evidence: index === 5 ? [] : structuredClone(base.evidence),
    }));
  }
  const saved = snapshot();
  saved.stale = kind === "stale";
  return [
    {
      id: id(),
      title: "Safer request retries",
      archived: false,
      harness: defaultHarness,
      repoPath: "/demo/atlas",
      worktreePath: "/demo/worktrees/retry-policy",
      branch: "margin/retry-policy",
      threadId: null,
      status: kind === "approval" ? "needsApproval" : "idle",
      createdAt: now(),
      error: null,
      messages: [
        message("user", "Make request retries safe for writes. Keep the existing backoff budget."),
        message(
          "tool",
          'SIMULATED COMMAND: rg -n "canRetry" src/http\nIllustrative search result: src/http/retry-policy.ts:8. No command ran.',
        ),
        message(
          "tool",
          "SIMULATED COMMAND: pnpm vitest run src/http/retry-policy.test.ts\nIllustrative result: 3 tests passed. No command ran.",
        ),
        message(
          "assistant",
          "**Demo transcript.** The sample patch separates retry policy from the request loop. See [the retry boundary](src/http/retry-policy.ts#L8-L11) and `src/http/request.ts:4`. The Full diff widget shows the saved patch. No model or command ran.",
        ),
        message(
          "tool",
          "SIMULATED COMMAND: git diff --stat\nIllustrative result: 3 files changed. No command ran.",
        ),
      ],
      snapshots: [saved],
      evidence: [
        {
          id: id(),
          command: "pnpm vitest run src/http/retry-policy.test.ts",
          cwd: "/demo/worktrees/retry-policy",
          exitCode: kind === "failed" ? 1 : 0,
          output:
            kind === "failed"
              ? "SIMULATED OUTPUT\nFAIL: does not retry POST on 503\nExpected false; received true.\n2 passed, 1 failed"
              : "SIMULATED OUTPUT\n3 tests passed.\nNo command was executed.",
          startedAt: now(),
          finishedAt: now(),
          snapshotId: saved.id,
          stale: saved.stale,
        },
      ],
      approvals:
        kind === "approval"
          ? [
              {
                id: id(),
                method: "command",
                command: "pnpm install",
                cwd: "/demo/worktrees/retry-policy",
                reason: "Illustrative dependency install approval.",
                details: "Demo only. Accepting or declining runs nothing.",
              },
            ]
          : [],
    },
  ];
}
let state: AppState = {
  tasks: example("finished"),
  settings: { harness: defaultHarness, executables: {}, model: null },
};
const listeners = new Set<(task: Task) => void>();
const pending = new Map<string, ReturnType<typeof setTimeout>>();
const copy = <T>(value: T): T => structuredClone(value);
function taskFor(taskId: string) {
  const task = state.tasks.find((t) => t.id === taskId);
  if (!task) throw new Error("This demo task no longer exists.");
  return task;
}
function checkoutAvailable(path: string) {
  if (
    state.tasks.some(
      (task) =>
        task.worktreePath === path &&
        (pending.has(task.id) ||
          ["running", "needsApproval"].includes(task.status) ||
          task.approvals.length),
    )
  ) {
    throw new Error(
      "Another thread is active in this checkout. Wait or stop it before reusing or starting this thread.",
    );
  }
}
function projectBranches(repoPath: string): ProjectBranch[] {
  if (!repoPath) return [];
  const branches = new Map<string, ProjectBranch>([
    [
      "refs/heads/main",
      { name: "main (illustrative)", ref: "refs/heads/main", checkoutPath: repoPath },
    ],
    [
      "refs/heads/feature",
      {
        name: "feature (illustrative, no checkout)",
        ref: "refs/heads/feature",
        checkoutPath: null,
      },
    ],
    [
      "refs/remotes/origin/main",
      {
        name: "origin/main (illustrative, cached)",
        ref: "refs/remotes/origin/main",
        checkoutPath: null,
      },
    ],
  ]);
  // Tasks are newest-first; preserve the latest saved checkout for each local branch.
  const seen = new Set<string>();
  for (const task of state.tasks.filter((task) => task.repoPath === repoPath)) {
    const ref = `refs/heads/${task.branch}`;
    if (seen.has(ref)) continue;
    seen.add(ref);
    branches.set(ref, {
      name: `${task.branch} (illustrative)`,
      ref,
      checkoutPath: task.worktreePath,
    });
  }
  return [...branches.values()];
}
function emit(task: Task) {
  listeners.forEach((listener) => listener(copy(task)));
}
function later(task: Task, finish: () => void) {
  emit(task);
  return new Promise<void>((resolve) => {
    const timer = setTimeout(() => {
      if (pending.get(task.id) === timer) {
        pending.delete(task.id);
        finish();
        task.status = "idle";
        emit(task);
      }
      resolve();
    }, 850);
    pending.set(task.id, timer);
  });
}
export function resetDemo(kind: DemoExample): AppState {
  state.tasks.forEach((task) => {
    task.status = "interrupted";
    pending.delete(task.id);
  });
  state = { ...state, tasks: example(kind) };
  return copy(state);
}
const illustrativeBranches = [
  { name: "main (illustrative)", ref: "refs/heads/main" },
  { name: "origin/main (illustrative, cached)", ref: "refs/remotes/origin/main" },
];
const illustrativeFiles = ["README.md", "src/http/retry-policy.ts", "src/http/request.ts"];
/** Illustrative Git state for any folder, in place of the `thread_info` command. */
export const demoThreadInfo = (path: string): ThreadInfo => ({
  branch: path.startsWith("/demo/worktrees/") ? `demo/${path.slice(16)}` : "main",
  detached: false,
  base: "origin/main",
  ahead: 2,
  filesChanged: 3,
  added: 42,
  removed: 7,
  untracked: 1,
  pr: { number: 128, url: "https://github.com/example/demo/pull/128", state: "open" },
});
async function terminalUnavailable(): Promise<never> {
  throw new Error(
    "Native terminals are unavailable in the browser demo. Open the desktop app to run a shell in the task worktree.",
  );
}
const demoMarkdown = `# OAuth token lifecycle

**Illustrative document.** The browser demo shows this sample for every Markdown file.

## Recovery flow

\`\`\`mermaid
flowchart LR
  A[Refresh token] -->|AADSTS50076| B{MFA required?}
  B -->|yes| C[Keep the connection]
  C --> D[Ask the user to reconnect]
  B -->|no| E[Mark the grant rejected]
\`\`\`

## Detection

\`\`\`csharp
public static bool RequiresMfa(string error) =>
    error.Contains("AADSTS50076", StringComparison.Ordinal);
\`\`\`

\`\`\`powershell
Get-ChildItem -Recurse -Filter *.md | Select-Object FullName
\`\`\`

\`\`\`ts
export const retryable = (status: number) => [429, 502, 503].includes(status);
\`\`\`

| Issue | Fix |
| --- | --- |
| MFA marked as rejected | Individual PR |
| Account switching | Coordinated |

- [x] M1 merged
- [ ] A1 in review
`;
export const demoApi: MarginApi = {
  getState: async () => copy(state),
  readMarkdown: async (_path, since) => (since ? null : { text: demoMarkdown, modified: 1 }),
  listFiles: async (taskId, path) => {
    const task = taskFor(taskId);
    const prefix = path ? `${path}/` : "";
    const entries = new Map<string, { name: string; path: string; directory: boolean }>();
    for (const file of (task.repoPath ? illustrativeFiles : []).filter((file) =>
      file.startsWith(prefix),
    )) {
      const rest = file.slice(prefix.length);
      const name = rest.split("/")[0];
      if (name) entries.set(name, { name, path: prefix + name, directory: rest.includes("/") });
    }
    if (path && !entries.size)
      throw new Error("This directory is not part of the illustrative demo.");
    return [...entries.values()].sort(
      (a, b) => Number(b.directory) - Number(a.directory) || a.name.localeCompare(b.name),
    );
  },
  listHarnesses: async () => copy(demoHarnesses),
  listModels: async (harness) => {
    const models = demoModels[harness];
    if (!models) throw new Error(`Unknown demo harness: ${harness}`);
    return copy(models);
  },
  pickProject: async () => null,
  listProjectBranches: async (repoPath) => copy(projectBranches(repoPath)),
  createTask: async (
    repoPath,
    title,
    model = null,
    options,
    harness = state.settings.harness,
    effort = null,
  ) => {
    if (!demoHarnesses.some((item) => item.id === harness))
      throw new Error(`Unknown demo harness: ${harness}`);
    if (!repoPath && options)
      throw new Error("No project threads do not support branch or checkout options.");
    const chosen =
      options && projectBranches(repoPath).find((branch) => branch.ref === options.branchRef);
    if (options && !chosen)
      throw new Error("Select an existing local or remote-tracking branch ref.");
    const reuse = options?.checkoutMode === "reuse";
    if (reuse && !chosen?.checkoutPath)
      throw new Error(
        "No valid existing checkout is available on this local branch. Choose a new worktree instead.",
      );
    if (reuse) checkoutAvailable(chosen!.checkoutPath!);
    const taskId = id();
    const task: Task = {
      id: taskId,
      title,
      archived: false,
      model: model?.trim() || null,
      effort: effort?.trim() || null,
      harness,
      repoPath,
      worktreePath: !repoPath
        ? `/demo/scratch/${taskId}`
        : reuse
          ? chosen!.checkoutPath!
          : `/demo/worktrees/${taskId}`,
      branch: !repoPath ? "" : reuse ? chosen!.ref.slice("refs/heads/".length) : `demo/${taskId}`,
      threadId: null,
      status: "idle",
      messages: [],
      snapshots: [],
      evidence: [],
      approvals: [],
      error: null,
      createdAt: now(),
    };
    state.tasks.unshift(task);
    emit(task);
    return copy(task);
  },
  steerMessage: async (taskId, text, attachments = []) => {
    const task = taskFor(taskId);
    if (task.status !== "running") {
      throw new Error("No turn is running to steer. Send the message instead.");
    }
    task.messages.push({ ...message("user", text), attachments: demoAttachments(attachments) });
    emit(task);
  },
  setTaskModel: async (taskId, model) => {
    const task = taskFor(taskId);
    if (task.archived) throw new Error("Restore this archived thread before changing its model.");
    task.model = model?.trim() || null;
    emit(task);
    return copy(task);
  },
  setTaskArchived: async (taskId, archived) => {
    const task = taskFor(taskId);
    if (
      archived &&
      (pending.has(taskId) ||
        ["running", "needsApproval"].includes(task.status) ||
        task.approvals.length)
    ) {
      throw new Error("Stop or finish this thread and resolve approvals before archiving it.");
    }
    task.archived = archived;
    emit(task);
    return copy(task);
  },
  renameTask: async (taskId, title) => {
    const task = taskFor(taskId);
    if (!title.trim() || title.trim().length > 200)
      throw new Error("Give the thread a name of 1–200 characters.");
    task.title = title.trim();
    emit(task);
    return copy(task);
  },
  revealWorktree: async () => {
    throw new Error("The browser demo has no worktree to open.");
  },
  openWorktreeTerminal: async () => {
    throw new Error("The browser demo has no worktree to open.");
  },
  projectIcons: async () => ({}),
  pickProjectIcon: async () => {
    throw new Error("Project icons need the desktop app.");
  },
  resetProjectIcon: async () => {},
  threadDetails: async (taskId) => {
    const task = taskFor(taskId);
    return {
      ahead: task.repoPath ? 2 : null,
      behind: task.repoPath ? 0 : null,
      upstream: task.repoPath ? `origin/${task.branch}` : null,
      staged: 0,
      unstaged: task.snapshots.at(-1)?.files.length ?? 0,
      untracked: 0,
      pullRequest: null,
      error: null,
    };
  },
  sendMessage: async (taskId, text, attachments = []) => {
    const task = taskFor(taskId);
    if (task.archived)
      throw new Error("Restore this archived thread before sending it a message.");
    checkoutAvailable(task.worktreePath);
    task.messages.push({ ...message("user", text), attachments: demoAttachments(attachments) });
    task.status = "running";
    // Like the desktop app, return once the turn starts, so it can be steered.
    void later(task, () => {
      task.messages.push(
        message(
          "assistant",
          `Simulated response: your message was saved in this browser session. This demo does not run ${demoHarnessName(task.harness)}. ` +
            (task.repoPath
              ? "Open Full diff, choose the saved diff and use “Capture diff” to load the illustrative patch."
              : "This no project thread uses a private scratch folder. Git diffs are unavailable."),
        ),
      );
    });
  },
  captureDiff: async (taskId) => {
    const task = taskFor(taskId);
    if (!task.repoPath) throw new Error("Saved diffs are unavailable for threads with no project.");
    if (task.archived)
      throw new Error("Restore this archived thread before sending it a message.");
    checkoutAvailable(task.worktreePath);
    const latest = task.snapshots.at(-1);
    const next = latest ? copy(latest) : snapshot();
    next.id = id();
    next.createdAt = now();
    next.stale = false;
    task.snapshots.push(next);
    emit(task);
  },
  interrupt: async (taskId) => {
    const task = taskFor(taskId);
    pending.delete(task.id);
    task.status = "interrupted";
    emit(task);
  },
  provideSecrets: async (taskId, values) => {
    const task = taskFor(taskId);
    const names = Object.keys(values);
    task.messages.push(
      message(
        "user",
        `I entered the secrets you asked for: ${names.join(", ")}. (Browser demo: nothing was saved.)`,
      ),
    );
    task.status = "running";
    void later(task, () =>
      task.messages.push(message("assistant", "Simulated response: the demo never uses secrets.")),
    );
  },
  approve: async (taskId, approvalId, decision) => {
    const task = taskFor(taskId);
    task.approvals = task.approvals.filter((a) => a.id !== approvalId);
    task.status = "idle";
    task.messages.push(
      message(
        "system",
        `Demo approval ${decision === "accept" ? "accepted" : "declined"}. Nothing executed.`,
      ),
    );
    emit(task);
  },
  refreshTask: async (taskId) => copy(taskFor(taskId)),
  listBranches: async (taskId) => {
    if (!taskFor(taskId).repoPath)
      throw new Error("Git branches are unavailable for threads with no project.");
    return copy(illustrativeBranches);
  },
  compareBranch: async (taskId, baseRef) => {
    const task = taskFor(taskId);
    if (!task.repoPath)
      throw new Error("Git comparisons are unavailable for threads with no project.");
    if (!illustrativeBranches.some((branch) => branch.ref === baseRef)) {
      throw new Error("Select an illustrative demo branch.");
    }
    const result = task.snapshots.at(-1) ? copy(task.snapshots.at(-1)!) : snapshot();
    result.id = id();
    result.baseCommit = `illustrative:${baseRef}`;
    result.stale = false;
    return result;
  },
  openTerminal: terminalUnavailable,
  writeTerminal: terminalUnavailable,
  terminalState: terminalUnavailable,
  removeCleanWorktrees: async () => [],
  resizeTerminal: terminalUnavailable,
  closeTerminal: terminalUnavailable,
  attachTerminal: terminalUnavailable,
  detachTerminal: terminalUnavailable,
  addInlineTerminal: async (taskId) => {
    const task = taskFor(taskId);
    task.messages.push(message("terminal", ""));
    emit(task);
    return copy(task);
  },
  saveTerminalTranscript: async () => {},
  // Subscribing is harmless; opening or controlling a terminal explicitly fails.
  subscribeTerminal: async () => () => {},
  subscribeText: async () => () => {},
  subscribe: async (listener) => {
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  },
};

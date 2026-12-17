# Plan: let chat agents control heffatron2000's layout

Goal: an agent running in a thread (Claude Code, Codex) can create workspaces, open
tabs (terminals, chats), split panes, focus/move panes, rename and close things,
the same moves the user makes with the keyboard.

Status: phase 1 (the `app-actions` block) is implemented in `src-tauri/src/app_actions.rs` and `src/lib/appActions.ts`. Phase 2 (`ht2 layout`) is not. Differences from this plan: `open` also takes `{"browser": url}`, `rename_tab` is left out, and app-action results live in memory rather than on the `Task`.

## 1. What exists today

### Ways an agent already talks back to the app

| Mechanism | Where | When it acts | What it can do |
|---|---|---|---|
| `sub-threads` fenced block | `prompts::sub_thread_requests` → `Service::start_sub_threads` (`service.rs`) | after the turn ends | start child threads |
| `send-message` fenced block | `prompts::message_requests` → `Service::send_messages` | after the turn ends | message other threads |
| `request-secret` fenced block | `prompts::secret_requests` (backend validates), `src/lib/secrets.ts` (frontend renders form) | after the turn ends | ask the user for secrets |
| `html-artifact` fenced block | `components/markdown/CodeBlock.tsx`, `HtmlArtifact.tsx` | render time | display only |
| `ht2` CLI over a localhost socket | `src-tauri/src/cli/{mod,ipc}.rs` | immediately | `Chat`, `Resume`, `Archive`, `Ping` |

All fenced blocks are parsed by `prompts::fenced_block`, documented to the agent in
`prompts::coding_context`, and failures are reported back with `Service::note` (a
`system` message in the thread, which the agent sees next turn). The per-turn context
JSON (`coding_context`) has `thread`, `parentThread`, `subThreads`, `threads`,
`workingDirectory` and `projectAttached`. It has nothing about the window.

The `ht2` socket (`ipc::Server`) is the only route from outside into the window:
`Request` → `handle()` → `UiRequest::ShowChat` → pushed to `CliInbox` (`main.rs`) +
`margin://cli` event → `followCliRequests` (`lib/api.ts`) → `useCliRequests` →
`App.handleCliRequest` → `openChat`. It is fire-and-forget: the window never
replies, and the inbox callback also un-minimises and focuses the window.

There is no MCP server and no way for an agent to change the layout. **The feature
does not exist, even partly**, but the CLI socket, the inbox/event bridge and the
fenced-block pipeline are all reusable.

### Where layout lives

Workspaces and layouts are frontend-only state; the backend has never seen them.

- `src/lib/workspaces.ts`: `Workspace { id, name, folder, layout }`, saved to
  `localStorage["ht2.workspaces"]` by `saveWorkspaces`; `newWorkspace(folder)`,
  `workspaceFor(workspaces, folder)`.
- `src/hooks/useWorkspaces.ts`: `create`, `select`, `rename`, `setFolder`, `close`,
  `setLayout`, `setAll`. Saved on every change.
- `src/lib/layout.ts` (pure, non-mutating): `Layout` is a binary tree of
  `{ axis, ratio, first, second }` splits with `Pane { id, tabs, activeTab }` leaves;
  `WidgetTab { id, widget: "terminal"|"chat", taskId?, cwd?, file? }`. Operations:
  `terminalTab`, `chatTab`, `leaf`, `addTab`, `selectTab`, `replaceTab`, `closePane`,
  `closeWidget`, `openEditorTab`, `moveTab`, `splitTab`, `splitPane`, `movePane`,
  `layoutRegions`, `nearestPane`, `panesOf`, `findTab`.
- `src/hooks/usePaneKeys.ts`: keymap actions `pane_*` (focus via `nearestPane`),
  `move_pane_*` (`movePane`), `split_*` (`splitPane` for a one-tab pane, `splitTab`
  otherwise), `previous_tab`/`next_tab`.
- `src/hooks/useNewWorkspaceShortcut.ts` + `App.newWorkspace` (Ctrl/Cmd+N):
  workspace in the home folder. `useWorkspaceNavigation`: `next_workspace` /
  `previous_workspace`.
- `App.closeWorkspace`: closes a workspace **and then removes its clean Git
  worktrees** (`api.removeCleanWorktrees`). `App.openChat`, `App.show` (select +
  `FocusRequest`) and `WorkspaceView`'s new-terminal logic (cwd of the source tab).
- Tabs have no stored name: `PaneTab.tsx` derives it from the program / file / task
  title. (Thread d2fd3e70 "rename tabs" was interrupted; if it lands a `name` field,
  `rename_tab` below uses it.)

Consequence for the design: the frontend must execute layout actions (it owns the
state and the pure functions), and it must tell the backend what the layout is so
the agent can see IDs.

## 2. Transport: recommendation

Options considered:

1. **Fenced block `app-actions`, applied when the turn ends** (like `sub-threads`).
   - Works for every agent with no setup, no shell permission and no network. This
     matters: Codex's sandbox blocks network, so it cannot reach the localhost
     socket without an escalation prompt, and Claude Code may prompt for a Bash
     call too.
   - Same convention, parser, error path (`note`) and prompt style the agent already
     knows. Small surface; easy to test in Rust.
   - Limits: only at turn end, so the agent cannot see the result of one action
     before deciding the next within a turn. Mitigated with `as` labels (see §3) so
     one block can create a pane and then put things in it, and with results in the
     next turn's context.
2. **`ht2` subcommands the agent runs from its shell mid-turn** (`ht2 layout split
   right --terminal`). Immediate, returns JSON, also useful to humans in app
   terminals. Costs: needs a reply channel from the window (today `UiRequest` is
   fire-and-forget), `ht2` on the agent's PATH, the calling thread's identity in the
   environment, and it runs into sandbox/approval prompts described above.
3. **MCP server** exposing tools. Best ergonomics for tool-calling, but needs
   per-agent registration (Claude `--mcp-config`, Codex `config.toml`/`-c`), a
   server process or an HTTP/stdio bridge per session, and a reply channel anyway.
   Most work, least consistent with the codebase.

**Recommend: phase 1 = fenced `app-actions` block. Phase 2 (optional) = `ht2 layout …`
subcommands that send the same action JSON over the existing socket.** Both share one
action schema, one Rust validator and one frontend executor, so phase 2 is mostly
plumbing. Skip MCP unless tool-call ergonomics become a real complaint.

## 3. Action vocabulary (JSON schema)

The block is a JSON array of at most 20 actions, applied in order; a failing action
is reported and skipped, the rest still run (same as `send-message`).

````
```app-actions
[
  {"action": "split", "pane": "here", "edge": "right", "open": {"terminal": {"cwd": "."}}, "as": "tests"},
  {"action": "type", "tab": "@tests", "text": "cargo test"},
  {"action": "new_workspace", "folder": "/path/to/repo", "name": "Review", "as": "review"},
  {"action": "open_tab", "workspace": "@review", "open": {"chat": "<thread id>"}}
]
```
````

References. Every `workspace`/`pane`/`tab` field takes one of:
- an ID from the `app` context (§5);
- `"here"`: the workspace / pane / tab showing this thread's chat;
- `"active"`: the workspace on screen or its focused pane/tab;
- `"@label"`: something an earlier action in the same block created with `"as"`.
  For a workspace label, `pane`/`tab` mean its first pane/tab.

`open` (what a new tab holds), exactly one of:
- `{"terminal": {"cwd"?: string}}`: shell. Relative `cwd` resolves against this
  thread's `workingDirectory`; default is the source tab's cwd as `WorkspaceView`
  does now.
- `{"chat": "<thread id>"}`: an existing thread (sub-threads resolve to their
  top-level thread, like `App.selectThread`).
- `{"chat": {"prompt"?, "agent"?, "model"?, "folder"?, "title"?, "branch"? | "worktree"?}}`:
  a new thread, started by the backend (`Service::start_chats`) before the window sees
  the batch, which then opens it by ID. Heff, init.lua and `ht2` may use it; coding
  threads use sub-threads blocks instead.
- `{"file": {"path": string, "line"?: number}}`: Neovim on a file in this thread's
  worktree (reuses `openEditorTab` / `isFileReference`; taskId = this thread).

Actions:

| action | fields | maps to |
|---|---|---|
| `new_workspace` | `folder?` (default this thread's worktree), `name?`, `open?`, `focus?`, `as?` | `spaces.create` (+ `setLayout(leaf(tab))` when `open` given), `spaces.rename` |
| `rename_workspace` | `workspace`, `name` | `spaces.rename` |
| `select_workspace` | `workspace` | `spaces.select` |
| `close_workspace` | `workspace` | `spaces.close` **without** `removeCleanWorktrees` (§6) |
| `open_tab` | `workspace?` / `pane?`, `open`, `focus?`, `as?` | `addTab(layout, tab, paneId)` |
| `split` | `pane` or `tab`, `edge`: left/right/top/bottom, `open?` (default terminal), `as?` | `splitPane`; with `tab` and no `open`, `splitTab` (moves that tab, like `split_*` keys) |
| `move_tab` | `tab`, `pane`, `before?` | `moveTab` (same workspace) / `setAll` across workspaces |
| `swap_panes` | `pane`, `with` | `movePane` |
| `focus` | `tab` or `pane` | `selectTab` + `App.show` (`FocusRequest`) |
| `resize` | `pane`, `ratio` 0.1–0.9 | new pure `setRatio(layout, splitId, ratio)` in `layout.ts` on the pane's parent split |
| `rename_tab` | `tab`, `name` | only once tabs have a `name` field (d2fd3e70); else "not supported" |
| `close_tab` | `tab` | `closeWidget` (§6 limits) |
| `type` | `tab` (terminal), `text` | `api.writeTerminal` with text only: control characters and newlines stripped, so it pre-fills the prompt and the user presses Enter (§6) |

`as` labels: `[a-z0-9_-]{1,32}`, unique per block. `focus` defaults to `false` for
everything except `focus`/`select_workspace`, so agents do not steal the user's
keyboard by default.

Rust types (new file `src-tauri/src/app_actions.rs`):

```rust
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum AppAction { NewWorkspace { folder: Option<String>, name: Option<String>, open: Option<Open>, focus: Option<bool>, r#as: Option<String> }, Split { pane: Option<Ref>, tab: Option<Ref>, edge: Edge, open: Option<Open>, r#as: Option<String> }, /* … */ }
pub fn app_action_requests(answer: &str) -> Option<Result<Vec<AppAction>, String>>; // fenced_block(answer, "app-actions")
pub fn validate(actions: &[AppAction], snapshot: Option<&LayoutSnapshot>, me: &Task, tasks: &[Task]) -> Vec<Result<ResolvedAction, String>>;
```

Validation in Rust (testable, since frontend tests are off-limits) checks: count
limit, label syntax/uniqueness/defined-before-use, IDs exist in the latest snapshot,
`"here"` exists (thread's chat is open somewhere), chat thread IDs exist and are not
archived, file paths stay inside the worktree, `folder` exists, `edge`/`ratio`
ranges, `type` text sanitised and ≤ 1000 chars, and the §6 permission rules. The
frontend executor then only applies already-resolved actions and reports stale-ID
races.

## 4. Flow

1. Turn ends → in `Service::code` (next to `sub_thread_requests`, `service.rs` ~1092):
   `if let Some(requests) = app_actions::app_action_requests(&answer) { self.apply_app_actions(&task, requests) }`.
2. `apply_app_actions` validates against the stored snapshot, notes each rejected
   action with `self.note(...)`, and sends the accepted batch
   `{ batchId, taskId, actions: [ResolvedAction] }` to the window as a new
   `UiRequest::AppActions` through the same inbox/event path as `ShowChat`.
   - Split the inbox callback in `main.rs` so `AppActions` does **not**
     unminimise/focus the window (only `ShowChat` should).
   - The `ui` closure currently lives only in the ipc server; hand `Service` a
     `ui: OnceLock<Arc<dyn Fn(UiRequest)>>` (set in `main.rs` setup) so turn-end
     code can reach it.
3. Frontend: extend `CliRequest` in `lib/types.ts` with
   `{ command: "appActions"; batchId; taskId; actions }`; `App.handleCliRequest`
   dispatches to a new `src/lib/appActions.ts` `applyAppActions(actions, ctx)` that
   runs them in order against a working copy of `workspaces` (so `@label`s get real
   IDs), commits with one `spaces.setAll`, then does focus/`writeTerminal`
   side-effects. Reuse `App.openChat`, `App.show`, `closeWorkspace`'s first half.
4. Frontend reports back: new Tauri command `app_actions_done(batchId, results:
   [{ index, ok, error?, created?: { label, kind, id } }])`. Backend notes failures
   in the thread ("App action 2 (split) was not applied: pane … no longer exists")
   and keeps the last batch's results on the `Task` (`last_app_actions`, skipped
   when empty) so the next context includes them. If the window never answers
   within 10 s (not loaded), note "the window did not apply your app actions".
5. Phase 2 (`ht2 layout`): `ipc::Request::AppActions { task_id: Option<String>,
   actions: Vec<AppAction> }`, same validator, but `handle()` awaits a
   `tokio::sync::oneshot` keyed by `batchId` that `app_actions_done` completes, and
   returns the results JSON on stdout. Agent identity: set `HT2_THREAD=<task id>`
   in the agent process env (`harness/process.rs::command` callers in
   `harness/claude.rs`, `harness/codex.rs`) and put `ht2` on that PATH
   (`cli::install`). Without `HT2_THREAD` the request acts as the user (no thread
   limits beyond the action limits).

## 5. Telling the agent the layout

The window reports its layout to the backend; the backend puts a compact view in
the per-turn context.

- New Tauri command `report_layout(snapshot: LayoutSnapshot)` in `main.rs`, storing
  into `Service.layout: Mutex<Option<LayoutSnapshot>>` (memory only; the window
  re-reports on start). Frontend calls it from `useWorkspaces` alongside
  `saveWorkspaces`, debounced ~250 ms, plus on focus changes in `WorkspaceView`
  (focused pane/tab is not in the saved state today; report it via a small
  `focusedTab` tracked in `App`).
- `LayoutSnapshot` (serde, in `app_actions.rs`): `{ active, focusedTab?,
  workspaces: [{ id, name, folder, layout: Node }] }` where `Node` mirrors
  `layout.ts` (split `{ id, axis, ratio, first, second }` | pane `{ id, activeTab,
  tabs: [{ id, widget, taskId?, cwd?, file? }] }`). Validate on the way in; a bad
  payload is rejected, not stored.
- `prompts::coding_context` gains an `"app"` field, top-level threads only:

```json
"app": {
  "here": { "workspace": "w1", "pane": "p3", "tab": "t7" },
  "active": "w1",
  "workspaces": [
    { "id": "w1", "name": "heffatron2000", "folder": "/…", "panes": [
      { "id": "p3", "area": "left 50%", "tabs": [
        { "id": "t7", "kind": "chat", "thread": "<id>", "title": "…", "active": true },
        { "id": "t8", "kind": "terminal", "cwd": "/…" } ] } ] }
  ],
  "lastAppActions": [ { "index": 0, "ok": true, "created": { "label": "tests", "pane": "p9" } } ]
}
```

  Flatten panes (with a human-readable `area` from a Rust port of `layoutRegions`)
  rather than sending the tree: agents reason about "the right pane" better than
  about nested splits; the tree stays available to the validator. Cap at 20
  workspaces × 30 tabs and say `"truncated": true` beyond that. Live terminal cwd is
  not known to the backend snapshot; send the stored `cwd` (and in a later
  improvement, read `Terminals` state by session, which the backend owns).
- Add an `APP_ACTIONS` instruction paragraph to `prompts.rs` (after `SECRETS`) in
  the same style: what the block is, the action list, references, limits, "only
  when the user asks you to change the window; never rearrange it unprompted".
  Include it only for top-level threads, like `SECRETS`.

## 6. Safety and approvals

Layout changes are reversible UI state, so no approval prompt for most actions,
but some are not harmless:

- **Only top-level threads** (the ones the user is looking at) may use
  `app-actions`; sub-threads get a note. Prevents a fan-out of agents rearranging the
  window. Thread-to-thread messages (`Action::Deliver`, hops > 0) may not trigger
  app actions either: a turn started by another thread's message is noted and
  skipped, so only the user's own requests drive the window.
- **Closing** kills shells and can lose work. `close_tab`/`close_workspace` are
  allowed only on tabs/workspaces this thread created (track `openedBy: taskId` on
  `WidgetTab` and `Workspace`, persisted in localStorage and `readTab`/
  `loadWorkspaces`, exported in the snapshot). Never the thread's own chat tab.
  `close_workspace` never calls `removeCleanWorktrees`.
- **No command execution.** `type` writes text without a newline or control
  characters, so the user must press Enter. Running commands stays inside the
  agent's own sandbox and approval rules; app actions must not become a way around
  them. (If later wanted: an approval card like `request-secret`'s form, rendered
  from the block, that the user confirms.)
- **Focus**: default `focus: false`; never move focus while the user is typing in a
  composer or terminal unless the action is explicitly `focus`.
- **Limits**: 20 actions per block, 5 new workspaces per block, labels and names
  ≤ 64 chars without control chars, folders must exist and be directories.
- **Visibility**: after a batch, add one `system` note listing what was done
  ("Split pane right with a terminal; opened workspace Review"), so the user sees
  why the window changed. Hide the `app-actions` block in chat like `sub-threads`
  (`CodeBlock.tsx`: `language-app-actions` → `null`).
- The ipc socket already requires the token file (0600), so phase 2 adds no new
  attack surface beyond what `ht2` has.

## 7. Persistence

- Layout changes go through `useWorkspaces`, so they persist to localStorage like
  user changes. No backend persistence of layout.
- Backend snapshot is in memory only; `Task.last_app_actions` (results of the last
  batch) is saved with the task in `store.rs` like other task fields, with
  `#[serde(default, skip_serializing_if = "Vec::is_empty")]` so old databases load.
- `openedBy` is optional in `readTab`/`loadWorkspaces`, so old saved layouts load.
- A batch arriving before the window loads waits in `CliInbox` (existing
  `take_cli_requests` behaviour), but is applied only after `loaded` and the
  workspaces are read; validation then re-runs against a fresh snapshot in the
  frontend for stale IDs.

## 8. Files to change

Backend
- `src-tauri/src/app_actions.rs` (new): `AppAction`, `Open`, `Ref`, `Edge`,
  `LayoutSnapshot`, `app_action_requests`, `validate`, `context_view(snapshot,
  task)`, regions/area helper.
- `src-tauri/src/prompts.rs`: make `fenced_block` `pub(crate)`; `APP_ACTIONS` text;
  `coding_context(task, tasks, config_dir, layout: Option<&LayoutSnapshot>)` adds
  `"app"`.
- `src-tauri/src/service.rs`: `layout` and `ui` fields; `set_layout`,
  `apply_app_actions`, `app_actions_done`; call in the turn-end block (~line 1092)
  guarded by top-level + hops == 0; pass the snapshot to `coding_context` (~1077).
- `src-tauri/src/model.rs`: `Task.last_app_actions`.
- `src-tauri/src/cli/ipc.rs`: `UiRequest::AppActions { batch_id, task_id, actions }`;
  phase 2 `Request::AppActions` + oneshot reply map.
- `src-tauri/src/main.rs`: register `report_layout`, `app_actions_done`; give
  `Service` the ui sender; don't focus the window for `AppActions`.
- `src-tauri/src/lib.rs`: `pub mod app_actions`.
- Phase 2: `src-tauri/src/cli/mod.rs` (`ht2 layout …`, HELP), harness env
  `HT2_THREAD` in `harness/claude.rs` / `harness/codex.rs`.

Frontend (verify with `pnpm --dir margin check`, build, and the running UI; no tests)
- `src/lib/appActions.ts` (new): `applyAppActions` executor over `layout.ts`.
- `src/lib/layout.ts`: `setRatio`; `openedBy` on `WidgetTab` + `readTab`.
- `src/lib/workspaces.ts`: `openedBy` on `Workspace`; `toSnapshot(workspaces, active,
  focusedTab)`.
- `src/hooks/useWorkspaces.ts`: debounced `api.reportLayout`.
- `src/lib/api.ts`: `reportLayout`, `appActionsDone` (+ demo no-ops in `demo.ts`).
- `src/lib/types.ts`: `CliRequest` union member `appActions`.
- `src/components/app/App.tsx`: dispatch `appActions` in `handleCliRequest`; track
  `focusedTab`; split `closeWorkspace` so agent closes skip worktree removal.
- `src/components/markdown/CodeBlock.tsx`: hide `language-app-actions`.

## 9. Rust tests (`src-tauri/tests/`)

New `tests/app_actions.rs`:
- parses a valid block; no block → `None`; invalid JSON / unknown action / unknown
  field → `Some(Err)` with a readable message; more than 20 → error.
- `as` labels: defined-before-use, duplicates rejected, `@label` of a workspace
  resolves `pane` to its first pane.
- `"here"` resolves to the pane holding the thread's chat; errors when the chat is
  not open; `"active"` uses `active` / `focusedTab`.
- unknown workspace/pane/tab IDs rejected; archived or unknown chat thread rejected;
  sub-thread chat resolves to its top-level thread.
- file path escaping the worktree (`../`, absolute outside) rejected; relative
  terminal `cwd` resolved against the worktree; nonexistent `folder` rejected.
- `close_tab`/`close_workspace` allowed only for `openedBy == thread`; own chat tab
  never closable.
- `type` strips `\r`, `\n`, ESC and other control chars; over-length rejected.
- `resize` ratio bounds; `edge` values.
- `LayoutSnapshot` deserialisation rejects malformed trees (pane without tabs id,
  split without children) and accepts the shape `toSnapshot` emits (fixture JSON in
  `tests/fixtures/layout_snapshot.json`).
- context view: flattens panes with `area`, caps and marks `truncated`, omits `app`
  for sub-threads and when no snapshot was reported.

In `tests/threads.rs` (existing turn-end harness tests, same style as the
sub-threads/send-message cases):
- a fake turn whose answer has an `app-actions` block emits one
  `UiRequest::AppActions` with resolved actions; rejected ones become `system`
  notes.
- a sub-thread's / a delivered message's block is not applied and is noted.
- `app_actions_done` with failures notes them and stores `last_app_actions`, which
  appear in the next `coding_context`.

Phase 2, in `tests/cli.rs`: `Request::AppActions` round-trips through
`ipc::Server` with a ui callback that answers via the reply map; a timeout returns
an error rather than hanging.

## 10. Order of work

1. `app_actions.rs` types, parser, validator, snapshot + tests.
2. `report_layout` + `"app"` in context (agent can see the layout; useful alone).
3. Turn-end application, `UiRequest::AppActions`, frontend executor, results back.
4. Prompt text, hide block in chat, `openedBy`.
5. Optional phase 2: `ht2 layout` + `HT2_THREAD`.

## 11. Focus independence and `ht2` layout commands

No action changes the workspace on screen, the keyboard focus, the tab a visible pane
shows or the OS window focus unless it asks (`focus: true`, `focus`, `select_workspace`).
`addTab` takes `select = false` for tabs opened beside a visible one, and terminals opened
in the background do not take the keyboard. Results carry the `workspace`, `pane`, `tab`
and `thread` IDs each action made.

`ht2 workspace new|ls|show|rename|close`, `ht2 tab open|move|focus|close|type`,
`ht2 pane split|swap|resize|focus` and `ht2 actions JSON` send `Request::Actions` over
IPC. `Service::cli_actions` checks them like palette commands, starts new chats, hands the
batch to the window (`UiRequest::AppActions`) and waits for its results. Unnamed targets
mean the tab of the terminal `ht2` runs in, else the workspace for its folder, never what
is on screen. The window comes forward only for batches that ask for focus.
`ht2 new --background` opens the chat in the folder's workspace without switching to it.

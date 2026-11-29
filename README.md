# heffatron2000

A local-first coding workspace that makes the change—not the chat log—the main thing to review. Built with **Tauri 2, Rust, React, and TypeScript** for Windows and macOS. No Electron, hosted runners, or new agent harness.

heffatron2000 drives your existing **Codex CLI through `codex app-server` over stdio**. Codex owns model access, authentication, tool execution, and its sandbox. heffatron2000 owns tasks, local worktrees, saved reviews, and the interface.

Previously called Margin. The source directory and internal protocol names still use `margin`; the app is packaged as **heffatron2000** with identifier `dev.heffatron2000.desktop`. This is a fresh app profile: it does not import the old `dev.margin.desktop` data or delete it.

## What works

- Choose a local or cached remote-tracking branch when starting a thread. Create an isolated task branch/worktree from it, or reuse the last existing checkout on a local branch without switching, resetting, or cleaning its staged, unstaged, or untracked changes. Any number of threads can run at once; threads sharing a checkout cannot run turns at the same time.
- Themes, keyboard shortcuts, the default agent and model, CLI paths and the sidebar side come from a Lua config, `~/.config/heffatron2000/init.lua`, that reloads on save; agents can edit it for you. See [CONFIG.md](margin/CONFIG.md).
- Ask an agent to work in parallel and it can start sub-threads: separate agent runs in their own worktrees, shown inside the parent chat with their provider, task and status rather than in the sidebar. Their branches and results are given to the parent agent on its next turn.
- A per-thread split-pane workspace with widget tabs: split side by side or stacked, resize dividers, and add Chat, Change brief, Evidence, Full diff, File explorer, or Terminal tabs. Drag a tab onto another tab bar to reorder or group it, or onto the left, right, top, or bottom of a pane to create a split with an animated half-pane preview. Drag empty tab-bar space onto another pane to swap whole tab groups; there is no separate drag handle. Empty source panes collapse, while drafts and terminal sessions stay mounted. Motion respects the system's reduced-motion preference. Layouts persist locally, and a border identifies the focused pane.
- A prompt-first task popup opened with `⌘N` / `Ctrl+N`, with project, model, branch, and checkout choices below the prompt. The selected model is saved with that task and does not change other sessions or global settings. A blank model uses the CLI default. Rounded, icon-labelled tabs show just the filename for Neovim editors. `⌘T` / `Ctrl+T` or **+** opens an empty tab with widget choices: **C** Chat, **B** Change brief, **E** Evidence, **D** Full diff, **T** Terminal, **F** File explorer. Right-click a tab for **Close tab**, or use `⌘W` / `Ctrl+W` to close the focused pane's active tab. Empty panes collapse automatically, including when their final tab moves elsewhere. New-tab shortcuts also recover a fully closed workspace without closing the thread or app.
- A fixed sidebar independent of the pane tree, with a draggable, persistent width on either side. Appearance, sidebar position, Codex configuration, and CLI diagnostics live in Settings, accessed through the sidebar gear.
- Working threads sit at the bottom of the sidebar, independently scrollable from idle and attention-needed threads above. Each thread shows its project. A **Done** indicator marks a completed result you have not viewed; opening that thread in the focused app clears it. Viewed-result markers persist locally across restarts. Done does not mean checks passed.
- Archive inactive threads from their sidebar row and find them using the archive toggle beside Settings. Restore them before starting a new message or review. Archiving keeps conversations, evidence and branches. A thread that made its own worktree has that worktree removed, and restoring it checks the branch out again; a worktree with uncommitted changes cannot be archived until they are committed or discarded. A thread working in an existing checkout leaves it untouched. Threads with active turns or unresolved approvals cannot be archived.
- Settings includes heffatron2000 Dark, heffatron2000 Light, and an adaptation of the user's `iceColdTheme` Neovim palette. Create named custom themes with live preview, editable interface/syntax colours and terminal defaults, save/cancel, and reversible editing or confirmed deletion. Preferences persist on this device. Theme changes do not restart terminals or replace shell/Neovim configuration. `iceColdTheme` authors transparent Normal and no ANSI palette, so app surfaces and ANSI defaults are adaptations, not claimed original colours.
- A change brief generated automatically after a coding turn, with explanations beside actual saved diff excerpts.
- One ordinary conversation and pinned composer per Chat widget. Questions and edit requests use the same Codex session and approval flow; there are no read-only step modes, walkthroughs, or separate edit confirmations. Every chat turn receives the latest saved change brief as context, so you can discuss it or ask for changes without copying it into chat.
- A separate Change brief widget with the summary, code-linked explanations, risks, and limitations. All referenced saved diff excerpts are visible there; the brief is not embedded in Chat.
- Searchable full-diff comparison against local and cached remote-tracking branches, including `origin/*`, with explicit refresh. Comparisons include the dirty worktree but do not fetch, check out branches, or replace saved reviews.
- File explorer with expandable, Git-ignore-aware folders. Files and chat file references open **Neovim inside an embedded Terminal tab in the same pane**, at the referenced line (or the start of a range). Each click opens a dedicated editor session without restarting existing terminals or unsaved editors. There is no separate file viewer; existing saved file-viewer tabs migrate to Neovim terminals.
- Right-aligned user bubbles and consecutive tool calls grouped under expandable counts, with highlighted code and output.
- Inline HTML artifacts in assistant Chat messages: Codex can return a fenced `html-artifact` block to show self-contained HTML/CSS directly in the conversation, with Preview/Source controls and a vertically resizable preview. Ordinary `html` examples, user messages and tool output stay inert code. Previews use an opaque-origin, script-free sandbox with restrictive CSP: no JavaScript, external resources, forms, app/native APIs or local-file access. Inline CSS, SVG and data-URL images work; interactive JavaScript artifacts are not supported. Artifacts persist as part of the ordinary message history, with no generated files to manage.
- Interactive native terminals in task worktrees, with 24-bit RGB colour support, bundled Nerd Font symbols, input, resize, UTF-8 output, interruption, and shell cleanup on pane/app close. Shells and Neovim receive `TERM=xterm-256color` and `COLORTERM=truecolor`; user startup configuration can override these values. Terminal commands run directly on your machine, **outside Codex's sandbox and approval flow**. Deliberately detached/disowned jobs may outlive a terminal.
- Immutable saved patch content, older discussions, full-diff inspection, and stale-review warnings. Explanation references are validated against captured hunks; an invalid explanation falls back to the patch rather than invented code.
- Execution evidence reported by Codex: command, working directory, exit status, output, and revision association. Failed, interrupted, unverified, and stale results remain visibly distinct.
- Local SQLite history, streaming updates, command/file-change approvals, cancellation, native folder picking, connection diagnostics, and dark/light themes. File references launch Neovim with separate filename arguments, never interpolated shell commands. Neovim is your local editor and can write files outside Codex's approval flow.

This is an **unsigned development MVP**, not a production release. No task merge/push UI, dependency bootstrap, task deletion, cloud execution, or other harness adapters are implemented yet. Finish integrating changes using normal Git tools in the task's displayed worktree; the app never automatically merges them into your original checkout.

## Run the desktop app

Requirements:

- Node.js 22+, pnpm 10.12.1, Git, and current stable Rust.
- Neovim (`nvim`) on PATH to open file references in the embedded terminal. macOS also checks `/opt/homebrew/bin/nvim` and `/usr/local/bin/nvim`. Install it separately; heffatron2000 does not bundle or install Neovim or replace your configuration.
- An existing Git project with at least one commit.
- **Codex CLI 0.172.x**. This adapter is developed against **0.172.0** and deliberately rejects other protocol versions rather than silently misinterpreting them.
- Windows 10/11: Microsoft C++ Build Tools with “Desktop development with C++,” the Windows SDK, and WebView2. Use native Windows Git and Codex, not executables inside WSL. Initial packaging targets Windows x64.
- macOS 13+: Xcode Command Line Tools (`xcode-select --install`). The native package uses system WKWebView; it does not bundle Chromium. Build on the desired architecture, or use the universal build below.

Install Codex if needed and sign in through its own terminal flow:

```sh
npm install -g @openai/codex@0.172.0
codex login
```

From the repository root:

```sh
pnpm --dir margin install --frozen-lockfile
pnpm --dir margin desktop
```

Open **Settings → CLI diagnostics**. If the executable is not found, supply its absolute path. On Windows, the official global npm `codex.cmd` shim is supported by invoking its JavaScript entry with Node directly; arbitrary batch wrappers are refused. On macOS, Homebrew and common user binary locations are also searched. heffatron2000 never copies your Codex credentials into its database.

Press `⌘N` / `Ctrl+N`, describe the change, and choose a Git project and optional model at the bottom of the popup. The searchable model picker reads the installed Codex CLI's available models; it does not start a task or model turn. Enter submits the popup prompt; Shift+Enter adds a newline. Escape or clicking outside dismisses it. `⌘+Enter` / `Ctrl+Enter` also starts the task from any popup field. Use `⌘T` / `Ctrl+T` or the pane header's **+** to add an empty tab, then choose its widget by name or key. Drag a tab onto a pane's edge to put **Change brief** beside **Chat**; there are no split buttons. Drag dividers to resize, use their arrow keys for keyboard resizing, or double-click a divider to reset it halfway. `Ctrl+Enter` / `⌘+Enter` submits from the single chat composer. You can ask about the brief or request edits in that same conversation; normal messages may result in worktree changes, subject to Codex approvals. Saved brief context is labelled by revision and freshness, not presented as live verification. Manual **Capture change review** is available only in **Change brief** and stays there while updating it; coding turns still generate reviews automatically. Legacy step discussions are retained in local history storage, but the step-discussion feature is no longer exposed.

The Branch picker lists local and cached remote-tracking refs without fetching. New worktrees start at the selected branch's committed tip, or the project's committed HEAD by default; dependencies, ignored files, local environment files, and uncommitted changes are not copied or set up. **Last checkout on this branch** is available only for an existing local checkout already on that branch. Its files are used directly, including uncommitted changes; the agent can modify them. Use only repositories and CLI configuration you trust.

## The `ht2` command

`ht2` is the app binary run under another name. An installed (release) build puts it on your PATH when it starts: on macOS and Linux as a symlink in `~/.local/bin`, and on Windows as an `ht2.cmd` shim in `%LOCALAPPDATA%\heffatron2000\bin`, which is added to your user PATH. An existing working `ht2` is left alone. To point `ht2` at a development build, run `margin/src-tauri/target/debug/margin --cli install`.

```sh
ht2                         # open the new-task popup for this checkout
ht2 "fix the flaky login test"   # start a task in this checkout right away, without focusing the app
ht2 --new-worktree "try a refactor"   # give the task its own new worktree and branch instead
pbpaste | ht2               # open the popup with the piped text as the prompt
ht2 - < spec.md             # start a task with the prompt from stdin
ht2 -b origin/main -m gpt-5 -w "add tests"   # branch, model, and wait for the turn
ht2 ls | status | cd | brief | diff | wait | open [FILE[:LINE]] | archive | config | doctor
```

By default `ht2` works in the checkout you run it from, on its current branch, like choosing **Last checkout** in the popup: the agent edits those files directly, and another thread active in the same checkout blocks it. Outside a branch (detached HEAD) it falls back to a new worktree. Run `ht2 help` for every option. Commands that only read history (`ls`, `status`, `cd`, `brief`, `diff`, `wait`) open the database read-only and work while the app is closed. Commands that change something ask the running app, starting it first if needed; a task started from a prompt starts the app in the background. The app accepts these requests on a localhost port with a random token stored in `cli.json` in its data folder, readable only by your user. `ht2` cannot answer approvals; do that in the app.

## Build packages

On Windows, build an NSIS installer:

```sh
pnpm --dir margin desktop:build --bundles nsis
```

On macOS, build a local `.app` and `.dmg`:

```sh
pnpm --dir margin desktop:build --bundles app,dmg
```

For a universal Apple Silicon + Intel build:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
pnpm --dir margin desktop:build --target universal-apple-darwin --bundles app,dmg
```

Outputs are under `margin/src-tauri/target/release/bundle/` (or `target/universal-apple-darwin/release/bundle/` for universal builds). Signing/notarization and Windows code-signing certificates are not configured, so downloaded development builds can trigger Gatekeeper or SmartScreen. Do not distribute them as signed releases. The checked-in GitHub Actions workflow builds Windows x64 and universal macOS artifacts; it does not publish releases, and must run on a connected GitHub repository before those platform artifacts can be claimed as verified.

## Browser preview

```sh
pnpm --dir margin dev
```

Opening the page in a browser runs a clearly marked, in-memory **interactive demo**, not a desktop runner. Review, failed-check, stale, approval, and empty examples are selectable from the sidebar's demo disclosure. Replies, branch listings, and comparisons are canned illustrations; no model, command, or local file is connected. The terminal explicitly reports that it is unavailable. The native app never silently switches to demo data if its backend fails.

Development uses **Rsbuild's bundled server with React hot reload**, avoiding a serial ES-module request waterfall on high-latency portals. Production still uses the original **Vite build**, targets, and Tauri packaging. On identical frozen source, five cache-disabled Chromium runs at 250 ms emulated latency measured a median UI-ready time of **1.75 s → 0.79 s**, with **23 → 6 HTTP requests** (21 → 3 scripts). Direct HTML TTFB was approximately 1–2 ms for both servers. These are controlled development measurements, not a promise about every remote connection.

## Checks

```sh
pnpm --dir margin test
pnpm --dir margin build
cargo test --manifest-path margin/src-tauri/Cargo.toml --no-default-features
cargo check --manifest-path margin/src-tauri/Cargo.toml
cargo fmt --manifest-path margin/src-tauri/Cargo.toml --check
```

Core tests use disposable Git repositories and, on Unix, a deterministic protocol-fixture subprocess. They exercise real worktree edits and a real verification command, not a model call. An explicitly ignored smoke test initializes the installed real Codex CLI, reads account state, and starts a read-only thread **without sending a model turn**. Run it with `MARGIN_CODEX_PATH` pointing at the CLI executable and `cargo test --manifest-path margin/src-tauri/Cargo.toml --no-default-features real_codex_initializes -- --ignored`.

## Boundaries and data

- Explanation sessions disable inherited MCP servers, app/plugin integrations, browser/computer tools, shell execution, multi-agent features, and web search, and check the effective configuration before starting a thread. They also request Codex's read-only, no-network sandbox. They receive saved excerpts, not permission to edit the worktree. Coding sessions use Codex's workspace-write sandbox, with network access off by default and supported execution/file-change escalations presented for approval. Unknown server capability requests are refused.
- “Local” means CLI processes, worktrees, and heffatron2000's database live on your machine. **Codex still sends context to its configured model provider.** Generating a change brief uses an extra read-only Codex turn and consumes its normal usage. Questions are ordinary chat turns and may result in edits. heffatron2000 is not an offline model runtime or an independent security sandbox.
- SQLite history and worktrees live in Tauri's per-user application data directory for `dev.heffatron2000.desktop`. They include code excerpts, conversations, and tool output and are **not encrypted**. Treat that directory like your source code; logs or assistant output can themselves contain sensitive information.
- Snapshots compare the task worktree against the task's starting commit, including staged, unstaged, deleted, and nonignored untracked files. Binary and oversized content is explicitly inventoried, not explained as text. Text captures are limited to 256 KiB per file and 512 KiB per patch. Filenames must be UTF-8. Renames currently appear as delete/add pairs.
- Evidence freshness is conservative and source-based: observed file writes invalidate previous executions; saved source fingerprints catch later differences. This is **not** continuous filesystem auditing or reproducibility proof. Ignored dependencies, environment variables, dirty submodule contents, external services, and unobserved change-then-revert sequences are outside that guarantee. Command output is limited to 64 KB per record.
- On restart, active turns are marked interrupted and are never automatically replayed. Check partial changes before continuing. Approval support is intentionally limited to known command/file-change requests; tasks requiring interactive terminal input or unsupported Codex capabilities must continue in the CLI.

## Layout

- `margin/src`: task UI, chat and change brief widgets, native IPC bridge, and isolated browser demo.
- `margin/src-tauri/src`: Codex protocol client, session orchestration, Git snapshots, review validation, SQLite persistence, and desktop commands.
- `margin/src-tauri/tests`: public-service, snapshot, and protocol integration tests.

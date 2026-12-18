# heffatron2000

A terminal multiplexer with a GUI chat inside it. Each workspace is a set of split panes holding terminal tabs; run `ht2` in any of them and that tab becomes a chat with a coding agent, working in that folder. Built with **Tauri 2, Rust, React and TypeScript** for macOS and Windows. No Electron, hosted runners or new agent harness.

heffatron2000 drives the agent CLIs you already have: **Codex through `codex app-server`**, **Claude Code** and **Amp**, over stdio. The CLI owns model access, sign-in, tool execution and its sandbox. heffatron2000 owns workspaces, terminals, threads, worktrees and the interface.

Previously called Margin. The source directory and internal protocol names still use `margin`; the app is packaged as **heffatron2000** with identifier `dev.heffatron2000.desktop` (development builds use their own ID, so they never share data with an installed copy).

## What works

### Workspaces and panes

- **Workspaces** are the top level, listed in the sidebar. A new one (`⌘N` on macOS, `Ctrl+N` on Windows and Linux, or the sidebar's button) opens a terminal in your home folder. Workspaces and their layouts persist across restarts, and every workspace you have visited keeps its terminals running in the background.
- **Right-click a workspace** for a native menu to rename or close it; double-clicking its name renames it too. Closing a workspace stops its terminals; its chats stay available through `ht2 ls` and `ht2 resume`. If the workspace was in a **linked Git worktree** (its folder, a terminal's current folder, or a chat's worktree) that has no uncommitted or untracked changes and that no other workspace or running thread is using, that worktree is removed with `git worktree remove`. The branch is kept, and main checkouts are never removed.
- **Split panes of tabs.** There are two kinds of tab: terminal and chat. `⌘T` (`Ctrl+T` on Windows and Linux) opens a terminal in the same folder as the current tab (a shell's current directory, or a chat's worktree), so aliases and anything else that changes directory carry over. `⌘W` (`Ctrl+W`) closes a tab, asking first when a terminal has a program running or a chat is mid-turn; on Windows, `Ctrl+W` in a terminal with a program running goes to that program instead. Every shortcut can be changed in `keymap.lua` (see [CONFIG.md](margin/CONFIG.md)); right-click a tab for a native menu with **Close Tab** and **Close Tabs to the Right**.
- **Drag a tab** onto another tab bar to move it, or onto a pane's edge to split it, with a preview of the new half. **Drag empty tab-bar space** to lift the whole tab group, which follows the pointer and swaps places with the pane you drop it on; Escape or dropping elsewhere springs it back. Drag the gaps between panes to resize them. Closing tabs and panes animates, and all motion respects the system's reduced-motion setting.
- **Tabs name themselves** after the program in front, such as `zsh`, `nvim` or `npm` (scripts run through an interpreter are named after the script), and show its icon on a coloured tile. Brand icons come from [Simple Icons](https://simpleicons.org) (CC0).
- **Tab status.** A tab shows three dots while working, an amber dot when it needs you, and a red or green dot when something you were not watching failed or finished. Chats take this from their thread. Terminals count as working while a program other than the shell prints output on its own; a bell or a desktop notification (OSC 9 or 777) asks for attention; a finished command is marked failed when the shell reports a non-zero exit code through OSC 133. Marks clear once the tab is on screen.
- **Islands UI.** Each pane's contents sit on a raised island, with the tab bar on the window background above it. Two or more tabs sit together in a rounded tray; a lone tab is just its icon and name. On macOS there is no title bar: the window buttons float over the top-left corner and the pane or sidebar there leaves room for them, and that space drags the window. Windows and Linux keep their system title bar.
- **The sidebar** opens and closes with a slide; hovering its button while it is closed pops it out over the panes without resizing them, and so does going back to WORKSPACES mode from the keyboard. Its width is draggable and it can sit on either side.
- **Keyboard modes**: WORKSPACES > PANES > CHAT or TERMINAL > PROMPT, with Vim-style keys for moving between workspaces, panes and tabs, splitting, and scrolling and searching chats. See [CONFIG.md](margin/CONFIG.md#navigation-modes).

### Terminals

- Native terminals (xterm.js on a real PTY) with 24-bit colour, bundled Nerd Font symbols and a WebGL renderer. Shells and Neovim get `TERM=xterm-256color` and `COLORTERM=truecolor`, plus `HT2_TERMINAL` (the session's ID) and `HT2_DATA_DIR`, and the app's own `ht2` first on `PATH`, so `ht2` in a terminal always talks to the app it runs in.
- Terminal commands run directly on your machine, **outside any agent's sandbox and approval flow**. Deliberately detached or disowned jobs may outlive their terminal.
- File references in chats open **Neovim** in a terminal tab beside the chat, at the referenced line, in that chat's worktree.
- **Markdown tabs** render a Markdown file the way chats render replies, with Mermaid diagrams, highlighted code blocks and tables, and redraw it whenever the file is saved. Open one with **Preview Markdown…** in the command palette, or ask an agent or Heff. Links to other Markdown files open in the same tab; links to other files open in Neovim.

### Chats

- **`ht2` turns a terminal tab into a chat** in that folder; outside the app it opens the chat in the workspace for that folder. In a Git checkout on a branch the chat works in that checkout directly; `--new-worktree` or `-b BRANCH` gives it its own new worktree and branch instead. Outside Git it works directly in the folder. When a chat's agent switches its checkout to another branch, such as one it makes for a pull request, the chat follows it to that branch. A chat made without a prompt is named after its first message.
- One conversation and composer per chat, with grouped tool calls, highlighted code, Mermaid diagrams drawn inline in the theme's colours, inline HTML artifacts (sandboxed: no scripts or external resources), approvals and cancellation. The diff of each coding turn is saved and available with `ht2 diff`.
- Sub-threads: an agent can start parallel runs, shown inside its chat, that work in its own checkout or, when it asks, in their own worktrees. Any number of chats can work in one checkout at the same time. Each sub-thread's result is sent back to the parent when its turn ends, and threads can message each other. A loop guard stops a chain of messages after 8 hops from your last message, and each thread accepts at most 30 messages from other threads until you message it again.
- Secrets without the chat: when an agent needs an API key or password, the chat shows a masked form. Each value is saved in its own file under the app's data folder, readable only by you, and the agent gets the file path, never the value.
- Codex threads run in Codex's own `workspace-write` sandbox, as the Codex CLI does: commands can write the checkout, the app's config and attachment folders, and the project's `.git` so commits do not ask. Anything else, such as network access, asks for approval. Codex's warnings, retried errors and, when it stops, the end of its error output appear in the thread.
- Amp threads run through `amp -x --stream-json`, which has no approval channel: **Amp runs commands under its own permission rules without asking the app**, outside any sandbox. A thread keeps the model and effort it started with, because Amp sets them only when it creates a thread. When Amp's agent asks a multiple-choice question, the question ends the turn and you answer it in the chat.

### Configuration

A command palette (`cmd+shift+p`) searches every window, thread and config command, opens terminals at any folder with a completing path picker, and runs commands you add in Lua. Themes, keyboard shortcuts, palette commands, scheduled jobs, the default agent and model, CLI paths, font size and the sidebar side come from a Lua config, `~/.config/heffatron2000/init.lua`, that reloads on save; agents can edit it for you. There is no settings panel. See [CONFIG.md](margin/CONFIG.md).

This is an **unsigned development build**, not a production release. There is no merge or push UI; finish integrating a chat's changes with normal Git tools in its worktree. The embedded terminal uses xterm.js; libghostty is being considered for later.

## Install

macOS 13 or later, on Apple silicon or Intel (one universal app):

```sh
curl -fsSL https://raw.githubusercontent.com/OliverHeffernan/heffatron2000/main/scripts/install.sh | sh
```

This downloads the latest release, installs `heffatron2000.app` into `/Applications` (or `~/Applications` when `/Applications` is not writable; set `HT2_APP_DIR` to choose), and links `ht2` into `~/.local/bin`. If that folder is not on your PATH, it adds it to your login shell's profile (`~/.zprofile`, `~/.bash_profile` or `~/.profile`); set `HT2_NO_MODIFY_PATH=1` to skip that. Quit heffatron2000 before running it.

**Gatekeeper:** releases are not signed with an Apple Developer ID or notarised; they only carry an ad-hoc signature. The script removes the `com.apple.quarantine` attribute from the installed app so macOS does not block its first launch (files downloaded with `curl` are not normally quarantined, so this is a safeguard). If you download the `.dmg` from the release page in a browser instead, run `xattr -dr com.apple.quarantine /Applications/heffatron2000.app` after copying the app, or allow it in **System Settings → Privacy & Security → Open Anyway**.

Windows 10 or 11, x64, in PowerShell:

```powershell
irm https://raw.githubusercontent.com/OliverHeffernan/heffatron2000/main/scripts/install.ps1 | iex
```

This runs the latest installer silently for your user only (no administrator rights), then puts `ht2` in `%LOCALAPPDATA%\heffatron2000\bin` and adds that folder to your user PATH. The installer is not code-signed, so SmartScreen may warn if you run a downloaded setup `.exe` yourself.

Both scripts download from the repository's GitHub releases without signing in, so they only work once the repository and its releases are public and the first release exists (see [Releases and updates](#releases-and-updates)). You can read [install.sh](scripts/install.sh) and [install.ps1](scripts/install.ps1) before running them.

### Updating

An installed app checks the latest release when it starts and every four hours. When a newer version is published, a notice appears at the bottom of the sidebar. **Restart to update** downloads the update, verifies its signature, installs it and restarts the app. If any thread has an active turn (running, reviewing, asking or waiting for approval), it first asks whether to stop it, as quitting does; answering No keeps everything running and leaves the notice in place. The close button hides the notice until the next version. Development builds (`pnpm desktop`) never check for updates.

Running the install command again also updates to the latest release.

## Run the desktop app

Requirements:

- Node.js 22+, pnpm 10.12.1, Git, and current stable Rust.
- An agent CLI: **Codex CLI 0.172 or newer** (older versions are rejected; newer ones are accepted), **Claude Code** or the **Amp CLI**. Sign in through the CLI's own flow, such as `codex login` or `amp login`.
- Neovim (`nvim`) on PATH to open file references. macOS also checks `/opt/homebrew/bin/nvim` and `/usr/local/bin/nvim`.
- Windows 10/11: Microsoft C++ Build Tools with "Desktop development with C++", the Windows SDK, and WebView2. Use native Windows Git and agent CLIs, not ones inside WSL.
- macOS 13+: Xcode Command Line Tools (`xcode-select --install`). The app uses the system WKWebView.

From the repository root:

```sh
pnpm --dir margin install --frozen-lockfile
pnpm --dir margin desktop
```

The app opens with a terminal in your home folder. Run `ht2` there to turn it into a chat, or `ht2 "fix the flaky login test"` to start one with a first message. `ht2 doctor` checks Git, Neovim, the agent CLIs and the app. heffatron2000 never copies your agent credentials into its database.

## The `ht2` command

`ht2` is the app binary run under another name. The install scripts put it on your PATH, and an installed build also checks this when it starts: on macOS and Linux as a symlink in `~/.local/bin`, and on Windows as an `ht2.cmd` shim in `%LOCALAPPDATA%\heffatron2000\bin`. Inside the app's own terminals, `ht2` is always that build's, whatever else is on your PATH.

```sh
ht2                               # turn this terminal tab into a chat in this folder
ht2 "fix the flaky login test"    # the same, sending a first message
ht2 --new-worktree "try a refactor"   # give the chat its own new worktree and branch
ht2 -b origin/main -a claude -m opus "add tests"   # worktree from a branch, agent, model
pbpaste | ht2                     # first message from piped text
ht2 resume [THREAD]               # turn this tab into an existing thread's chat
ht2 ls | status | cd | diff | wait | archive | config | doctor | install
ht2 browse [ADDRESS]              # turn this tab into a browser tab
```

### Driving browser tabs

`ht2 browser` reads and drives the app's browser tabs from a shell, so agents in threads can use the same pages you see. The agents are told about these commands in every turn. It works on tabs in any workspace without switching the one on screen or bringing the app forward: a tab you have not looked at yet loads its page hidden when a command needs it.

```sh
ht2 browser list [--json]                # tabs in every workspace: ID, title, address, workspace (* is the current one)
ht2 browser open ADDRESS…                # new tab in this folder's workspace; prints its ID
ht2 browser navigate [-t ID] ADDRESS…    # also go
ht2 browser read [-t ID] [--json]        # the page's text, then its interactive elements, numbered
ht2 browser click [-t ID] TARGET         # TARGET: a number from the latest read, or a CSS selector
ht2 browser type [-t ID] [--submit] TARGET TEXT…   # replace an element's text, then maybe press Enter
ht2 browser eval [-t ID] SCRIPT…         # run JavaScript in the page and print its result (- reads stdin)
ht2 browser screenshot [-t ID] [FILE]    # save the visible page as a PNG (default browser-ID.png)
```

Without `-t`, a command uses the tab `ht2` last opened or used, or the only open tab. Pages open only over http and https and never get the app's own IPC; scripts run through each platform's web view (WKWebView, WebView2, WebKitGTK). A new tab loads once it is on screen, and every command except `open` needs the app to be running already.

Run `ht2 help` for every option. Commands that only read history (`ls`, `status`, `cd`, `diff`, `wait`) open the database read-only and work while the app is closed. Commands that change something ask the running app, starting it if needed, over a localhost port with a random token stored in `cli.json` in the app's data folder, readable only by your user. `--wait` waits for the first turn to finish, outside the app only. `ht2` cannot answer approvals; do that in the chat.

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

Outputs are under `margin/src-tauri/target/release/bundle/` (or `target/universal-apple-darwin/release/bundle/` for universal builds). Signing/notarization and Windows code-signing certificates are not configured, so downloaded development builds can trigger Gatekeeper or SmartScreen. Do not distribute them as signed releases. The `desktop.yml` GitHub Actions workflow runs the checks and builds Windows x64 and universal macOS artifacts on every push; publishing releases is handled separately by `release.yml` (below).

## Releases and updates

Every push to `main` runs [`.github/workflows/release.yml`](.github/workflows/release.yml); you can also start it from **Actions → Release heffatron2000 → Run workflow**. Local commits do not trigger it. It:

1. Builds the universal macOS app and `.dmg` and the Windows x64 NSIS installer. The version is `0.1.<workflow run number>`, passed to `tauri build --config` at build time; `tauri.conf.json` stays at `0.1.0` and nothing is committed back. macOS builds get an ad-hoc signature, and the updater archives are signed with the Tauri updater key.
2. Writes `latest.json`, the updater manifest, and publishes GitHub release `v0.1.<run number>` with these assets:

| Asset | Used by |
| --- | --- |
| `heffatron2000-macos-universal.app.tar.gz` and `.sig` | `install.sh` and the macOS updater |
| `heffatron2000-macos-universal.dmg` | manual download |
| `heffatron2000-windows-x64-setup.exe` and `.sig` | `install.ps1` and the Windows updater |
| `latest.json` | the in-app updater |

The scripts and the app fetch `https://github.com/OliverHeffernan/heffatron2000/releases/latest/download/<asset>`, which GitHub redirects to the release marked latest. The entries inside `latest.json` point at the versioned `releases/download/v0.1.<N>/...` URLs, so a manifest always names the exact files its signatures cover. The app installs an update only when its version is higher than its own.

Runs are queued and never cancelled halfway through publishing. A release becomes latest only when its version is higher than the current latest, so an older run finishing late cannot replace a newer release. Rerunning a run whose release was already published fails instead of overwriting it; push again or start a new run. The release workflow does not run the tests; `desktop.yml` does, separately, so a push to `main` is released even if its checks fail.

### One-time setup

The updater's public key is committed in `margin/src-tauri/tauri.conf.json` (`plugins.updater.pubkey`). Its private key and password were generated on the maintainer's Mac in `~/.tauri/heffatron2000.key` and `~/.tauri/heffatron2000.key.password` and must never be committed. Back both up: installed apps only accept updates signed with this key, so losing it means everyone has to reinstall with the script after a new key is committed.

Add two repository secrets under **Settings → Secrets and variables → Actions**, or with the GitHub CLI, which reads the files without printing them:

```sh
gh secret set TAURI_SIGNING_PRIVATE_KEY --repo OliverHeffernan/heffatron2000 < ~/.tauri/heffatron2000.key
gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD --repo OliverHeffernan/heffatron2000 < ~/.tauri/heffatron2000.key.password
```

GitHub provides `GITHUB_TOKEN` itself; the publish job asks for `contents: write`, which repository or organisation Actions policies must allow. The install scripts and the updater download releases without signing in, which only works for a **public** repository. From a private repository both fail with a download error.

## Browser preview

```sh
pnpm --dir margin dev
```

Opening the page in a browser runs a clearly marked, in-memory **demo**: example chats are selectable from the sidebar, replies are canned, and terminals report that they are unavailable. The native app never silently switches to demo data if its backend fails.

Development uses **Rsbuild's bundled server with React hot reload**; production uses the **Vite build** and Tauri packaging.

## Checks

```sh
pnpm --dir margin check
pnpm --dir margin build
cargo test --manifest-path margin/src-tauri/Cargo.toml --no-default-features
cargo check --manifest-path margin/src-tauri/Cargo.toml
cargo fmt --manifest-path margin/src-tauri/Cargo.toml --check
```

The frontend has no unit tests by design: check it by typechecking, building and using it. Backend behaviour is tested in Rust under `margin/src-tauri/tests`, with disposable Git repositories, real PTYs and, on Unix, a deterministic protocol-fixture subprocess instead of a model. The PTY tests start your login shell, so an unusual shell or Neovim configuration can make them fail. An ignored smoke test starts the installed Codex CLI **without sending a model turn**: set `MARGIN_CODEX_PATH` and run `cargo test --manifest-path margin/src-tauri/Cargo.toml --no-default-features real_codex_initializes -- --ignored`.

## Boundaries and data

- Codex sessions use Codex's workspace-write sandbox with network access off by default; supported command and file-change escalations ask for approval, and unknown capability requests are refused.
- "Local" means the CLI processes, worktrees and heffatron2000's database live on your machine. **The agent CLI still sends context to its model provider.** heffatron2000 is not an offline model runtime or an independent security sandbox.
- Thread history and worktrees live in the app's per-user data folder. They include code excerpts, conversations and tool output and are **not encrypted**; treat that folder like your source code. Workspaces and layouts are kept in the app's local storage.
- On restart, active turns are marked interrupted and never replayed automatically. Check partial changes before continuing.

## Layout

- `margin/src`: workspaces, panes and tabs, chat and terminal widgets, the native IPC bridge, and the browser demo.
- `margin/src-tauri/src`: agent protocol clients, thread orchestration, terminals, Git worktrees and snapshots, SQLite persistence, the `ht2` CLI, the Lua config, and desktop commands.
- `margin/src-tauri/tests`: service, CLI, terminal, worktree, config and protocol integration tests.

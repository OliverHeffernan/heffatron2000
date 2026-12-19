# heffatron2000

A terminal multiplexer with GUI panes for coding agents and a browser. Your shells and Neovim run in real terminals, and right beside them your agent chats are proper graphical chats, not TUIs squeezed into a terminal. You can program all of it in Lua. When your workflow changes, you change heffatron2000 instead of switching to a new ADE.

Built with **Tauri 2, Rust, React and TypeScript** for macOS and Windows. No Electron, hosted runners or new agent harness.

## Why heffatron2000

### It's a terminal multiplexer first

Workspaces hold split panes of tabs, like tmux, on real PTYs with 24-bit colour and Neovim. Run `ht2` in any terminal tab and that tab becomes a chat with a coding agent working in that folder. Run `ht2 browse` and it becomes a browser tab. Chats and browsers are panes like any other: you drag, split and move between them with the same keys.

### Chats are GUI, not TUI

Agent CLIs normally run as text interfaces inside a terminal. heffatron2000 runs the same CLIs, but shows each conversation as a graphical chat:

- **Real rendering**: Markdown, highlighted code, and file edits as diffs, inline or side by side.
- **Diagrams and visuals**: Mermaid diagrams drawn in your theme's colours, and sandboxed HTML artifacts such as mockups, right in the conversation.
- **Proper controls**: grouped tool calls you can expand, approval prompts, masked forms for secrets so values never enter the chat, and a composer you can edit like a text box.
- **Links that go somewhere**: click a file reference and Neovim opens in the next pane at that line.

You still drive it from the keyboard. Vim-style keys scroll and search a chat just as they move between panes.

### Bring the agent you already use

heffatron2000 drives the CLIs you already have: **Codex** (through `codex app-server`), **Claude Code**, **Amp** and **opencode** (through `opencode acp`), each with your own sign-in. The CLI owns model access, tool execution and its sandbox. heffatron2000 owns workspaces, terminals, threads, worktrees and the interface.

You choose the agent and model for each thread, so one workspace can hold a Codex chat and a Claude chat side by side. A chat can work in its own Git worktree and branch, start sub-threads and message other threads. With `ht2 browser`, agents read and click the same browser tabs you are looking at.

### Program it like Neovim

There is no settings panel. `~/.config/heffatron2000/init.lua` is the whole configuration, and the app reloads it every time you save a file in that folder.

- **Vim-style modes** (WORKSPACES > PANES > CHAT or TERMINAL > PROMPT) and key bindings in Vim notation, including tmux-style chords and keys bound to Lua functions.
- **Your own commands** in the command palette, including ones with several steps, such as "pick a repo, pick a branch, open a workspace with a chat in it".
- **Your own interface**: Lua draws the status bar, each workspace's sidebar entry and the chat cards.
- **Your own look**: corner roundness, gaps between islands, tab style, density, motion, the macOS title bar, the terminal cursor and more, with example themes to start from.
- **Scheduled jobs**, themes as plain Lua files, fonts, the default agent and model, and more.

```lua
-- ~/.config/heffatron2000/init.lua
require("themes.icecold")                       -- a theme is just a Lua file
heffatron.keymap.set("", "<C-s>h", "pane_left")  -- tmux-style chord in every mode
heffatron.palette.add{ title = "API workspace", run = function()
  heffatron.app.new_workspace{ folder = "~/code/api", open = { chat = { agent = "claude" } } }
end }
```

### Heff runs the app for you

Press **Cmd+;** anywhere to open Heff, an agent whose job is heffatron2000 itself. Ask it in plain words to "open a workspace in ~/code/api with a Claude thread fixing the login test on a new branch", or to "split right and run the tests". It builds workspaces, panes and tabs, starts threads on any agent and model, and moves chats around. When a request needs only actions, Heff does them and its window closes by itself.

**Heff also changes your config.** Ask it to bind a key, add a palette command or make a theme, and it edits `init.lua` for you. The app reloads the config as soon as the file is saved, with no restart. Coding threads can edit the config the same way.

Heff types only into terminals it opened itself, never yours. Its own tool calls ask for your approval unless you set `heffatron.auto_approve = true`, which accepts every approval request from every agent without asking.

### Your workflow, not someone else's

Put together, a new habit costs you a line of Lua or a sentence to Heff. If you change agents, change how you lay out a task, or want a new shortcut, you stay in the same tool, with the same terminals and the same keys.

## Status

This is an **unsigned development build**, not a production release. There is no merge or push UI: finish integrating a chat's changes with normal Git tools in its worktree. The embedded terminal uses xterm.js; libghostty is being considered for later.

## Install

macOS 13 or later, on Apple silicon or Intel (one universal app):

```sh
curl -fsSL https://raw.githubusercontent.com/OliverHeffernan/heffatron2000/main/scripts/install.sh | sh
```

This downloads the latest release, installs `heffatron2000.app` into `/Applications` (or `~/Applications` when `/Applications` is not writable; set `HT2_APP_DIR` to choose), and links `ht2` into `~/.local/bin`. If that folder is not on your PATH, it adds it to your login shell's profile (`~/.zprofile`, `~/.bash_profile` or `~/.profile`); set `HT2_NO_MODIFY_PATH=1` to skip that. Quit heffatron2000 and run `ht2 daemon stop` before running it.

**Gatekeeper:** releases are not signed with an Apple Developer ID or notarised; they only carry an ad-hoc signature. The script removes the `com.apple.quarantine` attribute from the installed app so macOS does not block its first launch (files downloaded with `curl` are not normally quarantined, so this is a safeguard). If you download the `.dmg` from the release page in a browser instead, run `xattr -dr com.apple.quarantine /Applications/heffatron2000.app` after copying the app, or allow it in **System Settings → Privacy & Security → Open Anyway**.

Windows 10 or 11, x64, in PowerShell:

```powershell
irm https://raw.githubusercontent.com/OliverHeffernan/heffatron2000/main/scripts/install.ps1 | iex
```

This runs the latest installer silently for your user only (no administrator rights), then puts `ht2` in `%LOCALAPPDATA%\heffatron2000\bin` and adds that folder to your user PATH. The installer is not code-signed, so SmartScreen may warn if you run a downloaded setup `.exe` yourself.

Linux with a desktop, on Debian, Ubuntu or a relative (x64 or arm64), runs the same `install.sh`. In a graphical session it downloads the app's `.deb` and installs it with `apt-get` (which asks for your password), then links `ht2` into `~/.local/bin` and starts the daemon at login. The app then updates itself from the same releases, asking for your password to install each update. You can also install `heffatron2000-linux-x64.deb` or `heffatron2000-linux-arm64.deb` from the release page with `sudo apt install ./heffatron2000-linux-x64.deb`.

Linux without the app, such as a Raspberry Pi on 64-bit Raspberry Pi OS (x64 or arm64), runs the same `install.sh` with no graphical session, or with `HT2_DESKTOP=0` over SSH to a machine that has one. It installs `ht2` into `~/.local/bin` and starts the daemon at boot as a systemd user service, so threads, terminals and scheduled jobs run there with no screen; set `HT2_NO_SERVICE=1` to skip the service. Features that need a screen, such as browser tabs, are not available on that machine. To reach it from your other computers, install Tailscale on each, then pair them with `ht2 pair` (see [Devices](docs/FEATURES.md#devices)).

Both scripts download from the repository's GitHub releases without signing in, so they only work once the repository and its releases are public and the first release exists (see [Releases and updates](docs/DEVELOPMENT.md#releases-and-updates)). You can read [install.sh](scripts/install.sh) and [install.ps1](scripts/install.ps1) before running them.

### Updating

An installed app checks the latest release when it starts and every four hours. When a newer version is published, a notice appears at the bottom of the sidebar. **Restart to update** downloads the update, verifies its signature, installs it and restarts the app. If any thread has an active turn (running, reviewing, asking or waiting for approval), it first asks whether to stop it; answering No keeps everything running and leaves the notice in place. The close button hides the notice until the next version.

Running the install command again also updates to the latest release. On Linux without the app, `ht2 update` checks the release signature with the same key, replaces `ht2` and restarts the daemon; `ht2 update --check` only reports a newer version.

## Get started

You need an agent CLI: **Codex CLI 0.172 or newer**, **Claude Code**, the **Amp CLI** or **opencode**. Sign in through the CLI's own flow, such as `codex login`, `amp login` or `opencode auth login`; heffatron2000 never copies your agent credentials into its database. File references open in Neovim, so put `nvim` on your PATH (macOS also checks `/opt/homebrew/bin/nvim` and `/usr/local/bin/nvim`).

The app opens with a terminal in your home folder.

```sh
ht2                               # turn this terminal tab into a chat in this folder
ht2 "fix the flaky login test"    # the same, sending a first message
ht2 --new-worktree "try a refactor"   # give the chat its own new worktree and branch
ht2 -b origin/main -a claude -m opus "add tests"   # worktree from a branch, agent, model
ht2 browse [ADDRESS]              # turn this tab into a browser tab
ht2 doctor                        # check Git, Neovim, the agent CLIs and the app
```

Then press **Cmd+Shift+P** for the command palette, **Cmd+;** for Heff, and open `~/.config/heffatron2000/init.lua` to make it yours. On Windows and Linux, Cmd shortcuts use Ctrl.

## Boundaries and data

- **Terminal commands run directly on your machine**, outside any agent's sandbox and approval flow.
- Codex threads run in Codex's own `workspace-write` sandbox, with network access off by default; anything outside it asks for approval. **Amp runs commands under its own permission rules without asking the app**, outside any sandbox. opencode also follows its own permission rules, outside any sandbox, but the actions those rules ask about come to the app for approval.
- "Local" means the CLI processes, worktrees and heffatron2000's database live on your machine. **The agent CLI still sends context to its model provider.** heffatron2000 is not an offline model runtime or an independent security sandbox.
- Thread history and worktrees live in the app's per-user data folder. They include code excerpts, conversations and tool output and are **not encrypted**; treat that folder like your source code.

## Documentation

- [Features](docs/FEATURES.md): workspaces, terminals, chats, browser tabs, Heff and the `ht2` command in detail.
- [Config](margin/CONFIG.md): the Lua API, key bindings, navigation modes, palette commands, scheduled jobs and Heff.
- [Development](docs/DEVELOPMENT.md): running from source, checks, packaging and releases.

heffatron2000 was previously called Margin. The source directory and internal protocol names still use `margin`; the app is packaged as **heffatron2000** with identifier `dev.heffatron2000.desktop`.

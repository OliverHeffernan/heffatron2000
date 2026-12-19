# Features

The full reference for what heffatron2000 does. For the overview, see the [README](../README.md); for the Lua API, see [CONFIG.md](../margin/CONFIG.md).

## Workspaces and panes

- **Workspaces** are the top level, listed in the sidebar. A new one (`⌘N` on macOS, `Ctrl+N` on Windows and Linux, or the sidebar's button) opens a terminal in your home folder. Workspaces and their layouts persist across restarts, and every workspace you have visited keeps its terminals running in the background.
- **Right-click a workspace** for a native menu to rename or close it; double-clicking its name renames it too. Closing a workspace stops its terminals; its chats stay available through `ht2 ls` and `ht2 resume`. If the workspace was in a **linked Git worktree** (its folder, a terminal's current folder, or a chat's worktree) that has no uncommitted or untracked changes and that no other workspace or running thread is using, that worktree is removed with `git worktree remove`. The branch is kept, and main checkouts are never removed.
- **Split panes of tabs.** There are four kinds of tab: terminal, chat, browser and Markdown. `⌘T` (`Ctrl+T` on Windows and Linux) opens a terminal in the same folder as the current tab (a shell's current directory, or a chat's worktree), so aliases and anything else that changes directory carry over. `⌘W` (`Ctrl+W`) closes a tab, asking first when a terminal has a program running or a chat is mid-turn; on Windows, `Ctrl+W` in a terminal with a program running goes to that program instead. Every shortcut can be changed in `keymap.lua` (see [CONFIG.md](../margin/CONFIG.md)); right-click a tab for a native menu with **Close Tab** and **Close Tabs to the Right**.
- **Drag a tab** onto another tab bar to move it, or onto a pane's edge to split it, with a preview of the new half. **Drag empty tab-bar space** to lift the whole tab group, which follows the pointer and swaps places with the pane you drop it on; Escape or dropping elsewhere springs it back. Drag the gaps between panes to resize them. Closing tabs and panes animates, and all motion respects the system's reduced-motion setting.
- **Tabs name themselves** after the program in front, such as `zsh`, `nvim` or `npm` (scripts run through an interpreter are named after the script), and show its icon on a coloured tile. Brand icons come from [Simple Icons](https://simpleicons.org) (CC0).
- **Tab status.** A tab shows three dots while working, an amber dot when it needs you, and a red or green dot when something you were not watching failed or finished. Chats take this from their thread. Terminals count as working while a program other than the shell prints output on its own; a bell or a desktop notification (OSC 9 or 777) asks for attention; a finished command is marked failed when the shell reports a non-zero exit code through OSC 133. Marks clear once the tab is on screen.
- **Islands UI.** Each pane's contents sit on a raised island, with the tab bar on the window background above it. Two or more tabs sit together in a rounded tray; a lone tab is just its icon and name. On macOS there is no title bar: the window buttons float over the top-left corner and the pane or sidebar there leaves room for them, and that space drags the window. Windows and Linux keep their system title bar.
- **The sidebar** opens and closes with a slide; hovering its button while it is closed pops it out over the panes without resizing them, and so does going back to WORKSPACES mode from the keyboard. Its width is draggable and it can sit on either side.
- **Keyboard modes**: WORKSPACES > PANES > CHAT or TERMINAL > PROMPT, with Vim-style keys for moving between workspaces, panes and tabs, splitting, and scrolling and searching chats. See [CONFIG.md](../margin/CONFIG.md#navigation-modes).

## Terminals

- Native terminals (xterm.js on a real PTY) with 24-bit colour, bundled Nerd Font symbols and a WebGL renderer. Shells and Neovim get `TERM=xterm-256color` and `COLORTERM=truecolor`, plus `HT2_TERMINAL` (the session's ID) and `HT2_DATA_DIR`, and the app's own `ht2` first on `PATH`, so `ht2` in a terminal always talks to the app it runs in.
- Terminal commands run directly on your machine, **outside any agent's sandbox and approval flow**. Deliberately detached or disowned jobs may outlive their terminal.
- File references in chats open **Neovim** in a terminal tab beside the chat, at the referenced line, in that chat's worktree.
- **Markdown tabs** render a Markdown file the way chats render replies, with Mermaid diagrams, highlighted code blocks and tables, and redraw it whenever the file is saved. Open one with **Preview Markdown…** in the command palette, or ask an agent or Heff. Links to other Markdown files open in the same tab; links to other files open in Neovim.

## Chats

- **`ht2` turns a terminal tab into a chat** in that folder; outside the app it opens the chat in the workspace for that folder. In a Git checkout on a branch the chat works in that checkout directly; `--new-worktree` or `-b BRANCH` gives it its own new worktree and branch instead. Outside Git it works directly in the folder. When a chat's agent switches its checkout to another branch, such as one it makes for a pull request, the chat follows it to that branch. A chat made without a prompt is named after its first message.
- One conversation and composer per chat, with grouped tool calls, highlighted code, Mermaid diagrams drawn inline in the theme's colours, inline HTML artifacts (sandboxed: no scripts or external resources), approvals and cancellation. The diff of each coding turn is saved and available with `ht2 diff`.
- Sub-threads: an agent can start parallel runs, shown inside its chat, that work in its own checkout or, when it asks, in their own worktrees. Any number of chats can work in one checkout at the same time. Each sub-thread's result is sent back to the parent when its turn ends, and threads can message each other. A loop guard stops a chain of messages after 8 hops from your last message, and each thread accepts at most 30 messages from other threads until you message it again.
- Secrets without the chat: when an agent needs an API key or password, the chat shows a masked form. Each value is saved in its own file under the app's data folder, readable only by you, and the agent gets the file path, never the value.
- Agents can change the app's config when you ask, such as a theme, a shortcut or the default model; the app reloads it when the file is saved.
- Codex threads run in Codex's own `workspace-write` sandbox, as the Codex CLI does: commands can write the checkout, the app's config and attachment folders, and the project's `.git` so commits do not ask. Anything else, such as network access, asks for approval. Codex's warnings, retried errors and, when it stops, the end of its error output appear in the thread.
- Amp threads run through `amp -x --stream-json`, which has no approval channel: **Amp runs commands under its own permission rules without asking the app**, outside any sandbox. A thread keeps the model and effort it started with, because Amp sets them only when it creates a thread. When Amp's agent asks a multiple-choice question, the question ends the turn and you answer it in the chat.
- opencode threads run through `opencode acp`, the Agent Client Protocol. opencode applies its own permission rules, outside any sandbox; by default it edits and runs commands without asking, and what its rules ask about, such as touching folders outside the checkout, comes to the app for approval. The app's config, attachment and Git folders are allowed without asking. A model's reasoning level is its opencode variant, set again at the start of every turn. When opencode ends a turn without doing anything, as it does when the provider refuses the model, the thread shows an error that names the `opencode run` command that reveals why.

## Browser tabs

`ht2 browse [ADDRESS]` turns a terminal tab into a browser tab. `ht2 browser` reads and drives the app's browser tabs from a shell, so agents in threads can use the same pages you see. The agents are told about these commands in every turn. It works on tabs in any workspace without switching the one on screen or bringing the app forward: a tab you have not looked at yet loads its page hidden when a command needs it.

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

From the keyboard, a browser tab works like a chat. With the tab focused, `j` and `k` scroll a line, `<C-d>` and `<C-u>` half a screen and `gg` and `G` to the ends; `H` and `L` go back and forward, `o` edits the address, `/` finds in the page, and `f` labels links to follow by typing. Enter, or clicking the page, gives the page the keyboard to type into, and Escape takes it back. See [CONFIG.md](../margin/CONFIG.md#key-bindings) for every binding.

Without `-t`, a command uses the tab `ht2` last opened or used, or the only open tab. Pages open only over http and https and never get the app's own IPC; scripts run through each platform's web view (WKWebView, WebView2, WebKitGTK). A new tab loads once it is on screen, and every command except `open` needs the app to be running already.

## Heff

Heff is a meta-agent for heffatron2000 itself. Press `⌘;` (`Ctrl+;` on Windows and Linux) anywhere to open its floating prompt and ask it to arrange workspaces, panes and tabs, open terminals, pages or files, start threads on any agent and model, message threads, or change your config. It can start a thread in a new worktree on a branch you name and put it in a new workspace in one step. When a request needs only actions, Heff acts and its window closes by itself.

With several devices in a group (see [Devices](#devices)), Heff runs on the home daemon, so every device opens the same conversation, and it can act on any of them: its actions apply to the device whose window you asked from unless it names another, so "run the tests on the Pi" opens a terminal on the Pi and runs them there. It sees each device's workspaces and config commit, and after changing your config it commits the change and pulls it on the other devices. It makes threads with its own new_thread action only on the home daemon; on another device it starts a chat there instead. When the home daemon is offline, so is Heff; the rest of the group keeps working.

Heff types into, and runs commands in, only the terminals it opened itself. Its own tool calls, such as editing `init.lua`, need your approval, which arrives as a notification, unless `heffatron.auto_approve = true` accepts every agent's approval requests without asking. See [CONFIG.md](../margin/CONFIG.md#heff) for the details.

## Configuration

A command palette (`⌘⇧P`, `Ctrl+Shift+P` on Windows and Linux) searches every window, thread and config command, opens terminals at any folder with a completing path picker, and runs commands you add in Lua. Themes, keyboard shortcuts, palette commands, the status bar, sidebar entries and chat cards, scheduled jobs, the default agent and model, CLI paths, fonts and the sidebar side come from a Lua config, `~/.config/heffatron2000/init.lua`, that reloads on save. There is no settings panel. See [CONFIG.md](../margin/CONFIG.md).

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

Run `ht2 help` for every option. Commands that only read history (`ls`, `status`, `cd`, `diff`, `wait`) open the database read-only and work while the app is closed. Commands that change something ask the daemon, starting the app if needed, over a localhost port with a random token stored in `cli.json` in the app's data folder, readable only by your user. `--wait` waits for the first turn to finish, outside the app only. `ht2` cannot answer approvals; do that in the chat.

## Daemon

Threads, terminals, workspaces and scheduled jobs live in a background process, the daemon, which the app starts when none is running. Quitting the app leaves it running, so threads keep working, jobs run, and agents and `ht2` can change workspaces with no window open; the window shows those changes when it opens. A terminal tab's shell keeps running when the window closes and until the tab itself closes, on any device; the next window shows it with its screen and scrollback as they were, because the daemon keeps what each terminal has drawn. App actions can type into a terminal tab no window has opened, which starts its shell. When several windows show one terminal, it takes the smallest of their sizes. A chat's inline terminal still closes with its view. Workspaces are saved in `workspaces.json` in the data folder; the first window after this change brings along the workspaces it saved itself. Each device shows its own workspace, and a new device starts on the one the last device used was showing. The daemon also keeps what windows used to keep themselves, in `preferences.json`: each device's sidebar width, whether its sidebar shows and whether thread info is folded, and, shared by every device, recent palette items, the shell name new terminals show, and the text of each thread's unsent message, so a draft survives closing the window. Attachments to an unsent message stay with the window until it sends them. The app talks to the daemon over a socket in the data folder that only your user can open, or a local named pipe on Windows. `ht2 daemon` runs one in the foreground, and `ht2 daemon stop` stops it, interrupting any active turns. Installing an update stops it too. An installed app starts the daemon at login (a LaunchAgent on macOS, a Run key on Windows); `ht2 daemon enable` does the same from the command line, and on Linux sets up a systemd user service that, with lingering on, runs from boot without anyone logged in. `ht2 daemon disable` undoes it. On a headless Linux machine, `ht2` is its own build without the app, and `ht2 update` updates it and restarts the daemon. `ht2 doctor` shows what the daemon can do: threads and terminals always, Neovim and Git when they are installed.

## Devices

Your computers form a group over Tailscale. Each daemon listens on its computer's tailnet address, port 47820, never on the local network, and finds that address from the Tailscale app, which must be installed and signed in on every device. Being on the tailnet grants nothing: every connection is TLS in both directions, and each device proves it holds a key that pairing recorded, so a device someone shares into your tailnet still has to pair. Turning on Tailscale's Tailnet Lock means your own devices must also sign every new node.

`ht2 pair` prints a one-time code, and a QR code for it, that works for ten minutes; `ht2 pair CODE` on another computer joins the group. Joining one member joins them all: members send each other the member list, so a device paired with the Pi is soon known to the laptop too. `--scope` limits what a device may do on every member: `read` sees threads, workspaces and terminals, `chat` also sends messages, answers approvals and arranges workspaces, and `full`, the default, may also use terminals, Heff and app actions and change the group. `ht2 devices` lists the group with each daemon's version, config commit and what it can run, or why it did not answer; `ht2 unpair DEVICE` removes a device on every member, at once even for its open connections; `ht2 home DEVICE` names the home daemon, which hosts Heff and is the hub for the config. `--device NAME` makes `ht2 workspace`, `tab`, `pane` and `actions` act on another device's workspaces, so a coding thread can do there what Heff does. The group is kept in `group.json`, and this computer's key in `device-key.pem`, in the data folder. The config folder travels between devices through Git, with the daemons as each other's remotes at `ht2://DEVICE/config`; see [Devices in CONFIG.md](../margin/CONFIG.md#devices).

The window shows every daemon in the group at once. It connects to each one, and the sidebar lists every computer's workspaces together, in the same order as before. A computer that does not answer has its workspaces left out until it answers again; the window tries it every 15 seconds. A workspace on another computer works as this computer's do: its terminals, chats, files and Markdown tabs are on that computer, and so is everything its palette commands and init.lua's app actions open. **Create workspace on device…** in the palette asks for a computer, then a folder on it, completing paths there. **New workspace…** and **Open terminal at…** pick folders on the computer of the workspace on screen. Revealing folders and opening the system terminal work only for this computer's workspaces and say so. Browser tabs load pages from this computer, except `localhost`, `127.0.0.1` and `[::1]` addresses in another computer's workspace, which go through a portal to that computer: a dev server on the Pi at `localhost:5173` opens in a tab as if it ran here, WebSockets and hot reload included. The portal listens on the same port here when it is free, else on another port; the tab keeps the other computer's address either way, so every device opens the same tab, but pages that write the port into their own links or OAuth callbacks break when it differs. `ht2 portal DEVICE PORT` opens the same kind of portal from a terminal, for any program to use. Only devices with full scope may open portals, since they reach whatever listens on that computer's loopback.

## Data

- Thread history and worktrees live in the app's per-user data folder. They include code excerpts, conversations and tool output and are **not encrypted**; treat that folder like your source code. Workspaces, layouts, preferences and message drafts are kept in `workspaces.json` and `preferences.json` in the same folder.
- On restart, active turns are marked interrupted and never replayed automatically. Check partial changes before continuing.
- Development builds use their own app identifier, so they never share data with an installed copy.

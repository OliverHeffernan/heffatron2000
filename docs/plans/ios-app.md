# Plan: heffatron2000 on iPhone and iPad, as the Tauri app

Goal: the same React app, built with Tauri 2 for iOS. On iPhone it shows one tab at a time full screen. On iPad it keeps split panes. The device runs no daemon. It pairs into the device group with full scope and talks to the daemons over the tailnet, so threads, terminals and agents keep running on the computers.

Decided: iPad keeps split panes; the phone pairs with full scope, terminals included; the phone runs the theme and palette commands from `init.lua`; browser tabs open in a Safari sheet, with portals for other computers' `localhost`; installs come from Xcode with a free Apple account.

Status: not started.

## The phone is a client, and the protocol already allows it

- `DeviceKind::Phone` exists in `client/src/protocol.rs`, and `Call::Pair` accepts a device with no address. The daemon records it, and `share_group` spreads its key to every member, so pairing with one computer reaches them all.
- `ht2-client` (`client/`) has no Tauri or native UI dependencies, and its `Cargo.toml` already names the iOS app as a future user. Its TLS uses ring, which builds for `aarch64-apple-ios` without CMake.
- `Devices` (`src/devices.rs`) already routes each call to the daemon that owns the thread, terminal or tab, and merges every daemon's events. That is the device's whole backend, once it stops assuming a local daemon.
- Portals (`client/src/portal.rs`) are in the client crate, and `Link::through_portal` binds them with Tauri's async runtime, so the same code runs on iOS.
- The tailnet path needs nothing new: with the Tailscale iOS app connected, the device dials `KEY@100.x.y.z:47820` from the group list and the daemon checks its key.

## What the iOS build cannot carry

| Desktop piece | On iOS |
|---|---|
| Local daemon (`daemon::connect`, `service`, `harness`, `terminal` with portable-pty, `git`, `store`, `cli`) | Left out. iOS cannot spawn processes. All of it runs on the computers. |
| Browser tabs (native child webviews placed over panes) | Tauri's multi-webview is desktop only. A browser tab shows its address and opens in a Safari sheet. See "Browser tabs and portals". |
| Updater, single-instance, `rfd` folder picker, reveal in Finder, open in Terminal | Left out. Folders are picked with the existing `complete_path` picker against the daemon's disk. |
| Config folder at `~/.config/heffatron2000` | Fetched from the home daemon. See "Config on the device". |
| Notifications and clipboard plugins | Both support iOS. Notifications fire only while the app runs. |

## Rust changes

1. **Make the app crate build for iOS.** Tauri mobile needs a library entry point. Move the body of `main.rs` into a `run()` in the library, marked `#[cfg_attr(mobile, tauri::mobile_entry_point)]`, and keep `main.rs` as a one-line desktop wrapper. Gate the host modules and desktop-only commands behind a `host` feature that the iOS build turns off. Add `tauri.ios.conf.json` for the bundle ID, window settings and the camera usage string for QR codes.
2. **Let `Devices` run with no local daemon.** Its `local: Connect` becomes optional. Without it, the home daemon from the group comes first, and `is_local` is never true, so every "only this computer" command already reports itself unavailable through `Link::local_only`.
3. **Pairing from the device.** Move `Invitation` from `src/group.rs` into `ht2-client` so the device can decode a code. A new `pair` command creates the device's `Identity` in the app's data folder with iOS file protection on, dials the address in the code and sends `Call::Pair { kind: Phone, address: None }`. It saves the returned `Group`, which lists every daemon to connect to. Pair with `ht2 pair` (full scope is the default) and scan its QR code with `tauri-plugin-barcode-scanner`, or paste the code.
4. **Config files from the daemon.** A new `Call::ConfigFiles` (read scope) answers the config folder's commit and its text files, leaving out `.git` and `local.lua`, which stays on its own computer. A new `Event::Config { commit }` tells clients when the folder changes.
5. **Tests** in `ht2/tests/devices.rs`:
   - A phone-kind client pairs with one daemon, then reaches a second member that it never paired with directly.
   - A phone paired with `read` scope is refused `OpenTerminal`.
   - `ConfigFiles` leaves out `local.lua`.

## Config on the device

The app mirrors the home daemon's config folder into its data folder and runs `ht2_config::read_session` on the mirror, as the desktop window runs it on `~/.config/heffatron2000`. So the theme, palette commands, Lua sidebar cards and keymap (for iPad hardware keyboards) behave as on the desktop. `heffatron.device` reports role `client`, os `ios`, and no browser capability, so a config can branch on it. A `devices/<name>.lua` for the device's own name runs too. The app fetches the folder again on connect and on `Event::Config`. Palette commands record app actions that go to the daemon through `CheckActions` and `ApplyActions`, as they do today. Schedules stay on the daemons.

## Browser tabs and portals

A browser tab shows its address and title. Tapping it opens the page in a Safari sheet (`SFSafariViewController`), through a small Swift Tauri plugin. Before opening, the app passes the address through `Link::through_portal`, as the desktop does. An address on another computer's `localhost` then becomes a port on the device that reaches that port there. A dev server on the MacBook at `localhost:5173` opens on the phone, with WebSockets and hot reload.

The Safari sheet runs in its own process. The spike must confirm that it can reach a port the app listens on while the sheet is open. If it cannot, the sheet becomes a `WKWebView` in the app's own process, presented by the same plugin. Pages that write their own port into links still break when the port differs, as on the desktop.

## The interface

The app picks the layout by width, not by device. A compact width (any iPhone, or an iPad in Slide Over or narrow Split View) gets the one-pane shell. A regular width gets the desktop `App` with its panes, made usable by touch. Both read the same layout from the daemons, and neither rewrites the pane tree to suit itself.

### One-pane shell (compact width)

A workspace's panes, read left to right and top to bottom, flatten into one list of tabs. Splits made by agents, Heff or the desktop stay intact and show up as more tabs.

```
┌──────────────────────┐      ┌──────────────────────┐
│ Workspaces           │      │ ‹  heffatron2000-dev │
│ ──────────────────── │      │ [chat] [term] [web]  │  ← every tab in the workspace
│ heffatron2000-dev  ● │ ───▶ │                      │
│   MacBook · 2 chats  │      │   chat, full screen  │
│ orders from london   │      │                      │
│   pi · 1 working     │      │ ┌──────────────────┐ │
│ machine research     │      │ │ composer       ↑ │ │
└──────────────────────┘      └─┴──────────────────┴─┘
```

- **Root screen:** the sidebar becomes the workspace list for every device, with status from `tabStatus` and the Lua sidebar cards.
- **Workspace screen:** a scrolling tab strip and one tab full screen. Swiping sideways changes tab. A new tab opens in the pane the device last used, recorded as its `Focus`.
- **Chat:** the existing message, diff, Mermaid and approval components, at full width. The composer stays above the keyboard by following `visualViewport`. Long press replaces hover menus.
- **Heff and the palette:** a button and a bottom sheet in place of Cmd+; and Cmd+Shift+P.
- **Switch:** `import.meta.env.TAURI_ENV_PLATFORM === "ios"` loads the touch code, and a width query picks `MobileApp` or `App`. `MobileApp` reuses the chat, terminal, palette and Heff components, with no pane, divider or drag code.

### Split panes (regular width, iPad)

- Pane dividers and tab drags take touch, with larger hit areas.
- The modes (WORKSPACES, PANES, CHAT, TERMINAL) and the keymap work with a hardware keyboard. Without one, tapping a pane focuses it.
- The sidebar collapses to a drawer when the window narrows, before the switch to the one-pane shell.

### Terminals (both)

xterm.js attaches at the tab's size and reattaches at the new size on rotation. A key row above the keyboard sends Esc, Ctrl, Alt, Tab and the arrows, and hides when a hardware keyboard is connected. The WebGL renderer falls back to the DOM renderer when it fails. With full scope, the device can open new shells on any computer in the group.

## Background and reconnecting

iOS suspends the app and drops its sockets soon after it leaves the screen. On return, the app reconnects to each daemon, reloads `State` and `Workspaces`, reattaches visible terminals and fetches the config if its commit changed. Portals reopen on demand. Approval alerts on a locked device need Apple Push Notifications, which a free Apple account cannot use. That waits for a paid account.

## Installing with a free Apple account

Build and run from Xcode (`pnpm tauri ios dev` or `build`) onto a device signed in with your Apple ID as a Personal Team. The provisioning profile lasts seven days, after which you rebuild from Xcode. A free account allows three sideloaded apps per device and no push notifications. Nothing else in this plan needs a paid entitlement. Turn on Developer Mode on the iPhone and iPad once.

## Phases

1. **Spike.** `pnpm tauri ios init`, then build for the simulator with the `host` feature off, and list what fails to compile or render. On a real device with Tailscale on, confirm a tailnet dial works and that a Safari sheet reaches a port the app listens on.
2. **Remote-only backend and pairing**, with the Rust tests.
3. **One-pane shell:** workspace list, tab view, chat and composer, approvals.
4. **Terminals** with the key row.
5. **Config on the device**, Heff and the palette.
6. **Browser tabs and portals** in the Safari sheet.
7. **iPad split panes** by touch and hardware keyboard.

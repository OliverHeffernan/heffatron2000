# Development

How to run heffatron2000 from source, check it, package it and publish releases.

## Run the desktop app

Requirements:

- Node.js 22+, pnpm 10.12.1, Git, and current stable Rust.
- An agent CLI: **Codex CLI 0.172 or newer** (older versions are rejected; newer ones are accepted), **Claude Code**, the **Amp CLI** or **opencode**. Sign in through the CLI's own flow, such as `codex login`, `amp login` or `opencode auth login`.
- Neovim (`nvim`) on PATH to open file references. macOS also checks `/opt/homebrew/bin/nvim` and `/usr/local/bin/nvim`.
- Windows 10/11: Microsoft C++ Build Tools with "Desktop development with C++", the Windows SDK, and WebView2. Use native Windows Git and agent CLIs, not ones inside WSL.
- macOS 13+: Xcode Command Line Tools (`xcode-select --install`). The app uses the system WKWebView.

From the repository root:

```sh
pnpm --dir margin install --frozen-lockfile
pnpm --dir margin desktop
```

Development builds use their own app identifier, so they never share data with an installed copy, and they never check for updates.

## Run on an iPhone or iPad

The iOS app is the same Tauri app, built with Xcode (tested with 27.3) and the iOS Rust targets (`rustup target add aarch64-apple-ios aarch64-apple-ios-sim`). `tauri.ios.conf.json` names the signing team; a free Apple account works, but its profiles expire after seven days and it has no push notifications. The Xcode project under `margin/src-tauri/gen/apple` is generated and not committed, so a fresh checkout makes it first:

```sh
pnpm --dir margin tauri ios init
```

Then, from `margin/`, build for a connected device and install it:

```sh
pnpm tauri ios build --debug --target aarch64
xcrun devicectl list devices
xcrun devicectl device install app --device DEVICE_ID src-tauri/gen/apple/build/arm64/heffatron2000.ipa
```

The first install needs **Settings → General → VPN & Device Management** to trust your developer certificate, and **Developer Mode** turned on under Privacy & Security. The phone needs Tailscale signed in to the same tailnet, and pairs with `ht2 pair` on a computer.

For the simulator, build with `--target aarch64-sim` and install `src-tauri/gen/apple/build/arm64-sim/heffatron2000.app` with `xcrun simctl install`. The simulator cannot confirm a pairing link, so debug builds also pair from `HT2_PAIR_CODE`: `SIMCTL_CHILD_HT2_PAIR_CODE=CODE xcrun simctl launch SIMULATOR dev.heffatron2000.mobile`.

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

## Layout

- `margin/src`: workspaces, panes and tabs, chat and terminal widgets, the native IPC bridge, and the browser demo.
- `margin/src-tauri/src`: agent protocol clients, thread orchestration, terminals, Git worktrees and snapshots, SQLite persistence, the `ht2` CLI, the Lua config, the daemon (`daemon.rs`), and the desktop app, which is a client of the daemon (`main.rs`, `link.rs`).
- `margin/src-tauri/client`: the `ht2-client` crate shared by every client of the daemon: the data model, workspaces and app actions, the versioned protocol and the transports.
- `margin/src-tauri/ht2`: the `ht2` binary without the desktop app, for headless Linux machines. `cargo build -p ht2` builds it with no Tauri or WebKit; releases publish it as `ht2-linux-x64.tar.gz` and `ht2-linux-arm64.tar.gz`, signed with the updater key.
- `margin/src-tauri/config`: the `ht2-config` crate, the Lua config and its templates, which the daemon and every client evaluate, each told where it runs by a `Host`.
- `margin/src-tauri/tests`: service, CLI, terminal, worktree, config and protocol integration tests.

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

Every push to `main` runs [`.github/workflows/release.yml`](../.github/workflows/release.yml); you can also start it from **Actions → Release heffatron2000 → Run workflow**. Local commits do not trigger it. It:

1. Builds the universal macOS app and `.dmg`, the Windows x64 NSIS installer, the Linux x64 and arm64 `.deb` packages, and `ht2` alone for Linux x64 and arm64. The version is `0.1.<workflow run number>`, passed to `tauri build --config` at build time; `tauri.conf.json` stays at `0.1.0` and nothing is committed back. macOS builds get an ad-hoc signature, and the updater archives are signed with the Tauri updater key.
2. Writes `latest.json`, the updater manifest, and publishes GitHub release `v0.1.<run number>` with these assets:

| Asset | Used by |
| --- | --- |
| `heffatron2000-macos-universal.app.tar.gz` and `.sig` | `install.sh` and the macOS updater |
| `heffatron2000-macos-universal.dmg` | manual download |
| `heffatron2000-windows-x64-setup.exe` and `.sig` | `install.ps1` and the Windows updater |
| `heffatron2000-linux-x64.deb`, `heffatron2000-linux-arm64.deb` and `.sig` | `install.sh` with a desktop, and the Linux updater |
| `ht2-linux-x64.tar.gz`, `ht2-linux-arm64.tar.gz` and `.sig` | `install.sh` without a desktop, and `ht2 update` |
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

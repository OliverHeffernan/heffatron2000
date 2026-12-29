//! The desktop and mobile app: the window, its commands and its connections to the daemons.

#[cfg(desktop)]
mod browser;
/// iOS has no child webviews, so browser tabs open in a Safari sheet instead.
#[cfg(mobile)]
#[path = "browser_mobile.rs"]
mod browser;
mod link;
#[cfg(desktop)]
mod page;
#[cfg(desktop)]
mod update;
/// iOS apps update through Xcode or the App Store, never themselves.
#[cfg(mobile)]
mod update {
    #[derive(Default)]
    pub struct Pending;
    #[tauri::command]
    pub fn check_for_update() -> Option<()> {
        None
    }
    #[tauri::command]
    pub fn install_update() -> Result<bool, String> {
        Err("This app updates through Xcode.".into())
    }
}

use ht2_client::protocol::{Call, Capability};
use link::Link;
use margin_core::{cli, config, model::*, sidebar};
use serde_json::Value;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};

/// Window requests from the daemon that the frontend has not taken yet. They queue
/// here so a request that arrives while the app is starting is not lost.
#[derive(Default)]
struct CliInbox(Mutex<Vec<Value>>);

/// Hands the daemon's request to the window, such as where to put the keyboard after app
/// actions. `raise` brings the window forward: only for something a person asked to see.
pub(crate) fn to_window(handle: &AppHandle, request: Value, raise: bool) {
    handle.state::<CliInbox>().0.lock().unwrap().push(request);
    let _ = handle.emit("margin://cli", ());
    if !raise {
        return;
    }
    if let Some(window) = handle.get_webview_window("main") {
        #[cfg(desktop)]
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[tauri::command]
fn take_cli_requests(inbox: State<'_, CliInbox>) -> Vec<Value> {
    std::mem::take(&mut inbox.0.lock().unwrap())
}

/// `~/.config/heffatron2000` on every platform, so a config can be shared across machines.
/// A phone or tablet has none of its own: it runs a copy of its primary daemon's, which
/// [`Link`] keeps in the app's data folder.
fn config_dir(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    if cfg!(mobile) {
        return Ok(app
            .path()
            .app_data_dir()
            .map_err(|e| e.to_string())?
            .join("config"));
    }
    Ok(app
        .path()
        .home_dir()
        .map_err(|e| e.to_string())?
        .join(".config")
        .join("heffatron2000"))
}

/// The last config that ran without errors, kept alive so its palette commands can run.
#[derive(Default)]
struct UserPalette(Mutex<Option<config::Session>>);

/// Runs init.lua, keeps its palette commands and applies its settings. A failing run keeps
/// the last working config and its commands.
fn reload(app: &AppHandle, dir: &std::path::Path) -> config::Loaded {
    let (loaded, session) = ht2_config::read_session(dir, &client_host(app));
    if let Some(session) = session {
        *app.state::<UserPalette>().0.lock().unwrap() = Some(session);
    }
    if let Some(config) = &loaded.config {
        browser::set_keymap(&config.keymap);
        set_vibrancy(app, config.vibrancy);
    }
    loaded
}

/// This window as init.lua sees it: a client, which asks its daemon about Git, since the
/// daemon's computer holds the folders.
fn client_host(app: &AppHandle) -> config::Host {
    // A phone has none of a desktop's windows, Finder or folder picker, and is known by
    // the name it paired as, since iOS calls every device "localhost".
    let capabilities: &[Capability] = if cfg!(mobile) {
        &[]
    } else {
        &[
            Capability::Browser,
            Capability::RevealFiles,
            Capability::SystemPicker,
        ]
    };
    let mut host = config::host_as(config::Role::Client, capabilities);
    if let Some(name) = paired_name(app) {
        host.device.name = name;
    }
    let link = app.state::<Arc<Link>>().inner().clone();
    host.git = Arc::new(move |query| {
        let call = Call::Git {
            name: query.name.clone(),
            folder: query.folder.clone(),
            base: query.base.clone(),
        };
        let link = link.clone();
        // Lua waits for the answer, maybe on the async runtime already, so the daemon is
        // asked from a thread of its own.
        std::thread::spawn(move || tauri::async_runtime::block_on(link.call(call)))
            .join()
            .map_err(|_| "The Git lookup stopped.".to_string())?
    });
    host
}

/// heffatron.vibrancy: macOS blurs the desktop behind the window, which the stylesheet
/// lets show through a translucent canvas. The window is transparent on macOS only:
/// tauri.macos.conf.json repeats the window from tauri.conf.json with `transparent`, so
/// keep the two in step. Other systems ignore the setting.
fn set_vibrancy(app: &AppHandle, on: bool) {
    #[cfg(target_os = "macos")]
    if let Some(window) = app.get_webview_window("main") {
        use tauri::window::{Effect, EffectState, EffectsBuilder};
        let effects = on.then(|| {
            EffectsBuilder::new()
                .effect(Effect::UnderWindowBackground)
                .state(EffectState::FollowsWindowActiveState)
                .build()
        });
        // Best effort: without the effect the canvas stays as the theme draws it.
        let _ = window.set_effects(effects);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, on);
}

// Commands marked async run off the window's thread: the others run on it, so one
// that reads the store or runs Git would freeze the window until it finished.
#[tauri::command(async)]
fn load_config(app: AppHandle) -> Result<config::Loaded, String> {
    Ok(reload(&app, &config_dir(&app)?))
}

/// Reruns init.lua now, as saving a file in the config folder does.
#[tauri::command(async)]
fn reload_config(app: AppHandle) -> Result<(), String> {
    let loaded = reload(&app, &config_dir(&app)?);
    app.emit("margin://config", loaded)
        .map_err(|e| e.to_string())
}

/// The palette commands init.lua added: the top level, or the children of `parent`.
#[tauri::command(async)]
fn palette_commands(
    palette: State<'_, UserPalette>,
    parent: Option<u64>,
    layout: Option<serde_json::Value>,
) -> Result<Vec<config::UserCommand>, String> {
    match palette.0.lock().unwrap().as_ref() {
        Some(session) => session.commands(parent, layout),
        None => Ok(Vec::new()),
    }
}

/// Runs a palette command from init.lua and returns the window changes it asked for,
/// checked as app actions are, with folders relative to `folder`.
#[tauri::command(async)]
async fn palette_run(
    palette: State<'_, UserPalette>,
    link: State<'_, Arc<Link>>,
    id: u64,
    layout: Option<serde_json::Value>,
    folder: Option<String>,
    device: Option<String>,
) -> Result<LuaRun, String> {
    let recorded = match palette.0.lock().unwrap().as_ref() {
        Some(session) => session.run(id, layout)?,
        None => return Err("The config has no palette commands.".into()),
    };
    check_run(&link, recorded, folder, device).await
}

/// Runs the Lua function a key binding names, like `palette_run`.
#[tauri::command(async)]
async fn keymap_run(
    palette: State<'_, UserPalette>,
    link: State<'_, Arc<Link>>,
    function: u64,
    layout: Option<serde_json::Value>,
    folder: Option<String>,
    device: Option<String>,
) -> Result<LuaRun, String> {
    let recorded = match palette.0.lock().unwrap().as_ref() {
        Some(session) => session.run_binding(function, layout)?,
        None => return Err("The config has not loaded.".into()),
    };
    check_run(&link, recorded, folder, device).await
}

/// Calls the function a palette step from `heffatron.ui.input` or `.pick_path` gave with
/// the answer, like `palette_run`.
#[tauri::command(async)]
async fn palette_answer(
    palette: State<'_, UserPalette>,
    link: State<'_, Arc<Link>>,
    callback: u64,
    answer: String,
    layout: Option<serde_json::Value>,
    folder: Option<String>,
    device: Option<String>,
) -> Result<LuaRun, String> {
    let recorded = match palette.0.lock().unwrap().as_ref() {
        Some(session) => session.answer(callback, &answer, layout)?,
        None => return Err("The config has not loaded.".into()),
    };
    check_run(&link, recorded, folder, device).await
}

/// Draws the status bar, the chat cards asked for, and the tooltips and sidebar entries of
/// the workspaces in `tooltips`, with init.lua's functions; None until a config has loaded.
#[tauri::command(async)]
fn ui_render(
    palette: State<'_, UserPalette>,
    screen: serde_json::Value,
    cards: Vec<String>,
    tooltips: Vec<String>,
) -> Option<config::Rendered> {
    let session = palette.0.lock().unwrap();
    Some(session.as_ref()?.render(screen, &cards, &tooltips))
}

/// Has the daemon run a scheduled job now, as if it fell due.
#[tauri::command]
async fn run_job(link: State<'_, Arc<Link>>, name: String) -> Result<(), String> {
    link.call::<Value>(Call::RunJob { name }).await.map(drop)
}

/// Runs the `on_click` function of a status bar, card or tooltip item, or the function of
/// the menu item chosen (`event` None), like `palette_run`.
#[tauri::command(async)]
async fn ui_click(
    palette: State<'_, UserPalette>,
    link: State<'_, Arc<Link>>,
    id: u64,
    event: Option<serde_json::Value>,
    layout: Option<serde_json::Value>,
    folder: Option<String>,
    device: Option<String>,
) -> Result<LuaRun, String> {
    let recorded = match palette.0.lock().unwrap().as_ref() {
        Some(session) => session.click(id, event, layout)?,
        None => return Err("The config has not loaded.".into()),
    };
    check_run(&link, recorded, folder, device).await
}

/// The native right-click menu an item's `menu` gives.
#[tauri::command(async)]
fn ui_menu(
    palette: State<'_, UserPalette>,
    id: u64,
    layout: Option<serde_json::Value>,
) -> Result<Vec<config::MenuItem>, String> {
    match palette.0.lock().unwrap().as_ref() {
        Some(session) => session.menu(id, layout),
        None => Err("The config has not loaded.".into()),
    }
}

/// What a tooltip given as a function shows, when it opens.
#[tauri::command(async)]
fn ui_tooltip(
    palette: State<'_, UserPalette>,
    id: u64,
    layout: Option<serde_json::Value>,
) -> Result<config::Tooltip, String> {
    match palette.0.lock().unwrap().as_ref() {
        Some(session) => session.tooltip(id, layout),
        None => Err("The config has not loaded.".into()),
    }
}

/// What a Lua function asked of the window: app actions, checked, and the built-in
/// palette commands to run between them.
#[derive(serde::Serialize)]
struct LuaRun {
    /// The accepted actions, numbered as the daemon checked them.
    actions: Value,
    commands: Vec<config::PaletteStep>,
    /// A question for the palette to ask once the rest is done.
    ask: Option<config::Ask>,
    /// Text for the clipboard, from `heffatron.app.copy`.
    copy: Option<String>,
}

/// Has the daemon of `device`, the one the workspace on screen is on, check the app
/// actions a Lua function recorded and start the chats they ask for.
async fn check_run(
    link: &Arc<Link>,
    recorded: config::Recorded,
    folder: Option<String>,
    device: Option<String>,
) -> Result<LuaRun, String> {
    let actions = serde_json::to_value(recorded.actions).map_err(|e| e.to_string())?;
    let actions = link
        .call_on(device.as_deref(), Call::CheckActions { actions, folder })
        .await?;
    Ok(LuaRun {
        actions,
        commands: recorded.commands,
        ask: recorded.ask,
        copy: recorded.copy,
    })
}

/// What a partly typed path on `device`, else this computer, could become, for the
/// palette's folder and file pickers.
#[tauri::command]
async fn complete_path(
    link: State<'_, Arc<Link>>,
    input: String,
    base: Option<String>,
    files: bool,
    device: Option<String>,
) -> Result<Value, String> {
    let base = base.filter(|base| !base.is_empty());
    link.call_on(device.as_deref(), Call::CompletePath { input, base, files })
        .await
}

#[tauri::command(async)]
fn config_themes(app: AppHandle) -> Result<config::Themes, String> {
    Ok(config::themes(&config_dir(&app)?))
}
#[tauri::command(async)]
fn set_config_theme(app: AppHandle, name: String) -> Result<(), String> {
    config::set_theme(&config_dir(&app)?, &name)
}
#[tauri::command(async)]
fn set_config_value(
    app: AppHandle,
    key: String,
    value: Option<serde_json::Value>,
) -> Result<(), String> {
    let setting = config::Setting::parse(&key, value.as_ref())?;
    config::set(&config_dir(&app)?, &setting)
}
/// Shows a folder in Finder, Explorer or the file manager.
#[tauri::command]
fn reveal_folder(
    link: State<'_, Arc<Link>>,
    path: String,
    device: Option<String>,
) -> Result<(), String> {
    link.local_only("Revealing a folder", device.as_deref())?;
    let path = std::path::PathBuf::from(path);
    if !path.is_dir() {
        return Err(format!("{} is not a folder.", path.display()));
    }
    sidebar::reveal(&path)
}
/// A new chat in `folder` on `device` with agent `harness`, as `ht2` starts one from a
/// terminal.
#[tauri::command]
async fn new_chat(
    link: State<'_, Arc<Link>>,
    folder: String,
    harness: Option<String>,
    device: Option<String>,
) -> Result<Value, String> {
    link.call_on(device.as_deref(), Call::NewChat { folder, harness })
        .await
}

/// Every reachable device's threads, each with its `device`, and this computer's settings.
#[tauri::command]
async fn get_state(link: State<'_, Arc<Link>>) -> Result<Value, String> {
    link.devices().state().await
}
#[tauri::command]
async fn set_task_archived(
    link: State<'_, Arc<Link>>,
    task_id: String,
    archived: bool,
) -> Result<Task, String> {
    link.call(Call::SetTaskArchived { task_id, archived }).await
}
#[tauri::command]
async fn rename_task(
    link: State<'_, Arc<Link>>,
    task_id: String,
    title: String,
) -> Result<Task, String> {
    link.call(Call::RenameTask { task_id, title }).await
}
#[tauri::command]
async fn reveal_worktree(link: State<'_, Arc<Link>>, task_id: String) -> Result<(), String> {
    link.local_only("Revealing a worktree", owner(&link, &task_id).as_deref())?;
    let path: String = link.call(Call::TaskWorktree { task_id }).await?;
    sidebar::reveal(std::path::Path::new(&path))
}
#[tauri::command]
async fn open_worktree_terminal(link: State<'_, Arc<Link>>, task_id: String) -> Result<(), String> {
    link.local_only(
        "Opening the system terminal",
        owner(&link, &task_id).as_deref(),
    )?;
    let path: String = link.call(Call::TaskWorktree { task_id }).await?;
    sidebar::open_terminal(std::path::Path::new(&path))
}
/// The device a thread is on, when known.
fn owner(link: &Link, task_id: &str) -> Option<String> {
    link.devices().owner(&Call::TaskWorktree {
        task_id: task_id.into(),
    })
}
/// The icons of these projects on `device` as data URLs, by project path; projects
/// without one are left out.
#[tauri::command]
async fn project_icons(
    link: State<'_, Arc<Link>>,
    repo_paths: Vec<String>,
    device: Option<String>,
) -> Result<std::collections::HashMap<String, String>, String> {
    link.call_on(device.as_deref(), Call::ProjectIcons { repo_paths })
        .await
}
/// Asks for an image and makes it the project's icon. False when the user cancelled.
#[tauri::command]
async fn pick_project_icon(
    link: State<'_, Arc<Link>>,
    repo_path: String,
    device: Option<String>,
) -> Result<bool, String> {
    #[cfg(mobile)]
    {
        let _ = (link, repo_path, device);
        Err("Choose project icons on a computer.".into())
    }
    #[cfg(desktop)]
    {
        use base64::Engine;
        let Some(file) = rfd::AsyncFileDialog::new()
            .set_title("Choose a project icon")
            .add_filter("Images", &["png", "jpg", "jpeg", "svg", "icns"])
            .pick_file()
            .await
        else {
            return Ok(false);
        };
        let data = base64::engine::general_purpose::STANDARD.encode(file.read().await);
        link.call_on::<Value>(
            device.as_deref(),
            Call::SetProjectIcon {
                repo_path,
                file_name: file.file_name(),
                data,
            },
        )
        .await?;
        Ok(true)
    }
}
#[tauri::command]
async fn reset_project_icon(
    link: State<'_, Arc<Link>>,
    repo_path: String,
    device: Option<String>,
) -> Result<(), String> {
    link.call_on::<Value>(device.as_deref(), Call::ResetProjectIcon { repo_path })
        .await
        .map(drop)
}
#[tauri::command]
async fn thread_details(link: State<'_, Arc<Link>>, task_id: String) -> Result<Value, String> {
    link.call(Call::ThreadDetails { task_id }).await
}
/// The Git state and pull request of a thread's working directory, for its chat's info
/// panel. `refresh_pr` looks the pull request up again instead of reusing the last minute's.
#[tauri::command]
async fn thread_info(
    link: State<'_, Arc<Link>>,
    path: String,
    refresh_pr: Option<bool>,
    device: Option<String>,
) -> Result<Value, String> {
    link.call_on(
        device.as_deref(),
        Call::ThreadInfo {
            path,
            refresh_pr: refresh_pr.unwrap_or(false),
        },
    )
    .await
}
/// Bytes the daemon sent as base64, raw for the window to show from a blob URL.
fn image_bytes(base64_text: String) -> Result<tauri::ipc::Response, String> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(base64_text)
        .map(tauri::ipc::Response::new)
        .map_err(|e| e.to_string())
}
/// An attached image's bytes. Reads only image files inside the attachments folder.
#[tauri::command]
async fn read_attachment(
    link: State<'_, Arc<Link>>,
    path: String,
    device: Option<String>,
) -> Result<tauri::ipc::Response, String> {
    image_bytes(
        link.call_on(device.as_deref(), Call::ReadAttachment { path })
            .await?,
    )
}
/// An image file anywhere on disk, for chat messages that show one by its path.
#[tauri::command]
async fn read_local_image(
    link: State<'_, Arc<Link>>,
    path: String,
    device: Option<String>,
) -> Result<tauri::ipc::Response, String> {
    image_bytes(
        link.call_on(device.as_deref(), Call::ReadImage { path })
            .await?,
    )
}
#[tauri::command]
async fn list_harnesses(link: State<'_, Arc<Link>>) -> Result<Vec<HarnessInfo>, String> {
    link.call(Call::Harnesses).await
}
#[tauri::command]
async fn list_models(
    link: State<'_, Arc<Link>>,
    harness: String,
) -> Result<Vec<ModelOption>, String> {
    link.call(Call::ListModels { harness }).await
}
#[tauri::command]
async fn pick_project() -> Result<Option<String>, String> {
    #[cfg(mobile)]
    return Err("Type the folder's path instead.".into());
    #[cfg(desktop)]
    Ok(rfd::AsyncFileDialog::new()
        .set_title("Choose a folder")
        .pick_folder()
        .await
        .map(|p| p.path().to_string_lossy().into()))
}
/// Every daemon in the group, this computer's first, with whether the window reaches it.
#[tauri::command]
fn devices(link: State<'_, Arc<Link>>) -> Vec<margin_core::devices::DeviceState> {
    link.list()
}
/// A pairing link the app was opened with, until the pairing screen takes its code.
#[derive(Default)]
struct PairLink(Mutex<Option<String>>);

/// The code of the pairing link the app was last opened with, once.
#[tauri::command]
fn take_pair_link(link: State<'_, PairLink>) -> Option<String> {
    link.0.lock().unwrap().take()
}

/// Joins the group with a code from `ht2 pair`, on a device with no daemon of its own,
/// such as a phone, as `name`.
#[tauri::command]
async fn pair_device(
    app: AppHandle,
    link: State<'_, Arc<Link>>,
    code: String,
    name: String,
) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give this device a name.".into());
    }
    link.pair(&code, name).await?;
    if let Ok(dir) = app.path().app_data_dir() {
        let _ = std::fs::write(dir.join(PAIRED_NAME), name);
    }
    Ok(())
}

/// The file a device with no daemon keeps the name it paired as in.
const PAIRED_NAME: &str = "paired-name.txt";

/// The name this device paired as, when it has no daemon of its own.
fn paired_name(app: &AppHandle) -> Option<String> {
    let dir = app.path().app_data_dir().ok()?;
    let name = std::fs::read_to_string(dir.join(PAIRED_NAME)).ok()?;
    Some(name.trim().to_string()).filter(|name| !name.is_empty())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn create_task(
    link: State<'_, Arc<Link>>,
    repo_path: String,
    title: String,
    model: Option<String>,
    options: Option<CreateTaskOptions>,
    harness: Option<String>,
    effort: Option<String>,
    device: Option<String>,
) -> Result<Value, String> {
    link.call_on(
        device.as_deref(),
        Call::CreateTask {
            repo_path,
            title,
            model,
            options,
            harness,
            effort,
        },
    )
    .await
}
#[tauri::command]
async fn list_project_branches(
    link: State<'_, Arc<Link>>,
    repo_path: String,
    device: Option<String>,
) -> Result<Vec<ProjectBranch>, String> {
    link.call_on(device.as_deref(), Call::ProjectBranches { repo_path })
        .await
}
#[tauri::command]
async fn send_message(
    link: State<'_, Arc<Link>>,
    task_id: String,
    text: String,
    attachments: Option<Vec<NewAttachment>>,
) -> Result<(), String> {
    link.call::<Value>(Call::SendMessage {
        task_id,
        text,
        attachments: attachments.unwrap_or_default(),
    })
    .await
    .map(drop)
}
#[tauri::command]
async fn steer_message(
    link: State<'_, Arc<Link>>,
    task_id: String,
    text: String,
    attachments: Option<Vec<NewAttachment>>,
) -> Result<(), String> {
    link.call::<Value>(Call::SteerMessage {
        task_id,
        text,
        attachments: attachments.unwrap_or_default(),
    })
    .await
    .map(drop)
}
#[tauri::command]
async fn set_task_model(
    link: State<'_, Arc<Link>>,
    task_id: String,
    model: Option<String>,
) -> Result<Task, String> {
    link.call(Call::SetTaskModel { task_id, model }).await
}
#[tauri::command]
async fn provide_secrets(
    link: State<'_, Arc<Link>>,
    task_id: String,
    values: std::collections::HashMap<String, String>,
) -> Result<(), String> {
    link.call::<Value>(Call::ProvideSecrets { task_id, values })
        .await
        .map(drop)
}
#[tauri::command]
async fn capture_diff(link: State<'_, Arc<Link>>, task_id: String) -> Result<(), String> {
    link.call::<Value>(Call::CaptureDiff { task_id })
        .await
        .map(drop)
}
#[tauri::command]
async fn interrupt(link: State<'_, Arc<Link>>, task_id: String) -> Result<(), String> {
    link.call::<Value>(Call::Interrupt { task_id })
        .await
        .map(drop)
}
#[tauri::command]
async fn approve(
    link: State<'_, Arc<Link>>,
    task_id: String,
    approval_id: String,
    decision: String,
) -> Result<(), String> {
    link.call::<Value>(Call::Approve {
        task_id,
        approval_id,
        decision,
    })
    .await
    .map(drop)
}
#[tauri::command]
async fn add_inline_terminal(link: State<'_, Arc<Link>>, task_id: String) -> Result<Task, String> {
    link.call(Call::AddInlineTerminal { task_id }).await
}
#[tauri::command]
async fn save_terminal_transcript(
    link: State<'_, Arc<Link>>,
    task_id: String,
    message_id: String,
    text: String,
    styled: Option<String>,
) -> Result<(), String> {
    link.call::<Value>(Call::SaveTerminalTranscript {
        task_id,
        message_id,
        text,
        styled,
    })
    .await
    .map(drop)
}
/// Heff's conversation, made the first time the window asks for it.
#[tauri::command]
async fn heff_state(link: State<'_, Arc<Link>>) -> Result<Task, String> {
    link.call(Call::Heff).await
}
#[tauri::command]
async fn send_heff(link: State<'_, Arc<Link>>, text: String) -> Result<(), String> {
    link.call::<Value>(Call::SendHeff { text, from: None })
        .await
        .map(drop)
}
/// Clears Heff's conversation; the window asks the user to confirm first.
#[tauri::command]
async fn clear_heff(link: State<'_, Arc<Link>>) -> Result<Task, String> {
    link.call(Call::ClearHeff).await
}
/// Every reachable device's workspaces, as its daemon keeps them, with their version.
#[tauri::command]
async fn workspaces(
    link: State<'_, Arc<Link>>,
) -> Result<Vec<margin_core::devices::DeviceWorkspaces>, String> {
    link.devices().workspaces().await
}
/// Saves the window's edit to `device`'s workspaces, made from version `base`.
#[tauri::command]
async fn set_workspaces(
    link: State<'_, Arc<Link>>,
    device: Option<String>,
    base: u64,
    state: Value,
) -> Result<Value, String> {
    let state = serde_json::from_value(state).map_err(|e| e.to_string())?;
    link.call_on(device.as_deref(), Call::SetWorkspaces { base, state })
        .await
}
/// What this device keeps in the daemon: shared values and its own.
#[tauri::command]
async fn preferences(link: State<'_, Arc<Link>>) -> Result<Value, String> {
    link.call(Call::Preferences).await
}
/// Keeps a preference in the daemon, shared by every device or this one's own.
#[tauri::command]
async fn set_preference(
    link: State<'_, Arc<Link>>,
    key: String,
    value: Option<Value>,
    shared: bool,
) -> Result<(), String> {
    link.call::<Value>(Call::SetPreference { key, value, shared })
        .await
        .map(drop)
}
/// The pane with keyboard focus, on `device`, which "active" app actions act on.
#[tauri::command]
async fn focus_pane(
    link: State<'_, Arc<Link>>,
    pane: Option<String>,
    device: Option<String>,
) -> Result<(), String> {
    link.call_on::<Value>(device.as_deref(), Call::Focus { pane })
        .await
        .map(drop)
}
/// Applies app actions a Lua function asked for, as checked by `device`, and answers
/// their results.
#[tauri::command]
async fn apply_actions(
    link: State<'_, Arc<Link>>,
    actions: Value,
    device: Option<String>,
) -> Result<Value, String> {
    link.call_on(device.as_deref(), Call::ApplyActions { actions })
        .await
}
#[tauri::command]
async fn refresh_task(link: State<'_, Arc<Link>>, task_id: String) -> Result<Task, String> {
    link.call(Call::RefreshTask { task_id }).await
}
#[tauri::command]
async fn list_files(
    link: State<'_, Arc<Link>>,
    task_id: String,
    path: String,
) -> Result<Vec<margin_core::files::FileEntry>, String> {
    link.call(Call::ListFiles { task_id, path }).await
}
/// A markdown tab's file, unless it has not changed since `since`.
#[tauri::command]
async fn read_markdown(
    link: State<'_, Arc<Link>>,
    path: String,
    since: Option<u64>,
    device: Option<String>,
) -> Result<Option<margin_core::files::MarkdownFile>, String> {
    link.call_on(device.as_deref(), Call::ReadMarkdown { path, since })
        .await
}
#[tauri::command]
async fn list_branches(link: State<'_, Arc<Link>>, task_id: String) -> Result<Vec<Branch>, String> {
    link.call(Call::Branches { task_id }).await
}
#[tauri::command]
async fn compare_branch(
    link: State<'_, Arc<Link>>,
    task_id: String,
    base_ref: String,
) -> Result<Snapshot, String> {
    link.call(Call::CompareBranch { task_id, base_ref }).await
}
/// A shell or Neovim in a thread's worktree (`task_id`), or in a workspace folder
/// (`folder`), on the device of the thread or tab, else `device`.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn open_terminal(
    link: State<'_, Arc<Link>>,
    task_id: Option<String>,
    folder: Option<String>,
    cols: u16,
    rows: u16,
    path: Option<String>,
    line: Option<u32>,
    tab_id: Option<String>,
    device: Option<String>,
) -> Result<String, String> {
    let call = Call::OpenTerminal {
        task_id,
        folder,
        cols,
        rows,
        path,
        line,
        tab_id,
    };
    // The thread's or tab's device when known, else the workspace's: a new tab may not
    // have reached its daemon yet.
    let owner = link.devices().owner(&call).or(device);
    link.call_on(owner.as_deref(), call).await
}
#[tauri::command]
async fn write_terminal(
    link: State<'_, Arc<Link>>,
    session_id: String,
    data: String,
) -> Result<(), String> {
    link.call::<Value>(Call::WriteTerminal { session_id, data })
        .await
        .map(drop)
}
#[tauri::command]
async fn resize_terminal(
    link: State<'_, Arc<Link>>,
    session_id: String,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    link.call::<Value>(Call::ResizeTerminal {
        session_id,
        cols,
        rows,
    })
    .await
    .map(drop)
}
/// Removes the Git worktrees a closed workspace was in when they have no uncommitted
/// changes. `keep` holds folders still in use by other workspaces; running threads'
/// folders are kept too.
#[tauri::command]
async fn remove_clean_worktrees(
    link: State<'_, Arc<Link>>,
    folders: Vec<String>,
    keep: Vec<String>,
    device: Option<String>,
) -> Result<Vec<String>, String> {
    link.call_on(
        device.as_deref(),
        Call::RemoveCleanWorktrees { folders, keep },
    )
    .await
}
#[tauri::command]
async fn terminal_state(link: State<'_, Arc<Link>>, session_id: String) -> Result<Value, String> {
    link.call(Call::TerminalState { session_id }).await
}
#[tauri::command]
async fn close_terminal(link: State<'_, Arc<Link>>, session_id: String) -> Result<(), String> {
    link.call::<Value>(Call::CloseTerminal { session_id })
        .await
        .map(drop)
}
/// Shows a running terminal in this window: its screen now, then its output.
#[tauri::command]
async fn attach_terminal(
    link: State<'_, Arc<Link>>,
    session_id: String,
    cols: u16,
    rows: u16,
) -> Result<Value, String> {
    link.call(Call::AttachTerminal {
        session_id,
        cols,
        rows,
    })
    .await
}
/// This window no longer shows the terminal, which keeps running.
#[tauri::command]
async fn detach_terminal(link: State<'_, Arc<Link>>, session_id: String) -> Result<(), String> {
    link.call::<Value>(Call::DetachTerminal { session_id })
        .await
        .map(drop)
}

/// The daemon's workspaces as agents see them, for `ht2 browser` to list tabs from.
#[derive(Default)]
pub(crate) struct LastLayout(pub(crate) Mutex<Option<serde_json::Value>>);

/// Starts the app. On iOS, Xcode calls this through the entry point Tauri generates.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if let Some(args) = cli::invocation() {
        // Release builds use the Windows GUI subsystem, which has no console of its own.
        #[cfg(windows)]
        {
            extern "system" {
                fn AttachConsole(process: u32) -> i32;
            }
            unsafe { AttachConsole(u32::MAX) };
        }
        std::process::exit(cli::main(args));
    }
    // Installed builds keep `ht2` on PATH; development builds use `--cli install`.
    #[cfg(all(desktop, not(debug_assertions)))]
    std::thread::spawn(|| {
        if let Ok(exe) = std::env::current_exe().and_then(std::fs::canonicalize) {
            let _ = cli::install::install(&exe, false);
            // Threads, terminals and jobs keep running from login on, not only once the
            // app has been opened.
            if let Ok(data_dir) = cli::data_dir() {
                if let Err(error) = cli::service::enable(&exe, &data_dir) {
                    eprintln!("heffatron2000: {error}");
                }
            }
        }
    });
    let builder = tauri::Builder::default();
    // Tauri's macOS default menu has two native Close items with Cmd+W.
    // Remove only those items so the DOM can close the active widget instead.
    // Keep the standard application/edit/window menus and Cmd+Q intact.
    #[cfg(target_os = "macos")]
    let builder = builder.menu(|app| {
        use tauri::menu::{Menu, PredefinedMenuItem};
        let menu = Menu::default(app)?;
        // A new item reports "C&lose Window" but one in the menu reports "Close Window".
        let close_text = PredefinedMenuItem::close_window(app, None)?
            .text()?
            .replace('&', "");
        for item in menu.items()? {
            if let Some(submenu) = item.as_submenu() {
                for item in submenu.items()? {
                    if let Some(predefined) = item.as_predefined_menuitem() {
                        if predefined.text()?.replace('&', "") == close_text {
                            submenu.remove(predefined)?;
                        }
                    }
                }
            }
        }
        Ok(menu)
    });
    #[cfg(desktop)]
    let builder = builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.set_focus();
            }
        }));
    #[cfg(mobile)]
    let builder = builder.plugin(tauri_plugin_deep_link::init());
    let app = builder
        .manage(PairLink::default())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_notification::init())
        .manage(update::Pending::default())
        .setup(|app| {
            #[cfg(target_os = "macos")]
            browser::watch_keys(app.handle().clone());
            // Release builds on Windows have no console, so a panic would leave no trace.
            // It is appended to crash.log beside the thread history instead.
            let crash_log = app.path().app_data_dir()?.join("crash.log");
            let report = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                use std::io::Write;
                if let Ok(mut file) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&crash_log)
                {
                    let thread = std::thread::current();
                    let _ = writeln!(
                        file,
                        "{} heffatron2000 {} on {}, thread {}: {info}\n{}\n",
                        margin_core::model::now(),
                        env!("CARGO_PKG_VERSION"),
                        std::env::consts::OS,
                        thread.name().unwrap_or("unnamed"),
                        std::backtrace::Backtrace::force_capture()
                    );
                }
                report(info);
            }));
            // Threads, agents and terminals live in the daemon, which this connects to,
            // starting it when none runs, so they outlive the window.
            #[cfg(mobile)]
            follow_pair_links(app.handle());
            app.manage(LastLayout::default());
            app.manage(CliInbox::default());
            let link = Link::new(app.handle().clone(), app.path().app_data_dir()?)?;
            if let Err(error) = tauri::async_runtime::block_on(link.start()) {
                eprintln!("{error}");
            }
            app.manage(link);
            // The first connection may have come before the window could copy the config.
            link::mirror_config(app.handle());
            app.manage(UserPalette::default());
            if let Ok(dir) = config_dir(app.handle()) {
                reload(app.handle(), &dir);
                // Rerun init.lua whenever a file in the folder is added, removed or saved.
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    let mut last = config::fingerprint(&dir);
                    loop {
                        std::thread::sleep(std::time::Duration::from_millis(400));
                        let current = config::fingerprint(&dir);
                        if current != last {
                            last = current;
                            let loaded = reload(&handle, &dir);
                            let _ = handle.emit("margin://config", loaded);
                        }
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            load_config,
            reload_config,
            palette_commands,
            palette_run,
            palette_answer,
            ui_render,
            ui_click,
            ui_menu,
            ui_tooltip,
            run_job,
            keymap_run,
            complete_path,
            config_themes,
            set_config_theme,
            set_config_value,
            reveal_folder,
            new_chat,
            set_task_archived,
            rename_task,
            reveal_worktree,
            open_worktree_terminal,
            project_icons,
            pick_project_icon,
            reset_project_icon,
            thread_details,
            thread_info,
            read_attachment,
            read_local_image,
            list_harnesses,
            list_models,
            pick_project,
            create_task,
            list_project_branches,
            send_message,
            steer_message,
            provide_secrets,
            set_task_model,
            capture_diff,
            interrupt,
            approve,
            refresh_task,
            list_files,
            read_markdown,
            list_branches,
            compare_branch,
            add_inline_terminal,
            save_terminal_transcript,
            open_terminal,
            write_terminal,
            resize_terminal,
            terminal_state,
            remove_clean_worktrees,
            attach_terminal,
            detach_terminal,
            close_terminal,
            take_cli_requests,
            workspaces,
            set_workspaces,
            devices,
            pair_device,
            take_pair_link,
            preferences,
            set_preference,
            focus_pane,
            apply_actions,
            heff_state,
            send_heff,
            clear_heff,
            browser::browser_open,
            browser::browser_place,
            browser::browser_navigate,
            browser::browser_history,
            browser::browser_focus,
            browser::browser_script,
            browser::browser_zoom,
            browser::browser_close,
            browser::browser_snapshot,
            browser::open_external,
            update::check_for_update,
            update::install_update
        ])
        .build(tauri::generate_context!())
        .expect("Could not start heffatron2000");
    // Quitting leaves the daemon, and the turns and shells it runs, going.
    app.run(|_, _| {});
}

/// Keeps the code of a pairing link the app is opened with, at launch or later, such as
/// from the camera scanning `ht2 pair`'s QR code, and tells the window.
#[cfg(mobile)]
fn follow_pair_links(app: &AppHandle) {
    use tauri_plugin_deep_link::DeepLinkExt;
    let handle = app.clone();
    let keep = move |urls: Vec<tauri::Url>| {
        let code = urls.iter().find_map(|url| {
            url.as_str()
                .strip_prefix(margin_core::group::PAIR_LINK)
                .map(String::from)
        });
        if let Some(code) = code {
            *handle.state::<PairLink>().0.lock().unwrap() = Some(code);
            let _ = handle.emit("margin://pair-link", ());
        }
    };
    if let Ok(Some(urls)) = app.deep_link().get_current() {
        keep(urls);
    }
    // A simulator has no camera and takes no taps from scripts, so a development build
    // also pairs with a code given at launch:
    // SIMCTL_CHILD_HT2_PAIR_CODE=ht2-… xcrun simctl launch booted dev.heffatron2000.mobile
    #[cfg(debug_assertions)]
    if let Ok(code) = std::env::var("HT2_PAIR_CODE") {
        let link = format!("{}{code}", margin_core::group::PAIR_LINK);
        keep(tauri::Url::parse(&link).into_iter().collect());
    }
    app.deep_link().on_open_url(move |event| keep(event.urls()));
}

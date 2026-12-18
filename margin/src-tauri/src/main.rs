#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod browser;
mod page;
mod update;

use margin_core::{
    cli::{self, ipc},
    config, files,
    model::*,
    service::{Action, Service, Update},
    sidebar,
    terminal::Terminals,
};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};

/// Window requests from `ht2` that the frontend has not taken yet. They queue
/// here so a request that arrives while the app is starting is not lost.
#[derive(Default)]
struct CliInbox(Mutex<Vec<ipc::UiRequest>>);

/// Hands an `ht2` request to the window. A chat or page a person asked to see brings the
/// window forward, as do app actions that ask for focus; anything opened in the
/// background, such as `ht2 --background` chats and `ht2 browser` tabs, leaves it be.
pub(crate) fn to_window(handle: &AppHandle, request: ipc::UiRequest) {
    let raise = match &request {
        ipc::UiRequest::ShowChat { background, .. } => !background,
        ipc::UiRequest::ShowBrowser { tab, .. } => tab.is_none(),
        ipc::UiRequest::AppActions { batch, .. } => batch
            .actions
            .iter()
            .any(|numbered| numbered.action.asks_focus()),
        ipc::UiRequest::LoadBrowser { .. } => false,
    };
    handle.state::<CliInbox>().0.lock().unwrap().push(request);
    let _ = handle.emit("margin://cli", ());
    if !raise {
        return;
    }
    if let Some(window) = handle.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[tauri::command]
fn take_cli_requests(inbox: State<'_, CliInbox>) -> Vec<ipc::UiRequest> {
    std::mem::take(&mut inbox.0.lock().unwrap())
}

/// `~/.config/heffatron2000` on every platform, so a config can be shared across machines.
fn config_dir(app: &AppHandle) -> Result<std::path::PathBuf, String> {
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

/// The scheduled jobs of the last config that ran without errors, each with when it was
/// scheduled as it is now (see `config::reschedule`).
#[derive(Default)]
struct ScheduledJobs(Mutex<Vec<(config::Job, chrono::NaiveDateTime)>>);

/// A scheduled job that fell due, for the window to run with `schedule_run`.
#[derive(Clone, serde::Serialize)]
struct DueJob {
    name: String,
    /// Local time it fell due, as "YYYY-MM-DD HH:MM".
    at: String,
}

/// Checks every minute, just after it starts, which jobs fell due since the last check
/// and asks the window to run them. Jobs only run while the app is open; one missed while
/// the computer slept runs once when it wakes.
fn run_schedule(app: AppHandle) {
    use chrono::{Local, Timelike};
    let mut last = Local::now().naive_local();
    loop {
        let now = Local::now();
        let wait = 61 - u64::from(now.second().min(59));
        std::thread::sleep(std::time::Duration::from_secs(wait.min(30)));
        let now = Local::now().naive_local();
        let jobs = app.state::<ScheduledJobs>().0.lock().unwrap().clone();
        for (job, since) in &jobs {
            if let Some(at) = config::due(job, last.max(*since), now) {
                let due = DueJob {
                    name: job.name.clone(),
                    at: at.format("%Y-%m-%d %H:%M").to_string(),
                };
                let _ = app.emit("margin://schedule", due);
            }
        }
        last = now;
    }
}

/// Runs init.lua, keeps its palette commands and applies its settings. A failing run keeps
/// the last working config and its commands.
fn reload(app: &AppHandle, dir: &std::path::Path) -> config::Loaded {
    let (loaded, session) = config::read_session(dir);
    if let Some(session) = session {
        *app.state::<UserPalette>().0.lock().unwrap() = Some(session);
    }
    if let Some(config) = &loaded.config {
        browser::set_keymap(&config.keymap);
        let scheduled = app.state::<ScheduledJobs>();
        let mut jobs = scheduled.0.lock().unwrap();
        *jobs = config::reschedule(&jobs, &config.jobs, chrono::Local::now().naive_local());
        drop(jobs);
        app.state::<Arc<Service>>().apply_config(config);
        set_vibrancy(app, config.vibrancy);
    }
    loaded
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
fn palette_run(
    palette: State<'_, UserPalette>,
    service: State<'_, Arc<Service>>,
    id: u64,
    layout: Option<serde_json::Value>,
    folder: Option<String>,
) -> Result<LuaRun, String> {
    let recorded = match palette.0.lock().unwrap().as_ref() {
        Some(session) => session.run(id, layout)?,
        None => return Err("The config has no palette commands.".into()),
    };
    check_run(&service, recorded, folder)
}

/// Runs the Lua function a key binding names, like `palette_run`.
#[tauri::command(async)]
fn keymap_run(
    palette: State<'_, UserPalette>,
    service: State<'_, Arc<Service>>,
    function: u64,
    layout: Option<serde_json::Value>,
    folder: Option<String>,
) -> Result<LuaRun, String> {
    let recorded = match palette.0.lock().unwrap().as_ref() {
        Some(session) => session.run_binding(function, layout)?,
        None => return Err("The config has not loaded.".into()),
    };
    check_run(&service, recorded, folder)
}

/// Calls the function a palette step from `heffatron.ui.input` or `.pick_path` gave with
/// the answer, like `palette_run`.
#[tauri::command(async)]
fn palette_answer(
    palette: State<'_, UserPalette>,
    service: State<'_, Arc<Service>>,
    callback: u64,
    answer: String,
    layout: Option<serde_json::Value>,
    folder: Option<String>,
) -> Result<LuaRun, String> {
    let recorded = match palette.0.lock().unwrap().as_ref() {
        Some(session) => session.answer(callback, &answer, layout)?,
        None => return Err("The config has not loaded.".into()),
    };
    check_run(&service, recorded, folder)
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

/// Runs a scheduled job that fell due at `at`, or one the palette runs now, like
/// `palette_run`.
#[tauri::command(async)]
fn schedule_run(
    palette: State<'_, UserPalette>,
    service: State<'_, Arc<Service>>,
    name: String,
    at: String,
    layout: Option<serde_json::Value>,
    folder: Option<String>,
) -> Result<LuaRun, String> {
    let recorded = match palette.0.lock().unwrap().as_ref() {
        Some(session) => session.run_job(&name, &at, layout)?,
        None => return Err("The config has not loaded.".into()),
    };
    check_run(&service, recorded, folder)
}

/// Runs the `on_click` function of a status bar, card or tooltip item, or the function of
/// the menu item chosen (`event` None), like `palette_run`.
#[tauri::command(async)]
fn ui_click(
    palette: State<'_, UserPalette>,
    service: State<'_, Arc<Service>>,
    id: u64,
    event: Option<serde_json::Value>,
    layout: Option<serde_json::Value>,
    folder: Option<String>,
) -> Result<LuaRun, String> {
    let recorded = match palette.0.lock().unwrap().as_ref() {
        Some(session) => session.click(id, event, layout)?,
        None => return Err("The config has not loaded.".into()),
    };
    check_run(&service, recorded, folder)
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
    actions: Vec<margin_core::app_actions::Numbered>,
    commands: Vec<config::PaletteStep>,
    /// A question for the palette to ask once the rest is done.
    ask: Option<config::Ask>,
    /// Text for the clipboard, from `heffatron.app.copy`.
    copy: Option<String>,
}

fn check_run(
    service: &Arc<Service>,
    recorded: config::Recorded,
    folder: Option<String>,
) -> Result<LuaRun, String> {
    let actions = recorded.actions;
    let root = folder
        .map(|folder| margin_core::paths::expand(&folder, std::path::Path::new("/")))
        .or_else(margin_core::paths::home)
        .unwrap_or_default();
    let tasks = service.state()?.tasks;
    let (accepted, rejected) = margin_core::app_actions::check_in(actions, &root, &tasks);
    if !rejected.is_empty() {
        let reasons: Vec<String> = rejected
            .into_iter()
            .map(|(index, reason)| format!("change {}: {reason}", index + 1))
            .collect();
        return Err(reasons.join(" "));
    }
    // New chats, { chat = { prompt, … } }, start here; the window opens them by ID.
    let (accepted, failed) = service.start_chats(accepted, None);
    if !failed.is_empty() {
        let reasons: Vec<String> = failed
            .into_iter()
            .map(|(index, reason)| format!("change {}: {reason}", index + 1))
            .collect();
        return Err(reasons.join(" "));
    }
    Ok(LuaRun {
        actions: accepted,
        commands: recorded.commands,
        ask: recorded.ask,
        copy: recorded.copy,
    })
}

/// What a partly typed path could become, for the palette's folder and file pickers.
#[tauri::command(async)]
fn complete_path(
    input: String,
    base: Option<String>,
    files: bool,
) -> margin_core::paths::Completion {
    let home = margin_core::paths::home().unwrap_or_default();
    let base = base
        .filter(|base| !base.is_empty())
        .map(|base| margin_core::paths::expand(&base, &home))
        .filter(|base| base.is_dir())
        .unwrap_or(home);
    margin_core::paths::complete(&input, &base, files)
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
fn reveal_folder(path: String) -> Result<(), String> {
    let path = std::path::PathBuf::from(path);
    if !path.is_dir() {
        return Err(format!("{} is not a folder.", path.display()));
    }
    sidebar::reveal(&path)
}
/// A new chat in `folder` with agent `harness`, as `ht2` starts one from a terminal.
#[tauri::command(async)]
fn new_chat(
    service: State<'_, Arc<Service>>,
    folder: String,
    harness: Option<String>,
) -> Result<Task, String> {
    let path = std::path::Path::new(&folder);
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| folder.clone());
    service
        .create_in_folder(
            path,
            &format!("Chat in {name}"),
            None,
            harness.as_deref(),
            None,
            false,
            None,
        )
        .map(Task::without_history)
}

#[tauri::command(async)]
fn get_state(service: State<'_, Arc<Service>>) -> Result<AppState, String> {
    let mut state = service.state()?;
    state.tasks = state.tasks.into_iter().map(Task::without_history).collect();
    Ok(state)
}
#[tauri::command(async)]
fn set_task_archived(
    service: State<'_, Arc<Service>>,
    task_id: String,
    archived: bool,
) -> Result<Task, String> {
    service
        .set_task_archived(&task_id, archived)
        .map(Task::without_history)
}
#[tauri::command(async)]
fn rename_task(
    service: State<'_, Arc<Service>>,
    task_id: String,
    title: String,
) -> Result<Task, String> {
    service
        .rename_task(&task_id, &title)
        .map(Task::without_history)
}
#[tauri::command]
fn reveal_worktree(service: State<'_, Arc<Service>>, task_id: String) -> Result<(), String> {
    sidebar::reveal(std::path::Path::new(&service.task(&task_id)?.worktree_path))
}
#[tauri::command]
fn open_worktree_terminal(service: State<'_, Arc<Service>>, task_id: String) -> Result<(), String> {
    sidebar::open_terminal(std::path::Path::new(&service.task(&task_id)?.worktree_path))
}
/// The icons of these projects as data URLs, by project path; projects without one are left out.
#[tauri::command(async)]
fn project_icons(
    service: State<'_, Arc<Service>>,
    repo_paths: Vec<String>,
) -> std::collections::HashMap<String, String> {
    let mut icons = sidebar::project_icons(service.data_dir());
    repo_paths
        .into_iter()
        .filter_map(|path| Some((icons.remove(&sidebar::project_id(&path))?, path)))
        .map(|(icon, path)| (path, icon))
        .collect()
}
/// Asks for an image and makes it the project's icon. False when the user cancelled.
#[tauri::command]
async fn pick_project_icon(
    service: State<'_, Arc<Service>>,
    repo_path: String,
) -> Result<bool, String> {
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_title("Choose a project icon")
        .add_filter("Images", &["png", "jpg", "jpeg", "svg", "icns"])
        .pick_file()
        .await
    else {
        return Ok(false);
    };
    sidebar::set_project_icon(service.data_dir(), &repo_path, file.path())?;
    Ok(true)
}
#[tauri::command(async)]
fn reset_project_icon(service: State<'_, Arc<Service>>, repo_path: String) -> Result<(), String> {
    sidebar::reset_project_icon(service.data_dir(), &repo_path)
}
#[tauri::command]
async fn thread_details(
    service: State<'_, Arc<Service>>,
    task_id: String,
) -> Result<sidebar::ThreadDetails, String> {
    let task = service.task(&task_id)?;
    tauri::async_runtime::spawn_blocking(move || sidebar::thread_details(&task))
        .await
        .map_err(|e| e.to_string())
}
/// The Git state and pull request of a thread's working directory, for its chat's info
/// panel. `refresh_pr` looks the pull request up again instead of reusing the last minute's.
#[tauri::command]
async fn thread_info(
    path: String,
    refresh_pr: Option<bool>,
) -> Result<margin_core::thread_info::ThreadInfo, String> {
    tauri::async_runtime::spawn_blocking(move || {
        margin_core::thread_info::thread_info(
            std::path::Path::new(&path),
            refresh_pr.unwrap_or(false),
        )
    })
    .await
    .map_err(|e| e.to_string())
}
/// An attached image's bytes, sent raw so the app can show it from a blob URL. Reads only
/// image files inside the app's attachments folder.
#[tauri::command]
async fn read_attachment(
    service: State<'_, Arc<Service>>,
    path: String,
) -> Result<tauri::ipc::Response, String> {
    let root = service.data_dir().join("attachments");
    tauri::async_runtime::spawn_blocking(move || {
        margin_core::attachments::read_image(&root, std::path::Path::new(&path))
    })
    .await
    .map_err(|e| e.to_string())?
    .map(|(bytes, _)| tauri::ipc::Response::new(bytes))
}
/// An image file anywhere on disk, for chat messages that show one by its path. Reads
/// only image files, raw like `read_attachment`.
#[tauri::command]
async fn read_local_image(path: String) -> Result<tauri::ipc::Response, String> {
    tauri::async_runtime::spawn_blocking(move || {
        margin_core::attachments::read_local_image(std::path::Path::new(&path))
    })
    .await
    .map_err(|e| e.to_string())?
    .map(|(bytes, _)| tauri::ipc::Response::new(bytes))
}
#[tauri::command]
fn list_harnesses(service: State<'_, Arc<Service>>) -> Vec<HarnessInfo> {
    service.harnesses()
}
#[tauri::command]
async fn list_models(
    service: State<'_, Arc<Service>>,
    harness: String,
) -> Result<Vec<ModelOption>, String> {
    service.list_models(&harness).await
}
#[tauri::command]
async fn pick_project() -> Option<String> {
    rfd::AsyncFileDialog::new()
        .set_title("Choose a folder")
        .pick_folder()
        .await
        .map(|p| p.path().to_string_lossy().into())
}
#[tauri::command]
async fn create_task(
    service: State<'_, Arc<Service>>,
    repo_path: String,
    title: String,
    model: Option<String>,
    options: Option<CreateTaskOptions>,
    harness: Option<String>,
    effort: Option<String>,
) -> Result<Task, String> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let task = service.create_task_with_options(
            &repo_path,
            &title,
            model,
            options,
            harness.as_deref(),
        )?;
        match effort {
            Some(effort) => service.set_task_effort(&task.id, Some(effort)),
            None => Ok(task),
        }
        .map(Task::without_history)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn list_project_branches(
    service: State<'_, Arc<Service>>,
    repo_path: String,
) -> Result<Vec<ProjectBranch>, String> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.list_project_branches(&repo_path))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn send_message(
    service: State<'_, Arc<Service>>,
    task_id: String,
    text: String,
    attachments: Option<Vec<NewAttachment>>,
) -> Result<(), String> {
    service.start(
        &task_id,
        Action::Code(text, attachments.unwrap_or_default()),
    )
}
#[tauri::command]
async fn steer_message(
    service: State<'_, Arc<Service>>,
    task_id: String,
    text: String,
    attachments: Option<Vec<NewAttachment>>,
) -> Result<(), String> {
    let service = service.inner().clone();
    service
        .steer(&task_id, text, attachments.unwrap_or_default())
        .await
}
#[tauri::command(async)]
fn set_task_model(
    service: State<'_, Arc<Service>>,
    task_id: String,
    model: Option<String>,
) -> Result<Task, String> {
    service
        .set_task_model(&task_id, model)
        .map(Task::without_history)
}
#[tauri::command]
async fn provide_secrets(
    service: State<'_, Arc<Service>>,
    task_id: String,
    values: std::collections::HashMap<String, String>,
) -> Result<(), String> {
    service.provide_secrets(&task_id, values)
}
#[tauri::command(async)]
fn capture_diff(service: State<'_, Arc<Service>>, task_id: String) -> Result<(), String> {
    service.capture_diff(&task_id)
}
#[tauri::command]
async fn interrupt(service: State<'_, Arc<Service>>, task_id: String) -> Result<(), String> {
    service.interrupt(&task_id).await
}
#[tauri::command]
async fn approve(
    service: State<'_, Arc<Service>>,
    task_id: String,
    approval_id: String,
    decision: String,
) -> Result<(), String> {
    service.approve(&task_id, &approval_id, &decision).await
}
#[tauri::command(async)]
fn add_inline_terminal(service: State<'_, Arc<Service>>, task_id: String) -> Result<Task, String> {
    service
        .add_inline_terminal(&task_id)
        .map(Task::without_history)
}
#[tauri::command(async)]
fn save_terminal_transcript(
    service: State<'_, Arc<Service>>,
    task_id: String,
    message_id: String,
    text: String,
    styled: Option<String>,
) -> Result<(), String> {
    service.save_terminal_transcript(&task_id, &message_id, text, styled)
}
/// Heff's conversation, made the first time the window asks for it.
#[tauri::command(async)]
fn heff_state(service: State<'_, Arc<Service>>) -> Result<Task, String> {
    service.heff().map(Task::without_history)
}
#[tauri::command]
async fn send_heff(service: State<'_, Arc<Service>>, text: String) -> Result<(), String> {
    service.inner().clone().send_heff(text)
}
/// Clears Heff's conversation; the window asks the user to confirm first.
#[tauri::command]
async fn clear_heff(service: State<'_, Arc<Service>>) -> Result<Task, String> {
    service
        .inner()
        .clone()
        .clear_heff()
        .await
        .map(Task::without_history)
}
/// The window's workspaces, panes and tabs, for agents to see in their context.
#[tauri::command(async)]
fn report_layout(
    service: State<'_, Arc<Service>>,
    layout: serde_json::Value,
) -> Result<(), String> {
    service.set_layout(layout)
}
/// How the window applied a batch of app actions an agent asked for.
#[tauri::command(async)]
fn app_actions_done(
    service: State<'_, Arc<Service>>,
    batch_id: String,
    results: Vec<margin_core::app_actions::ActionResult>,
) -> Result<(), String> {
    service.app_actions_done(&batch_id, results)
}
#[tauri::command]
async fn refresh_task(service: State<'_, Arc<Service>>, task_id: String) -> Result<Task, String> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        service.refresh(&task_id).map(Task::without_history)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn list_files(
    service: State<'_, Arc<Service>>,
    task_id: String,
    path: String,
) -> Result<Vec<files::FileEntry>, String> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        files::list(&service.task_worktree(&task_id)?, &path)
    })
    .await
    .map_err(|e| e.to_string())?
}
/// A markdown tab's file, unless it has not changed since `since`.
#[tauri::command]
async fn read_markdown(
    path: String,
    since: Option<u64>,
) -> Result<Option<files::MarkdownFile>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        files::read_markdown(std::path::Path::new(&path), since)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn list_branches(
    service: State<'_, Arc<Service>>,
    task_id: String,
) -> Result<Vec<Branch>, String> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.list_branches(&task_id))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn compare_branch(
    service: State<'_, Arc<Service>>,
    task_id: String,
    base_ref: String,
) -> Result<Snapshot, String> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.compare_branch(&task_id, &base_ref))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
/// A shell or Neovim in a thread's worktree (`task_id`), or in a workspace folder (`folder`).
#[allow(clippy::too_many_arguments)]
async fn open_terminal(
    service: State<'_, Arc<Service>>,
    terminals: State<'_, Arc<Terminals>>,
    task_id: Option<String>,
    folder: Option<String>,
    cols: u16,
    rows: u16,
    path: Option<String>,
    line: Option<u32>,
) -> Result<String, String> {
    let service = service.inner().clone();
    let terminals = terminals.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let root = match (task_id, folder) {
            (Some(task_id), _) => service.task_worktree(&task_id)?,
            (None, Some(folder)) => {
                let root = std::fs::canonicalize(&folder)
                    .map_err(|_| format!("{folder} no longer exists."))?;
                if !root.is_dir() {
                    return Err(format!("{folder} is not a folder."));
                }
                root
            }
            (None, None) => return Err("A terminal needs a thread or a folder.".into()),
        };
        terminals.open(&root, cols, rows, path.as_deref(), line)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn write_terminal(
    terminals: State<'_, Arc<Terminals>>,
    session_id: String,
    data: String,
) -> Result<(), String> {
    let terminals = terminals.inner().clone();
    tauri::async_runtime::spawn_blocking(move || terminals.write(&session_id, &data))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn resize_terminal(
    terminals: State<'_, Arc<Terminals>>,
    session_id: String,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    let terminals = terminals.inner().clone();
    tauri::async_runtime::spawn_blocking(move || terminals.resize(&session_id, cols, rows))
        .await
        .map_err(|e| e.to_string())?
}
/// Removes the Git worktrees a closed workspace was in when they have no uncommitted
/// changes. `keep` holds folders still in use by other workspaces; running threads'
/// folders are kept too.
#[tauri::command]
async fn remove_clean_worktrees(
    service: State<'_, Arc<Service>>,
    folders: Vec<String>,
    keep: Vec<String>,
) -> Result<Vec<String>, String> {
    let mut keep: Vec<std::path::PathBuf> = keep.into_iter().map(Into::into).collect();
    keep.extend(
        service
            .state()?
            .tasks
            .iter()
            .filter(|task| ["running", "needsApproval"].contains(&task.status.as_str()))
            .filter(|task| !task.worktree_path.is_empty())
            .map(|task| task.worktree_path.clone().into()),
    );
    let folders: Vec<std::path::PathBuf> = folders.into_iter().map(Into::into).collect();
    let removed = tauri::async_runtime::spawn_blocking(move || {
        margin_core::worktrees::remove_clean(&folders, &keep)
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(removed
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect())
}
#[tauri::command]
async fn terminal_state(
    terminals: State<'_, Arc<Terminals>>,
    session_id: String,
) -> Result<margin_core::terminal::TerminalState, String> {
    let terminals = terminals.inner().clone();
    tauri::async_runtime::spawn_blocking(move || terminals.state(&session_id))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn close_terminal(
    terminals: State<'_, Arc<Terminals>>,
    session_id: String,
) -> Result<(), String> {
    let terminals = terminals.inner().clone();
    tauri::async_runtime::spawn_blocking(move || terminals.close(&session_id))
        .await
        .map_err(|e| e.to_string())?
}

/// A folder holding an `ht2` that is this build, for the app's own terminals, so `ht2`
/// there reaches this app even beside an installed release.
fn terminal_bin(data_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .ok()?;
    let bin = data_dir.join("bin");
    std::fs::create_dir_all(&bin).ok()?;
    #[cfg(unix)]
    {
        let link = bin.join("ht2");
        if std::fs::read_link(&link).ok().as_deref() != Some(exe.as_path()) {
            let _ = std::fs::remove_file(&link);
            std::os::unix::fs::symlink(&exe, &link).ok()?;
        }
    }
    #[cfg(windows)]
    {
        let copy = bin.join("ht2.exe");
        std::fs::copy(&exe, &copy).ok()?;
    }
    Some(bin)
}

fn main() {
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
    #[cfg(not(debug_assertions))]
    std::thread::spawn(|| {
        if let Ok(exe) = std::env::current_exe().and_then(std::fs::canonicalize) {
            let _ = cli::install::install(&exe, false);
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
    let app = builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_notification::init())
        .manage(update::Pending::default())
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .setup(|app| {
            #[cfg(target_os = "macos")]
            browser::watch_keys(app.handle().clone());
            // Release builds on Windows have no console, so a panic would leave no trace.
            // It is appended to crash.log beside the thread history instead.
            let crash_log = app.path().app_data_dir()?.join("crash.log");
            let report = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                use std::io::Write;
                if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&crash_log) {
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
            let handle = app.handle().clone();
            let service = Service::open(app.path().app_data_dir()?, move |update| {
                let _ = match update {
                    Update::Task(task) => handle.emit("margin://task", task),
                    Update::Text(text) => handle.emit("margin://text", text),
                    Update::AppActions(batch) => handle.emit("margin://app-actions", batch),
                    Update::Heff(task) => handle.emit("margin://heff", task),
                };
            })?;
            app.manage(service.clone());
            app.manage(UserPalette::default());
            app.manage(ScheduledJobs::default());
            let schedule = app.handle().clone();
            std::thread::spawn(move || run_schedule(schedule));
            if let Ok(dir) = config_dir(app.handle()) {
                service.set_config_dir(dir.clone());
                let _ = config::ensure(&dir, &service.legacy_config_lines().unwrap_or_default());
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
            app.manage(CliInbox::default());
            let (handle, data_dir, cli_service) = (app.handle().clone(), app.path().app_data_dir()?, service.clone());
            tauri::async_runtime::spawn(async move {
                let pages = handle.clone();
                let server = match ipc::Server::bind(&data_dir).await {
                    Ok(server) => server.browser(move |request| browser::handle(pages.clone(), request)),
                    Err(error) => return eprintln!("ht2 requests are unavailable: {error}"),
                };
                server.run(cli_service, move |request| to_window(&handle, request)).await;
            });
            let handle = app.handle().clone();
            let terminals = Terminals::new(move |event| { let _ = handle.emit("margin://terminal", event); });
            let data_dir = app.path().app_data_dir()?;
            terminals.set_app(data_dir.clone(), terminal_bin(&data_dir));
            app.manage(terminals);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![get_state, load_config, reload_config, palette_commands, palette_run, palette_answer, ui_render, ui_click, ui_menu, ui_tooltip, schedule_run, keymap_run, complete_path, config_themes, set_config_theme, set_config_value, reveal_folder, new_chat, set_task_archived, rename_task, reveal_worktree, open_worktree_terminal, project_icons, pick_project_icon, reset_project_icon, thread_details, thread_info, read_attachment, read_local_image, list_harnesses, list_models, pick_project, create_task, list_project_branches, send_message, steer_message, provide_secrets, set_task_model, capture_diff, interrupt, approve, refresh_task, list_files, read_markdown, list_branches, compare_branch, add_inline_terminal, save_terminal_transcript, open_terminal, write_terminal, resize_terminal, terminal_state, remove_clean_worktrees, close_terminal, take_cli_requests, report_layout, app_actions_done, heff_state, send_heff, clear_heff, browser::browser_open, browser::browser_place, browser::browser_navigate, browser::browser_history, browser::browser_focus, browser::browser_script, browser::browser_zoom, browser::browser_close, browser::browser_snapshot, browser::open_external, update::check_for_update, update::install_update])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let service = window.state::<Arc<Service>>();
                let active = service.state().map(|s| s.tasks.iter().any(|t| ["running", "needsApproval"].contains(&t.status.as_str()))).unwrap_or(false);
                if active && rfd::MessageDialog::new().set_title("Stop active tasks and quit?").set_description("Quitting stops the agent CLI processes. Local changes and conversations are kept, but active turns are not automatically replayed.").set_buttons(rfd::MessageButtons::YesNo).show() != rfd::MessageDialogResult::Yes { api.prevent_close(); }
            }
        })
        .build(tauri::generate_context!())
        .expect("Could not start heffatron2000");
    app.run(|handle, event| {
        if let tauri::RunEvent::ExitRequested { .. } = event {
            handle.state::<Arc<Terminals>>().shutdown();
            let service = handle.state::<Arc<Service>>().inner().clone();
            tauri::async_runtime::block_on(service.shutdown());
        }
    });
}

//! The daemon's workspaces: their panes and tabs, saved in `workspaces.json`, and every
//! change made to them. Agents', Heff's and `ht2`'s app actions, init.lua's commands and
//! scheduled jobs all apply here, so none of them needs a window open. Windows show the
//! workspaces, edit them through [`Daemon::set_workspaces`], and are told where to put the
//! keyboard afterwards.
use crate::{
    app_actions::{ActionResult, AppActionBatch, Numbered},
    apply::{self, Home, Options},
    cli::ipc::UiRequest,
    config,
    daemon::Daemon,
    model::{Task, HEFF_ID},
};
use chrono::NaiveDateTime;
use ht2_client::{
    layout::{self, Tab, Widget, Workspaces},
    protocol::{
        ConfigFile, ConfigFiles, Event, PreferenceChange, Preferences, VersionedWorkspaces,
        WorkspacesEdit,
    },
};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// What only a window can do, sent to the connected windows as [`Event::Window`].
#[derive(Clone, Debug, Serialize)]
#[serde(
    tag = "command",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum WindowRequest {
    /// Workspaces changed by actions: show `focus`, keep `background` tabs from taking
    /// the keyboard, and start the terminals of `wake`'s workspaces to type into them.
    Applied {
        focus: Option<Focus>,
        background: Vec<String>,
        wake: Vec<String>,
        /// The panes a batch of Heff's touched, for its closing animation.
        heff_panes: Option<Vec<String>>,
        clear_heff: bool,
        /// Bring the window to the front.
        raise: bool,
    },
    /// Load browser tab `tab`'s page, hidden if it is off screen, for `ht2 browser`.
    LoadBrowser { tab: String },
    /// Built-in palette commands a scheduled job asked for.
    Commands { ids: Vec<String> },
    /// Something went wrong with no one watching, such as a scheduled job failing.
    Notice { text: String },
}

impl WindowRequest {
    pub fn raises(&self) -> bool {
        matches!(self, WindowRequest::Applied { raise: true, .. })
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Focus {
    pub workspace_id: String,
    pub tab_id: String,
}

pub(crate) struct Desk {
    path: PathBuf,
    spaces: Mutex<VersionedWorkspaces>,
    /// The pane with keyboard focus on the window used last.
    focused: Mutex<Option<String>>,
    /// The terminal session each terminal tab shows, once a window has started it.
    shells: Mutex<HashMap<String, String>>,
    prefs_path: PathBuf,
    prefs: Mutex<Saved>,
    /// The last config that loaded, for its scheduled jobs.
    config: Mutex<Option<config::Session>>,
    jobs: Mutex<Vec<(config::Job, NaiveDateTime)>>,
}

impl Desk {
    pub(crate) fn open(data_dir: &Path) -> Self {
        let path = data_dir.join("workspaces.json");
        let spaces = std::fs::read(&path)
            .ok()
            .and_then(|body| serde_json::from_slice(&body).ok())
            .unwrap_or_default();
        let prefs_path = data_dir.join("preferences.json");
        let prefs = std::fs::read(&prefs_path)
            .ok()
            .and_then(|body| serde_json::from_slice(&body).ok())
            .unwrap_or_default();
        Self {
            path,
            prefs_path,
            prefs: Mutex::new(prefs),
            spaces: Mutex::new(spaces),
            focused: Mutex::default(),
            shells: Mutex::default(),
            config: Mutex::default(),
            jobs: Mutex::default(),
        }
    }

    pub(crate) fn opened_shell(&self, tab: Option<String>, session: &str) {
        if let Some(tab) = tab {
            self.shells.lock().unwrap().insert(tab, session.into());
        }
    }

    pub(crate) fn closed_shell(&self, session: &str) {
        self.shells
            .lock()
            .unwrap()
            .retain(|_, open| open != session);
    }

    pub(crate) fn shell_of(&self, tab: &str) -> Option<String> {
        self.shells.lock().unwrap().get(tab).cloned()
    }

    fn tab_of_session(&self, session: &str) -> Option<String> {
        let shells = self.shells.lock().unwrap();
        shells
            .iter()
            .find(|(_, open)| open.as_str() == session)
            .map(|(tab, _)| tab.clone())
    }
}

/// Preferences as `preferences.json` keeps them: shared ones, and each device's by its ID.
#[derive(Default, Serialize, serde::Deserialize)]
struct Saved {
    shared: serde_json::Map<String, Value>,
    devices: HashMap<String, serde_json::Map<String, Value>>,
}

/// The device preference holding the workspace a device shows.
const SHOWN: &str = "workspace";

/// Writes `body` to `path` through a temporary file, so a crash never leaves half of it.
fn save(path: &Path, body: &[u8]) {
    let temporary = path.with_extension("json.new");
    if std::fs::write(&temporary, body)
        .and_then(|()| std::fs::rename(&temporary, path))
        .is_err()
    {
        eprintln!("ht2 daemon: could not save {}", path.display());
    }
}

/// The workspaces without which one is on screen, to tell an edit of what every device
/// shares from one device switching workspace.
fn shared_part(state: &Workspaces) -> Workspaces {
    Workspaces {
        workspaces: state.workspaces.clone(),
        active: String::new(),
    }
}

/// A local time as "YYYY-MM-DD HH:MM", as jobs are told when they fell due.
fn minute(time: NaiveDateTime) -> String {
    time.format("%Y-%m-%d %H:%M").to_string()
}

impl Daemon {
    pub fn workspaces(&self) -> VersionedWorkspaces {
        self.desk.spaces.lock().unwrap().clone()
    }

    /// The workspaces as `device` sees them, with the one it shows on screen.
    pub fn workspaces_for(&self, device: &str) -> VersionedWorkspaces {
        let mut spaces = self.workspaces();
        spaces.state.active = self.shown(device, &spaces.state);
        spaces
    }

    /// The workspace `device` shows: its own choice while that workspace exists, else
    /// the one the device used last shows, which is also what a new device starts with.
    fn shown(&self, device: &str, state: &Workspaces) -> String {
        let prefs = self.desk.prefs.lock().unwrap();
        prefs
            .devices
            .get(device)
            .and_then(|own| own.get(SHOWN))
            .and_then(Value::as_str)
            .filter(|id| state.get(id).is_some())
            .map_or_else(|| state.active.clone(), String::from)
    }

    /// An event as `device` hears it: workspaces with its own on screen, and only shared
    /// preferences and its own.
    pub(crate) fn for_device(&self, event: Event, device: &str) -> Option<Event> {
        match event {
            Event::Workspaces(mut spaces) => {
                spaces.state.active = self.shown(device, &spaces.state);
                Some(Event::Workspaces(spaces))
            }
            Event::Preference(change)
                if change
                    .device
                    .as_deref()
                    .is_some_and(|owner| owner != device) =>
            {
                None
            }
            event => Some(event),
        }
    }

    pub fn preferences(&self, device: &str) -> Preferences {
        let prefs = self.desk.prefs.lock().unwrap();
        Preferences {
            shared: prefs.shared.clone(),
            device: prefs.devices.get(device).cloned().unwrap_or_default(),
        }
    }

    /// Keeps a preference, shared or `device`'s own, and tells the clients that see it.
    pub fn set_preference(
        &self,
        device: &str,
        key: String,
        value: Option<Value>,
        shared: bool,
    ) -> Result<(), String> {
        if key.is_empty() || key.len() > 200 {
            return Err("A preference needs a name of 1 to 200 characters.".into());
        }
        self.store_preference(device, &key, value.clone(), shared);
        let _ = self.events.send(Event::Preference(PreferenceChange {
            key,
            value,
            shared,
            device: (!shared).then(|| device.to_string()),
        }));
        Ok(())
    }

    fn store_preference(&self, device: &str, key: &str, value: Option<Value>, shared: bool) {
        let mut prefs = self.desk.prefs.lock().unwrap();
        let map = if shared {
            &mut prefs.shared
        } else {
            prefs.devices.entry(device.into()).or_default()
        };
        let changed = match value {
            Some(value) => map.insert(key.into(), value.clone()).as_ref() != Some(&value),
            None => map.remove(key).is_some(),
        };
        if changed {
            save(
                &self.desk.prefs_path,
                &serde_json::to_vec(&*prefs).unwrap_or_default(),
            );
        }
    }

    pub fn focus(&self, pane: Option<String>) {
        *self.desk.focused.lock().unwrap() = pane;
    }

    /// The workspaces as agents see them.
    pub fn layout_report(&self) -> serde_json::Value {
        let tasks = self.tasks();
        let spaces = self.desk.spaces.lock().unwrap();
        let focused = self.desk.focused.lock().unwrap().clone();
        apply::report(&spaces.state, focused.as_deref(), &tasks)
    }

    fn tasks(&self) -> Vec<Task> {
        self.service
            .state()
            .map(|state| state.tasks)
            .unwrap_or_default()
    }

    /// Saves `state` as the next version and tells every client and the agents.
    fn commit(&self, spaces: &mut VersionedWorkspaces, state: Workspaces, tasks: &[Task]) {
        spaces.version += 1;
        spaces.state = state;
        save(
            &self.desk.path,
            &serde_json::to_vec(&*spaces).unwrap_or_default(),
        );
        let focused = self.desk.focused.lock().unwrap().clone();
        let _ = self
            .service
            .set_layout(apply::report(&spaces.state, focused.as_deref(), tasks));
        let _ = self.events.send(Event::Workspaces(spaces.clone()));
        // A tab's shell runs until its tab closes, on whichever device closed it.
        let mut closed = Vec::new();
        self.desk.shells.lock().unwrap().retain(|tab, session| {
            let open = spaces.state.find_tab(tab).is_some();
            if !open {
                closed.push(session.clone());
            }
            open
        });
        if !closed.is_empty() {
            let terminals = self.terminals.clone();
            std::thread::spawn(move || {
                for session in closed {
                    let _ = terminals.close(&session);
                }
            });
        }
    }

    /// `device`'s edit. Switching workspace is its own and always accepted; a change to
    /// what every device shares is accepted only if nothing else changed the workspaces
    /// since the version it started from.
    pub fn set_workspaces(&self, device: &str, base: u64, state: Workspaces) -> WorkspacesEdit {
        let tasks = self.tasks();
        let mut spaces = self.desk.spaces.lock().unwrap();
        let shared = shared_part(&state) != shared_part(&spaces.state);
        if shared && base != spaces.version {
            let mut current = spaces.state.clone();
            current.active = self.shown(device, &current);
            return WorkspacesEdit {
                accepted: false,
                version: spaces.version,
                state: Some(current),
            };
        }
        // The workspace on screen for actions that name "active" is the one on the
        // device used last.
        self.store_preference(
            device,
            SHOWN,
            Some(Value::String(state.active.clone())),
            false,
        );
        if shared {
            self.commit(&mut spaces, state, &tasks);
        } else if spaces.state.active != state.active {
            spaces.state.active = state.active;
            save(
                &self.desk.path,
                &serde_json::to_vec(&*spaces).unwrap_or_default(),
            );
            let focused = self.desk.focused.lock().unwrap().clone();
            let _ =
                self.service
                    .set_layout(apply::report(&spaces.state, focused.as_deref(), &tasks));
        }
        WorkspacesEdit {
            accepted: true,
            version: spaces.version,
            state: None,
        }
    }

    /// What closing these tabs would interrupt: a program in front of a terminal's shell,
    /// or a chat's active turn.
    fn busy(&self, tabs: &[&Tab], tasks: &[Task]) -> Vec<String> {
        tabs.iter()
            .filter_map(|tab| match tab.widget {
                Widget::Terminal => {
                    let session = self.desk.shells.lock().unwrap().get(&tab.id).cloned()?;
                    let state = self.terminals.state(&session).ok()?;
                    state.busy.then(|| {
                        format!(
                            "{} is running in a terminal",
                            state.program.unwrap_or_else(|| "a program".into())
                        )
                    })
                }
                Widget::Chat => {
                    let task = tasks
                        .iter()
                        .find(|task| Some(task.id.as_str()) == tab.chat_of())?;
                    let turn = match task.status.as_str() {
                        "running" => "is working",
                        "needsApproval" => "is waiting for approval",
                        "asking" => "is waiting for your answer",
                        _ => return None,
                    };
                    Some(format!("\"{}\" {turn}", task.title))
                }
                _ => None,
            })
            .collect()
    }

    /// Applies a batch of checked app actions, saves the result, tells the windows where
    /// to focus, then types what it asks into terminals once they run. Answers with the
    /// results in the order of the actions. `launch` starts the app to show a focus the
    /// batch asks for when no window is open.
    pub async fn apply(
        self: &Arc<Self>,
        batch: AppActionBatch,
        home: Home,
        trusted: bool,
        launch: bool,
    ) -> Vec<ActionResult> {
        let daemon = self.clone();
        let heff = batch.task_id == HEFF_ID;
        let applied = tokio::task::spawn_blocking(move || {
            let tasks = daemon.tasks();
            let focused_pane = daemon.desk.focused.lock().unwrap().clone();
            let busy = |tabs: &[&Tab]| daemon.busy(tabs, &tasks);
            let options = Options {
                trusted,
                home,
                focused_pane,
                busy: &busy,
            };
            let mut spaces = daemon.desk.spaces.lock().unwrap();
            let applied = apply::apply(&batch, &spaces.state, &options);
            if applied.state != spaces.state {
                daemon.commit(&mut spaces, applied.state.clone(), &tasks);
            }
            applied
        })
        .await;
        let Ok(applied) = applied else {
            return Vec::new();
        };
        let wake = applied
            .typing
            .iter()
            .filter_map(|typing| Some(applied.state.find_tab(&typing.tab)?.0.id.clone()))
            .collect();
        let raise = applied.focus.is_some();
        self.window(
            WindowRequest::Applied {
                focus: applied.focus.clone().map(|(workspace_id, tab_id)| Focus {
                    workspace_id,
                    tab_id,
                }),
                background: applied.background.clone(),
                wake,
                heff_panes: heff.then(|| applied.touched.clone()),
                clear_heff: applied.clear_heff,
                raise,
            },
            launch && raise,
        );
        let typed = applied.typing.into_iter().map(|typing| {
            let daemon = self.clone();
            async move {
                let failure = daemon.type_into(&typing.tab, &typing.text, typing.run).await;
                let tab = &typing.tab;
                let text = &typing.text;
                match failure {
                    Some(failure) => ActionResult {
                        ok: false,
                        summary: format!("type: {failure}."),
                        ..typing.result
                    },
                    None => ActionResult {
                        summary: if typing.run {
                            format!("Ran \"{text}\" in terminal tab {tab}.")
                        } else {
                            format!("Typed \"{text}\" into terminal tab {tab}, without pressing Enter.")
                        },
                        ..typing.result
                    },
                }
            }
        });
        let mut results = applied.results;
        results.extend(futures_join(typed).await);
        results.sort_by_key(|result| result.index);
        results
    }

    /// Starts a shell tab's shell, at a standard size until a window shows it, so actions
    /// can type into it with no window open.
    fn start_shell(&self, tab: &str) -> Result<(), String> {
        if self
            .desk
            .shell_of(tab)
            .is_some_and(|session| self.terminals.alive(&session))
        {
            return Ok(());
        }
        let folder = {
            let spaces = self.desk.spaces.lock().unwrap();
            let (workspace, _, found) = spaces
                .state
                .find_tab(tab)
                .ok_or("that tab is no longer open")?;
            if found.file.is_some() {
                return Err("text can only be typed into a shell's terminal tab".into());
            }
            found
                .cwd
                .clone()
                .unwrap_or_else(|| workspace.folder.clone())
        };
        let root = crate::daemon::terminal_root(&self.service, None, Some(folder))?;
        let session = self.terminals.open(&root, 80, 24, None, None)?;
        self.desk.opened_shell(Some(tab.into()), &session);
        Ok(())
    }

    /// Types text at a terminal tab's prompt, pressing Enter after it only for `run`, once
    /// its shell has started and while no program runs in front of it. Answers why it
    /// could not.
    async fn type_into(self: &Arc<Self>, tab: &str, text: &str, run: bool) -> Option<String> {
        let daemon = self.clone();
        let owned = tab.to_string();
        match tokio::task::spawn_blocking(move || daemon.start_shell(&owned)).await {
            Ok(Err(failure)) => return Some(failure),
            Err(failure) => return Some(failure.to_string()),
            Ok(Ok(())) => {}
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut since = None;
        let mut busy = false;
        while Instant::now() < deadline {
            let session = self.desk.shells.lock().unwrap().get(tab).cloned();
            if let Some(session) = session {
                // A moment after it opens, so a new shell has read its startup files.
                let started = *since.get_or_insert_with(Instant::now);
                if started.elapsed() >= Duration::from_millis(600) {
                    if let Ok(state) = self.terminals.state(&session) {
                        busy = state.busy;
                        if !busy {
                            let data = if run {
                                format!("{text}\r")
                            } else {
                                text.to_string()
                            };
                            return self.terminals.write(&session, &data).err();
                        }
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        Some(if busy {
            "a program is running in that terminal, so nothing was typed".into()
        } else {
            "the terminal's shell did not start".into()
        })
    }

    /// Applies the app actions a thread's turn asked for, and tells the thread how they went.
    pub(crate) async fn apply_thread_batch(self: &Arc<Self>, batch: AppActionBatch) {
        let id = batch.id.clone();
        let results = self.apply(batch, Home::Thread, false, false).await;
        if let Err(error) = self.service.app_actions_done(&id, results) {
            eprintln!("ht2 daemon: {error}");
        }
    }

    /// Carries out what `ht2` asked for.
    pub fn ui(self: &Arc<Self>, request: UiRequest) {
        match request {
            UiRequest::AppActions {
                batch,
                folder,
                terminal,
            } => {
                // What names nothing is the tab of the terminal ht2 ran in, else its
                // folder's workspace; never what happens to be on screen.
                let tab = terminal.and_then(|session| self.desk.tab_of_session(&session));
                let home = tab
                    .or_else(|| {
                        let spaces = self.desk.spaces.lock().unwrap();
                        layout::workspace_for(&spaces.state.workspaces, &folder)
                            .map(|item| item.id.clone())
                    })
                    .map_or(Home::Nothing, Home::At);
                let daemon = self.clone();
                tokio::spawn(async move {
                    let id = batch.id.clone();
                    let results = daemon.apply(batch, home, true, true).await;
                    let _ = daemon.service.app_actions_done(&id, results);
                });
            }
            UiRequest::ShowChat {
                task_id,
                folder,
                terminal,
                background,
            } => self.show_chat(&task_id, &folder, terminal, background),
            UiRequest::ShowBrowser {
                url,
                folder,
                terminal,
                tab,
            } => self.show_browser(&url, &folder, terminal, tab),
            UiRequest::LoadBrowser { tab } => self.window(WindowRequest::LoadBrowser { tab }, true),
        }
    }

    /// Changes the workspaces with `change`, which answers the tab to focus, if any.
    fn edit(
        &self,
        change: impl FnOnce(&mut Workspaces) -> Option<(String, String)>,
    ) -> Option<(String, String)> {
        let tasks = self.tasks();
        let mut spaces = self.desk.spaces.lock().unwrap();
        let mut state = spaces.state.clone();
        let focus = change(&mut state);
        if let Some((workspace, _)) = &focus {
            state.active = workspace.clone();
        }
        if state != spaces.state {
            self.commit(&mut spaces, state, &tasks);
        }
        focus
    }

    fn show_focus(&self, focus: Option<(String, String)>, background: Vec<String>) {
        let raise = focus.is_some();
        self.window(
            WindowRequest::Applied {
                focus: focus.map(|(workspace_id, tab_id)| Focus {
                    workspace_id,
                    tab_id,
                }),
                background,
                wake: Vec::new(),
                heff_panes: None,
                clear_heff: false,
                raise,
            },
            raise,
        );
    }

    /// Shows a thread as a chat tab: in place of the app terminal `ht2` ran in; else where
    /// it is already open; else in the workspace for `folder`, made if there is none. In
    /// the background, it opens beside what is on screen without taking focus.
    fn show_chat(&self, task: &str, folder: &str, terminal: Option<String>, background: bool) {
        let terminal_tab = terminal.and_then(|session| self.desk.tab_of_session(&session));
        let chat = Tab::chat(task);
        let opened = chat.id.clone();
        let focus = self.edit(|state| {
            if background {
                if state.find_chat(task).is_some() {
                    return None;
                }
                add_or_create(state, folder, chat, false);
                return None;
            }
            if let Some(holder) =
                terminal_tab.and_then(|tab| Some((state.find_tab(&tab)?.0.id.clone(), tab)))
            {
                let item = state.get(&holder.0)?.clone();
                state.set_layout(
                    &item.id,
                    layout::replace_tab(item.layout.as_ref(), &holder.1, chat),
                );
                return Some((item.id, opened.clone()));
            }
            if let Some((item, _, tab)) = state.find_chat(task) {
                let (item, tab) = (item.clone(), tab.id.clone());
                state.set_layout(&item.id, layout::select_tab(item.layout.as_ref(), &tab));
                return Some((item.id, tab));
            }
            Some(add_or_create(state, folder, chat, true))
        });
        self.show_focus(focus, if background { vec![opened] } else { Vec::new() });
    }

    /// Shows a page in a browser tab: in place of the app terminal `ht2 browse` ran in,
    /// else in the workspace for `folder`. With `tab`, `ht2 browser open` chose its ID and
    /// it loads in the background.
    fn show_browser(&self, url: &str, folder: &str, terminal: Option<String>, tab: Option<String>) {
        let mut page = Tab::browser(url);
        if let Some(tab) = tab {
            page.id = tab.clone();
            self.edit(|state| {
                add_or_create(state, folder, page, false);
                None
            });
            self.window(WindowRequest::LoadBrowser { tab }, true);
            return;
        }
        let terminal_tab = terminal.and_then(|session| self.desk.tab_of_session(&session));
        let opened = page.id.clone();
        let focus = self.edit(|state| {
            if let Some((item, tab)) =
                terminal_tab.and_then(|tab| Some((state.find_tab(&tab)?.0.clone(), tab)))
            {
                state.set_layout(
                    &item.id,
                    layout::replace_tab(item.layout.as_ref(), &tab, page),
                );
                return Some((item.id, opened));
            }
            Some(add_or_create(state, folder, page, true))
        });
        self.show_focus(focus, Vec::new());
    }

    /// Follows the config folder: runs init.lua again whenever a file in it changes, keeps
    /// its settings and scheduled jobs, and runs the jobs as they fall due.
    pub fn follow_config(self: &Arc<Self>, dir: PathBuf) {
        *self.config_dir.lock().unwrap() = Some(dir.clone());
        // Without Git the config still works; it only cannot be shared.
        if let Err(error) = crate::config_repo::prepare(&dir) {
            eprintln!("ht2 daemon: the config folder is not a Git repository: {error}");
        }
        let daemon = self.clone();
        std::thread::spawn(move || {
            let mut last = None;
            loop {
                let current = config::fingerprint(&dir);
                if last.as_ref() != Some(&current) {
                    let (loaded, session) = config::read_session(&dir);
                    match (&loaded.config, session) {
                        (Some(config), Some(session)) => {
                            daemon.service.apply_config(config);
                            let now = chrono::Local::now().naive_local();
                            // Only the jobs addressed to this computer run here.
                            let here: Vec<config::Job> = config
                                .jobs
                                .iter()
                                .filter(|job| job.runs_on(&daemon.device().name))
                                .cloned()
                                .collect();
                            let mut jobs = daemon.desk.jobs.lock().unwrap();
                            *jobs = config::reschedule(&jobs, &here, now);
                            drop(jobs);
                            *daemon.desk.config.lock().unwrap() = Some(session);
                            // Clients with no config folder, such as phones, read it again.
                            let _ = daemon.events.send(Event::Config);
                        }
                        _ => eprintln!(
                            "ht2 daemon: init.lua did not load: {}",
                            loaded.error.unwrap_or_default()
                        ),
                    }
                    last = Some(current);
                }
                std::thread::sleep(Duration::from_millis(400));
            }
        });
        let daemon = self.clone();
        let runtime = tokio::runtime::Handle::current();
        std::thread::spawn(move || daemon.run_schedule(runtime));
    }

    /// The config folder's text files, for a client with none of its own.
    pub async fn config_files(&self) -> Result<ConfigFiles, String> {
        let dir = self
            .config_dir
            .lock()
            .unwrap()
            .clone()
            .ok_or("This daemon has no config folder.")?;
        tokio::task::spawn_blocking(move || read_config_files(&dir))
            .await
            .map_err(|e| e.to_string())
    }

    /// Checks every minute, just after it starts, which jobs fell due since the last check
    /// and runs them. A job missed while the computer slept runs once when it wakes.
    fn run_schedule(self: Arc<Self>, runtime: tokio::runtime::Handle) {
        use chrono::{Local, Timelike};
        let mut last = Local::now().naive_local();
        loop {
            let wait = 61 - u64::from(Local::now().second().min(59));
            std::thread::sleep(Duration::from_secs(wait.min(30)));
            let now = Local::now().naive_local();
            let jobs = self.desk.jobs.lock().unwrap().clone();
            for (job, since) in &jobs {
                if let Some(at) = config::due(job, last.max(*since), now) {
                    let (daemon, name) = (self.clone(), job.name.clone());
                    runtime.spawn(async move {
                        if let Err(error) = daemon.run_job(&name, &minute(at)).await {
                            let text = format!("Scheduled job \"{name}\": {error}");
                            eprintln!("ht2 daemon: {text}");
                            daemon.window(WindowRequest::Notice { text }, false);
                        }
                    });
                }
            }
            last = now;
        }
    }

    /// Runs scheduled job `name` as if it fell due at `at`, and applies what it asks for.
    pub async fn run_job(self: &Arc<Self>, name: &str, at: &str) -> Result<(), String> {
        let daemon = self.clone();
        let (name, at) = (name.to_string(), at.to_string());
        let (actions, commands) = tokio::task::spawn_blocking(move || {
            let tasks = daemon.tasks();
            let (screen, folder) = {
                let spaces = daemon.desk.spaces.lock().unwrap();
                let focused = daemon.desk.focused.lock().unwrap().clone();
                let folder = spaces
                    .state
                    .get(&spaces.state.active)
                    .map(|item| item.folder.clone());
                (
                    apply::screen(&spaces.state, focused.as_deref(), &tasks),
                    folder,
                )
            };
            let recorded = {
                let session = daemon.desk.config.lock().unwrap();
                session
                    .as_ref()
                    .ok_or("The config has not loaded.")?
                    .run_job(&name, &at, Some(screen))?
            };
            let actions = serde_json::to_value(recorded.actions).map_err(|e| e.to_string())?;
            let accepted = crate::daemon::check_actions(&daemon.service, actions, folder)?;
            let accepted: Vec<Numbered> =
                serde_json::from_value(accepted).map_err(|e| e.to_string())?;
            let commands: Vec<String> = recorded.commands.into_iter().map(|step| step.id).collect();
            Ok::<_, String>((accepted, commands))
        })
        .await
        .map_err(|e| e.to_string())??;
        if !actions.is_empty() {
            let batch = AppActionBatch {
                id: layout::new_id(),
                task_id: String::new(),
                actions,
            };
            let failed: Vec<String> = self
                .apply(batch, Home::Thread, true, false)
                .await
                .into_iter()
                .filter(|result| !result.ok)
                .map(|result| result.summary)
                .collect();
            if !failed.is_empty() {
                return Err(failed.join(" "));
            }
        }
        if !commands.is_empty() {
            self.window(WindowRequest::Commands { ids: commands }, false);
        }
        Ok(())
    }

    /// Runs scheduled job `name` now, if it is addressed to this computer.
    pub async fn run_job_now(self: &Arc<Self>, name: &str) -> Result<(), String> {
        let addressed = self
            .desk
            .jobs
            .lock()
            .unwrap()
            .iter()
            .any(|(job, _)| job.name == name);
        if !addressed {
            return Err(format!(
                "\"{name}\" is not a job of {}: its on names other devices, or the config has not loaded.",
                self.device().name
            ));
        }
        self.run_job(name, &minute(chrono::Local::now().naive_local()))
            .await
    }
}

/// Adds `tab` to the workspace for `folder`, else to a new workspace there. Shown when
/// `show`; otherwise only a pane off screen shows it, and a new workspace goes on screen
/// only when none is. Answers its workspace and tab.
fn add_or_create(state: &mut Workspaces, folder: &str, tab: Tab, show: bool) -> (String, String) {
    let id = tab.id.clone();
    if let Some(item) = layout::workspace_for(&state.workspaces, folder).cloned() {
        let select = show || item.id != state.active;
        state.set_layout(
            &item.id,
            layout::add_tab(item.layout.as_ref(), tab, None, select),
        );
        return (item.id, id);
    }
    let added = layout::new_workspace(folder, tab);
    let workspace = added.id.clone();
    if show || state.get(&state.active).is_none() {
        state.active = workspace.clone();
    }
    state.workspaces.push(added);
    (workspace, id)
}

/// Waits for every future, in order.
pub(crate) async fn futures_join<T>(
    futures: impl IntoIterator<Item = impl std::future::Future<Output = T> + Send + 'static>,
) -> Vec<T>
where
    T: Send + 'static,
{
    let handles: Vec<_> = futures.into_iter().map(tokio::spawn).collect();
    let mut out = Vec::new();
    for handle in handles {
        if let Ok(value) = handle.await {
            out.push(value);
        }
    }
    out
}

/// The largest config file sent to a client, and the most files.
const CONFIG_FILE_LIMIT: u64 = 1024 * 1024;
const CONFIG_FILES_LIMIT: usize = 500;

/// Every text file in the config folder `dir`, except Git's and `local.lua`, which belongs
/// to this computer alone.
fn read_config_files(dir: &Path) -> ConfigFiles {
    let commit = crate::git::text(dir, &["rev-parse", "HEAD"])
        .ok()
        .map(|commit| commit.trim().to_string())
        .filter(|commit| !commit.is_empty());
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(folder) = pending.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            let Ok(relative) = path.strip_prefix(dir) else {
                continue;
            };
            let name: Vec<_> = relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect();
            if name.first().is_some_and(|first| first == ".git") || name == ["local.lua"] {
                continue;
            }
            if meta.is_dir() {
                pending.push(path);
            } else if meta.len() <= CONFIG_FILE_LIMIT && files.len() < CONFIG_FILES_LIMIT {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    files.push(ConfigFile {
                        path: name.join("/"),
                        text,
                    });
                }
            }
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    ConfigFiles { commit, files }
}

//! `ht2 daemon`: heffatron2000's backend without a window. It owns the threads, agent
//! CLIs and terminals, and serves them to clients over the protocol in
//! [`ht2_client::protocol`], so turns and shells keep running when no window is open.
use crate::{
    app_actions,
    apply::Home,
    attachments,
    desk::{Desk, WindowRequest},
    files,
    model::{id, Task},
    paths,
    service::{Action, Service, Update},
    sidebar,
    terminal::Terminals,
    thread_info, worktrees,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use ht2_client::{
    connection::{write_line, RequestHandler},
    protocol::{
        Call, Capability, ClientFrame, ClientRequest, DaemonFrame, Device, DeviceKind, Event,
        Hello, Refusal, Welcome, OLDEST_SUPPORTED, PROTOCOL_VERSION,
    },
    transport::{Listener, LocalSocket, Stream},
    Client,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    sync::{broadcast, mpsc, oneshot, Notify},
};

/// How many events a slow client may fall behind before it is disconnected to catch up.
const EVENT_BACKLOG: usize = 4096;
/// How long a client has to answer a request, such as a browser tab loading a page.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
/// The longest line a client may send: a message with ten 20 MB attachments, in base64.
const MAX_LINE: u64 = 300 * 1024 * 1024;

/// Where the answer to a request sent to a client goes.
type Reply = oneshot::Sender<Result<Value, String>>;

pub struct Daemon {
    pub(crate) service: Arc<Service>,
    pub(crate) terminals: Arc<Terminals>,
    device: Device,
    pub(crate) events: broadcast::Sender<Event>,
    pub(crate) desk: Desk,
    /// Connected clients that load browser tabs, newest last, by connection.
    browsers: Mutex<Vec<(u64, mpsc::UnboundedSender<DaemonFrame>)>>,
    /// Requests sent to clients and not answered yet, with the connection each went to.
    requests: Mutex<HashMap<u64, (u64, Reply)>>,
    next_id: AtomicU64,
    /// Notified when a client asks the daemon to stop.
    stop: Notify,
    /// What a window was asked to show while none was connected, oldest first.
    unshown: Mutex<Vec<Value>>,
}

impl Daemon {
    /// Opens the threads and terminals kept in `data_dir`. `bin` holds the `ht2` that the
    /// daemon's shells should find first on PATH.
    pub fn open(data_dir: PathBuf, bin: Option<PathBuf>) -> Result<Arc<Self>, String> {
        let (events, _) = broadcast::channel(EVENT_BACKLOG);
        let sender = events.clone();
        // Threads' app actions are applied here, once the daemon exists.
        let (batches, mut batch_queue) = mpsc::unbounded_channel();
        let service = Service::open(data_dir.clone(), move |update| {
            let _ = sender.send(match update {
                Update::Task(task) => Event::Task(task),
                Update::Text(text) => Event::Text(text),
                Update::Heff(task) => Event::Heff(task),
                Update::AppActions(batch) => {
                    let _ = batches.send(batch);
                    return;
                }
            });
        })?;
        let sender = events.clone();
        let terminals = Terminals::new(move |event| {
            let _ = sender.send(Event::Terminal(event));
        });
        terminals.set_app(data_dir.clone(), bin);
        let daemon = Arc::new(Self {
            service,
            terminals,
            device: device(&data_dir)?,
            desk: Desk::open(&data_dir),
            events,
            browsers: Mutex::default(),
            requests: Mutex::default(),
            next_id: AtomicU64::new(1),
            stop: Notify::new(),
            unshown: Mutex::default(),
        });
        let weak = Arc::downgrade(&daemon);
        tokio::spawn(async move {
            while let Some(batch) = batch_queue.recv().await {
                let Some(daemon) = weak.upgrade() else { return };
                tokio::spawn(async move { daemon.apply_thread_batch(batch).await });
            }
        });
        Ok(daemon)
    }

    pub fn service(&self) -> &Arc<Service> {
        &self.service
    }

    /// This daemon as clients see it.
    pub fn device(&self) -> &Device {
        &self.device
    }

    /// What this daemon can do. Browser tabs, revealing files and the system picker need a
    /// desktop window, which a daemon on its own does not have.
    /// What this daemon can do, checked as each client connects, so installing Neovim
    /// or Git shows up without a restart. A daemon never has a screen of its own: browser
    /// tabs and system dialogs come from desktop clients on its computer.
    pub fn capabilities(&self) -> Vec<Capability> {
        let mut capabilities = vec![Capability::Threads, Capability::Terminals];
        let path = std::env::var_os("PATH");
        if crate::terminal::find_nvim(path.as_deref(), Path::new(".")).is_ok() {
            capabilities.push(Capability::Editor);
        }
        if which::which("git").is_ok() {
            capabilities.push(Capability::Git);
        }
        capabilities
    }

    /// Asks connected windows for what only a window can do. With none connected, the
    /// request is dropped, unless `launch`: then it waits for the next window, and a
    /// desktop build starts the app, behind other windows unless the request raises one.
    pub fn window(&self, request: WindowRequest, launch: bool) {
        let background = !request.raises();
        let Ok(request) = serde_json::to_value(request) else {
            return;
        };
        // Under the clients' lock, so a window that connects now either gets this event
        // or takes it from the queue.
        let first = {
            let browsers = self.browsers.lock().unwrap();
            if !browsers.is_empty() {
                let _ = self.events.send(Event::Window(request));
                return;
            }
            if !launch {
                return;
            }
            let mut unshown = self.unshown.lock().unwrap();
            unshown.push(request);
            unshown.len() == 1
        };
        if first && cfg!(feature = "desktop") {
            if let Err(error) = crate::cli::launch(background) {
                eprintln!("ht2 daemon: {error}");
            }
        }
    }

    /// Has the newest desktop client that shows browser tabs carry out an `ht2 browser`
    /// request. Fails when no such client is connected.
    pub async fn browser(&self, request: impl Serialize) -> Result<Value, String> {
        let request = serde_json::to_value(request).map_err(|e| e.to_string())?;
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (answer, answered) = oneshot::channel();
        // Choosing the client and recording the request under the clients' lock means a
        // client that leaves meanwhile either was never chosen or fails the request.
        let client = {
            let browsers = self.browsers.lock().unwrap();
            let (connection, client) = browsers
                .last()
                .cloned()
                .ok_or("Browser tabs need the heffatron2000 app open on the daemon's computer.")?;
            self.requests
                .lock()
                .unwrap()
                .insert(id, (connection, answer));
            client
        };
        let frame = DaemonFrame::Request {
            id,
            request: ClientRequest::Browser { request },
        };
        if client.send(frame).is_err() {
            self.requests.lock().unwrap().remove(&id);
            return Err("The heffatron2000 app closed.".into());
        }
        let answer = tokio::time::timeout(REQUEST_TIMEOUT, answered).await;
        self.requests.lock().unwrap().remove(&id);
        match answer {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err("The heffatron2000 app closed.".into()),
            Err(_) => Err("The heffatron2000 app did not answer in time.".into()),
        }
    }

    /// Waits until a client asks the daemon to stop.
    pub async fn stopped(&self) {
        self.stop.notified().await
    }

    /// Serves clients from `listener` until the process ends.
    pub async fn serve(self: Arc<Self>, mut listener: Box<dyn Listener>) {
        loop {
            match listener.accept().await {
                Ok(stream) => {
                    tokio::spawn(self.clone().client(stream));
                }
                Err(error) => eprintln!("ht2 daemon: could not accept a client: {error}"),
            }
        }
    }

    /// Stops the agent CLIs and shells.
    pub async fn shutdown(&self) {
        self.terminals.shutdown();
        self.service.shutdown().await;
    }

    async fn client(self: Arc<Self>, stream: Box<dyn Stream>) {
        let (read, mut write) = tokio::io::split(stream);
        let mut lines = BufReader::new(read.take(MAX_LINE)).lines();
        let Ok(Some(line)) = lines.next_line().await else {
            return;
        };
        // The client's device is not recorded yet: local clients are the same user, and
        // pairing remote devices comes with the Tailscale transport.
        let hello = match serde_json::from_str::<Hello>(&line) {
            Ok(hello) if hello.protocol >= OLDEST_SUPPORTED => hello,
            Ok(hello) => {
                let refused = format!(
                    "This app speaks protocol {}, older than the heffatron2000 daemon supports ({OLDEST_SUPPORTED}). Update the app.",
                    hello.protocol
                );
                let _ = write_line(&mut write, &Refusal { refused }).await;
                return;
            }
            Err(error) => {
                let refused = format!("The first line was not a greeting: {error}");
                let _ = write_line(&mut write, &Refusal { refused }).await;
                return;
            }
        };
        // Subscribe before welcoming, so no event after the welcome is missed.
        let mut events = self.events.subscribe();
        let welcome = Welcome {
            protocol: PROTOCOL_VERSION,
            daemon: self.device.clone(),
            capabilities: self.capabilities(),
        };
        if write_line(&mut write, &welcome).await.is_err() {
            return;
        }

        let (replies, mut outgoing) = mpsc::unbounded_channel::<DaemonFrame>();
        let connection = self.next_id.fetch_add(1, Ordering::Relaxed);
        if hello.capabilities.contains(&Capability::Browser) {
            let mut browsers = self.browsers.lock().unwrap();
            browsers.push((connection, replies.clone()));
            for request in std::mem::take(&mut *self.unshown.lock().unwrap()) {
                let _ = replies.send(DaemonFrame::Event {
                    event: Event::Window(request),
                });
            }
        }
        let (daemon, device) = (self.clone(), hello.device.id.clone());
        tokio::spawn(async move {
            loop {
                let frame = tokio::select! {
                    frame = outgoing.recv() => match frame {
                        Some(frame) => frame,
                        None => break,
                    },
                    event = events.recv() => match event {
                        Ok(event) => match daemon.for_device(event, &device) {
                            Some(event) => DaemonFrame::Event { event },
                            None => continue,
                        },
                        // A client that missed events would show stale state, so it is
                        // disconnected and reconnects with a fresh snapshot.
                        Err(_) => break,
                    },
                };
                if write_line(&mut write, &frame).await.is_err() {
                    break;
                }
            }
            let _ = write.shutdown().await;
        });

        // Shells this client opened outside a tab, such as a chat's inline terminal,
        // closed when it disconnects; a tab's shell keeps running until its tab closes,
        // and a window reattaches to it. None once it has disconnected, so a shell that
        // opens later closes at once.
        let shells: Arc<Mutex<Option<Vec<String>>>> = Arc::new(Mutex::new(Some(Vec::new())));
        while let Ok(Some(line)) = lines.next_line().await {
            let frame: Value = match serde_json::from_str(&line) {
                Ok(frame) => frame,
                Err(_) => continue,
            };
            let Some(id) = frame["id"].as_u64() else {
                continue;
            };
            let call = match serde_json::from_value::<ClientFrame>(frame) {
                Ok(ClientFrame::Call { call, .. }) => call,
                Ok(ClientFrame::Reply { value, error, .. }) => {
                    if let Some((_, answer)) = self.requests.lock().unwrap().remove(&id) {
                        let _ = answer.send(match error {
                            Some(error) => Err(error),
                            None => Ok(value.unwrap_or(Value::Null)),
                        });
                    }
                    continue;
                }
                Err(_) => {
                    let _ = replies.send(reply(id, Err(
                        "This heffatron2000 daemon does not know that request. Update it with the app.".into(),
                    )));
                    continue;
                }
            };
            let (daemon, replies, shells) = (self.clone(), replies.clone(), shells.clone());
            let device = hello.device.id.clone();
            let viewer = connection.to_string();
            let opens_shell = matches!(call, Call::OpenTerminal { tab_id: None, .. });
            tokio::spawn(async move {
                let result = daemon.clone().handle(device, viewer, call).await;
                if let (true, Ok(Value::String(session))) = (opens_shell, &result) {
                    match shells.lock().unwrap().as_mut() {
                        Some(shells) => shells.push(session.clone()),
                        None => {
                            daemon.desk.closed_shell(session);
                            let _ = daemon.terminals.close(session);
                        }
                    }
                }
                let _ = replies.send(reply(id, result));
            });
        }
        let shells = shells.lock().unwrap().take().unwrap_or_default();
        let daemon = self.clone();
        tokio::task::spawn_blocking(move || {
            daemon.terminals.leave(None, &connection.to_string());
            for session in shells {
                // Already closed by the client, or exited.
                daemon.desk.closed_shell(&session);
                let _ = daemon.terminals.close(&session);
            }
        });
        let mut browsers = self.browsers.lock().unwrap();
        browsers.retain(|(id, _)| *id != connection);
        // Requests it will never answer fail now instead of when they time out.
        self.requests
            .lock()
            .unwrap()
            .retain(|_, (to, _)| *to != connection);
    }

    /// `viewer` names the connection, for the terminals it shows.
    async fn handle(
        self: Arc<Self>,
        device: String,
        viewer: String,
        call: Call,
    ) -> Result<Value, String> {
        let service = self.service.clone();
        let terminals = self.terminals.clone();
        // Most calls read the store, run Git or start processes; keep them off the
        // runtime's threads.
        let blocking = |work: Box<dyn FnOnce() -> Result<Value, String> + Send>| async move {
            tokio::task::spawn_blocking(work)
                .await
                .map_err(|e| e.to_string())?
        };
        match call {
            Call::State => {
                blocking(Box::new(move || {
                    let mut state = service.state()?;
                    state.tasks = state.tasks.into_iter().map(Task::without_history).collect();
                    to_value(state)
                }))
                .await
            }
            Call::Task { task_id } => {
                blocking(Box::new(move || {
                    to_value(service.task(&task_id)?.without_history())
                }))
                .await
            }
            Call::Harnesses => to_value(service.harnesses()),
            Call::SendMessage {
                task_id,
                text,
                attachments,
            } => {
                blocking(Box::new(move || {
                    service.start(&task_id, Action::Code(text, attachments))?;
                    Ok(Value::Null)
                }))
                .await
            }
            Call::Interrupt { task_id } => {
                service.interrupt(&task_id).await?;
                Ok(Value::Null)
            }
            Call::Approve {
                task_id,
                approval_id,
                decision,
            } => {
                service.approve(&task_id, &approval_id, &decision).await?;
                Ok(Value::Null)
            }
            Call::OpenTerminal {
                task_id,
                folder,
                cols,
                rows,
                path,
                line,
                tab_id,
            } => {
                let daemon = self.clone();
                blocking(Box::new(move || {
                    // A tab's shell outlives the windows showing it: one that opens the
                    // tab again gets the same shell.
                    let running = tab_id
                        .as_deref()
                        .and_then(|tab| daemon.desk.shell_of(tab))
                        .filter(|session| terminals.alive(session));
                    let session = match running {
                        Some(session) => session,
                        None => {
                            let root = terminal_root(&service, task_id, folder)?;
                            let session =
                                terminals.open(&root, cols, rows, path.as_deref(), line)?;
                            daemon.desk.opened_shell(tab_id, &session);
                            session
                        }
                    };
                    terminals.view(&session, &viewer, cols, rows)?;
                    to_value(session)
                }))
                .await
            }
            Call::WriteTerminal { session_id, data } => {
                blocking(Box::new(move || {
                    terminals.write(&session_id, &data)?;
                    Ok(Value::Null)
                }))
                .await
            }
            Call::ResizeTerminal {
                session_id,
                cols,
                rows,
            } => {
                blocking(Box::new(move || {
                    terminals.view(&session_id, &viewer, cols, rows)?;
                    Ok(Value::Null)
                }))
                .await
            }
            Call::AttachTerminal {
                session_id,
                cols,
                rows,
            } => {
                blocking(Box::new(move || {
                    terminals.view(&session_id, &viewer, cols, rows)?;
                    to_value(terminals.screen(&session_id)?)
                }))
                .await
            }
            Call::DetachTerminal { session_id } => {
                blocking(Box::new(move || {
                    terminals.leave(Some(&session_id), &viewer);
                    Ok(Value::Null)
                }))
                .await
            }
            Call::TerminalState { session_id } => {
                blocking(Box::new(move || to_value(terminals.state(&session_id)?))).await
            }
            Call::CloseTerminal { session_id } => {
                let daemon = self.clone();
                blocking(Box::new(move || {
                    daemon.desk.closed_shell(&session_id);
                    terminals.close(&session_id)?;
                    Ok(Value::Null)
                }))
                .await
            }
            Call::RemoveCleanWorktrees { folders, keep } => {
                blocking(Box::new(move || {
                    // Running threads' folders are kept as well as the ones asked for.
                    let mut keep: Vec<PathBuf> = keep.into_iter().map(Into::into).collect();
                    keep.extend(
                        service
                            .state()?
                            .tasks
                            .iter()
                            .filter(|task| {
                                ["running", "needsApproval"].contains(&task.status.as_str())
                            })
                            .filter(|task| !task.worktree_path.is_empty())
                            .map(|task| task.worktree_path.clone().into()),
                    );
                    let folders: Vec<PathBuf> = folders.into_iter().map(Into::into).collect();
                    let removed: Vec<String> = worktrees::remove_clean(&folders, &keep)
                        .iter()
                        .map(|path| path.to_string_lossy().into_owned())
                        .collect();
                    to_value(removed)
                }))
                .await
            }
            Call::ListModels { harness } => to_value(service.list_models(&harness).await?),
            Call::CreateTask {
                repo_path,
                title,
                model,
                options,
                harness,
                effort,
            } => {
                blocking(Box::new(move || {
                    let task = service.create_task_with_options(
                        &repo_path,
                        &title,
                        model,
                        options,
                        harness.as_deref(),
                    )?;
                    let task = match effort {
                        Some(effort) => service.set_task_effort(&task.id, Some(effort))?,
                        None => task,
                    };
                    to_value(task.without_history())
                }))
                .await
            }
            Call::NewChat { folder, harness } => {
                blocking(Box::new(move || {
                    let path = Path::new(&folder);
                    let name = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| folder.clone());
                    let task = service.create_in_folder(
                        path,
                        &format!("Chat in {name}"),
                        None,
                        harness.as_deref(),
                        None,
                        false,
                        None,
                    )?;
                    to_value(task.without_history())
                }))
                .await
            }
            Call::SetTaskArchived { task_id, archived } => {
                blocking(Box::new(move || {
                    to_value(
                        service
                            .set_task_archived(&task_id, archived)?
                            .without_history(),
                    )
                }))
                .await
            }
            Call::RenameTask { task_id, title } => {
                blocking(Box::new(move || {
                    to_value(service.rename_task(&task_id, &title)?.without_history())
                }))
                .await
            }
            Call::SetTaskModel { task_id, model } => {
                blocking(Box::new(move || {
                    to_value(service.set_task_model(&task_id, model)?.without_history())
                }))
                .await
            }
            Call::RefreshTask { task_id } => {
                blocking(Box::new(move || {
                    to_value(service.refresh(&task_id)?.without_history())
                }))
                .await
            }
            Call::SteerMessage {
                task_id,
                text,
                attachments,
            } => {
                service.steer(&task_id, text, attachments).await?;
                Ok(Value::Null)
            }
            Call::ProvideSecrets { task_id, values } => {
                service.provide_secrets(&task_id, values)?;
                Ok(Value::Null)
            }
            Call::CaptureDiff { task_id } => {
                blocking(Box::new(move || {
                    service.capture_diff(&task_id)?;
                    Ok(Value::Null)
                }))
                .await
            }
            Call::AddInlineTerminal { task_id } => {
                blocking(Box::new(move || {
                    to_value(service.add_inline_terminal(&task_id)?.without_history())
                }))
                .await
            }
            Call::SaveTerminalTranscript {
                task_id,
                message_id,
                text,
                styled,
            } => {
                blocking(Box::new(move || {
                    service.save_terminal_transcript(&task_id, &message_id, text, styled)?;
                    Ok(Value::Null)
                }))
                .await
            }
            Call::TaskWorktree { task_id } => {
                blocking(Box::new(move || {
                    to_value(service.task(&task_id)?.worktree_path)
                }))
                .await
            }
            Call::ProjectBranches { repo_path } => {
                blocking(Box::new(move || {
                    to_value(service.list_project_branches(&repo_path)?)
                }))
                .await
            }
            Call::Branches { task_id } => {
                blocking(Box::new(move || to_value(service.list_branches(&task_id)?))).await
            }
            Call::CompareBranch { task_id, base_ref } => {
                blocking(Box::new(move || {
                    to_value(service.compare_branch(&task_id, &base_ref)?)
                }))
                .await
            }
            Call::ThreadDetails { task_id } => {
                blocking(Box::new(move || {
                    to_value(sidebar::thread_details(&service.task(&task_id)?))
                }))
                .await
            }
            Call::ThreadInfo { path, refresh_pr } => {
                blocking(Box::new(move || {
                    to_value(thread_info::thread_info(Path::new(&path), refresh_pr))
                }))
                .await
            }
            Call::ListFiles { task_id, path } => {
                blocking(Box::new(move || {
                    to_value(files::list(&service.task_worktree(&task_id)?, &path)?)
                }))
                .await
            }
            Call::ReadMarkdown { path, since } => {
                blocking(Box::new(move || {
                    to_value(files::read_markdown(Path::new(&path), since)?)
                }))
                .await
            }
            Call::ReadAttachment { path } => {
                blocking(Box::new(move || {
                    let root = service.data_dir().join("attachments");
                    let (bytes, _) = attachments::read_image(&root, Path::new(&path))?;
                    to_value(BASE64.encode(bytes))
                }))
                .await
            }
            Call::ReadImage { path } => {
                blocking(Box::new(move || {
                    let (bytes, _) = attachments::read_local_image(Path::new(&path))?;
                    to_value(BASE64.encode(bytes))
                }))
                .await
            }
            Call::CompletePath { input, base, files } => {
                blocking(Box::new(move || {
                    let home = paths::home().unwrap_or_default();
                    let base = base
                        .map(|base| paths::expand(&base, &home))
                        .unwrap_or_else(|| home.clone());
                    to_value(paths::complete(&input, &base, files))
                }))
                .await
            }
            Call::ProjectIcons { repo_paths } => {
                blocking(Box::new(move || {
                    let mut icons = sidebar::project_icons(service.data_dir());
                    let found: HashMap<String, String> = repo_paths
                        .into_iter()
                        .filter_map(|path| {
                            Some((path.clone(), icons.remove(&sidebar::project_id(&path))?))
                        })
                        .collect();
                    to_value(found)
                }))
                .await
            }
            Call::SetProjectIcon {
                repo_path,
                file_name,
                data,
            } => {
                blocking(Box::new(move || {
                    let bytes = BASE64.decode(data).map_err(|e| e.to_string())?;
                    // The icon code reads a file and judges it by its extension.
                    let name = Path::new(&file_name)
                        .file_name()
                        .ok_or("The icon has no file name.")?;
                    let folder = service.data_dir().join("incoming").join(id());
                    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
                    let file = folder.join(name);
                    let result =
                        fs::write(&file, bytes)
                            .map_err(|e| e.to_string())
                            .and_then(|()| {
                                sidebar::set_project_icon(service.data_dir(), &repo_path, &file)
                            });
                    let _ = fs::remove_dir_all(&folder);
                    result?;
                    Ok(Value::Null)
                }))
                .await
            }
            Call::ResetProjectIcon { repo_path } => {
                blocking(Box::new(move || {
                    sidebar::reset_project_icon(service.data_dir(), &repo_path)?;
                    Ok(Value::Null)
                }))
                .await
            }
            Call::Heff => {
                blocking(Box::new(move || {
                    to_value(service.heff()?.without_history())
                }))
                .await
            }
            Call::SendHeff { text } => {
                service.send_heff(text)?;
                Ok(Value::Null)
            }
            Call::ClearHeff => to_value(service.clear_heff().await?.without_history()),
            Call::Workspaces => to_value(self.workspaces_for(&device)),
            Call::SetWorkspaces { base, state } => {
                let daemon = self.clone();
                blocking(Box::new(move || {
                    to_value(daemon.set_workspaces(&device, base, state))
                }))
                .await
            }
            Call::Preferences => to_value(self.preferences(&device)),
            Call::SetPreference { key, value, shared } => {
                let daemon = self.clone();
                blocking(Box::new(move || {
                    daemon.set_preference(&device, key, value, shared)?;
                    Ok(Value::Null)
                }))
                .await
            }
            Call::Focus { pane } => {
                self.focus(pane);
                Ok(Value::Null)
            }
            Call::Layout => {
                let daemon = self.clone();
                blocking(Box::new(move || Ok(daemon.layout_report()))).await
            }
            Call::ApplyActions { actions } => {
                let actions = serde_json::from_value(actions).map_err(|e| e.to_string())?;
                let batch = app_actions::AppActionBatch {
                    id: id(),
                    task_id: String::new(),
                    actions,
                };
                to_value(self.apply(batch, Home::Thread, true, false).await)
            }
            Call::Git { name, folder, base } => {
                let query = crate::config::GitQuery { name, folder, base };
                blocking(Box::new(move || crate::config::git(&query))).await
            }
            Call::RunJob { name } => {
                self.run_job_now(&name).await?;
                Ok(Value::Null)
            }
            Call::CheckActions { actions, folder } => {
                blocking(Box::new(move || check_actions(&service, actions, folder))).await
            }
            Call::Shutdown => {
                // Answer first; the process stops once the reply has had time to leave.
                let daemon = self.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    daemon.stop.notify_one();
                });
                Ok(Value::Null)
            }
        }
    }
}

/// Checks app actions init.lua recorded, against the folder of the workspace they ran in,
/// and starts the chats they ask for. Answers with the accepted actions, numbered.
pub(crate) fn check_actions(
    service: &Arc<Service>,
    actions: Value,
    folder: Option<String>,
) -> Result<Value, String> {
    let actions: Vec<app_actions::AppAction> =
        serde_json::from_value(actions).map_err(|e| e.to_string())?;
    let root = folder
        .map(|folder| paths::expand(&folder, Path::new("/")))
        .or_else(paths::home)
        .unwrap_or_default();
    let tasks = service.state()?.tasks;
    let numbered = |failures: Vec<(usize, String)>| {
        failures
            .into_iter()
            .map(|(index, reason)| format!("change {}: {reason}", index + 1))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let (accepted, rejected) = app_actions::check_in(actions, &root, &tasks);
    if !rejected.is_empty() {
        return Err(numbered(rejected));
    }
    // New chats, { chat = { prompt, … } }, start here; the window opens them by ID.
    let (accepted, failed) = service.start_chats(accepted, None);
    if !failed.is_empty() {
        return Err(numbered(failed));
    }
    to_value(accepted)
}

/// Connects to the daemon for `data_dir`, starting one when none answers. `capabilities`
/// and `handler` are the client's, as in [`Client::connect`].
pub async fn connect(
    data_dir: &Path,
    device: Device,
    capabilities: Vec<Capability>,
    handler: Option<RequestHandler>,
) -> Result<Client, String> {
    let address = LocalSocket::address(data_dir);
    let attempt = || {
        Client::connect(
            &LocalSocket,
            &address,
            device.clone(),
            capabilities.clone(),
            handler.clone(),
        )
    };
    if let Ok(client) = attempt().await {
        return Ok(client);
    }
    crate::cli::start_daemon(data_dir)?;
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    loop {
        tokio::time::sleep(Duration::from_millis(100)).await;
        match attempt().await {
            Ok(client) => return Ok(client),
            Err(error) if std::time::Instant::now() > deadline => {
                let log = data_dir.join("daemon.log");
                return Err(format!(
                    "The heffatron2000 daemon did not start: {error} See {}.",
                    log.display()
                ));
            }
            Err(_) => {}
        }
    }
}

/// The folder a new terminal starts in: a thread's worktree, or a folder the user chose.
pub fn terminal_root(
    service: &Service,
    task_id: Option<String>,
    folder: Option<String>,
) -> Result<PathBuf, String> {
    match (task_id, folder) {
        (Some(task_id), _) => service.task_worktree(&task_id),
        (None, Some(folder)) => {
            let root =
                fs::canonicalize(&folder).map_err(|_| format!("{folder} no longer exists."))?;
            if !root.is_dir() {
                return Err(format!("{folder} is not a folder."));
            }
            Ok(root)
        }
        (None, None) => Err("A terminal needs a thread or a folder.".into()),
    }
}

fn to_value(value: impl Serialize) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|e| e.to_string())
}

fn reply(id: u64, result: Result<Value, String>) -> DaemonFrame {
    match result {
        Ok(value) => DaemonFrame::Reply {
            id,
            value: Some(value),
            error: None,
        },
        Err(error) => DaemonFrame::Reply {
            id,
            value: None,
            error: Some(error),
        },
    }
}

/// The identity this daemon keeps in `device.json`, made on first start.
#[derive(Serialize, Deserialize)]
struct Saved {
    id: String,
}

fn device(data_dir: &Path) -> Result<Device, String> {
    let path = data_dir.join("device.json");
    let saved = match fs::read(&path)
        .ok()
        .and_then(|body| serde_json::from_slice::<Saved>(&body).ok())
    {
        Some(saved) => saved,
        None => {
            let saved = Saved { id: id() };
            let body = serde_json::to_vec(&json!({ "id": saved.id })).map_err(|e| e.to_string())?;
            crate::cli::ipc::write_private(&path, &body)?;
            saved
        }
    };
    Ok(Device {
        id: saved.id,
        name: crate::config::computer_name(),
        kind: DeviceKind::Daemon,
    })
}

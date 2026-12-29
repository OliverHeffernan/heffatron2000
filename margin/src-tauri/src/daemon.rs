//! `ht2 daemon`: heffatron2000's backend without a window. It owns the threads, agent
//! CLIs and terminals, and serves them to clients over the protocol in
//! [`ht2_client::protocol`], so turns and shells keep running when no window is open.
use crate::{
    app_actions,
    apply::Home,
    attachments,
    config_repo::{self, GitRequest, GitService},
    desk::{futures_join, Desk, WindowRequest},
    files,
    group::{now_ms, Invitation, Membership},
    model::{id, Task, HEFF_ID},
    paths,
    service::{Action, Service, Update},
    sidebar,
    terminal::Terminals,
    thread_info, worktrees,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use ht2_client::{
    connection::{write_line, RequestHandler},
    portal::{first_line, PortalOpen, PortalRequest},
    protocol::{
        Call, Capability, ClientFrame, ClientRequest, DaemonFrame, Device, DeviceKind,
        DeviceStatus, Event, Group, Hello, Member, Refusal, Scope, Welcome, OLDEST_SUPPORTED,
        PROTOCOL_VERSION,
    },
    tailnet::{Tailnet, TailnetListener},
    transport::{Listener, LocalSocket, Peer, Stream},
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
/// The longest first line: a greeting or a portal request.
const MAX_FIRST_LINE: usize = 64 * 1024;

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
    /// The devices this daemon trusts, and its own key.
    pub group: Membership,
    /// The config folder, for the commit it is on.
    pub(crate) config_dir: Mutex<Option<PathBuf>>,
    /// The connection to the group's home daemon, which hosts Heff, by its key: Heff's
    /// calls go there, and its updates come back to this daemon's clients.
    home_link: tokio::sync::Mutex<Option<(String, Arc<Client>)>>,
}

/// The least scope a call needs. Calls that only read need [`Scope::Read`]; talking to
/// agents and arranging workspaces needs [`Scope::Chat`]; anything that runs commands,
/// such as terminals, Heff and app actions, or changes the group needs [`Scope::Full`].
/// A call this list does not name needs full scope.
pub fn needs(call: &Call) -> Scope {
    match call {
        Call::State
        | Call::Task { .. }
        | Call::Harnesses
        | Call::TerminalState { .. }
        | Call::AttachTerminal { .. }
        | Call::DetachTerminal { .. }
        | Call::ListModels { .. }
        | Call::TaskWorktree { .. }
        | Call::ProjectBranches { .. }
        | Call::Branches { .. }
        | Call::CompareBranch { .. }
        | Call::ThreadDetails { .. }
        | Call::ThreadInfo { .. }
        | Call::ListFiles { .. }
        | Call::ReadMarkdown { .. }
        | Call::ReadAttachment { .. }
        | Call::ReadImage { .. }
        | Call::CompletePath { .. }
        | Call::ProjectIcons { .. }
        | Call::Workspaces
        | Call::Preferences
        | Call::Focus { .. }
        | Call::Layout
        | Call::Group
        | Call::Devices
        | Call::ConfigFiles => Scope::Read,
        Call::SendMessage { .. }
        | Call::Interrupt { .. }
        | Call::Approve { .. }
        | Call::CreateTask { .. }
        | Call::NewChat { .. }
        | Call::SetTaskArchived { .. }
        | Call::RenameTask { .. }
        | Call::SetTaskModel { .. }
        | Call::RefreshTask { .. }
        | Call::SteerMessage { .. }
        | Call::ProvideSecrets { .. }
        | Call::CaptureDiff { .. }
        | Call::SetWorkspaces { .. }
        | Call::SetPreference { .. } => Scope::Chat,
        _ => Scope::Full,
    }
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
            group: Membership::open(&data_dir, &device(&data_dir)?.name)?,
            config_dir: Mutex::default(),
            home_link: tokio::sync::Mutex::default(),
        });
        daemon.reach_elsewhere();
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
                Ok((stream, peer)) => {
                    tokio::spawn(self.clone().client(stream, peer));
                }
                Err(error) => eprintln!("ht2 daemon: could not accept a client: {error}"),
            }
        }
    }

    /// The first line a client gets.
    async fn welcome(&self) -> Welcome {
        let folder = self.config_dir.lock().unwrap().clone();
        let config_commit = match folder {
            Some(folder) => tokio::task::spawn_blocking(move || {
                crate::git::text(&folder, &["rev-parse", "HEAD"])
                    .ok()
                    .map(|commit| commit.trim().to_string())
                    .filter(|commit| !commit.is_empty())
            })
            .await
            .ok()
            .flatten(),
            None => None,
        };
        Welcome {
            protocol: PROTOCOL_VERSION,
            daemon: self.device.clone(),
            capabilities: self.capabilities(),
            version: Some(crate::cli::update::VERSION.into()),
            config_commit,
        }
    }

    /// Accepts other devices on `bind`, telling them to reach this daemon at `advertise`.
    /// Answers the address it listens on.
    pub async fn listen_on(
        self: &Arc<Self>,
        bind: &str,
        advertise: Option<String>,
    ) -> Result<String, String> {
        let listener = TailnetListener::bind(bind, &self.group.identity)
            .await
            .map_err(|e| format!("Could not listen on {bind}: {e}"))?;
        let address = advertise.unwrap_or_else(|| listener.address.to_string());
        self.group.set_address(address.clone());
        tokio::spawn(self.clone().serve(Box::new(listener)));
        // Members that were offline when the group changed hear about it later.
        let daemon = self.clone();
        tokio::spawn(async move {
            loop {
                daemon.share_group();
                tokio::time::sleep(Duration::from_secs(5 * 60)).await;
            }
        });
        Ok(address)
    }

    /// Accepts other devices on this computer's tailnet address, found from Tailscale;
    /// `HT2_LISTEN` (and `HT2_ADVERTISE`) choose another, such as for testing.
    pub async fn listen_on_tailnet(self: &Arc<Self>) -> Result<String, String> {
        if let Ok(bind) = std::env::var("HT2_LISTEN") {
            return self
                .listen_on(&bind, std::env::var("HT2_ADVERTISE").ok())
                .await;
        }
        let found = tokio::task::spawn_blocking(crate::group::tailnet_self)
            .await
            .map_err(|e| e.to_string())?;
        let (ip, name) = found.ok_or(
            "Tailscale is not running here, so other devices cannot reach this daemon yet. Install Tailscale and run tailscale up.",
        )?;
        let port = ht2_client::tailnet::PORT;
        let advertise = format!("{}:{port}", name.unwrap_or_else(|| ip.clone()));
        self.listen_on(&format!("{ip}:{port}"), Some(advertise))
            .await
    }

    /// Connects to another daemon as this one.
    pub async fn dial(&self, key: &str, address: &str) -> Result<Client, String> {
        let device = Device {
            id: self.device.id.clone(),
            name: self.device.name.clone(),
            kind: DeviceKind::Daemon,
        };
        Client::connect(
            &Tailnet::new(self.group.identity.clone()),
            &format!("{key}@{address}"),
            device,
            vec![],
            None,
        )
        .await
        .map_err(|error| format!("Could not reach {address}: {error}"))
    }

    /// The group's home daemon, when it is another: it hosts Heff.
    fn heff_home(&self) -> Option<Member> {
        let home = self.group.group().home?;
        (home != self.group.key())
            .then(|| self.group.member(&home))
            .flatten()
            .filter(|member| !member.revoked && member.address.is_some())
    }

    /// Sends a call for Heff to the home daemon, naming this device as the one asked
    /// from, so Heff's actions apply here by default.
    async fn at_home(self: &Arc<Self>, home: &Member, call: Call) -> Result<Value, String> {
        let call = match call {
            Call::SendHeff { text, from } => Call::SendHeff {
                text,
                from: from.or_else(|| Some(self.group.key().to_string())),
            },
            call => call,
        };
        let unreachable = |error: String| {
            format!(
                "Heff runs on {}, the group's home, which did not answer: {error}",
                home.name
            )
        };
        let client = self.home_heff(home).await.map_err(unreachable)?;
        client.call(call).await
    }

    /// The open connection to the home daemon, made when there is none. It passes Heff's
    /// updates on to this daemon's clients for as long as it stays open.
    async fn home_heff(self: &Arc<Self>, home: &Member) -> Result<Arc<Client>, String> {
        let mut link = self.home_link.lock().await;
        if let Some((_, client)) = link
            .as_ref()
            .filter(|(key, client)| *key == home.key && client.is_open())
        {
            return Ok(client.clone());
        }
        let address = home.address.clone().unwrap_or_default();
        let client = tokio::time::timeout(Duration::from_secs(10), self.dial(&home.key, &address))
            .await
            .map_err(|_| "it took too long.".to_string())??;
        let client = Arc::new(client);
        let mut events = client.events();
        let relay = Arc::downgrade(self);
        tokio::spawn(async move {
            loop {
                let event = match events.recv().await {
                    Ok(event @ Event::Heff(_)) => event,
                    Ok(Event::Text(text)) if text.task_id == HEFF_ID => Event::Text(text),
                    Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                };
                let Some(daemon) = relay.upgrade() else { break };
                let _ = daemon.events.send(event);
            }
        });
        if let Some((_, old)) = link.replace((home.key.clone(), client.clone())) {
            old.close().await;
        }
        Ok(client)
    }

    /// Lets Heff, when this daemon hosts it, act on the group's other devices.
    fn reach_elsewhere(self: &Arc<Self>) {
        let (resolving, forwarding, listing) = (
            Arc::downgrade(self),
            Arc::downgrade(self),
            Arc::downgrade(self),
        );
        self.service.reach_elsewhere(crate::service::Elsewhere {
            resolve: Box::new(move |name| {
                let daemon = resolving.upgrade().ok_or("The daemon is stopping.")?;
                daemon.resolve_device(name)
            }),
            forward: Box::new(move |key, heff, actions| {
                let daemon = forwarding.upgrade();
                Box::pin(async move {
                    let daemon = daemon.ok_or("The daemon is stopping.")?;
                    daemon.forward_heff(&key, heff, actions).await
                })
            }),
            devices: Box::new(move || {
                let daemon = listing.upgrade();
                Box::pin(async move {
                    match daemon {
                        Some(daemon) => daemon.heff_devices().await,
                        None => Value::Null,
                    }
                })
            }),
        });
    }

    /// The daemon in the group called `name`, or whose key starts with it: its key and
    /// name, or None for this daemon.
    fn resolve_device(&self, name: &str) -> Result<Option<(String, String)>, String> {
        let live: Vec<Member> = self
            .group
            .group()
            .members
            .into_iter()
            .filter(|member| !member.revoked)
            .collect();
        let mut found: Vec<&Member> = live
            .iter()
            .filter(|member| member.name.eq_ignore_ascii_case(name))
            .collect();
        if found.is_empty() && name.len() >= 6 {
            found = live
                .iter()
                .filter(|member| member.key.starts_with(name))
                .collect();
        }
        let member = match found.as_slice() {
            [one] => *one,
            [] => return Err(format!("no device in the group is called {name}.")),
            _ => {
                return Err(format!(
                "more than one device is called {name}; name it by its key from the devices field."
            ))
            }
        };
        if member.key == self.group.key() {
            return Ok(None);
        }
        if member.address.is_none() {
            return Err(format!(
                "{} is a client, not a daemon, so it has no workspaces.",
                member.name
            ));
        }
        Ok(Some((member.key.clone(), member.name.clone())))
    }

    /// Sends Heff's actions to the daemon with `key` and answers with its results.
    async fn forward_heff(
        &self,
        key: &str,
        heff: Task,
        actions: Vec<app_actions::AppAction>,
    ) -> Result<Vec<app_actions::ActionResult>, String> {
        let member = self
            .group
            .member(key)
            .ok_or("That device left the group.")?;
        let address = member.address.clone().unwrap_or_default();
        let client = tokio::time::timeout(Duration::from_secs(10), self.dial(key, &address))
            .await
            .map_err(|_| "it did not answer.".to_string())??;
        let call = Call::HeffActions {
            heff: Box::new(heff),
            actions: serde_json::to_value(actions).map_err(|e| e.to_string())?,
        };
        let results = client.call_as(call).await;
        client.close().await;
        results
    }

    /// Carries out actions Heff sent from the home daemon, checked by Heff's rules, as
    /// it carries out its own: in this device's workspaces, with its folders and
    /// terminals. Only Heff's own device makes threads with new_thread.
    async fn heff_actions(
        self: &Arc<Self>,
        heff: Task,
        actions: Value,
    ) -> Result<Vec<app_actions::ActionResult>, String> {
        use app_actions::{ActionResult, AppAction};
        if !heff.is_heff() {
            return Err("Only Heff's actions can be sent from another device.".into());
        }
        let actions: Vec<AppAction> = serde_json::from_value(actions).map_err(|e| e.to_string())?;
        let service = self.service.clone();
        let (accepted, rejected) = tokio::task::spawn_blocking(move || -> Result<_, String> {
            let tasks = service.state()?.tasks;
            let (checked, mut rejected) = app_actions::check(actions, &heff, &tasks);
            let (threads, checked): (Vec<_>, Vec<_>) = checked
                .into_iter()
                .partition(|numbered| matches!(numbered.action, AppAction::NewThread { .. }));
            rejected.extend(threads.into_iter().map(|numbered| (numbered.index, "new_thread makes threads only on Heff's own device; here, open a chat with {\"chat\":{\"prompt\":\"...\"}} instead.".to_string())));
            // A chat's prompt is the user's first message: the thread cannot reach Heff.
            let (accepted, failed) = service.start_chats(checked, None);
            rejected.extend(failed);
            Ok((accepted, rejected))
        })
        .await
        .map_err(|e| e.to_string())??;
        let mut results = if accepted.is_empty() {
            Vec::new()
        } else {
            let batch = app_actions::AppActionBatch {
                id: id(),
                task_id: HEFF_ID.into(),
                actions: accepted,
            };
            self.apply(batch, Home::Thread, false, false).await
        };
        results.extend(rejected.into_iter().map(|(index, summary)| ActionResult {
            index,
            ok: false,
            summary,
            ..Default::default()
        }));
        results.sort_by_key(|result| result.index);
        Ok(results)
    }

    /// The group's devices for Heff's context: what each daemon reports, and the other
    /// daemons' workspaces. A daemon that does not answer soon is listed with why.
    async fn heff_devices(self: &Arc<Self>) -> Value {
        let group = self.group.group();
        let probes = group
            .members
            .into_iter()
            .filter(|member| !member.revoked)
            .map(|member| {
                let daemon = self.clone();
                let home = group.home.as_deref() == Some(member.key.as_str());
                async move {
                    let this = member.key == daemon.group.key();
                    let mut entry = json!({
                        "name": member.name,
                        "key": member.key,
                        "kind": member.kind,
                        "this": this,
                        "home": home,
                    });
                    let welcome = if this {
                        Some(daemon.welcome().await)
                    } else if let Some(address) = member.address.clone() {
                        let probe = async {
                            let client = daemon.dial(&member.key, &address).await?;
                            let layout = client.call(Call::Layout).await;
                            client.close().await;
                            Ok::<_, String>((client.welcome.clone(), layout?))
                        };
                        match tokio::time::timeout(Duration::from_secs(5), probe).await {
                            Ok(Ok((welcome, layout))) => {
                                entry["layout"] = layout;
                                Some(welcome)
                            }
                            Ok(Err(error)) => {
                                entry["error"] = error.into();
                                None
                            }
                            Err(_) => {
                                entry["error"] = format!("{address} did not answer.").into();
                                None
                            }
                        }
                    } else {
                        entry["client"] = true.into();
                        None
                    };
                    entry["online"] = welcome.is_some().into();
                    if let Some(welcome) = welcome {
                        entry["version"] = json!(welcome.version);
                        entry["configCommit"] = json!(welcome.config_commit);
                        entry["capabilities"] = json!(welcome.capabilities);
                    }
                    entry
                }
            });
        Value::Array(futures_join(probes).await)
    }

    /// Joins the group of the daemon that made `code`.
    async fn join(self: &Arc<Self>, code: &str) -> Result<Member, String> {
        let invitation = Invitation::decode(code)?;
        if invitation.key == self.group.key() {
            return Err("That code is this daemon's own. Use it on the other device.".into());
        }
        let other = self.dial(&invitation.key, &invitation.address).await?;
        let group: Group = other
            .call_as(Call::Pair {
                secret: invitation.secret,
                name: self.device.name.clone(),
                address: self.group.address(),
                kind: DeviceKind::Daemon,
            })
            .await?;
        self.group.merge(group);
        self.share_group();
        self.group
            .member(&invitation.key)
            .ok_or_else(|| "The other daemon did not list itself.".into())
    }

    /// Sends this daemon's copy of the group to every other daemon in it, in the background.
    fn share_group(self: &Arc<Self>) {
        let group = self.group.group();
        for peer in self.group.peers() {
            let (daemon, group) = (self.clone(), group.clone());
            tokio::spawn(async move {
                let Some(address) = peer.address else { return };
                if let Ok(other) = daemon.dial(&peer.key, &address).await {
                    let _ = other.call(Call::SyncGroup { group }).await;
                }
            });
        }
    }

    /// Every member, asking each daemon in turn whether it answers.
    async fn devices(self: &Arc<Self>) -> Vec<DeviceStatus> {
        let group = self.group.group();
        let probes = group
            .members
            .into_iter()
            .filter(|member| !member.revoked)
            .map(|member| {
                let daemon = self.clone();
                let home = group.home.as_deref() == Some(member.key.as_str());
                async move {
                    let this = member.key == daemon.group.key();
                    let (welcome, error) = if this {
                        (Some(daemon.welcome().await), None)
                    } else if let Some(address) = member.address.clone() {
                        match tokio::time::timeout(
                            Duration::from_secs(8),
                            daemon.dial(&member.key, &address),
                        )
                        .await
                        {
                            // A daemon that removed this one still greets it, then refuses.
                            Ok(Ok(client)) => match client.call(Call::Group).await {
                                Ok(_) => (Some(client.welcome.clone()), None),
                                Err(error) => (None, Some(error)),
                            },
                            Ok(Err(error)) => (None, Some(error)),
                            Err(_) => (None, Some(format!("{address} did not answer."))),
                        }
                    } else {
                        (None, None)
                    };
                    DeviceStatus {
                        member,
                        this,
                        home,
                        welcome,
                        error,
                    }
                }
            });
        futures_join(probes).await
    }

    /// Stops the agent CLIs and shells.
    pub async fn shutdown(&self) {
        self.terminals.shutdown();
        self.service.shutdown().await;
    }

    /// What `peer` may do now: everything for this user's own clients, a member's scope
    /// for a device, and nothing but pairing for any other key. Checked on every call, so
    /// removing a device takes effect at once.
    fn scope_of(&self, peer: &Peer) -> Option<Scope> {
        match peer {
            Peer::Local => Some(Scope::Full),
            Peer::Key(key) if key == self.group.key() => Some(Scope::Full),
            Peer::Key(key) => self.group.scope_of(key),
        }
    }

    /// Connects a portal stream to `port` on this computer's loopback, for a device with
    /// full scope: a portal reaches whatever listens there, unauthenticated.
    async fn portal(&self, mut stream: Box<dyn Stream>, peer: Peer, port: u16) {
        if self.scope_of(&peer) != Some(Scope::Full) {
            let refused = "Only a device paired with full scope can open portals.".to_string();
            let _ = write_line(&mut stream, &Refusal { refused }).await;
            return;
        }
        // "localhost" tries both 127.0.0.1 and ::1, as a browser here would.
        let mut local = match tokio::net::TcpStream::connect(("localhost", port)).await {
            Ok(local) => local,
            Err(error) => {
                let refused = format!("Nothing is listening on port {port}: {error}");
                let _ = write_line(&mut stream, &Refusal { refused }).await;
                return;
            }
        };
        let open = PortalOpen {
            portal: format!("localhost:{port}"),
        };
        if write_line(&mut stream, &open).await.is_ok() {
            let _ = tokio::io::copy_bidirectional(&mut stream, &mut local).await;
        }
    }

    /// Serves this computer's config repository to a device: fetching for any member,
    /// pushing only with full scope.
    async fn config_git(&self, mut stream: Box<dyn Stream>, peer: Peer, service: GitService) {
        let scope = self.scope_of(&peer);
        let refused = match (scope, service) {
            (None, _) => Some("This device is not in the group. Pair it with ht2 pair first."),
            (Some(scope), GitService::ReceivePack) if scope != Scope::Full => {
                Some("Only a device paired with full scope can push to the config.")
            }
            _ => None,
        };
        let folder = self.config_dir.lock().unwrap().clone();
        let started = match (refused, folder) {
            (Some(refused), _) => Err(refused.to_string()),
            (None, None) => Err("This daemon has no config folder.".to_string()),
            (None, Some(folder)) => config_repo::start(&folder, service),
        };
        match started {
            Ok(child) => config_repo::pipe(child, service, stream).await,
            Err(refused) => {
                let _ = write_line(&mut stream, &Refusal { refused }).await;
            }
        }
    }

    async fn client(self: Arc<Self>, mut stream: Box<dyn Stream>, peer: Peer) {
        // Read unbuffered, so the bytes after a portal request stay on the stream.
        let Some(line) = first_line(&mut stream, MAX_FIRST_LINE).await else {
            return;
        };
        if let Ok(request) = serde_json::from_slice::<PortalRequest>(&line) {
            return self.portal(stream, peer, request.portal).await;
        }
        if let Ok(request) = serde_json::from_slice::<GitRequest>(&line) {
            return self.config_git(stream, peer, request.git).await;
        }
        let line = String::from_utf8_lossy(&line);
        let (read, mut write) = tokio::io::split(stream);
        let mut lines = BufReader::new(read.take(MAX_LINE)).lines();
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
        let (replies, mut outgoing) = mpsc::unbounded_channel::<DaemonFrame>();
        let connection = self.next_id.fetch_add(1, Ordering::Relaxed);
        // Only a window on this computer can load this computer's pages. Registered before
        // the welcome, so a request the client makes once welcomed finds it.
        if peer == Peer::Local && hello.capabilities.contains(&Capability::Browser) {
            let mut browsers = self.browsers.lock().unwrap();
            browsers.push((connection, replies.clone()));
            for request in std::mem::take(&mut *self.unshown.lock().unwrap()) {
                let _ = replies.send(DaemonFrame::Event {
                    event: Event::Window(request),
                });
            }
        }
        let welcome = self.welcome().await;
        if write_line(&mut write, &welcome).await.is_err() {
            self.browsers
                .lock()
                .unwrap()
                .retain(|(id, _)| *id != connection);
            return;
        }
        let (daemon, device, watcher) = (self.clone(), hello.device.id.clone(), peer.clone());
        tokio::spawn(async move {
            loop {
                let frame = tokio::select! {
                    frame = outgoing.recv() => match frame {
                        Some(frame) => frame,
                        None => break,
                    },
                    event = events.recv() => match event {
                        // A device that is not a member hears nothing.
                        Ok(_) if daemon.scope_of(&watcher).is_none() => continue,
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
            let allowed = match daemon.scope_of(&peer) {
                Some(scope) => scope >= needs(&call),
                None => matches!(call, Call::Pair { .. }),
            };
            if !allowed {
                let refused = match daemon.scope_of(&peer) {
                    Some(_) => "This device's scope does not allow that. Pair it again with more access to do it.",
                    None => "This device is not in the group. Pair it with ht2 pair first.",
                };
                let _ = replies.send(reply(id, Err(refused.into())));
                continue;
            }
            let key = match &peer {
                Peer::Key(key) => Some(key.clone()),
                Peer::Local => None,
            };
            tokio::spawn(async move {
                let result = daemon.clone().handle(device, viewer, key, call).await;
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

    /// `viewer` names the connection, for the terminals it shows; `key` is the device's
    /// key when it connected over the network.
    async fn handle(
        self: Arc<Self>,
        device: String,
        viewer: String,
        key: Option<String>,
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
        if is_heff_call(&call) {
            if let Some(home) = self.heff_home() {
                return self.at_home(&home, call).await;
            }
        }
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
            Call::SendHeff { text, from } => {
                service.set_heff_origin(from.filter(|key| key != self.group.key()));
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
            Call::HeffActions { heff, actions } => {
                to_value(self.heff_actions(*heff, actions).await?)
            }
            Call::ConfigFiles => to_value(self.config_files().await?),
            Call::Shutdown => {
                // Answer first; the process stops once the reply has had time to leave.
                let daemon = self.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    daemon.stop.notify_one();
                });
                Ok(Value::Null)
            }
            Call::PairingCode { scope } => to_value(self.group.code(scope)?),
            Call::Join { code } => to_value(self.join(&code).await?),
            Call::Pair {
                secret,
                name,
                address,
                kind,
            } => {
                let key = key.ok_or("Pairing is for devices that connect over the network.")?;
                let scope = self.group.redeem(&secret).ok_or(
                    "That pairing code is wrong, used or expired. Make a new one with ht2 pair.",
                )?;
                self.group.add(Member {
                    key,
                    name,
                    kind,
                    address: address.filter(|_| kind == DeviceKind::Daemon),
                    scope,
                    revoked: false,
                    updated: now_ms(),
                });
                self.share_group();
                to_value(self.group.group())
            }
            Call::Group => to_value(self.group.group()),
            Call::SyncGroup { group } => {
                if self.group.merge(group) {
                    self.share_group();
                }
                Ok(Value::Null)
            }
            Call::Devices => to_value(self.devices().await),
            Call::Unpair { key } => {
                let removed = self.group.revoke(&key)?;
                self.share_group();
                to_value(removed)
            }
            Call::SetHome { key } => {
                self.group.set_home(&key)?;
                self.share_group();
                Ok(Value::Null)
            }
        }
    }
}

/// Checks app actions init.lua recorded, against the folder of the workspace they ran in,
/// and starts the chats they ask for. Answers with the accepted actions, numbered.
/// Calls about Heff, which the group's home daemon hosts.
fn is_heff_call(call: &Call) -> bool {
    match call {
        Call::Heff | Call::SendHeff { .. } | Call::ClearHeff => true,
        Call::Approve { task_id, .. }
        | Call::Interrupt { task_id }
        | Call::SteerMessage { task_id, .. } => task_id == HEFF_ID,
        _ => false,
    }
}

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
            // `~` is this computer's home, for a client such as a phone that has none.
            let home = crate::paths::home().unwrap_or_else(|| PathBuf::from("/"));
            let root = fs::canonicalize(crate::paths::expand(&folder, &home))
                .map_err(|_| format!("{folder} no longer exists."))?;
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

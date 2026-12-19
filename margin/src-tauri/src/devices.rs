//! The window's connections to every daemon in the group: this computer's, and the
//! daemon of each other computer paired with it (`ht2 pair`). A call goes to the daemon
//! that owns what it names: a thread, a terminal or a tab, learned from the daemons'
//! replies and events, or the device the caller names. Every daemon's events reach the
//! window with the device they came from. A device that does not answer stays listed
//! with the reason, and is tried again every little while.
use ht2_client::{
    layout,
    protocol::{Call, Device, Event, Group, VersionedWorkspaces},
    tailnet::{Identity, Tailnet},
    Client,
};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::broadcast::error::RecvError;

/// How the window reaches this computer's daemon, starting it when none runs.
pub type Connect =
    Arc<dyn Fn() -> Pin<Box<dyn Future<Output = Result<Client, String>> + Send>> + Send + Sync>;

/// How long another computer's daemon may take to answer before it counts as unreachable.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(6);
/// How often the group is read again and unreachable devices are tried again.
const RETRY_EVERY: Duration = Duration::from_secs(15);

/// What the window hears from the daemons.
pub trait Listener: Send + Sync + 'static {
    /// An event from the daemon of `device`.
    fn event(&self, device: &str, event: Event);
    /// A device connected, lost its connection, or joined or left the group.
    fn devices_changed(&self);
}

/// A daemon in the group as the window sees it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceState {
    pub key: String,
    pub name: String,
    /// This computer's daemon.
    pub this: bool,
    pub connected: bool,
    /// Why it could not be reached, while it cannot.
    pub error: Option<String>,
}

/// One device's workspaces, for the window to show beside the others'.
#[derive(Clone, Debug, Serialize)]
pub struct DeviceWorkspaces {
    pub device: String,
    #[serde(flatten)]
    pub spaces: VersionedWorkspaces,
}

struct Peer {
    key: String,
    name: Mutex<String>,
    /// Where other computers reach it; None for this computer's daemon.
    address: Option<String>,
    client: Mutex<Option<Arc<Client>>>,
    error: Mutex<Option<String>>,
    /// Held while connecting, so two calls do not both connect.
    connecting: tokio::sync::Mutex<()>,
}

impl Peer {
    fn new(key: &str, name: &str, address: Option<String>) -> Arc<Self> {
        Arc::new(Self {
            key: key.into(),
            name: Mutex::new(name.into()),
            address,
            client: Mutex::default(),
            error: Mutex::default(),
            connecting: tokio::sync::Mutex::new(()),
        })
    }

    fn name(&self) -> String {
        self.name.lock().unwrap().clone()
    }

    fn open(&self) -> Option<Arc<Client>> {
        self.client
            .lock()
            .unwrap()
            .clone()
            .filter(|client| client.is_open())
    }

    fn state(&self, this: bool) -> DeviceState {
        DeviceState {
            key: self.key.clone(),
            name: self.name(),
            this,
            connected: self.open().is_some(),
            error: self.error.lock().unwrap().clone(),
        }
    }
}

/// Which device owns each thread, terminal session, tab and workspace the window knows.
#[derive(Default)]
struct Owners {
    tasks: HashMap<String, String>,
    sessions: HashMap<String, String>,
    /// Tabs and workspaces, by device, replaced whenever its workspaces change.
    layouts: HashMap<String, (Vec<String>, Vec<String>)>,
}

pub struct Devices {
    hello: Device,
    identity: Arc<Identity>,
    local: Connect,
    listener: Arc<dyn Listener>,
    /// This computer's daemon first, then the others in the group by name.
    peers: Mutex<Vec<Arc<Peer>>>,
    owners: Mutex<Owners>,
}

impl Devices {
    /// The window's devices, as `hello` to each daemon. `identity` is this computer's key,
    /// which its daemon paired with the group, and which proves the window to the others.
    pub fn new(
        hello: Device,
        identity: Arc<Identity>,
        local: Connect,
        listener: Arc<dyn Listener>,
    ) -> Arc<Self> {
        let me = Peer::new(&identity.fingerprint, "This computer", None);
        Arc::new(Self {
            hello,
            identity,
            local,
            listener,
            peers: Mutex::new(vec![me]),
            owners: Mutex::default(),
        })
    }

    /// This computer's key.
    pub fn local_key(&self) -> &str {
        &self.identity.fingerprint
    }

    /// Whether `device` names this computer; None does too.
    pub fn is_local(&self, device: Option<&str>) -> bool {
        device.is_none_or(|key| key == self.local_key())
    }

    /// Every daemon in the group, this computer's first.
    pub fn list(&self) -> Vec<DeviceState> {
        let peers = self.peers.lock().unwrap().clone();
        peers
            .iter()
            .map(|peer| peer.state(peer.address.is_none()))
            .collect()
    }

    /// Another computer's daemon: its name and where it is reached, as `key@address`.
    pub fn remote(&self, key: &str) -> Option<(String, String)> {
        let peer = self.peer(key)?;
        let address = peer.address.as_ref()?;
        Some((peer.name(), format!("{key}@{address}")))
    }

    fn peer(&self, key: &str) -> Option<Arc<Peer>> {
        let peers = self.peers.lock().unwrap();
        peers.iter().find(|peer| peer.key == key).cloned()
    }

    /// The device that owns the thread, terminal or tab `call` names, if known.
    pub fn owner(&self, call: &Call) -> Option<String> {
        let fields = serde_json::to_value(call).ok()?;
        let owners = self.owners.lock().unwrap();
        let named = |field: &str| fields.get(field).and_then(Value::as_str);
        if let Some(found) = named("taskId").and_then(|id| owners.tasks.get(id)) {
            return Some(found.clone());
        }
        if let Some(found) = named("sessionId").and_then(|id| owners.sessions.get(id)) {
            return Some(found.clone());
        }
        named("tabId").and_then(|tab| owners.tab(tab))
    }

    /// The device that owns tab `tab`, such as a browser tab, if known.
    pub fn tab_owner(&self, tab: &str) -> Option<String> {
        self.owners.lock().unwrap().tab(tab)
    }

    /// The device that owns workspace `workspace`, if known.
    pub fn workspace_owner(&self, workspace: &str) -> Option<String> {
        let owners = self.owners.lock().unwrap();
        owners
            .layouts
            .iter()
            .find(|(_, (_, spaces))| spaces.iter().any(|id| id == workspace))
            .map(|(key, _)| key.clone())
    }

    /// Sends `call` to `device`, or with None to the device that owns what it names, else
    /// to this computer's daemon.
    pub async fn call(self: &Arc<Self>, device: Option<&str>, call: Call) -> Result<Value, String> {
        let key = match device {
            Some(key) => key.to_string(),
            None => self
                .owner(&call)
                .unwrap_or_else(|| self.local_key().to_string()),
        };
        let returns_task = matches!(
            call,
            Call::Task { .. }
                | Call::CreateTask { .. }
                | Call::NewChat { .. }
                | Call::SetTaskArchived { .. }
                | Call::RenameTask { .. }
                | Call::SetTaskModel { .. }
                | Call::RefreshTask { .. }
                | Call::AddInlineTerminal { .. }
        );
        let opens_terminal = matches!(call, Call::OpenTerminal { .. });
        let mut reply = self.client(&key).await?.call(call).await?;
        let mut owners = self.owners.lock().unwrap();
        if returns_task {
            if let Some(id) = reply.get("id").and_then(Value::as_str) {
                owners.tasks.insert(id.into(), key.clone());
            }
            tag(&mut reply, &key);
        }
        if let (true, Some(session)) = (opens_terminal, reply.as_str()) {
            owners.sessions.insert(session.into(), key);
        }
        Ok(reply)
    }

    /// Every reachable device's threads, each tagged with its `device`, and this
    /// computer's settings: an [`AppState`](ht2_client::model::AppState) with tagged tasks.
    pub async fn state(self: &Arc<Self>) -> Result<Value, String> {
        let mut state = self.call(None, Call::State).await?;
        let local = self.local_key().to_string();
        let mut tasks = self.tasks_of(&local, &mut state);
        for peer in self.remotes() {
            if peer.open().is_none() {
                continue;
            }
            if let Ok(mut other) = self.call(Some(&peer.key), Call::State).await {
                tasks.extend(self.tasks_of(&peer.key, &mut other));
            }
        }
        state["tasks"] = Value::Array(tasks);
        Ok(state)
    }

    /// The threads in `state`, tagged with `device`, which is recorded as their owner.
    fn tasks_of(&self, device: &str, state: &mut Value) -> Vec<Value> {
        let Some(Value::Array(tasks)) = state.get_mut("tasks").map(Value::take) else {
            return Vec::new();
        };
        let mut owners = self.owners.lock().unwrap();
        tasks
            .into_iter()
            .map(|mut task| {
                if let Some(id) = task.get("id").and_then(Value::as_str) {
                    owners.tasks.insert(id.into(), device.into());
                }
                tag(&mut task, device);
                task
            })
            .collect()
    }

    /// Every reachable device's workspaces, this computer's first. This computer's must
    /// answer; the others are left out when they do not.
    pub async fn workspaces(self: &Arc<Self>) -> Result<Vec<DeviceWorkspaces>, String> {
        let local = self.local_key().to_string();
        let mut all = vec![self.workspaces_of(&local).await?];
        for peer in self.remotes() {
            if peer.open().is_some() {
                if let Ok(spaces) = self.workspaces_of(&peer.key).await {
                    all.push(spaces);
                }
            }
        }
        Ok(all)
    }

    async fn workspaces_of(self: &Arc<Self>, key: &str) -> Result<DeviceWorkspaces, String> {
        let value = self.call(Some(key), Call::Workspaces).await?;
        let spaces: VersionedWorkspaces = serde_json::from_value(value)
            .map_err(|error| format!("The daemon's reply was unreadable: {error}"))?;
        self.learn(key, &Event::Workspaces(spaces.clone()));
        Ok(DeviceWorkspaces {
            device: key.into(),
            spaces,
        })
    }

    fn remotes(&self) -> Vec<Arc<Peer>> {
        let peers = self.peers.lock().unwrap();
        peers
            .iter()
            .filter(|peer| peer.address.is_some())
            .cloned()
            .collect()
    }

    /// The open connection to `key`'s daemon, connecting first when there is none.
    pub async fn client(self: &Arc<Self>, key: &str) -> Result<Arc<Client>, String> {
        let peer = self
            .peer(key)
            .ok_or("That device is not in the group, or is not a daemon.")?;
        if let Some(client) = peer.open() {
            return Ok(client);
        }
        let _connecting = peer.connecting.lock().await;
        if let Some(client) = peer.open() {
            return Ok(client);
        }
        let reconnected = peer.client.lock().unwrap().is_some();
        let connected = match &peer.address {
            None => (self.local)().await,
            Some(address) => tokio::time::timeout(
                CONNECT_TIMEOUT,
                Client::connect(
                    &Tailnet::new(self.identity.clone()),
                    &format!("{key}@{address}"),
                    self.hello.clone(),
                    // Another computer's pages, files and dialogs are not this window's.
                    vec![],
                    None,
                ),
            )
            .await
            .unwrap_or_else(|_| Err("it did not answer in time.".into())),
        };
        let client = match connected {
            Ok(client) => Arc::new(client),
            Err(error) => {
                let before = peer.error.lock().unwrap().replace(error.clone());
                if before.as_ref() != Some(&error) {
                    self.listener.devices_changed();
                }
                return Err(match peer.address {
                    None => error,
                    Some(_) => format!("Could not reach {}: {error}", peer.name()),
                });
            }
        };
        *peer.client.lock().unwrap() = Some(client.clone());
        *peer.error.lock().unwrap() = None;
        tokio::spawn(self.clone().follow(peer.clone(), client.clone()));
        if reconnected || peer.address.is_some() {
            // The window missed what changed while it was not connected, or has not heard
            // of this device at all yet.
            self.replay(key, &client).await;
        }
        self.listener.devices_changed();
        Ok(client)
    }

    /// Tells the window `key`'s workspaces and every thread, as events.
    async fn replay(&self, key: &str, client: &Client) {
        if let Ok(spaces) = client
            .call_as::<VersionedWorkspaces>(Call::Workspaces)
            .await
        {
            self.deliver(key, Event::Workspaces(spaces));
        }
        if let Ok(state) = client.call(Call::State).await {
            let tasks = state.get("tasks").cloned().unwrap_or_default();
            for task in serde_json::from_value::<Vec<_>>(tasks).unwrap_or_default() {
                self.deliver(key, Event::Task(Box::new(task)));
            }
        }
    }

    fn deliver(&self, key: &str, event: Event) {
        self.learn(key, &event);
        self.listener.event(key, event);
    }

    fn learn(&self, key: &str, event: &Event) {
        let mut owners = self.owners.lock().unwrap();
        match event {
            Event::Task(task) => {
                owners.tasks.insert(task.id.clone(), key.into());
            }
            Event::Terminal(terminal) => {
                owners
                    .sessions
                    .insert(terminal.session_id.clone(), key.into());
            }
            Event::Workspaces(spaces) => {
                let state = &spaces.state;
                let tabs = state
                    .workspaces
                    .iter()
                    .flat_map(|space| layout::tabs(space.layout.as_ref()))
                    .map(|tab| tab.id.clone())
                    .collect();
                let ids = state
                    .workspaces
                    .iter()
                    .map(|space| space.id.clone())
                    .collect();
                owners.layouts.insert(key.into(), (tabs, ids));
            }
            _ => {}
        }
    }

    /// Hands `client`'s events to the window until the connection closes, then connects
    /// again: this computer's daemon at once, others at the next retry.
    fn follow(
        self: Arc<Self>,
        peer: Arc<Peer>,
        client: Arc<Client>,
    ) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(async move { self.follow_until_closed(peer, client).await })
    }

    async fn follow_until_closed(self: Arc<Self>, peer: Arc<Peer>, client: Arc<Client>) {
        let mut events = client.events();
        loop {
            let event = tokio::select! {
                event = events.recv() => event,
                _ = client.closed() => break,
            };
            match event {
                Ok(event) => self.deliver(&peer.key, event),
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => break,
            }
        }
        if peer.address.is_some() {
            peer.error
                .lock()
                .unwrap()
                .get_or_insert_with(|| "The connection closed.".into());
        }
        self.listener.devices_changed();
        loop {
            let still_listed = self
                .peer(&peer.key)
                .is_some_and(|now| Arc::ptr_eq(&now, &peer));
            if !still_listed {
                return;
            }
            tokio::time::sleep(match peer.address {
                None => Duration::from_millis(500),
                Some(_) => RETRY_EVERY,
            })
            .await;
            if peer.open().is_some() || self.client(&peer.key).await.is_ok() {
                return;
            }
        }
    }

    /// Reads the group from this computer's daemon and connects to the daemons in it it
    /// is not connected to yet; forgets the ones that left.
    pub async fn refresh(self: &Arc<Self>) -> Result<(), String> {
        let group: Group = self
            .client(self.local_key())
            .await?
            .call_as(Call::Group)
            .await?;
        let local = self.local_key().to_string();
        let mut changed = false;
        {
            let mut peers = self.peers.lock().unwrap();
            let mut next: Vec<Arc<Peer>> = Vec::new();
            for peer in peers.iter() {
                let member = group.members.iter().find(|member| member.key == peer.key);
                if let Some(member) = member {
                    let mut name = peer.name.lock().unwrap();
                    if *name != member.name {
                        *name = member.name.clone();
                        changed = true;
                    }
                }
                // A device that left, or moved, is hung up on; one that moved is listed again.
                let same = peer.address.is_none()
                    || member
                        .is_some_and(|member| !member.revoked && member.address == peer.address);
                if same {
                    next.push(peer.clone());
                } else {
                    changed = true;
                    if let Some(client) = peer.client.lock().unwrap().take() {
                        tokio::spawn(async move { client.close().await });
                    }
                }
            }
            for member in &group.members {
                let daemon = !member.revoked && member.address.is_some() && member.key != local;
                if daemon && !next.iter().any(|peer| peer.key == member.key) {
                    changed = true;
                    next.push(Peer::new(&member.key, &member.name, member.address.clone()));
                }
            }
            next[1..].sort_by_key(|peer| peer.name().to_lowercase());
            *peers = next;
        }
        if changed {
            self.listener.devices_changed();
        }
        let waiting: Vec<_> = self
            .remotes()
            .into_iter()
            .filter(|peer| peer.open().is_none())
            .map(|peer| {
                let devices = self.clone();
                tokio::spawn(async move { devices.client(&peer.key).await })
            })
            .collect();
        for attempt in waiting {
            let _ = attempt.await;
        }
        Ok(())
    }

    /// Keeps the group current and tries unreachable devices again, for as long as the
    /// window runs.
    pub fn start(self: &Arc<Self>) {
        let devices = self.clone();
        tokio::spawn(async move {
            loop {
                let _ = devices.refresh().await;
                tokio::time::sleep(RETRY_EVERY).await;
            }
        });
    }
}

impl Owners {
    fn tab(&self, tab: &str) -> Option<String> {
        self.layouts
            .iter()
            .find(|(_, (tabs, _))| tabs.iter().any(|id| id == tab))
            .map(|(key, _)| key.clone())
    }
}

/// Adds the device a thread belongs to, for the window.
fn tag(task: &mut Value, device: &str) {
    if let Some(task) = task.as_object_mut() {
        task.insert("device".into(), Value::String(device.into()));
    }
}

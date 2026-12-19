//! The window's connection to its daemon, which owns the threads, agents and terminals.
//! The app starts the daemon when none runs, reconnects when the connection drops, and
//! hands the daemon's events to the window as the `margin://` events it always had.
use crate::browser;
use ht2_client::layout::Workspaces;
use ht2_client::tailnet::{Identity, Tailnet};
use ht2_client::{
    connection::RequestHandler,
    model::AppState,
    portal,
    protocol::{Call, Capability, ClientRequest, Device, DeviceKind, Event},
    transport::Transport,
    Client,
};
use margin_core::cli::ipc::BrowserRequest;
use serde::de::DeserializeOwned;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, OnceLock},
    time::Duration,
};
use tauri::{async_runtime::JoinHandle, AppHandle, Emitter, Manager, Url};
use tokio::sync::{broadcast::error::RecvError, Mutex};

pub struct Link {
    app: AppHandle,
    data_dir: PathBuf,
    device: Device,
    client: Mutex<Option<Arc<Client>>>,
    /// Another computer's daemon the window shows instead of this computer's.
    remote: std::sync::Mutex<Option<Remote>>,
    /// This computer's key, which its daemon paired with the group, for reaching others.
    identity: OnceLock<Arc<Identity>>,
    /// Portals to the shown computer's loopback ports, by its port: the local port each
    /// listens on, and the task that serves it.
    portals: std::sync::Mutex<HashMap<u16, (u16, JoinHandle<()>)>>,
}

/// A daemon in the group, on another computer.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Remote {
    pub key: String,
    pub name: String,
    pub address: String,
}

impl Link {
    pub fn new(app: AppHandle, data_dir: PathBuf) -> Result<Arc<Self>, String> {
        let device = Device {
            id: device_id(&data_dir)?,
            name: "heffatron2000 app".into(),
            kind: DeviceKind::Desktop,
        };
        Ok(Arc::new(Self {
            app,
            data_dir,
            device,
            client: Mutex::new(None),
            remote: std::sync::Mutex::new(None),
            identity: OnceLock::new(),
            portals: std::sync::Mutex::new(HashMap::new()),
        }))
    }

    /// This computer's key, kept in the data folder its daemon uses.
    pub fn identity(&self) -> Result<Arc<Identity>, String> {
        if let Some(identity) = self.identity.get() {
            return Ok(identity.clone());
        }
        let loaded = Identity::load_or_create(&self.data_dir).map_err(|e| e.to_string())?;
        Ok(self.identity.get_or_init(|| Arc::new(loaded)).clone())
    }

    /// The other computer's daemon the window shows, if it does not show this computer's.
    pub fn remote(&self) -> Option<Remote> {
        self.remote.lock().unwrap().clone()
    }

    /// Fails when the window shows another computer, whose files this one cannot open.
    pub fn local_only(&self, what: &str) -> Result<(), String> {
        match self.remote() {
            None => Ok(()),
            Some(remote) => Err(format!(
                "{what} works only for this computer; the window shows {}.",
                remote.name
            )),
        }
    }

    /// Shows another computer's daemon, or with None this computer's again: hangs up on
    /// the current daemon, and the next call connects to the other.
    pub async fn show(self: &Arc<Self>, remote: Option<Remote>) {
        *self.remote.lock().unwrap() = remote;
        for (_, (_, task)) in self.portals.lock().unwrap().drain() {
            task.abort();
        }
        if let Some(client) = self.client.lock().await.take() {
            client.close().await;
        }
    }

    /// The address a tab loads for `url`. When the window shows another computer, its
    /// `localhost` pages, such as a dev server there, load through a portal: a port here
    /// that reaches the same port there. The same port when it is free here, else another.
    pub fn through_portal(&self, mut url: Url) -> Result<Url, String> {
        let Some(remote) = self.remote() else {
            return Ok(url);
        };
        let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        let Some(port) = url.port_or_known_default().filter(|_| loopback) else {
            return Ok(url);
        };
        let mut portals = self.portals.lock().unwrap();
        let local = match portals.get(&port) {
            Some((local, _)) => *local,
            None => {
                let (listener, local) = portal::bind(port)
                    .map_err(|error| format!("Could not open a portal to port {port}: {error}"))?;
                let transport: Arc<dyn Transport> = Arc::new(Tailnet::new(self.identity()?));
                let address = format!("{}@{}", remote.key, remote.address);
                let task = tauri::async_runtime::spawn(async move {
                    if let Err(error) = portal::serve(listener, transport, address, port).await {
                        eprintln!("The portal to port {port} closed: {error}");
                    }
                });
                portals.insert(port, (local, task));
                local
            }
        };
        if local != port {
            let _ = url.set_port(Some(local));
        }
        Ok(url)
    }

    /// The address `url`, loaded through a portal, has on the shown computer: its own
    /// port where the portal listens on another one here.
    pub fn remote_address(&self, mut url: Url) -> Url {
        if !matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")) {
            return url;
        }
        let Some(local) = url.port_or_known_default() else {
            return url;
        };
        let portals = self.portals.lock().unwrap();
        if let Some((port, _)) = portals.iter().find(|(_, (at, _))| *at == local) {
            let _ = url.set_port(Some(*port));
        }
        url
    }

    /// The open connection, connecting first, and starting the daemon, when there is none.
    pub async fn client(self: &Arc<Self>) -> Result<Arc<Client>, String> {
        let mut current = self.client.lock().await;
        if let Some(client) = current.as_ref().filter(|client| client.is_open()) {
            return Ok(client.clone());
        }
        let app = self.app.clone();
        let handler: RequestHandler = Arc::new(move |request| {
            let app = app.clone();
            Box::pin(async move {
                match request {
                    ClientRequest::Browser { request } => {
                        let request: BrowserRequest =
                            serde_json::from_value(request).map_err(|e| e.to_string())?;
                        browser::handle(app, request).await
                    }
                    ClientRequest::Unknown => {
                        Err("This app is too old for that request. Update it.".into())
                    }
                }
            })
        });
        let client = Arc::new(match self.remote() {
            // Another computer's pages, files and dialogs are not this window's to show.
            Some(remote) => Client::connect(
                &Tailnet::new(self.identity()?),
                &format!("{}@{}", remote.key, remote.address),
                self.device.clone(),
                vec![],
                None,
            )
            .await
            .map_err(|error| format!("Could not reach {}: {error}", remote.name))?,
            None => {
                margin_core::daemon::connect(
                    &self.data_dir,
                    self.device.clone(),
                    vec![
                        Capability::Browser,
                        Capability::RevealFiles,
                        Capability::SystemPicker,
                    ],
                    Some(handler),
                )
                .await?
            }
        });
        let reconnected = current.is_some();
        *current = Some(client.clone());
        drop(current);
        tokio::spawn(self.clone().forward(client.clone()));
        if let Ok(spaces) = client
            .call_as::<ht2_client::protocol::VersionedWorkspaces>(Call::Workspaces)
            .await
        {
            self.keep(&spaces.state);
            if reconnected {
                let _ = self.app.emit("margin://workspaces", spaces);
            }
        }
        if reconnected {
            // Events were missed while the connection was down; resend every thread.
            if let Ok(state) = client.call_as::<AppState>(Call::State).await {
                for task in state.tasks {
                    let _ = self.app.emit("margin://task", task);
                }
            }
        }
        Ok(client)
    }

    /// Keeps the workspaces' browser tabs for `ht2 browser` to list.
    fn keep(&self, state: &Workspaces) {
        let report = margin_core::apply::report(state, None, &[]);
        *self.app.state::<crate::LastLayout>().0.lock().unwrap() = Some(report);
    }

    /// Sends `call` to the daemon and reads its reply as `T`.
    pub async fn call<T: DeserializeOwned>(self: &Arc<Self>, call: Call) -> Result<T, String> {
        self.client().await?.call_as(call).await
    }

    /// Hands the daemon's events to the window until the connection closes, then
    /// reconnects, so the window keeps hearing about threads after the daemon restarts.
    fn forward(
        self: Arc<Self>,
        client: Arc<Client>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
        Box::pin(async move { self.follow(client).await })
    }

    async fn follow(self: Arc<Self>, client: Arc<Client>) {
        let mut events = client.events();
        loop {
            let event = tokio::select! {
                event = events.recv() => event,
                _ = client.closed() => break,
            };
            let event = match event {
                Ok(event) => event,
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => break,
            };
            let app = &self.app;
            let _ = match event {
                Event::Task(task) => app.emit("margin://task", task),
                Event::Text(text) => app.emit("margin://text", text),
                Event::Heff(task) => app.emit("margin://heff", task),
                Event::Terminal(event) => app.emit("margin://terminal", event),
                Event::Workspaces(spaces) => {
                    self.keep(&spaces.state);
                    app.emit("margin://workspaces", spaces)
                }
                Event::Preference(change) => app.emit("margin://preference", change),
                Event::Window(request) => {
                    let raise = request["raise"] == true;
                    crate::to_window(app, request, raise);
                    Ok(())
                }
                Event::Unknown => Ok(()),
            };
        }
        // Reconnect, unless another call already did.
        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;
            if self.client().await.is_ok() {
                return;
            }
        }
    }
}

/// The ID this app keeps in `desktop.json`, made on first start.
fn device_id(data_dir: &std::path::Path) -> Result<String, String> {
    let path = data_dir.join("desktop.json");
    if let Some(id) = std::fs::read(&path)
        .ok()
        .and_then(|body| serde_json::from_slice::<serde_json::Value>(&body).ok())
        .and_then(|saved| saved["id"].as_str().map(String::from))
    {
        return Ok(id);
    }
    let id = margin_core::model::id();
    std::fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
    let body = serde_json::to_vec(&serde_json::json!({ "id": id })).map_err(|e| e.to_string())?;
    std::fs::write(&path, body).map_err(|e| e.to_string())?;
    Ok(id)
}

//! The window's connections to the daemons, which own the threads, agents, terminals and
//! workspaces: this computer's, which the app starts when none runs, and every other one
//! in the group (see [`Devices`]). Their events reach the window as the `margin://`
//! events it always had, each thread and set of workspaces tagged with its device.
use super::browser;
use ht2_client::tailnet::{Identity, Tailnet};
use ht2_client::{
    connection::RequestHandler,
    portal,
    protocol::{Call, Capability, ClientRequest, ConfigFiles, Device, DeviceKind, Event, Group},
    transport::Transport,
    Client,
};
use margin_core::cli::ipc::BrowserRequest;
use margin_core::devices::{Connect, DeviceState, Devices, Listener};
use serde::de::DeserializeOwned;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tauri::{async_runtime::JoinHandle, AppHandle, Emitter, Manager, Url};

pub struct Link {
    devices: Arc<Devices>,
    identity: Arc<Identity>,
    /// Portals to other computers' loopback ports, by device and port there: the local
    /// port each listens on, and the task that serves it.
    portals: Mutex<Portals>,
}

/// By device and port there: the port here, and the task that serves it.
type Portals = HashMap<(String, u16), (u16, JoinHandle<()>)>;

/// Hands the daemons' events to the window.
struct Window {
    app: AppHandle,
    /// Where a device with no daemon keeps the group it paired into.
    group_file: PathBuf,
}

impl Listener for Window {
    fn event(&self, device: &str, primary: bool, event: Event) {
        let app = &self.app;
        let local = primary;
        let _ = match event {
            Event::Task(task) => {
                let mut task = serde_json::to_value(task).unwrap_or_default();
                if let Some(fields) = task.as_object_mut() {
                    fields.insert("device".into(), device.into());
                }
                app.emit("margin://task", task)
            }
            Event::Text(text) => app.emit("margin://text", text),
            Event::Terminal(event) => app.emit("margin://terminal", event),
            Event::Workspaces(spaces) => {
                if local {
                    keep(app, &spaces.state);
                }
                app.emit(
                    "margin://workspaces",
                    margin_core::devices::DeviceWorkspaces {
                        device: device.into(),
                        spaces,
                    },
                )
            }
            // Heff and this device's preferences live on this computer's daemon.
            Event::Heff(task) if local => app.emit("margin://heff", task),
            Event::Preference(change) if local => app.emit("margin://preference", change),
            Event::Window(request) => {
                let raise = request["raise"] == true;
                super::to_window(app, request, raise);
                Ok(())
            }
            Event::Config if local => {
                mirror_config(app);
                Ok(())
            }
            _ => Ok(()),
        };
    }

    fn devices_changed(&self) {
        let _ = self.app.emit("margin://devices", ());
        // The primary daemon may have just connected, with a config changed meanwhile.
        mirror_config(&self.app);
    }

    fn group_changed(&self, group: &Group) {
        let body = serde_json::to_vec_pretty(group).unwrap_or_default();
        if let Err(error) = std::fs::write(&self.group_file, body) {
            eprintln!("Could not keep the device group: {error}");
        }
    }
}

/// On a device with no config folder of its own, copies the primary daemon's into the
/// one the app runs, whose watcher then reruns init.lua.
pub(super) fn mirror_config(app: &AppHandle) {
    if !cfg!(mobile) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let (Some(link), Ok(dir)) = (app.try_state::<Arc<Link>>(), super::config_dir(&app)) else {
            return;
        };
        // Fails while no daemon answers; the next connection tries again.
        let Ok(files) = link.call::<ConfigFiles>(Call::ConfigFiles).await else {
            return;
        };
        if let Err(error) = margin_core::config::mirror(&dir, &files) {
            eprintln!("Could not copy the config folder: {error}");
        }
    });
}

/// Keeps this computer's browser tabs for `ht2 browser` to list.
fn keep(app: &AppHandle, state: &ht2_client::layout::Workspaces) {
    let report = margin_core::apply::report(state, None, &[]);
    *app.state::<super::LastLayout>().0.lock().unwrap() = Some(report);
}

impl Link {
    pub fn new(app: AppHandle, data_dir: PathBuf) -> Result<Arc<Self>, String> {
        let hello = Device {
            id: device_id(&data_dir)?,
            name: "heffatron2000 app".into(),
            kind: if cfg!(mobile) {
                DeviceKind::Phone
            } else {
                DeviceKind::Desktop
            },
        };
        // This computer's key, kept in the data folder its daemon uses: it proves the
        // window to the other daemons in the group.
        let identity = Arc::new(Identity::load_or_create(&data_dir).map_err(|e| e.to_string())?);
        let handler: RequestHandler = {
            let app = app.clone();
            Arc::new(move |request| {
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
            })
        };
        let group_file = data_dir.join("paired-group.json");
        let group: Group = std::fs::read(&group_file)
            .ok()
            .and_then(|body| serde_json::from_slice(&body).ok())
            .unwrap_or_default();
        // A phone or tablet cannot run a daemon; it reaches the group it paired into.
        let local: Option<Connect> = cfg!(desktop).then(|| -> Connect {
            let hello = hello.clone();
            Arc::new(move || {
                let (data_dir, hello, handler) = (data_dir.clone(), hello.clone(), handler.clone());
                Box::pin(async move {
                    margin_core::daemon::connect(
                        &data_dir,
                        hello,
                        vec![
                            Capability::Browser,
                            Capability::RevealFiles,
                            Capability::SystemPicker,
                        ],
                        Some(handler),
                    )
                    .await
                })
            })
        });
        let window = Arc::new(Window { app, group_file });
        Ok(Arc::new(Self {
            devices: Devices::new(hello, identity.clone(), local, group, window),
            identity,
            portals: Mutex::default(),
        }))
    }

    pub fn devices(&self) -> &Arc<Devices> {
        &self.devices
    }

    /// Connects to this computer's daemon, starting it when none runs, then to the rest
    /// of the group in the background. A device with no daemon connects only in the
    /// background, so the window shows while the daemons answer, or to pair.
    pub async fn start(&self) -> Result<(), String> {
        self.devices.start();
        if cfg!(mobile) {
            return Ok(());
        }
        self.client().await.map(drop)
    }

    /// Joins the group with a code from `ht2 pair`, as `name`.
    pub async fn pair(&self, code: &str, name: &str) -> Result<Group, String> {
        self.devices.pair(code, name).await
    }

    /// The open connection to this computer's daemon.
    pub async fn client(&self) -> Result<Arc<Client>, String> {
        self.devices.client(self.devices.local_key()).await
    }

    /// Every daemon in the group, this computer's first.
    pub fn list(&self) -> Vec<DeviceState> {
        self.devices.list()
    }

    /// Fails for another computer's `device`, whose files and screen this one cannot use.
    pub fn local_only(&self, what: &str, device: Option<&str>) -> Result<(), String> {
        if self.devices.is_local(device) {
            return Ok(());
        }
        let name = device
            .and_then(|key| self.devices.remote(key))
            .map_or_else(|| "another computer".into(), |(name, _)| name);
        Err(format!(
            "{what} works only for this computer's workspaces; this one is on {name}."
        ))
    }

    /// The address a tab of `device` loads for `url`. Another computer's `localhost`
    /// pages, such as a dev server there, load through a portal: a port here that reaches
    /// the same port there. The same port when it is free here, else another.
    pub fn through_portal(&self, device: Option<&str>, mut url: Url) -> Result<Url, String> {
        if self.devices.is_local(device) {
            return Ok(url);
        }
        // A device with no daemon of its own reaches the primary computer's pages.
        let key = match device {
            Some(key) => key.to_string(),
            None => self.devices.primary()?,
        };
        let key = key.as_str();
        let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        let Some(port) = url.port_or_known_default().filter(|_| loopback) else {
            return Ok(url);
        };
        let (_, address) = self
            .devices
            .remote(key)
            .ok_or("That device is not in the group any more.")?;
        let mut portals = self.portals.lock().unwrap();
        let local = match portals.get(&(key.to_string(), port)) {
            Some((local, task)) if !task.inner().is_finished() => *local,
            _ => {
                let (listener, local) = portal::bind(port)
                    .map_err(|error| format!("Could not open a portal to port {port}: {error}"))?;
                let transport: Arc<dyn Transport> = Arc::new(Tailnet::new(self.identity.clone()));
                let task = tauri::async_runtime::spawn(async move {
                    if let Err(error) = portal::serve(listener, transport, address, port).await {
                        eprintln!("The portal to port {port} closed: {error}");
                    }
                });
                portals.insert((key.to_string(), port), (local, task));
                local
            }
        };
        if local != port {
            let _ = url.set_port(Some(local));
        }
        Ok(url)
    }

    /// The address `url`, loaded through a portal, has on its computer: its own port
    /// where the portal listens on another one here.
    pub fn remote_address(&self, mut url: Url) -> Url {
        if !matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")) {
            return url;
        }
        let Some(local) = url.port_or_known_default() else {
            return url;
        };
        let portals = self.portals.lock().unwrap();
        if let Some(((_, port), _)) = portals.iter().find(|(_, (at, _))| *at == local) {
            let _ = url.set_port(Some(*port));
        }
        url
    }

    /// Sends `call` to the daemon that owns what it names, else this computer's, and
    /// reads its reply as `T`.
    pub async fn call<T: DeserializeOwned>(&self, call: Call) -> Result<T, String> {
        self.call_on(None, call).await
    }

    /// Sends `call` to `device`'s daemon; with None, as [`Link::call`] does.
    pub async fn call_on<T: DeserializeOwned>(
        &self,
        device: Option<&str>,
        call: Call,
    ) -> Result<T, String> {
        let value = self.devices.call(device, call).await?;
        serde_json::from_value(value)
            .map_err(|error| format!("The daemon's reply was unreadable: {error}"))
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

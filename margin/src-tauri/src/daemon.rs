//! `ht2 daemon`: heffatron2000's backend without a window. It owns the threads, agent
//! CLIs and terminals, and serves them to clients over the protocol in
//! [`ht2_client::protocol`], so turns and shells keep running when no window is open.
use crate::{
    model::{id, Task},
    service::{Action, Service, Update},
    terminal::Terminals,
};
use ht2_client::{
    connection::write_line,
    protocol::{
        Call, Capability, ClientFrame, DaemonFrame, Device, DeviceKind, Event, Hello, Refusal,
        Welcome, OLDEST_SUPPORTED, PROTOCOL_VERSION,
    },
    transport::{Listener, Stream},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    sync::{broadcast, mpsc},
};

/// How many events a slow client may fall behind before it is disconnected to catch up.
const EVENT_BACKLOG: usize = 4096;
/// The longest line a client may send: a message with ten 20 MB attachments, in base64.
const MAX_LINE: u64 = 300 * 1024 * 1024;

pub struct Daemon {
    service: Arc<Service>,
    terminals: Arc<Terminals>,
    device: Device,
    events: broadcast::Sender<Event>,
}

impl Daemon {
    /// Opens the threads and terminals kept in `data_dir`. `bin` holds the `ht2` that the
    /// daemon's shells should find first on PATH.
    pub fn open(data_dir: PathBuf, bin: Option<PathBuf>) -> Result<Arc<Self>, String> {
        let (events, _) = broadcast::channel(EVENT_BACKLOG);
        let sender = events.clone();
        let service = Service::open(data_dir.clone(), move |update| {
            let _ = sender.send(match update {
                Update::Task(task) => Event::Task(task),
                Update::Text(text) => Event::Text(text),
                Update::Heff(task) => Event::Heff(task),
                Update::AppActions(batch) => {
                    Event::AppActions(serde_json::to_value(batch).unwrap_or_default())
                }
            });
        })?;
        let sender = events.clone();
        let terminals = Terminals::new(move |event| {
            let _ = sender.send(Event::Terminal(event));
        });
        terminals.set_app(data_dir.clone(), bin);
        Ok(Arc::new(Self {
            service,
            terminals,
            device: device(&data_dir)?,
            events,
        }))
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
    pub fn capabilities(&self) -> Vec<Capability> {
        vec![Capability::Threads, Capability::Terminals]
    }

    /// Tells connected clients what `ht2` asked a window to show.
    pub fn show(&self, request: impl Serialize) {
        if let Ok(request) = serde_json::to_value(request) {
            let _ = self.events.send(Event::Window(request));
        }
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
        match serde_json::from_str::<Hello>(&line) {
            Ok(hello) if hello.protocol >= OLDEST_SUPPORTED => {}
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
        }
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
        tokio::spawn(async move {
            loop {
                let frame = tokio::select! {
                    frame = outgoing.recv() => match frame {
                        Some(frame) => frame,
                        None => break,
                    },
                    event = events.recv() => match event {
                        Ok(event) => DaemonFrame::Event { event },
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
                Err(_) => {
                    let _ = replies.send(reply(id, Err(
                        "This heffatron2000 daemon does not know that request. Update it with the app.".into(),
                    )));
                    continue;
                }
            };
            let (daemon, replies) = (self.clone(), replies.clone());
            tokio::spawn(async move {
                let _ = replies.send(reply(id, daemon.handle(call).await));
            });
        }
    }

    async fn handle(self: Arc<Self>, call: Call) -> Result<Value, String> {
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
            } => {
                blocking(Box::new(move || {
                    let root = terminal_root(&service, task_id, folder)?;
                    to_value(terminals.open(&root, cols, rows, path.as_deref(), line)?)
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
                    terminals.resize(&session_id, cols, rows)?;
                    Ok(Value::Null)
                }))
                .await
            }
            Call::TerminalState { session_id } => {
                blocking(Box::new(move || to_value(terminals.state(&session_id)?))).await
            }
            Call::CloseTerminal { session_id } => {
                blocking(Box::new(move || {
                    terminals.close(&session_id)?;
                    Ok(Value::Null)
                }))
                .await
            }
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
        name: host_name(),
        kind: DeviceKind::Daemon,
    })
}

/// This computer's name, as other devices will show it.
fn host_name() -> String {
    #[cfg(unix)]
    {
        let mut buffer = [0u8; 256];
        if unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len()) } == 0 {
            let end = buffer.iter().position(|b| *b == 0).unwrap_or(buffer.len());
            let name = String::from_utf8_lossy(&buffer[..end]);
            // macOS reports "Olivers-MacBook.local".
            let name = name.strip_suffix(".local").unwrap_or(&name);
            if !name.is_empty() {
                return name.into();
            }
        }
    }
    #[cfg(windows)]
    if let Some(name) = std::env::var_os("COMPUTERNAME") {
        return name.to_string_lossy().into_owned();
    }
    "this computer".into()
}

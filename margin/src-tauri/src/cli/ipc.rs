//! The connection between the `ht2` command and the running app: a localhost
//! socket whose port and token the app writes to a file only its user can read.
//! One JSON request line gets one JSON reply line.
use crate::{
    git,
    model::{id, CheckoutMode, CreateTaskOptions, Task},
    service::{Action, Service},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    path::Path,
    sync::Arc,
    time::Duration,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};

const ENDPOINT: &str = "cli.json";

#[derive(Serialize, Deserialize)]
struct Endpoint {
    port: u16,
    token: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "command",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Request {
    Ping,
    /// Show the new-task popup. A project of "" means no project; None keeps the popup's default.
    /// A branch ref preselects that branch's existing checkout.
    NewPrompt {
        project: Option<String>,
        prompt: String,
        branch: Option<String>,
    },
    /// Create a thread and send its first message, without touching the window.
    Start {
        project: String,
        prompt: String,
        model: Option<String>,
        agent: Option<String>,
        branch: Option<String>,
        reuse: bool,
    },
    /// Show a thread, optionally with a file from its worktree open in Neovim.
    Open {
        task_id: String,
        file: Option<String>,
        line: Option<u32>,
    },
    Archive {
        task_id: String,
        archived: bool,
    },
}

#[derive(Serialize, Deserialize)]
struct Envelope {
    token: String,
    request: Request,
}

pub struct Server {
    listener: tokio::net::TcpListener,
    token: String,
}

impl Server {
    /// Listens on a new localhost port and records it for `ht2` in `data_dir`.
    pub async fn bind(data_dir: &Path) -> Result<Self, String> {
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let token = format!("{}{}", id(), id()).replace('-', "");
        let body = serde_json::to_vec(&Endpoint {
            port,
            token: token.clone(),
        })
        .map_err(|e| e.to_string())?;
        write_private(&data_dir.join(ENDPOINT), &body)?;
        Ok(Self { listener, token })
    }

    /// Answers requests until the app exits. `ui` receives the requests that
    /// change the window (NewPrompt and Open) after they are validated.
    pub async fn run(self, service: Arc<Service>, ui: impl Fn(Request) + Send + Sync + 'static) {
        let ui: Arc<dyn Fn(Request) + Send + Sync> = Arc::new(ui);
        let token: Arc<str> = self.token.into();
        loop {
            let Ok((stream, _)) = self.listener.accept().await else {
                continue;
            };
            let (service, ui, token) = (service.clone(), ui.clone(), token.clone());
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut line = String::new();
                // A request is a prompt plus a few fields; refuse anything far larger.
                let mut reader = tokio::io::BufReader::new(read.take(1_000_000));
                if reader.read_line(&mut line).await.is_err() {
                    return;
                }
                let result = match serde_json::from_str::<Envelope>(&line) {
                    Ok(envelope) if envelope.token == *token => {
                        handle(service, ui, envelope.request).await
                    }
                    Ok(_) => Err("This ht2 request was not authorised.".into()),
                    Err(error) => Err(format!("Invalid ht2 request: {error}")),
                };
                let reply = match result {
                    Ok(value) => json!({ "ok": true, "value": value }),
                    Err(error) => json!({ "ok": false, "error": error }),
                };
                let _ = write.write_all(format!("{reply}\n").as_bytes()).await;
            });
        }
    }
}

async fn handle(
    service: Arc<Service>,
    ui: Arc<dyn Fn(Request) + Send + Sync>,
    request: Request,
) -> Result<Value, String> {
    match request {
        Request::Ping => Ok(json!({ "pid": std::process::id() })),
        Request::NewPrompt { .. } => {
            ui(request);
            Ok(Value::Null)
        }
        Request::Open {
            ref task_id,
            ref file,
            line,
        } => {
            let task = service.task(task_id)?;
            if task.parent_id.is_some() && file.is_some() {
                return Err("Files in a sub-thread's worktree cannot be opened in the app. Open its parent thread instead.".into());
            }
            if let Some(file) = file {
                if line == Some(0) {
                    return Err("Line numbers start at 1.".into());
                }
                git::contained_file(&service.task_worktree(task_id)?, file)?;
            }
            ui(request);
            Ok(Value::Null)
        }
        Request::Archive { task_id, archived } => {
            let task = service.set_task_archived(&task_id, archived)?;
            Ok(summary(&task))
        }
        Request::Start {
            project,
            prompt,
            model,
            agent,
            branch,
            reuse,
        } => tokio::task::spawn_blocking(move || {
            start(&service, &project, &prompt, model, agent, branch, reuse)
                .map(|task| summary(&task))
        })
        .await
        .map_err(|e| e.to_string())?,
    }
}

fn start(
    service: &Arc<Service>,
    project: &str,
    prompt: &str,
    model: Option<String>,
    agent: Option<String>,
    branch: Option<String>,
    reuse: bool,
) -> Result<Task, String> {
    // Like the popup: the configured model only applies to the configured agent.
    let settings = service.state()?.settings;
    let model = model.or_else(|| {
        agent
            .as_deref()
            .is_none_or(|agent| agent == settings.harness)
            .then_some(settings.model)
            .flatten()
    });
    let options = match branch {
        None if reuse => return Err("Choose the branch whose checkout to reuse.".into()),
        None => None,
        Some(name) => {
            let root = git::project_root(Path::new(project))?;
            let branch = git::list_branches(&root)?
                .into_iter()
                .find(|branch| branch.name == name || branch.r#ref == name)
                .ok_or_else(|| format!("No local or remote-tracking branch named \"{name}\"."))?;
            Some(CreateTaskOptions {
                branch_ref: branch.r#ref,
                checkout_mode: if reuse {
                    CheckoutMode::Reuse
                } else {
                    CheckoutMode::New
                },
            })
        }
    };
    let title: String = prompt
        .trim()
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(64)
        .collect();
    let task =
        service.create_task_with_options(project, &title, model, options, agent.as_deref())?;
    service.start(&task.id, Action::Code(prompt.trim().into(), Vec::new()))?;
    service.task(&task.id)
}

fn summary(task: &Task) -> Value {
    json!({
        "id": task.id,
        "title": task.title,
        "status": task.status,
        "archived": task.archived,
        "worktreePath": task.worktree_path,
        "branch": task.branch,
    })
}

/// Sends a request to the running app. None means no app answered: there is no
/// endpoint file, or nothing accepts connections on its port. Once a request is
/// sent, every outcome is Some, so a request that may have run is never resent.
pub fn call(data_dir: &Path, request: &Request) -> Option<Result<Value, String>> {
    let endpoint: Endpoint =
        serde_json::from_slice(&fs::read(data_dir.join(ENDPOINT)).ok()?).ok()?;
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, endpoint.port));
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(2)).ok()?;
    let body = serde_json::to_string(&Envelope {
        token: endpoint.token,
        request: request.clone(),
    })
    .ok()?;
    // Creating a worktree can take a while on a large repository.
    let _ = stream.set_read_timeout(Some(Duration::from_secs(120)));
    let reply = (|| {
        stream.write_all(format!("{body}\n").as_bytes())?;
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line)?;
        Ok::<_, std::io::Error>(line)
    })();
    let reply = match reply {
        Ok(line) if !line.is_empty() => line,
        Ok(_) | Err(_) if matches!(request, Request::Ping) => return None,
        _ => return Some(Err("heffatron2000 did not answer. Check the app before retrying; the request may have run.".into())),
    };
    let reply: Value = match serde_json::from_str(&reply) {
        Ok(reply) => reply,
        Err(_) if matches!(request, Request::Ping) => return None,
        Err(error) => return Some(Err(format!("Unreadable reply from heffatron2000: {error}"))),
    };
    Some(if reply["ok"] == true {
        Ok(reply["value"].clone())
    } else {
        Err(reply["error"]
            .as_str()
            .unwrap_or("heffatron2000 refused the request.")
            .into())
    })
}

/// Atomically replaces `path` with a file only the current user can read.
pub(crate) fn write_private(path: &Path, body: &[u8]) -> Result<(), String> {
    let temporary = path.with_extension("tmp");
    let _ = fs::remove_file(&temporary);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&temporary).map_err(|e| e.to_string())?;
    file.write_all(body).map_err(|e| e.to_string())?;
    drop(file);
    fs::rename(&temporary, path).map_err(|e| e.to_string())
}

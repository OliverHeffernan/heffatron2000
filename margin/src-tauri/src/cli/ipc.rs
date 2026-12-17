//! The connection between the `ht2` command and the running app: a localhost
//! socket whose port and token the app writes to a file only its user can read.
//! One JSON request line gets one JSON reply line.
use crate::{
    git,
    model::{id, Task},
    paths,
    service::{Action, Service},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    future::Future,
    io::{BufRead, BufReader, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    path::Path,
    pin::Pin,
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
    /// Start a chat in `folder` and show it: in place of the app terminal `terminal`
    /// when `ht2` runs in one, otherwise in the workspace for the folder. A prompt
    /// is sent as the chat's first message.
    Chat {
        folder: String,
        prompt: String,
        model: Option<String>,
        agent: Option<String>,
        branch: Option<String>,
        new_worktree: bool,
        terminal: Option<String>,
        /// Open the chat without switching workspace, focus or bringing the window forward.
        #[serde(default)]
        background: bool,
    },
    /// Show an existing thread as a chat, like Chat does with a new one.
    Resume {
        task_id: String,
        folder: String,
        terminal: Option<String>,
    },
    Archive {
        task_id: String,
        archived: bool,
    },
    /// Show a web page in a browser tab, placed like Chat places a chat. `address` is what
    /// was typed: an address, a bare domain, `localhost:3000`, or words to search for.
    Browse {
        address: String,
        folder: String,
        terminal: Option<String>,
    },
    /// `ht2 browser`: read and drive the app's browser tabs.
    Browser(BrowserRequest),
    /// App actions, as init.lua's `heffatron.app` makes them, with folders and files
    /// relative to `folder`. Where an action names no workspace, pane or tab, it is the
    /// app terminal `terminal` that `ht2` runs in, or else the workspace for `folder`.
    /// Answers with each action's result and the IDs it made.
    Actions {
        actions: Vec<crate::app_actions::AppAction>,
        folder: String,
        terminal: Option<String>,
    },
    /// The window's workspaces, panes and tabs, as it last reported them.
    Layout,
}

/// What `ht2 browser` asks of the app's browser tabs. `tab` is a tab's ID or a prefix of
/// one; without it, the tab `ht2` last opened or used, or else the only one open.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum BrowserRequest {
    List,
    /// A new browser tab in the workspace for `folder`. The app chooses `tab`, the new
    /// tab's ID, and makes `address` a web address as `ht2 browse` does.
    Open {
        address: String,
        folder: String,
        #[serde(default)]
        tab: Option<String>,
    },
    Navigate {
        tab: Option<String>,
        address: String,
    },
    /// The page's text and its interactive elements, numbered for click and type.
    Read {
        tab: Option<String>,
    },
    /// `target` is an element's number from the last read, or a CSS selector.
    Click {
        tab: Option<String>,
        target: String,
    },
    /// Replaces the element's text with `text`, then presses Enter if `submit`.
    Type {
        tab: Option<String>,
        target: String,
        text: String,
        submit: bool,
    },
    /// Runs JavaScript in the page and answers with its result.
    Eval {
        tab: Option<String>,
        script: String,
    },
    /// The visible page as a base64 PNG.
    Screenshot {
        tab: Option<String>,
    },
}

/// Carries out browser requests; only the desktop app has browser tabs.
pub type BrowserHandler = Arc<
    dyn Fn(BrowserRequest) -> Pin<Box<dyn Future<Output = Result<Value, String>> + Send>>
        + Send
        + Sync,
>;

/// What the window is asked to do after a request is validated.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "command",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum UiRequest {
    /// Show the thread as a chat tab. `terminal` is the app terminal `ht2` ran in, whose
    /// tab the chat replaces; without it, the chat opens in the workspace for `folder`.
    ShowChat {
        task_id: String,
        folder: String,
        terminal: Option<String>,
        /// Open it without switching workspace or focus.
        #[serde(default)]
        background: bool,
    },
    /// Show `url` in a browser tab, in place of the app terminal `terminal`, else in the
    /// workspace for `folder`. `tab` is the new tab's ID when the app chose it.
    ShowBrowser {
        url: String,
        folder: String,
        terminal: Option<String>,
        #[serde(default)]
        tab: Option<String>,
    },
    /// Load browser tab `tab`'s page, hidden if it is off screen, for `ht2 browser` to
    /// drive. Its workspace stays where it is.
    LoadBrowser { tab: String },
    /// Apply `ht2`'s app actions and answer with `app_actions_done`. Where an action names
    /// nothing, it means the tab of the app terminal `terminal`, else the workspace for
    /// `folder`.
    AppActions {
        batch: crate::app_actions::AppActionBatch,
        folder: String,
        terminal: Option<String>,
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
    browser: Option<BrowserHandler>,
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
        Ok(Self {
            listener,
            token,
            browser: None,
        })
    }

    /// Answers `ht2 browser` requests with `handler`. Without one, they are refused.
    pub fn browser<F>(
        mut self,
        handler: impl Fn(BrowserRequest) -> F + Send + Sync + 'static,
    ) -> Self
    where
        F: Future<Output = Result<Value, String>> + Send + 'static,
    {
        self.browser = Some(Arc::new(move |request| Box::pin(handler(request))));
        self
    }

    /// Answers requests until the app exits. `ui` receives what the window should show.
    pub async fn run(self, service: Arc<Service>, ui: impl Fn(UiRequest) + Send + Sync + 'static) {
        let ui: Arc<dyn Fn(UiRequest) + Send + Sync> = Arc::new(ui);
        let token: Arc<str> = self.token.into();
        let browser = self.browser;
        loop {
            let Ok((stream, _)) = self.listener.accept().await else {
                continue;
            };
            let (service, ui, token, browser) =
                (service.clone(), ui.clone(), token.clone(), browser.clone());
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
                        handle(service, ui, browser, envelope.request).await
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
    ui: Arc<dyn Fn(UiRequest) + Send + Sync>,
    browser: Option<BrowserHandler>,
    request: Request,
) -> Result<Value, String> {
    match request {
        Request::Ping => Ok(json!({ "pid": std::process::id() })),
        Request::Browser(request) => {
            let browser = browser.ok_or("Browser tabs need the heffatron2000 desktop app.")?;
            let request = match request {
                BrowserRequest::Open {
                    address, folder, ..
                } => {
                    let url = page_address(&address, Path::new(&folder))?;
                    let folder = workspace_folder(&folder)?;
                    let tab = id();
                    ui(UiRequest::ShowBrowser {
                        url: url.clone(),
                        folder: folder.clone(),
                        terminal: None,
                        tab: Some(tab.clone()),
                    });
                    BrowserRequest::Open {
                        address: url,
                        folder,
                        tab: Some(tab),
                    }
                }
                BrowserRequest::Navigate { tab, address } => BrowserRequest::Navigate {
                    tab,
                    address: page_address(&address, &paths::home().unwrap_or_default())?,
                },
                other => other,
            };
            browser(request).await
        }
        Request::Resume {
            task_id,
            folder,
            terminal,
        } => {
            let task = service.task(&task_id)?;
            if task.parent_id.is_some() {
                return Err(
                    "Sub-threads are shown inside their parent's chat. Resume the parent instead."
                        .into(),
                );
            }
            if task.archived {
                return Err(format!(
                    "\"{}\" is archived. Restore it with ht2 unarchive first.",
                    task.title
                ));
            }
            ui(UiRequest::ShowChat {
                task_id,
                folder: workspace_folder(&folder)?,
                terminal,
                background: false,
            });
            Ok(summary(&task))
        }
        Request::Browse {
            address,
            folder,
            terminal,
        } => {
            let url = page_address(&address, Path::new(&folder))?;
            ui(UiRequest::ShowBrowser {
                url: url.clone(),
                folder: workspace_folder(&folder)?,
                terminal,
                tab: None,
            });
            Ok(json!({ "url": url }))
        }
        Request::Archive { task_id, archived } => {
            let task = service.set_task_archived(&task_id, archived)?;
            Ok(summary(&task))
        }
        Request::Chat {
            folder,
            prompt,
            model,
            agent,
            branch,
            new_worktree,
            terminal,
            background,
        } => {
            let task = tokio::task::spawn_blocking(move || {
                chat(
                    &service,
                    &folder,
                    &prompt,
                    model,
                    agent,
                    branch,
                    new_worktree,
                )
                .map(|task| (task, folder))
            })
            .await
            .map_err(|e| e.to_string())??;
            let (task, folder) = task;
            ui(UiRequest::ShowChat {
                task_id: task.id.clone(),
                folder: workspace_folder(&folder)?,
                terminal,
                background,
            });
            Ok(summary(&task))
        }
        Request::Actions {
            mut actions,
            folder,
            terminal,
        } => {
            expand_prefixes(&mut actions, service.layout().as_ref());
            let root =
                std::fs::canonicalize(&folder).map_err(|_| format!("{folder} is not a folder."))?;
            let shown = workspace_folder(&folder)?;
            let results = service
                .cli_actions(actions, &root, |batch| {
                    ui(UiRequest::AppActions {
                        batch,
                        folder: shown,
                        terminal,
                    })
                })
                .await?;
            serde_json::to_value(results).map_err(|e| e.to_string())
        }
        Request::Layout => service
            .layout()
            .ok_or_else(|| "The window has not reported its workspaces yet.".into()),
    }
}

/// The folder a workspace for `folder` would open: its Git project, or the folder itself.
/// The page for what was typed: an http or https address as it is, a local file (a
/// file:// URL, or a path, relative ones from `base`) as its file:// address, `localhost`
/// and IP addresses over http, a bare domain over https, nothing as the home page, and
/// anything else as a search. Other schemes, such as javascript:, are refused.
pub fn page_address(typed: &str, base: &Path) -> Result<String, String> {
    let text = typed.trim();
    if text.chars().any(char::is_control) {
        return Err("A web address cannot contain control characters.".into());
    }
    if let Some(file) = paths::local_page(text, base) {
        return file;
    }
    if text.is_empty() {
        return Ok("https://duckduckgo.com/".into());
    }
    let lower = text.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        if text.contains(char::is_whitespace) {
            return Err(format!("{text} is not a web address."));
        }
        return Ok(text.into());
    }
    // Any other scheme, such as ftp:// or file:, and the script ones without slashes.
    let scheme = lower.split(':').next().unwrap_or("");
    if text.contains("://") || ["javascript", "data", "about", "blob"].contains(&scheme) {
        return Err(format!(
            "Browser tabs open http and https pages and local files, not {scheme}: ones."
        ));
    }
    if !text.contains(char::is_whitespace) {
        let host = text.split(['/', '?', '#']).next().unwrap_or("");
        let name = host.split(':').next().unwrap_or("");
        let local = name == "localhost"
            || (!name.is_empty()
                && name
                    .split('.')
                    .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit())));
        if local {
            return Ok(format!("http://{text}"));
        }
        let tld = name.rsplit('.').next().unwrap_or("");
        if name.contains('.') && tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic()) {
            return Ok(format!("https://{text}"));
        }
    }
    let query: String = text
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    Ok(format!("https://duckduckgo.com/?q={query}"))
}

/// Replaces each workspace, pane or tab reference that is the start of exactly one ID in
/// the window's layout with that ID, so `ht2` takes the short IDs it prints.
fn expand_prefixes(actions: &mut [crate::app_actions::AppAction], layout: Option<&Value>) {
    let Some(layout) = layout else { return };
    let list = |value: &Value, key: &str| value[key].as_array().cloned().unwrap_or_default();
    let mut ids: Vec<String> = Vec::new();
    for workspace in list(layout, "workspaces") {
        ids.extend(workspace["id"].as_str().map(String::from));
        for pane in list(&workspace, "panes") {
            ids.extend(pane["id"].as_str().map(String::from));
            for tab in list(&pane, "tabs") {
                ids.extend(tab["id"].as_str().map(String::from));
            }
        }
    }
    for action in actions {
        for reference in action.references_mut() {
            if reference.starts_with('@') || ids.contains(reference) {
                continue;
            }
            let matching: Vec<&String> = ids
                .iter()
                .filter(|id| id.starts_with(&**reference))
                .collect();
            if let [id] = matching.as_slice() {
                *reference = (*id).clone();
            }
        }
    }
}

fn workspace_folder(folder: &str) -> Result<String, String> {
    let folder = Path::new(folder);
    let root = git::project_root(folder)
        .or_else(|_| std::fs::canonicalize(folder).map_err(|e| e.to_string()))?;
    Ok(root.to_string_lossy().into_owned())
}

fn chat(
    service: &Arc<Service>,
    folder: &str,
    prompt: &str,
    model: Option<String>,
    agent: Option<String>,
    branch: Option<String>,
    new_worktree: bool,
) -> Result<Task, String> {
    // The configured model only applies to the configured agent.
    let settings = service.state()?.settings;
    let model = model.or_else(|| {
        agent
            .as_deref()
            .is_none_or(|agent| agent == settings.harness)
            .then_some(settings.model)
            .flatten()
    });
    let first_line: String = prompt
        .trim()
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(64)
        .collect();
    let title = if first_line.trim().is_empty() {
        let name = Path::new(folder)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| folder.to_owned());
        format!("Chat in {name}")
    } else {
        first_line
    };
    let task = service.create_in_folder(
        Path::new(folder),
        &title,
        model,
        agent.as_deref(),
        branch,
        new_worktree,
        None,
    )?;
    if !prompt.trim().is_empty() {
        service.start(&task.id, Action::Code(prompt.trim().into(), Vec::new()))?;
    }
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

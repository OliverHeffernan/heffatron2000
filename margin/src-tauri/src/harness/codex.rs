use super::{display, process, Event, Harness, Input, Session, SessionConfig, TurnEnd};
use crate::model::{Approval, HarnessInfo, ModelOption};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    process::Stdio,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin},
    sync::{mpsc, oneshot, Mutex},
};

type Reply = oneshot::Sender<Result<Value, String>>;

/// The oldest Codex CLI whose app-server protocol this adapter speaks. Newer releases
/// are accepted: the session still fails closed when Codex does not apply the sandbox
/// profile, and requests it does not understand are refused.
const MINIMUM: (u32, u32) = (0, 172);

/// Whether `codex --version` output, such as "codex-cli 0.175.0", is [`MINIMUM`] or newer.
pub fn supported_version(version: &str) -> bool {
    let mut parts = version
        .strip_prefix("codex-cli ")
        .unwrap_or_default()
        .split('.')
        .map(|part| part.parse::<u32>().ok());
    match (parts.next().flatten(), parts.next().flatten()) {
        (Some(major), Some(minor)) => (major, minor) >= MINIMUM,
        _ => false,
    }
}

pub async fn version(path: &str) -> Result<String, String> {
    let output = tokio::time::timeout(
        Duration::from_secs(10),
        process::command(path, "node_modules/@openai/codex/bin/codex.js")?
            .arg("--version")
            .output(),
    )
    .await
    .map_err(|_| "Codex --version timed out".to_string())?
    .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("Codex --version failed. Check the executable path.".into());
    }
    let version = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if !supported_version(&version) {
        return Err(format!("{version} is too old. This build needs Codex CLI {}.{} or newer; update it with npm install -g @openai/codex.", MINIMUM.0, MINIMUM.1));
    }
    Ok(version)
}

pub struct Client {
    stdin: Mutex<ChildStdin>,
    child: Mutex<Child>,
    pending: Arc<Mutex<HashMap<u64, Reply>>>,
    sequence: AtomicU64,
    pub events: Mutex<mpsc::Receiver<Value>>,
    pid: u32,
}

impl Client {
    pub async fn start(path: &str, cwd: &Path) -> Result<Arc<Self>, String> {
        version(path).await?;
        let mut process = process::command(path, "node_modules/@openai/codex/bin/codex.js")?;
        let mut child = process
            .arg("app-server")
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Cannot start codex app-server: {e}"))?;
        let pid = child.id().ok_or("Codex process has no ID")?;
        let stdin = child.stdin.take().ok_or("Codex stdin unavailable")?;
        let stdout = child.stdout.take().ok_or("Codex stdout unavailable")?;
        let stderr = child.stderr.take().ok_or("Codex stderr unavailable")?;
        let pending = Arc::new(Mutex::new(HashMap::<u64, Reply>::new()));
        let (tx, rx) = mpsc::channel(256);
        let replies = pending.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut line = String::new();
                match reader.read_line(&mut line).await {
                    Ok(0) => break,
                    Ok(_) => match serde_json::from_str::<Value>(&line) {
                        Ok(message) => {
                            if message.get("method").is_none() {
                                if let Some(id) = message["id"].as_u64() {
                                    if let Some(reply) = replies.lock().await.remove(&id) {
                                        let result = if message.get("error").is_some() {
                                            Err(format!(
                                                "Codex: {}",
                                                message["error"]["message"]
                                                    .as_str()
                                                    .unwrap_or("request failed")
                                            ))
                                        } else {
                                            Ok(message["result"].clone())
                                        };
                                        let _ = reply.send(result);
                                    }
                                }
                            } else if tx.send(message).await.is_err() {
                                break;
                            }
                        }
                        Err(_) => {
                            let _ = tx.send(json!({"method":"margin/protocolError","params":{"message":"Codex returned malformed JSON. The session was stopped; no request was replayed."}})).await;
                            break;
                        }
                    },
                    Err(_) => break,
                }
            }
            for (_, sender) in replies.lock().await.drain() {
                let _ = sender.send(Err("Codex disconnected. The request may have run; inspect the task before continuing.".into()));
            }
            let _ = tx.send(json!({"method":"margin/disconnected"})).await;
        });
        tokio::spawn(async move {
            // Drain stderr to avoid pipe deadlock; credentials/config output is not persisted.
            let mut reader = stderr;
            let mut bytes = [0; 4096];
            while matches!(reader.read(&mut bytes).await, Ok(n) if n > 0) {}
        });
        let client = Arc::new(Self {
            stdin: Mutex::new(stdin),
            child: Mutex::new(child),
            pending,
            sequence: AtomicU64::new(1),
            events: Mutex::new(rx),
            pid,
        });
        if let Err(error) = client
            .request(
                "initialize",
                json!({"clientInfo":{"name":"heffatron2000_local","title":"heffatron2000","version":"0.1.0"}}),
            )
            .await
        {
            client.close().await;
            return Err(error);
        }
        if let Err(error) = client
            .send(json!({"method":"initialized","params":{}}))
            .await
        {
            client.close().await;
            return Err(error);
        }
        Ok(client)
    }
    pub async fn send(&self, value: Value) -> Result<(), String> {
        let mut bytes = serde_json::to_vec(&value).map_err(|e| e.to_string())?;
        bytes.push(b'\n');
        let mut stdin = self.stdin.lock().await;
        stdin.write_all(&bytes).await.map_err(|e| {
            format!("Codex connection failed: {e}. The request may have run; it was not replayed.")
        })?;
        stdin.flush().await.map_err(|e| e.to_string())
    }
    pub async fn request(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.sequence.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);
        if let Err(error) = self
            .send(json!({"id":id,"method":method,"params":params}))
            .await
        {
            self.pending.lock().await.remove(&id);
            return Err(error);
        }
        // Starting or resuming a thread waits for its MCP servers, each up to its own
        // startup_timeout_sec, and a required one that fails ends in an error that says
        // which. Giving up sooner hid that error behind a timeout.
        let limit = match method {
            "thread/start" | "thread/resume" => Duration::from_secs(600),
            _ => Duration::from_secs(60),
        };
        match tokio::time::timeout(limit, rx).await {
            Ok(Ok(result)) => result,
            _ => {
                self.pending.lock().await.remove(&id);
                Err(format!("Codex {method} did not acknowledge the request. Its outcome is unknown; do not repeat it without inspecting the task."))
            }
        }
    }
    pub async fn close(&self) {
        process::kill_tree(self.pid).await;
        let mut child = self.child.lock().await;
        let _ = child.kill().await;
        let _ = child.wait().await;
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // Only while it runs: once closed and reaped, its ID may belong to another process.
        if matches!(self.child.get_mut().try_wait(), Ok(None)) {
            process::signal_tree(self.pid);
        }
    }
}

/// Codex CLI through its JSON-RPC `app-server`.
pub struct Codex;

const NOT_SIGNED_IN: &str = "Codex is not signed in. Run codex login in your terminal, then retry from the app. heffatron2000 uses your existing local Codex login.";

fn signed_in(account: &Value) -> bool {
    !account["account"].is_null() || !account["requiresOpenaiAuth"].as_bool().unwrap_or(true)
}

#[async_trait]
impl Harness for Codex {
    fn info(&self) -> HarnessInfo {
        HarnessInfo {
            id: "codex".into(),
            name: "Codex".into(),
            default_executable: "codex".into(),
            setup_hint: "Install Codex CLI 0.172 or newer (npm install -g @openai/codex), then run codex login in a terminal.".into(),
            icon: include_str!("../../icons/agents/codex.svg").into(),
        }
    }
    async fn version(&self, executable: &str) -> Result<String, String> {
        version(executable).await
    }
    async fn account(
        &self,
        executable: &str,
        cwd: &Path,
    ) -> Result<(bool, Option<String>), String> {
        let client = Client::start(executable, cwd).await?;
        let account = client
            .request("account/read", json!({"refreshToken":false}))
            .await;
        client.close().await;
        let account = account?;
        Ok((
            signed_in(&account),
            account["account"]["type"].as_str().map(String::from),
        ))
    }
    async fn models(&self, executable: &str, cwd: &Path) -> Result<Vec<ModelOption>, String> {
        let client = Client::start(executable, cwd).await?;
        let result = list_models(&client).await;
        client.close().await;
        result
    }
    async fn start(
        &self,
        executable: &str,
        cwd: &Path,
        config: SessionConfig<'_>,
    ) -> Result<Arc<dyn Session>, String> {
        let client = Client::start(executable, cwd).await?;
        match CodexSession::open(client.clone(), cwd, config).await {
            Ok(session) => Ok(Arc::new(session)),
            Err(error) => {
                client.close().await;
                Err(error)
            }
        }
    }
}

async fn list_models(client: &Client) -> Result<Vec<ModelOption>, String> {
    let mut models = Vec::new();
    let mut cursor: Option<String> = None;
    let mut cursors = HashSet::new();
    loop {
        // Codex 0.172.0 generated ModelListParams/ModelListResponse:
        // request cursor/includeHidden; response data/nextCursor.
        let response = client
            .request("model/list", json!({"cursor":cursor,"includeHidden":false}))
            .await?;
        let page: ModelPage = serde_json::from_value(response)
            .map_err(|e| format!("Invalid Codex model/list response: {e}"))?;
        for model in page.data.into_iter().filter(|model| !model.hidden) {
            if model.model.trim().is_empty() {
                return Err("Codex returned an empty selectable model slug.".into());
            }
            models.push(ModelOption {
                id: model.model,
                name: model.display_name,
                description: model.description,
                is_default: model.is_default,
                efforts: model
                    .supported_reasoning_efforts
                    .into_iter()
                    .map(|option| option.reasoning_effort)
                    .collect(),
                default_effort: model.default_reasoning_effort,
            });
        }
        match page.next_cursor {
            None => return Ok(models),
            Some(next) => {
                if !cursors.insert(next.clone()) {
                    return Err("Codex model/list repeated a pagination cursor.".into());
                }
                cursor = Some(next);
            }
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelPage {
    data: Vec<CatalogModel>,
    next_cursor: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct CatalogModel {
    model: String,
    display_name: String,
    description: String,
    hidden: bool,
    is_default: bool,
    #[serde(default)]
    supported_reasoning_efforts: Vec<EffortOption>,
    #[serde(default)]
    default_reasoning_effort: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct EffortOption {
    reasoning_effort: String,
}

/// The permission profile every thread runs under. Codex's sandbox enforces it for
/// every command, so only a command the user approves to run outside the sandbox escapes it.
const PROFILE: &str = "heffatron2000";
/// Env files the sandbox keeps unreadable and unwritable anywhere under a root.
const ENV_FILES: [&str; 3] = ["**/.env", "**/.env.*", "**/*.env"];
/// Package registries commands may download from without asking, through Codex's
/// network proxy. Every other host is refused, including Git remotes, so pushing
/// and other network access still ask.
const REGISTRIES: [&str; 14] = [
    "registry.npmjs.org",
    "registry.yarnpkg.com",
    "pypi.org",
    "files.pythonhosted.org",
    "crates.io",
    "index.crates.io",
    "static.crates.io",
    "proxy.golang.org",
    "sum.golang.org",
    "rubygems.org",
    "repo.maven.apache.org",
    "codeload.github.com",
    "objects.githubusercontent.com",
    "raw.githubusercontent.com",
];

/// Codex config that selects [`PROFILE`]: the `:workspace` profile plus the extra
/// writable folders and the checkout's Git folder, downloads from package registries,
/// and no access to env files in the checkout or the other folders the session protects.
fn permissions(config: &SessionConfig) -> Value {
    let deny: serde_json::Map<String, Value> = ENV_FILES
        .iter()
        .map(|glob| (glob.to_string(), json!("deny")))
        .collect();
    let mut filesystem = serde_json::Map::new();
    // Linux and Windows list matching files when each command starts; macOS matches patterns.
    filesystem.insert("glob_scan_max_depth".into(), json!(8));
    filesystem.insert(":workspace_roots".into(), Value::Object(deny.clone()));
    for dir in config.writable {
        filesystem.insert(dir.to_string_lossy().into(), json!("write"));
    }
    for dir in config.protected {
        filesystem.insert(dir.to_string_lossy().into(), Value::Object(deny.clone()));
    }
    // Commits and branches without asking. `:workspace` keeps .git read-only so that
    // nothing can plant a hook or config that later runs outside the sandbox; those stay so.
    for git in config.git {
        // Codex protects a worktree's own Git folder by name, so it needs its own rule.
        filesystem.insert(git.to_string_lossy().into(), json!("write"));
        for name in ["hooks", "config"] {
            // A rule needs an existing path: the Linux sandbox refuses missing ones.
            let path = git.join(name);
            if path.exists() {
                filesystem.insert(path.to_string_lossy().into(), json!("read"));
            }
        }
    }
    let domains: serde_json::Map<String, Value> = REGISTRIES
        .iter()
        .map(|host| (host.to_string(), json!("allow")))
        .collect();
    json!({
        "default_permissions": PROFILE,
        "features": {"network_proxy": true},
        "permissions": {PROFILE: {
            "extends": ":workspace",
            "filesystem": filesystem,
            "network": {"enabled": true, "domains": domains},
        }},
    })
}

struct CodexSession {
    client: Arc<Client>,
    thread: String,
    cwd: String,
    model: Option<String>,
    effort: Option<String>,
    turn: Mutex<Option<String>>,
    final_text: Mutex<String>,
    /// Approval IDs shown to the user, mapped to their JSON-RPC request IDs and whether each
    /// is an MCP tool call approval, which is answered in the elicitation shape.
    pending: Mutex<HashMap<String, (Value, bool)>>,
}

impl CodexSession {
    async fn open(
        client: Arc<Client>,
        cwd: &Path,
        config: SessionConfig<'_>,
    ) -> Result<Self, String> {
        let account = client
            .request("account/read", json!({"refreshToken":false}))
            .await?;
        if !signed_in(&account) {
            return Err(NOT_SIGNED_IN.into());
        }
        let cwd = cwd.to_string_lossy().to_string();
        // No "sandbox" here: Codex ignores a permission profile when one is set.
        let mut params = json!({"cwd":cwd,"approvalPolicy":"on-request","model":config.model,"config":permissions(&config)});
        let (thread, response) = if let Some(thread) = config.resume {
            params["threadId"] = thread.into();
            let response = client.request("thread/resume", params).await?;
            (thread.to_string(), response)
        } else {
            let response = client.request("thread/start", params).await?;
            let thread = response["thread"]["id"]
                .as_str()
                .ok_or("Codex did not return a thread ID")?
                .to_string();
            (thread, response)
        };
        // Fail closed: without the profile, env files would be readable.
        if response["activePermissionProfile"]["id"] != PROFILE {
            return Err("Codex did not apply heffatron2000's sandbox profile, which keeps .env files unreadable, so the turn was not started. Check that no managed Codex requirements restrict permission profiles.".into());
        }
        Ok(Self {
            client,
            thread,
            cwd,
            model: config.model.map(String::from),
            effort: config.effort.map(String::from),
            turn: Mutex::new(None),
            final_text: Mutex::new(String::new()),
            pending: Mutex::new(HashMap::new()),
        })
    }
}

#[async_trait]
impl Session for CodexSession {
    fn thread_id(&self) -> String {
        self.thread.clone()
    }
    async fn send(&self, input: &[Input]) -> Result<(), String> {
        let input = input_json(input);
        let params = json!({
            "threadId": self.thread,
            "input": input,
            "model": self.model,
            "effort": self.effort,
            "approvalPolicy": "on-request",
        });
        self.final_text.lock().await.clear();
        let response = self.client.request("turn/start", params).await?;
        let turn = response["turn"]["id"]
            .as_str()
            .ok_or("Codex did not return a turn ID")?;
        *self.turn.lock().await = Some(turn.into());
        Ok(())
    }
    async fn steer(&self, input: &[Input]) -> Result<(), String> {
        let turn = self.turn.lock().await.clone();
        let turn = turn.ok_or("No turn is running to steer. Send the message instead.")?;
        let params =
            json!({"threadId":self.thread,"input":input_json(input),"expectedTurnId":turn});
        self.client.request("turn/steer", params).await.map(|_| ())
    }
    async fn next_event(&self) -> Event {
        let mut events = self.client.events.lock().await;
        while let Some(event) = events.recv().await {
            let Some(turn) = self.turn.lock().await.clone() else {
                continue;
            };
            if let Some(event) = self.translate(&event, &turn).await {
                return event;
            }
        }
        Event::TurnEnded(TurnEnd::Disconnected)
    }
    async fn interrupt(&self) -> Result<(), String> {
        let turn = self.turn.lock().await.clone();
        if let Some(turn) = turn {
            self.client
                .request(
                    "turn/interrupt",
                    json!({"threadId":self.thread,"turnId":turn}),
                )
                .await?;
        }
        Ok(())
    }
    async fn respond(&self, approval_id: &str, accept: bool) -> Result<(), String> {
        let request = self
            .pending
            .lock()
            .await
            .remove(approval_id)
            .ok_or("This approval has already been resolved")?;
        let decision = if accept { "accept" } else { "decline" };
        let (request, tool_call) = request;
        let result = if tool_call {
            json!({"action":decision,"content":null,"_meta":null})
        } else {
            json!({"decision":decision})
        };
        self.client
            .send(json!({"id":request,"result":result}))
            .await
    }
    async fn close(&self) {
        self.client.close().await;
    }
}

impl CodexSession {
    /// Maps one app-server message to an event, or None when it is not part of this turn.
    async fn translate(&self, event: &Value, turn: &str) -> Option<Event> {
        let method = event["method"].as_str().unwrap_or_default();
        let p = &event["params"];
        if method == "margin/disconnected" || method == "margin/protocolError" {
            return Some(Event::TurnEnded(TurnEnd::Disconnected));
        }
        // Requests are answered whatever thread or turn they come from: Codex waits for
        // every answer. This app-server belongs to this session alone, so its other threads
        // are sub-agents Codex spawned for it, whose approvals would otherwise hang the turn.
        if let Some(request_id) = event.get("id") {
            if [
                "item/commandExecution/requestApproval",
                "item/fileChange/requestApproval",
            ]
            .contains(&method)
            {
                let key = request_id.to_string();
                self.pending
                    .lock()
                    .await
                    .insert(key.clone(), (request_id.clone(), false));
                return Some(Event::ApprovalRequested(Approval {
                    id: key,
                    method: method.into(),
                    command: display(&p["command"]),
                    cwd: p["cwd"].as_str().unwrap_or(&self.cwd).into(),
                    reason: p["reason"]
                        .as_str()
                        .unwrap_or("Codex requests your permission")
                        .into(),
                    details: serde_json::to_string_pretty(p).unwrap_or_default(),
                }));
            }
            // Codex asks before calling an MCP tool, such as one that updates a pull request,
            // through an elicitation with no fields to fill in: a yes or no like the others.
            let meta = &p["_meta"];
            if method == "mcpServer/elicitation/request"
                && p["mode"] == "form"
                && meta["codex_approval_kind"] == "mcp_tool_call"
                && p["requestedSchema"]["properties"]
                    .as_object()
                    .is_some_and(|fields| fields.is_empty())
            {
                let key = request_id.to_string();
                self.pending
                    .lock()
                    .await
                    .insert(key.clone(), (request_id.clone(), true));
                let server = p["serverName"].as_str().unwrap_or("MCP");
                let tool = meta["tool_name"].as_str().unwrap_or("tool");
                let arguments = &meta["tool_params"];
                return Some(Event::ApprovalRequested(Approval {
                    id: key,
                    method: method.into(),
                    command: if arguments.is_null() {
                        format!("{server}: {tool}")
                    } else {
                        format!("{server}: {tool} {}", display(arguments))
                    },
                    cwd: self.cwd.clone(),
                    reason: p["message"]
                        .as_str()
                        .unwrap_or("Codex requests permission to call an MCP tool")
                        .into(),
                    details: serde_json::to_string_pretty(p).unwrap_or_default(),
                }));
            }
            // Unknown capabilities are refused, never treated as generic approvals.
            let refused = self.client.send(json!({"id":request_id,"error":{"code":-32601,"message":"heffatron2000 does not support this request in this context"}})).await;
            return Some(match refused {
                Ok(()) => Event::Unsupported(method.into()),
                Err(_) => Event::TurnEnded(TurnEnd::Disconnected),
            });
        }
        if method == "serverRequest/resolved" {
            let key = p["requestId"].to_string();
            self.pending.lock().await.remove(&key);
            return Some(Event::ApprovalResolved(key));
        }
        if p["threadId"].as_str().is_some_and(|t| t != self.thread)
            || p["turnId"].as_str().is_some_and(|t| t != turn)
        {
            return None;
        }
        let item_id =
            |id: &Value| format!("{}:{turn}:{}", self.thread, id.as_str().unwrap_or("item"));
        match method {
            "item/agentMessage/delta" => Some(Event::AssistantDelta {
                item: item_id(&p["itemId"]),
                text: p["delta"].as_str().unwrap_or_default().into(),
            }),
            "item/commandExecution/outputDelta" => Some(Event::CommandOutput {
                item: item_id(&p["itemId"]),
                text: p["delta"].as_str().unwrap_or_default().into(),
            }),
            "item/started" | "item/completed" => {
                let item = &p["item"];
                let completed = method == "item/completed";
                let id = item_id(&item["id"]);
                match item["type"].as_str().unwrap_or_default() {
                    "agentMessage" if completed => {
                        let text = item["text"].as_str().unwrap_or_default().to_string();
                        if item["phase"].as_str() != Some("commentary") {
                            *self.final_text.lock().await = text.clone();
                        }
                        Some(Event::AssistantMessage { item: id, text })
                    }
                    "commandExecution" => {
                        let command = display(&item["command"]);
                        let cwd = item["cwd"].as_str().map(String::from);
                        Some(if completed {
                            Event::CommandCompleted {
                                item: id,
                                command,
                                cwd,
                                exit_code: item["exitCode"].as_i64().map(|n| n as i32),
                                output: item["aggregatedOutput"].as_str().map(String::from),
                            }
                        } else {
                            Event::CommandStarted {
                                item: id,
                                command,
                                cwd,
                            }
                        })
                    }
                    "fileChange" => Some(Event::FileChange {
                        summary: completed.then(|| display(&item["changes"])),
                    }),
                    _ => None,
                }
            }
            "error" if !p["willRetry"].as_bool().unwrap_or(false) => {
                Some(Event::TurnEnded(TurnEnd::Failed(format!(
                    "Codex: {}",
                    p["error"]["message"].as_str().unwrap_or("turn failed")
                ))))
            }
            "turn/completed" if p["turn"]["id"].as_str() == Some(turn) => {
                *self.turn.lock().await = None;
                Some(Event::TurnEnded(match p["turn"]["status"].as_str() {
                    Some("completed") => TurnEnd::Completed(self.final_text.lock().await.clone()),
                    Some("interrupted") => TurnEnd::Interrupted,
                    _ => TurnEnd::Failed(format!(
                        "Codex turn failed: {}",
                        p["turn"]["error"]["message"]
                            .as_str()
                            .unwrap_or("unknown error")
                    )),
                }))
            }
            _ => None,
        }
    }
}

fn input_json(input: &[Input]) -> Vec<Value> {
    input
        .iter()
        .map(|part| match part {
            Input::Text(text) => json!({"type":"text","text":text}),
            Input::Image { path, .. } => json!({"type":"localImage","path":path}),
        })
        .collect()
}

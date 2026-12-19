//! opencode through `opencode acp`, the Agent Client Protocol as JSON-RPC over stdio
//! (developed against opencode 1.19.6; 1.14 speaks the same). opencode applies its own
//! permission rules, and the ones that ask reach the app as approval requests. A
//! prompt sent while a turn runs joins that turn, and opencode answers every prompt
//! of a turn when it ends.
use super::{display, process, Event, Harness, Input, Session, SessionConfig, TurnEnd};
use crate::model::{Approval, HarnessInfo, ModelOption};
use async_trait::async_trait;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    path::Path,
    process::Stdio,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, Command},
    sync::{mpsc, oneshot, Mutex},
};

pub struct Opencode;

/// What the official npm `opencode.cmd` shim launches on Windows.
const NPM_ENTRY: &str = "node_modules/opencode-ai/bin/opencode.exe";
/// Reasoning variants in increasing order; opencode lists a model's variants unordered.
const EFFORTS: [&str; 7] = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];

async fn output(executable: &str, args: &[&str]) -> Result<String, String> {
    let output = tokio::time::timeout(
        Duration::from_secs(60),
        process::command(executable, NPM_ENTRY)?.args(args).output(),
    )
    .await
    .map_err(|_| format!("opencode {} timed out", args.join(" ")))?
    .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "opencode {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[async_trait]
impl Harness for Opencode {
    fn info(&self) -> HarnessInfo {
        HarnessInfo {
            id: "opencode".into(),
            name: "opencode".into(),
            default_executable: "opencode".into(),
            setup_hint: "Install opencode (npm install -g opencode-ai), then run opencode auth login in a terminal to connect a provider; its free models need no login.".into(),
            icon: include_str!("../../icons/agents/opencode.svg").into(),
        }
    }
    async fn version(&self, executable: &str) -> Result<String, String> {
        // Such as "1.19.6".
        let text = output(executable, &["--version"]).await?;
        text.split_whitespace()
            .next()
            .filter(|v| v.starts_with(|c: char| c.is_ascii_digit()))
            .map(String::from)
            .ok_or_else(|| "opencode --version failed. Check the executable path.".into())
    }
    async fn account(
        &self,
        executable: &str,
        _cwd: &Path,
    ) -> Result<(bool, Option<String>), String> {
        // opencode's own free models need no credentials, so it is always ready. Stored
        // credentials are listed as "●  GitHub Copilot \x1b[90moauth".
        let text = output(executable, &["auth", "list"]).await?;
        let providers: Vec<&str> = text
            .lines()
            .filter_map(|line| line.trim().strip_prefix('●'))
            .map(|rest| rest.split('\x1b').next().unwrap_or_default().trim())
            .filter(|name| !name.is_empty())
            .collect();
        Ok((true, (!providers.is_empty()).then(|| providers.join(", "))))
    }
    async fn models(&self, executable: &str, _cwd: &Path) -> Result<Vec<ModelOption>, String> {
        // Each model is its "provider/model" ID on one line, then its JSON.
        let text = output(executable, &["models", "--verbose"]).await?;
        let mut models = Vec::new();
        let mut object: Option<String> = None;
        for line in text.lines() {
            if line == "{" {
                object = Some(String::new());
            }
            let Some(json) = object.as_mut() else {
                continue;
            };
            json.push_str(line);
            json.push('\n');
            if line != "}" {
                continue;
            }
            let model: Value = serde_json::from_str(json)
                .map_err(|e| format!("Invalid opencode models output: {e}"))?;
            object = None;
            let (Some(provider), Some(id)) = (model["providerID"].as_str(), model["id"].as_str())
            else {
                continue;
            };
            let mut efforts: Vec<String> = model["variants"]
                .as_object()
                .into_iter()
                .flat_map(|variants| variants.keys().cloned())
                .collect();
            efforts.sort_by_key(|e| {
                let rank = EFFORTS.iter().position(|k| k == e);
                (rank.unwrap_or(EFFORTS.len()), e.clone())
            });
            models.push(ModelOption {
                id: format!("{provider}/{id}"),
                name: model["name"].as_str().unwrap_or(id).into(),
                description: provider.into(),
                is_default: false,
                efforts,
                default_effort: None,
            });
        }
        if models.is_empty() {
            return Err(
                "opencode did not report any models. Run opencode models in a terminal to see why."
                    .into(),
            );
        }
        Ok(models)
    }
    async fn start(
        &self,
        executable: &str,
        cwd: &Path,
        config: SessionConfig<'_>,
    ) -> Result<Arc<dyn Session>, String> {
        let mut command = process::command(executable, NPM_ENTRY)?;
        command.arg("acp").arg("--cwd").arg(cwd).current_dir(cwd);
        // opencode asks before tools touch folders outside the checkout; the app's config,
        // attachment and Git folders are part of the work, as for the other agents.
        if std::env::var_os("OPENCODE_CONFIG_CONTENT").is_none() {
            let folders: serde_json::Map<String, Value> = config
                .writable
                .iter()
                .chain(config.git)
                .map(|dir| (format!("{}/**", dir.display()), json!("allow")))
                .collect();
            command.env(
                "OPENCODE_CONFIG_CONTENT",
                json!({"permission": {"external_directory": folders}}).to_string(),
            );
        }
        let process = Process::spawn(command)?;
        match open(&process, cwd, &config).await {
            Ok(session) => Ok(Arc::new(OpencodeSession {
                process,
                session,
                model: config.model.map(String::from),
                cwd: cwd.to_string_lossy().into(),
                pending: Mutex::new(HashMap::new()),
                turn: Mutex::new(Turn::default()),
            })),
            Err(error) => {
                process.close().await;
                Err(error)
            }
        }
    }
}

/// Starts or resumes the session with the thread's model and reasoning level, returning
/// its ID.
async fn open(process: &Process, cwd: &Path, config: &SessionConfig<'_>) -> Result<String, String> {
    process
        .request(
            "initialize",
            json!({"protocolVersion":1,"clientCapabilities":{"fs":{"readTextFile":false,"writeTextFile":false},"terminal":false}}),
        )
        .await?;
    let params = |session: Option<&str>| {
        let mut params = json!({"cwd": cwd.to_string_lossy(), "mcpServers": []});
        if let Some(session) = session {
            params["sessionId"] = session.into();
        }
        params
    };
    let (session, opened) = match config.resume {
        // Resuming, unlike loading, does not replay the thread's history.
        Some(session) => (
            session.to_string(),
            process
                .request("session/resume", params(Some(session)))
                .await?,
        ),
        None => {
            let opened = process.request("session/new", params(None)).await?;
            let session = opened["sessionId"]
                .as_str()
                .ok_or("opencode did not return a session ID")?;
            (session.to_string(), opened)
        }
    };
    // A model's reasoning level is its variant, which opencode selects as a suffix.
    let model = config.model.map(String::from).or_else(|| {
        config.effort?;
        opened["configOptions"]
            .as_array()?
            .iter()
            .find(|option| option["id"] == "model")?["currentValue"]
            .as_str()
            .map(String::from)
    });
    if let Some(model) = model {
        let id = match config.effort {
            Some(effort) => format!("{model}/{effort}"),
            None => model,
        };
        process
            .request(
                "session/set_model",
                json!({"sessionId": session, "modelId": id}),
            )
            .await
            .map_err(|e| format!("{e} Choose another model for this thread."))?;
    }
    Ok(session)
}

type Reply = oneshot::Sender<Result<Value, String>>;

struct Process {
    stdin: Mutex<ChildStdin>,
    child: Mutex<Child>,
    pid: u32,
    /// Replies to the app's setup requests, by ID. Prompt replies arrive as events.
    pending: Arc<Mutex<HashMap<u64, Reply>>>,
    events: Mutex<mpsc::Receiver<Value>>,
    sequence: AtomicU64,
}

impl Process {
    fn spawn(mut command: Command) -> Result<Self, String> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Cannot start opencode: {e}"))?;
        let pid = child.id().ok_or("opencode process has no ID")?;
        let stdin = child.stdin.take().ok_or("opencode stdin unavailable")?;
        let stdout = child.stdout.take().ok_or("opencode stdout unavailable")?;
        let errors =
            process::StderrTail::new(child.stderr.take().ok_or("opencode stderr unavailable")?);
        let pending = Arc::new(Mutex::new(HashMap::<u64, Reply>::new()));
        let replies = pending.clone();
        let (tx, rx) = mpsc::channel(256);
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                // Skip anything that is not a protocol message, such as a stray warning.
                let Ok(message) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                let reply = match message["id"].as_u64() {
                    Some(id) if message.get("method").is_none() => replies.lock().await.remove(&id),
                    _ => None,
                };
                if let Some(reply) = reply {
                    let _ = reply.send(match message.get("error") {
                        Some(error) => Err(format!(
                            "opencode: {}",
                            error["message"].as_str().unwrap_or("request failed")
                        )),
                        None => Ok(message["result"].clone()),
                    });
                } else if tx.send(message).await.is_err() {
                    break;
                }
            }
            let reason = errors.exit_reason("opencode").await;
            for (_, reply) in replies.lock().await.drain() {
                let _ = reply.send(Err(reason.clone()));
            }
            let _ = tx
                .send(json!({"method":"margin/disconnected","params":{"message":reason}}))
                .await;
        });
        Ok(Self {
            stdin: Mutex::new(stdin),
            child: Mutex::new(child),
            pid,
            pending,
            events: Mutex::new(rx),
            sequence: AtomicU64::new(1),
        })
    }
    async fn write(&self, value: Value) -> Result<(), String> {
        let mut bytes = serde_json::to_vec(&value).map_err(|e| e.to_string())?;
        bytes.push(b'\n');
        let mut stdin = self.stdin.lock().await;
        stdin.write_all(&bytes).await.map_err(|e| {
            format!(
                "opencode connection failed: {e}. The request may have run; it was not replayed."
            )
        })?;
        stdin.flush().await.map_err(|e| e.to_string())
    }
    /// Sends a request whose reply arrives as an event, returning its ID.
    async fn send(&self, method: &str, params: Value) -> Result<u64, String> {
        let id = self.sequence.fetch_add(1, Ordering::Relaxed);
        self.write(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .await?;
        Ok(id)
    }
    async fn request(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.sequence.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);
        if let Err(error) = self
            .write(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .await
        {
            self.pending.lock().await.remove(&id);
            return Err(error);
        }
        match tokio::time::timeout(Duration::from_secs(60), rx).await {
            Ok(Ok(result)) => result,
            _ => {
                self.pending.lock().await.remove(&id);
                Err(format!("opencode did not answer {method}."))
            }
        }
    }
    async fn reply(&self, id: &Value, result: Value) -> Result<(), String> {
        self.write(json!({"jsonrpc":"2.0","id":id,"result":result}))
            .await
    }
    async fn close(&self) {
        process::kill_tree(self.pid).await;
        let mut child = self.child.lock().await;
        let _ = child.kill().await;
        let _ = child.wait().await;
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // Only while it runs: once closed and reaped, its ID may belong to another process.
        if matches!(self.child.get_mut().try_wait(), Ok(None)) {
            process::signal_tree(self.pid);
        }
    }
}

/// A tool call, as far as opencode has described it.
#[derive(Default)]
struct Tool {
    /// The tool's name, which opencode gives only when the call starts; later updates
    /// title the call by what it does.
    name: String,
    kind: String,
    input: Value,
    shown: bool,
    /// How much of a command's output has been shown; opencode resends all of it.
    output: usize,
}

#[derive(Default)]
struct Turn {
    active: bool,
    interrupted: bool,
    /// Prompts of this turn opencode has not answered yet.
    prompts: usize,
    /// Whether opencode reported any work, which tells a turn it could not run, such as
    /// one whose model the provider refused, from one that finished.
    worked: bool,
    /// The assistant message streaming now, by ID, and its text so far.
    message: Option<(String, String)>,
    /// The text of the latest assistant message, the turn's final answer.
    last: String,
    failure: Option<String>,
    tools: HashMap<String, Tool>,
    queue: VecDeque<Event>,
}

impl Turn {
    /// Completes the streaming message, replacing its deltas with its whole text.
    fn finish_message(&mut self) {
        if let Some((item, text)) = self.message.take() {
            self.last = text.clone();
            self.queue.push_back(Event::AssistantMessage { item, text });
        }
    }
}

struct OpencodeSession {
    process: Process,
    session: String,
    model: Option<String>,
    cwd: String,
    /// Permission requests shown to the user, by approval ID: the request's JSON-RPC ID
    /// and the options opencode offered.
    pending: Mutex<HashMap<String, (Value, Value)>>,
    turn: Mutex<Turn>,
}

fn prompt(input: &[Input]) -> Result<Vec<Value>, String> {
    input
        .iter()
        .map(|part| match part {
            Input::Text(text) => Ok(json!({"type":"text","text":text})),
            Input::Image { path, mime_type } => {
                let bytes = std::fs::read(path)
                    .map_err(|e| format!("Could not read attachment {}: {e}", path.display()))?;
                Ok(json!({"type":"image","mimeType":mime_type,"data":BASE64.encode(bytes)}))
            }
        })
        .collect()
}

#[async_trait]
impl Session for OpencodeSession {
    fn thread_id(&self) -> String {
        self.session.clone()
    }
    async fn send(&self, input: &[Input]) -> Result<(), String> {
        let prompt = prompt(input)?;
        *self.turn.lock().await = Turn {
            active: true,
            prompts: 1,
            ..Turn::default()
        };
        self.process
            .send(
                "session/prompt",
                json!({"sessionId": self.session, "prompt": prompt}),
            )
            .await
            .map(|_| ())
    }
    async fn steer(&self, input: &[Input]) -> Result<(), String> {
        let prompt = prompt(input)?;
        {
            let mut turn = self.turn.lock().await;
            if !turn.active {
                return Err("The turn has already finished. Send the message instead.".into());
            }
            turn.prompts += 1;
        }
        self.process
            .send(
                "session/prompt",
                json!({"sessionId": self.session, "prompt": prompt}),
            )
            .await
            .map(|_| ())
    }
    async fn next_event(&self) -> Event {
        loop {
            if let Some(event) = self.turn.lock().await.queue.pop_front() {
                return event;
            }
            let frame = self.process.events.lock().await.recv().await;
            let Some(frame) = frame else {
                return Event::TurnEnded(TurnEnd::Disconnected("opencode exited.".into()));
            };
            self.translate(frame).await;
        }
    }
    async fn interrupt(&self) -> Result<(), String> {
        {
            let mut turn = self.turn.lock().await;
            if !turn.active {
                return Ok(());
            }
            turn.interrupted = true;
            // Cancelling a turn answers the permission requests it is waiting on.
            for (approval, (id, _)) in self.pending.lock().await.drain() {
                self.process
                    .reply(&id, json!({"outcome":{"outcome":"cancelled"}}))
                    .await?;
                turn.queue.push_back(Event::ApprovalResolved(approval));
            }
        }
        self.process
            .write(json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":self.session}}))
            .await
    }
    async fn respond(&self, approval_id: &str, accept: bool) -> Result<(), String> {
        let (id, options) = self
            .pending
            .lock()
            .await
            .remove(approval_id)
            .ok_or("This approval has already been resolved")?;
        // Once, not always: a later request should ask again.
        let (exact, family) = if accept {
            ("allow_once", "allow")
        } else {
            ("reject_once", "reject")
        };
        let options = options.as_array().cloned().unwrap_or_default();
        let option = options
            .iter()
            .find(|o| o["kind"] == exact)
            .or_else(|| {
                options
                    .iter()
                    .find(|o| o["kind"].as_str().is_some_and(|k| k.starts_with(family)))
            })
            .and_then(|o| o["optionId"].as_str());
        let outcome = match option {
            Some(option) => json!({"outcome":"selected","optionId":option}),
            None => json!({"outcome":"cancelled"}),
        };
        self.process.reply(&id, json!({ "outcome": outcome })).await
    }
    async fn close(&self) {
        self.process.close().await;
    }
}

impl OpencodeSession {
    /// Queues the events one JSON-RPC message describes.
    async fn translate(&self, frame: Value) {
        let mut turn = self.turn.lock().await;
        let params = &frame["params"];
        match frame["method"].as_str() {
            Some("margin/disconnected") if turn.active => {
                let end = if turn.interrupted {
                    TurnEnd::Interrupted
                } else {
                    TurnEnd::Disconnected(
                        params["message"]
                            .as_str()
                            .unwrap_or("opencode exited.")
                            .into(),
                    )
                };
                turn.finish_message();
                turn.active = false;
                turn.queue.push_back(Event::TurnEnded(end));
            }
            // Updates of other sessions, such as a subagent's, are not part of the thread.
            Some("session/update") if turn.active && params["sessionId"] == self.session => {
                self.update(&mut turn, &params["update"]);
            }
            Some("session/request_permission") if turn.active => {
                turn.finish_message();
                turn.worked = true;
                let call = &params["toolCall"];
                let id = call["toolCallId"].as_str().unwrap_or_default();
                let tool = turn
                    .tools
                    .get(id)
                    .map(|tool| tool.name.clone())
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| display(&call["kind"]));
                let input = &call["rawInput"];
                let approval = Approval {
                    id: frame["id"].to_string(),
                    method: tool.clone(),
                    command: ["command", "filepath", "filePath", "path", "url", "pattern"]
                        .iter()
                        .find_map(|key| input[key].as_str())
                        .or(call["title"].as_str())
                        .map(String::from)
                        .unwrap_or_else(|| display(input)),
                    cwd: self.cwd.clone(),
                    reason: format!("opencode requests permission to use {tool}"),
                    details: serde_json::to_string_pretty(input).unwrap_or_default(),
                };
                self.pending.lock().await.insert(
                    approval.id.clone(),
                    (frame["id"].clone(), params["options"].clone()),
                );
                turn.queue.push_back(Event::ApprovalRequested(approval));
            }
            Some(method) if !frame["id"].is_null() => {
                // Unknown capabilities are refused, never treated as generic approvals.
                let refused = self
                    .process
                    .write(json!({"jsonrpc":"2.0","id":frame["id"],"error":{"code":-32601,"message":"heffatron2000 does not support this request"}}))
                    .await;
                turn.queue.push_back(match refused {
                    Ok(()) => Event::Unsupported(method.into()),
                    Err(error) => Event::TurnEnded(TurnEnd::Disconnected(error)),
                });
            }
            None if turn.active => {
                // A prompt's reply: the turn ends once opencode has answered all of them.
                if let Some(error) = frame.get("error") {
                    turn.failure = Some(format!(
                        "opencode: {}",
                        error["message"].as_str().unwrap_or("turn failed")
                    ));
                }
                turn.prompts = turn.prompts.saturating_sub(1);
                if turn.prompts > 0 {
                    return;
                }
                turn.finish_message();
                let stop = frame["result"]["stopReason"].as_str().unwrap_or_default();
                let end = if turn.interrupted || stop == "cancelled" {
                    TurnEnd::Interrupted
                } else if let Some(failure) = turn.failure.take() {
                    TurnEnd::Failed(failure)
                } else if stop == "refusal" {
                    TurnEnd::Failed("opencode: the model refused to continue.".into())
                } else if !turn.worked {
                    // opencode reports a provider's errors, such as an unsupported model,
                    // only in its own interface, and ends the turn as if it finished.
                    TurnEnd::Failed(format!(
                        "opencode ended the turn without a reply. Run opencode run{} hi in a terminal to see why.",
                        self.model.as_deref().map(|m| format!(" -m {m}")).unwrap_or_default()
                    ))
                } else {
                    if stop == "max_tokens" || stop == "max_turn_requests" {
                        turn.queue.push_back(Event::Notice(format!(
                            "opencode stopped the turn early ({stop})."
                        )));
                    }
                    TurnEnd::Completed(turn.last.clone())
                };
                for approval in self.pending.lock().await.drain().map(|(id, _)| id) {
                    turn.queue.push_back(Event::ApprovalResolved(approval));
                }
                turn.active = false;
                turn.queue.push_back(Event::TurnEnded(end));
            }
            _ => {}
        }
    }

    fn update(&self, turn: &mut Turn, update: &Value) {
        match update["sessionUpdate"].as_str().unwrap_or_default() {
            "agent_message_chunk" => {
                let Some(text) = update["content"]["text"].as_str() else {
                    return;
                };
                turn.worked = true;
                let item = update["messageId"]
                    .as_str()
                    .map(String::from)
                    .unwrap_or_else(|| format!("{}:message", self.session));
                if turn.message.as_ref().is_some_and(|(id, _)| *id != item) {
                    turn.finish_message();
                }
                let (_, streamed) = turn
                    .message
                    .get_or_insert_with(|| (item.clone(), String::new()));
                streamed.push_str(text);
                turn.queue.push_back(Event::AssistantDelta {
                    item,
                    text: text.into(),
                });
            }
            kind @ ("tool_call" | "tool_call_update") => {
                turn.finish_message();
                turn.worked = true;
                let id = update["toolCallId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                let mut tool = turn.tools.remove(&id).unwrap_or_default();
                if kind == "tool_call" {
                    tool.name = update["title"].as_str().unwrap_or("tool").into();
                }
                if let Some(kind) = update["kind"].as_str() {
                    tool.kind = kind.into();
                }
                if update["rawInput"]
                    .as_object()
                    .is_some_and(|i| !i.is_empty())
                {
                    tool.input = update["rawInput"].clone();
                }
                let status = update["status"].as_str().unwrap_or_default();
                let finished = status == "completed" || status == "failed";
                let events = self.tool_events(&id, &mut tool, update, finished);
                turn.queue.extend(events);
                if !finished {
                    turn.tools.insert(id, tool);
                }
            }
            _ => {}
        }
    }

    fn tool_events(&self, id: &str, tool: &mut Tool, update: &Value, finished: bool) -> Vec<Event> {
        let mut events = Vec::new();
        let input = &tool.input;
        let result = &update["rawOutput"];
        match tool.kind.as_str() {
            "execute" => {
                let command = input["command"]
                    .as_str()
                    .map(String::from)
                    .unwrap_or_else(|| display(&update["title"]));
                let cwd = Some(input["cwd"].as_str().unwrap_or(&self.cwd).to_string());
                if !tool.shown && (finished || input["command"].is_string()) {
                    tool.shown = true;
                    events.push(Event::CommandStarted {
                        item: id.into(),
                        command: command.clone(),
                        cwd: cwd.clone(),
                    });
                }
                if finished {
                    let output = result["output"]
                        .as_str()
                        .or(result["error"].as_str())
                        .map(String::from)
                        .unwrap_or_else(|| content_text(&update["content"]));
                    events.push(Event::CommandCompleted {
                        item: id.into(),
                        command,
                        cwd,
                        exit_code: result["metadata"]["exit"].as_i64().map(|c| c as i32),
                        output: Some(output),
                    });
                } else if let Some(text) = content_text(&update["content"]).get(tool.output..) {
                    if !text.is_empty() {
                        tool.output += text.len();
                        events.push(Event::CommandOutput {
                            item: id.into(),
                            text: text.into(),
                        });
                    }
                }
            }
            "edit" => {
                if !tool.shown {
                    tool.shown = true;
                    events.push(Event::FileChange { summary: None });
                }
                if finished && update["status"] == "completed" {
                    events.push(Event::FileChange {
                        summary: file_change(input, &result["metadata"]),
                    });
                }
            }
            _ => {
                let started = input.as_object().is_some_and(|i| !i.is_empty());
                if !tool.shown && (started || finished) {
                    tool.shown = true;
                    let detail = [
                        "filePath",
                        "path",
                        "pattern",
                        "url",
                        "query",
                        "description",
                        "prompt",
                    ]
                    .iter()
                    .find_map(|key| input[key].as_str())
                    .map(String::from)
                    .unwrap_or_else(|| display(input));
                    let mut summary = format!("{} {detail}", tool.name);
                    if summary.len() > 300 {
                        let mut end = 300;
                        while !summary.is_char_boundary(end) {
                            end -= 1;
                        }
                        summary.truncate(end);
                        summary.push('…');
                    }
                    events.push(Event::ToolUsed { summary });
                }
            }
        }
        events
    }
}

/// The text parts of a tool call's content.
fn content_text(content: &Value) -> String {
    content
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| part["content"]["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// An edit's result as the file changes Codex reports, `[{path, kind, diff}]`, so the
/// chat shows every agent's edits the same way. opencode reports a unified diff, except
/// when it writes a new file, whose diff is its content. None when the edit names no file,
/// such as a patch, which then shows only that files changed.
fn file_change(input: &Value, metadata: &Value) -> Option<String> {
    let path = metadata["filediff"]["file"]
        .as_str()
        .or(metadata["filepath"].as_str())
        .or(input["filePath"].as_str())?;
    let (kind, diff) = if metadata["exists"] == false {
        (
            "add",
            input["content"].as_str().unwrap_or_default().to_string(),
        )
    } else {
        let diff = metadata["diff"].as_str().unwrap_or_default();
        // From the first hunk, without the file headers.
        (
            "update",
            diff.find("@@ ")
                .map_or("", |start| &diff[start..])
                .to_string(),
        )
    };
    Some(json!([{"path": path, "kind": {"type": kind}, "diff": diff}]).to_string())
}

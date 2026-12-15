//! Claude Code through `claude -p` with stream-json input and output, the same
//! control protocol its Agent SDK uses (developed against Claude Code 2.1.332).
use super::{display, process, Event, Harness, Input, Session, SessionConfig, TurnEnd};
use crate::model::{Approval, HarnessInfo, ModelOption};
use async_trait::async_trait;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet, VecDeque},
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
    process::{Child, ChildStdin},
    sync::{mpsc, oneshot, Mutex},
};

pub struct Claude;

/// What the official npm `claude.cmd` shim launches on Windows.
const NPM_ENTRY: &str = "node_modules/@anthropic-ai/claude-code/bin/claude.exe";
const NOT_SIGNED_IN: &str = "Claude Code is not signed in. Run claude in your terminal and sign in, then retry from the app. heffatron2000 uses your existing local Claude Code login.";
const STREAM_ARGS: [&str; 6] = [
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--verbose",
    "--include-partial-messages",
];

#[async_trait]
impl Harness for Claude {
    fn info(&self) -> HarnessInfo {
        HarnessInfo {
            id: "claude".into(),
            name: "Claude Code".into(),
            default_executable: "claude".into(),
            setup_hint: "Install Claude Code (npm install -g @anthropic-ai/claude-code), then run claude in a terminal and sign in.".into(),
            icon: include_str!("../../icons/agents/claude.svg").into(),
        }
    }
    async fn version(&self, executable: &str) -> Result<String, String> {
        let output = tokio::time::timeout(
            Duration::from_secs(10),
            process::command(executable, NPM_ENTRY)?
                .arg("--version")
                .output(),
        )
        .await
        .map_err(|_| "Claude Code --version timed out".to_string())?
        .map_err(|e| e.to_string())?;
        let version = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !output.status.success() || !version.contains("Claude Code") {
            return Err("Claude Code --version failed. Check the executable path.".into());
        }
        Ok(version)
    }
    async fn account(
        &self,
        executable: &str,
        cwd: &Path,
    ) -> Result<(bool, Option<String>), String> {
        let (process, init) = Process::initialize(executable, cwd, &[]).await?;
        process.close().await;
        Ok(account(&init))
    }
    async fn models(&self, executable: &str, cwd: &Path) -> Result<Vec<ModelOption>, String> {
        let (process, init) = Process::initialize(executable, cwd, &[]).await?;
        process.close().await;
        let models = init["models"]
            .as_array()
            .ok_or("Claude Code did not report its models.")?;
        // "default" means the CLI's own choice, which the app offers separately.
        let default = models
            .iter()
            .find(|model| model["value"] == "default")
            .map(|model| &model["resolvedModel"]);
        Ok(models
            .iter()
            .filter(|model| model["value"] != "default")
            .filter_map(|model| {
                Some(ModelOption {
                    id: model["value"].as_str().filter(|v| !v.is_empty())?.into(),
                    name: model["displayName"].as_str().unwrap_or_default().into(),
                    description: model["description"].as_str().unwrap_or_default().into(),
                    is_default: default
                        .is_some_and(|d| !d.is_null() && *d == model["resolvedModel"]),
                    efforts: model["supportedEffortLevels"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|level| Some(level.as_str()?.to_string()))
                        .collect(),
                    default_effort: None,
                })
            })
            .collect())
    }
    async fn start(
        &self,
        executable: &str,
        cwd: &Path,
        config: SessionConfig<'_>,
    ) -> Result<Arc<dyn Session>, String> {
        // Auto mode: Claude Code's classifier lets routine edits, reads and
        // commands proceed and stops risky ones; anything it escalates asks the app.
        let mut args: Vec<String> = [
            "--permission-prompt-tool",
            "stdio",
            "--permission-mode",
            "auto",
            // Echoes each user message when the CLI reads it, so steering knows
            // whether the running turn took a message in.
            "--replay-user-messages",
        ]
        .map(String::from)
        .to_vec();
        for dir in config.writable {
            args.extend(["--add-dir".into(), dir.to_string_lossy().to_string()]);
        }
        if let Some(model) = config.model {
            args.extend(["--model".into(), model.into()]);
        }
        if let Some(effort) = config.effort {
            args.extend(["--effort".into(), effort.into()]);
        }
        let thread = match config.resume {
            Some(thread) => {
                args.extend(["--resume".into(), thread.into()]);
                thread.to_string()
            }
            None => {
                let thread = uuid::Uuid::new_v4().to_string();
                args.extend(["--session-id".into(), thread.clone()]);
                thread
            }
        };
        let (process, init) = Process::initialize(executable, cwd, &args).await?;
        if !account(&init).0 {
            process.close().await;
            return Err(NOT_SIGNED_IN.into());
        }
        Ok(Arc::new(ClaudeSession {
            process,
            thread,
            cwd: cwd.to_string_lossy().into(),
            pending: Mutex::new(HashMap::new()),
            turn: Mutex::new(Turn::default()),
        }))
    }
}

/// Signed in when a token, an API key, a Claude.ai login, or a third-party provider
/// supplies credentials. Since 2.1.335 a Claude.ai login reports only its email,
/// organization and subscription, without a tokenSource.
fn account(init: &Value) -> (bool, Option<String>) {
    let account = &init["account"];
    let source = |key: &str| {
        account[key]
            .as_str()
            .filter(|s| !s.is_empty() && *s != "none")
    };
    let provider = account["apiProvider"]
        .as_str()
        .filter(|p| *p != "firstParty");
    let login = ["email", "organization", "subscriptionType"]
        .into_iter()
        .find_map(source);
    let signed_in = login.is_some()
        || source("tokenSource").is_some()
        || source("apiKeySource").is_some()
        || provider.is_some();
    let label = login
        .or(provider)
        .or_else(|| source("tokenSource"))
        .or_else(|| source("apiKeySource"))
        .map(String::from);
    (signed_in, label)
}

type Reply = oneshot::Sender<Result<Value, String>>;

struct Process {
    stdin: Mutex<ChildStdin>,
    child: Mutex<Child>,
    pid: u32,
    pending: Arc<Mutex<HashMap<String, Reply>>>,
    events: Mutex<mpsc::Receiver<Value>>,
    sequence: AtomicU64,
}

impl Process {
    /// Starts the CLI and completes the control handshake, returning its reply.
    async fn initialize(
        executable: &str,
        cwd: &Path,
        args: &[String],
    ) -> Result<(Self, Value), String> {
        let mut child = process::command(executable, NPM_ENTRY)?
            .arg("-p")
            .args(STREAM_ARGS)
            .args(args)
            // heffatron2000 closes the CLI when its turn ends, which kills background
            // commands and agents; without them, agents finish within the turn.
            .env("CLAUDE_CODE_DISABLE_BACKGROUND_TASKS", "1")
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Cannot start Claude Code: {e}"))?;
        let pid = child.id().ok_or("Claude Code process has no ID")?;
        let stdin = child.stdin.take().ok_or("Claude Code stdin unavailable")?;
        let stdout = child
            .stdout
            .take()
            .ok_or("Claude Code stdout unavailable")?;
        let stderr = child
            .stderr
            .take()
            .ok_or("Claude Code stderr unavailable")?;
        let errors = process::StderrTail::new(stderr);
        let pending = Arc::new(Mutex::new(HashMap::<String, Reply>::new()));
        let replies = pending.clone();
        let (tx, rx) = mpsc::channel(256);
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                // Skip anything that is not a protocol message, such as a stray warning.
                let Ok(message) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                if message["type"] == "control_response" {
                    let response = &message["response"];
                    let id = response["request_id"].as_str().unwrap_or_default();
                    if let Some(reply) = replies.lock().await.remove(id) {
                        let _ = reply.send(if response["subtype"] == "success" {
                            Ok(response["response"].clone())
                        } else {
                            Err(format!(
                                "Claude Code: {}",
                                response["error"].as_str().unwrap_or("request failed")
                            ))
                        });
                    }
                } else if tx.send(message).await.is_err() {
                    break;
                }
            }
            let reason = errors.exit_reason("Claude Code").await;
            for (_, reply) in replies.lock().await.drain() {
                let _ = reply.send(Err(reason.clone()));
            }
            let _ = tx
                .send(json!({"type":"margin/disconnected","message":reason}))
                .await;
        });
        let process = Self {
            stdin: Mutex::new(stdin),
            child: Mutex::new(child),
            pid,
            pending,
            events: Mutex::new(rx),
            sequence: AtomicU64::new(1),
        };
        match process.control(json!({"subtype":"initialize"})).await {
            Ok(init) => Ok((process, init)),
            Err(error) => {
                process.close().await;
                Err(error)
            }
        }
    }
    async fn send(&self, value: Value) -> Result<(), String> {
        let mut bytes = serde_json::to_vec(&value).map_err(|e| e.to_string())?;
        bytes.push(b'\n');
        let mut stdin = self.stdin.lock().await;
        stdin.write_all(&bytes).await.map_err(|e| {
            format!("Claude Code connection failed: {e}. The request may have run; it was not replayed.")
        })?;
        stdin.flush().await.map_err(|e| e.to_string())
    }
    async fn control(&self, request: Value) -> Result<Value, String> {
        let id = format!(
            "heffatron-{}",
            self.sequence.fetch_add(1, Ordering::Relaxed)
        );
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id.clone(), tx);
        let subtype = request["subtype"].as_str().unwrap_or_default().to_string();
        if let Err(error) = self
            .send(json!({"type":"control_request","request_id":id,"request":request}))
            .await
        {
            self.pending.lock().await.remove(&id);
            return Err(error);
        }
        match tokio::time::timeout(Duration::from_secs(60), rx).await {
            Ok(Ok(result)) => result,
            _ => {
                self.pending.lock().await.remove(&id);
                Err(format!("Claude Code did not acknowledge {subtype}. Its outcome is unknown; do not repeat it without inspecting the task."))
            }
        }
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

enum Tool {
    Command(String),
    /// A file edit, by the path it edits.
    Edit(String),
    Other,
}

#[derive(Default)]
struct Turn {
    active: bool,
    interrupted: bool,
    /// The assistant message currently streaming, and messages already streamed.
    message: String,
    streamed: HashSet<String>,
    /// Text blocks still streaming, by item ID.
    text: HashMap<String, String>,
    tools: HashMap<String, Tool>,
    declined: HashSet<String>,
    queue: VecDeque<Event>,
    /// Steered messages the CLI has not yet read, by UUID.
    steers: HashSet<String>,
    /// The end of a turn that finished before it read a steered message. The CLI then
    /// starts another turn for that message, which this turn continues into.
    held: Option<TurnEnd>,
}

/// How long to wait for the CLI to start a turn for steered messages it has not echoed.
const STEER_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// Input as Anthropic message content blocks, which Amp's stream-json input also reads.
pub(super) fn content_json(input: &[Input]) -> Result<Vec<Value>, String> {
    let mut content = Vec::new();
    for part in input {
        content.push(match part {
            Input::Text(text) => json!({"type":"text","text":text}),
            Input::Image { path, mime_type } => {
                let bytes = std::fs::read(path)
                    .map_err(|e| format!("Could not read attachment {}: {e}", path.display()))?;
                json!({"type":"image","source":{"type":"base64","media_type":mime_type,"data":BASE64.encode(bytes)}})
            }
        });
    }
    Ok(content)
}

struct ClaudeSession {
    process: Process,
    thread: String,
    cwd: String,
    /// Permission requests shown to the user, by request ID.
    pending: Mutex<HashMap<String, Value>>,
    turn: Mutex<Turn>,
}

#[async_trait]
impl Session for ClaudeSession {
    fn thread_id(&self) -> String {
        self.thread.clone()
    }
    async fn send(&self, input: &[Input]) -> Result<(), String> {
        let content = content_json(input)?;
        *self.turn.lock().await = Turn {
            active: true,
            ..Turn::default()
        };
        self.process
            .send(json!({"type":"user","message":{"role":"user","content":content},"parent_tool_use_id":null,"session_id":self.thread}))
            .await
    }
    async fn steer(&self, input: &[Input]) -> Result<(), String> {
        let content = content_json(input)?;
        let id = uuid::Uuid::new_v4().to_string();
        {
            let mut turn = self.turn.lock().await;
            if !turn.active {
                return Err("The turn has already finished. Send the message instead.".into());
            }
            turn.steers.insert(id.clone());
        }
        self.process
            .send(json!({"type":"user","uuid":id,"message":{"role":"user","content":content},"parent_tool_use_id":null,"session_id":self.thread}))
            .await
    }
    async fn next_event(&self) -> Event {
        loop {
            let holding = {
                let mut turn = self.turn.lock().await;
                if let Some(event) = turn.queue.pop_front() {
                    return event;
                }
                turn.held.is_some()
            };
            let receive = async { self.process.events.lock().await.recv().await };
            let frame = if holding {
                match tokio::time::timeout(STEER_WAIT, receive).await {
                    Ok(frame) => frame,
                    Err(_) => {
                        // No turn started for the steered messages, so the CLI read them
                        // in the turn that just ended.
                        let mut turn = self.turn.lock().await;
                        turn.active = false;
                        turn.steers.clear();
                        return Event::TurnEnded(turn.held.take().unwrap());
                    }
                }
            } else {
                receive.await
            };
            let Some(frame) = frame else {
                return Event::TurnEnded(TurnEnd::Disconnected("Claude Code exited.".into()));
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
        }
        self.process
            .control(json!({"subtype":"interrupt"}))
            .await
            .map(|_| ())
    }
    async fn respond(&self, approval_id: &str, accept: bool) -> Result<(), String> {
        let request = self
            .pending
            .lock()
            .await
            .remove(approval_id)
            .ok_or("This approval has already been resolved")?;
        let decision = if accept {
            json!({"behavior":"allow","updatedInput":request["input"]})
        } else {
            if let Some(tool) = request["tool_use_id"].as_str() {
                self.turn.lock().await.declined.insert(tool.into());
            }
            json!({"behavior":"deny","message":"The user declined this action."})
        };
        self.process
            .send(json!({"type":"control_response","response":{"subtype":"success","request_id":approval_id,"response":decision}}))
            .await
    }
    async fn close(&self) {
        self.process.close().await;
    }
}

impl ClaudeSession {
    /// Queues the events one stream-json frame describes.
    async fn translate(&self, frame: Value) {
        let mut turn = self.turn.lock().await;
        let top_level = frame["parent_tool_use_id"].is_null();
        match frame["type"].as_str().unwrap_or_default() {
            "margin/disconnected" => turn.queue.push_back(Event::TurnEnded(TurnEnd::Disconnected(
                frame["message"]
                    .as_str()
                    .unwrap_or("Claude Code exited.")
                    .into(),
            ))),
            "stream_event" if top_level => {
                let event = &frame["event"];
                let item = format!("{}:{}:{}", self.thread, turn.message, event["index"]);
                match event["type"].as_str().unwrap_or_default() {
                    "message_start" => {
                        turn.message = event["message"]["id"].as_str().unwrap_or_default().into();
                        let message = turn.message.clone();
                        turn.streamed.insert(message);
                    }
                    "content_block_start" if event["content_block"]["type"] == "text" => {
                        let text = event["content_block"]["text"].as_str().unwrap_or_default();
                        turn.text.insert(item, text.into());
                    }
                    "content_block_delta" if event["delta"]["type"] == "text_delta" => {
                        let delta = event["delta"]["text"].as_str().unwrap_or_default();
                        if let Some(text) = turn.text.get_mut(&item) {
                            text.push_str(delta);
                            turn.queue.push_back(Event::AssistantDelta {
                                item,
                                text: delta.into(),
                            });
                        }
                    }
                    "content_block_stop" => {
                        if let Some(text) = turn.text.remove(&item) {
                            turn.queue.push_back(Event::AssistantMessage { item, text });
                        }
                    }
                    _ => {}
                }
            }
            "assistant" => {
                let message = &frame["message"];
                let streamed = turn
                    .streamed
                    .contains(message["id"].as_str().unwrap_or_default());
                for (index, block) in message["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .enumerate()
                {
                    match block["type"].as_str().unwrap_or_default() {
                        "text" if top_level && !streamed => {
                            turn.queue.push_back(Event::AssistantMessage {
                                item: format!(
                                    "{}:{}:{index}",
                                    self.thread,
                                    frame["uuid"].as_str().unwrap_or_default()
                                ),
                                text: block["text"].as_str().unwrap_or_default().into(),
                            });
                        }
                        "tool_use" => {
                            let id = block["id"].as_str().unwrap_or_default().to_string();
                            let (tool, event) = tool_started(&id, block, &self.cwd);
                            turn.tools.insert(id, tool);
                            turn.queue.push_back(event);
                        }
                        _ => {}
                    }
                }
            }
            "system" if frame["subtype"] == "init" && turn.held.is_some() => {
                // The CLI started a turn for the steered messages; continue into it.
                turn.held = None;
                turn.steers.clear();
            }
            "user" => {
                if let Some(id) = frame["uuid"].as_str() {
                    turn.steers.remove(id);
                }
                for block in frame["message"]["content"].as_array().into_iter().flatten() {
                    if block["type"] != "tool_result" {
                        continue;
                    }
                    let id = block["tool_use_id"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string();
                    let declined = turn.declined.remove(&id);
                    match turn.tools.remove(&id) {
                        Some(Tool::Command(command)) => {
                            let failed = block["is_error"].as_bool().unwrap_or(false);
                            let output = if declined {
                                "Declined; the command did not run.".to_string()
                            } else {
                                command_output(&frame["tool_use_result"], &block["content"])
                            };
                            turn.queue.push_back(Event::CommandCompleted {
                                item: id,
                                command,
                                cwd: Some(self.cwd.clone()),
                                exit_code: if declined {
                                    None
                                } else if failed {
                                    exit_code(&output)
                                } else {
                                    Some(0)
                                },
                                output: Some(output),
                            });
                        }
                        Some(Tool::Edit(path)) if !declined => {
                            turn.queue.push_back(Event::FileChange {
                                summary: Some(file_change(&path, &frame["tool_use_result"])),
                            })
                        }
                        _ => {}
                    }
                }
            }
            "control_request" => {
                let id = frame["request_id"].as_str().unwrap_or_default().to_string();
                let request = &frame["request"];
                let subtype = request["subtype"].as_str().unwrap_or_default();
                if subtype == "can_use_tool" && request["tool_name"] == "AskUserQuestion" {
                    // The app has no question form: the agent asks in its final message
                    // instead, and the thread waits on the user's answer in chat.
                    let response = json!({"subtype":"success","request_id":id,"response":{"behavior":"deny","message":ASK_IN_CHAT}});
                    turn.queue.push_back(
                        match self
                            .process
                            .send(json!({"type":"control_response","response":response}))
                            .await
                        {
                            Ok(()) => Event::AskedUser,
                            Err(error) => Event::TurnEnded(TurnEnd::Disconnected(error)),
                        },
                    );
                } else if subtype == "can_use_tool" {
                    let input = &request["input"];
                    let tool = request["tool_name"].as_str().unwrap_or("tool");
                    turn.queue.push_back(Event::ApprovalRequested(Approval {
                        id: id.clone(),
                        method: tool.into(),
                        command: ["command", "file_path", "notebook_path", "url", "pattern"]
                            .iter()
                            .find_map(|key| input[key].as_str())
                            .map(String::from)
                            .unwrap_or_else(|| display(input)),
                        cwd: self.cwd.clone(),
                        reason: request["decision_reason"]
                            .as_str()
                            .map(String::from)
                            .unwrap_or_else(|| {
                                format!("Claude Code requests permission to use {tool}")
                            }),
                        details: serde_json::to_string_pretty(input).unwrap_or_default(),
                    }));
                    self.pending.lock().await.insert(id, request.clone());
                } else {
                    // Unknown capabilities are refused, never treated as generic approvals.
                    let response = json!({"subtype":"error","request_id":id,"error":"heffatron2000 does not support this request in this context"});
                    turn.queue.push_back(
                        match self
                            .process
                            .send(json!({"type":"control_response","response":response}))
                            .await
                        {
                            Ok(()) => Event::Unsupported(subtype.into()),
                            Err(error) => Event::TurnEnded(TurnEnd::Disconnected(error)),
                        },
                    );
                }
            }
            "control_cancel_request" => {
                let id = frame["request_id"].as_str().unwrap_or_default().to_string();
                if self.pending.lock().await.remove(&id).is_some() {
                    turn.queue.push_back(Event::ApprovalResolved(id));
                }
            }
            "result" => {
                let end = if turn.interrupted {
                    TurnEnd::Interrupted
                } else if frame["subtype"] == "success" && frame["is_error"] != true {
                    TurnEnd::Completed(frame["result"].as_str().unwrap_or_default().into())
                } else {
                    let errors: Vec<&str> = frame["errors"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .collect();
                    TurnEnd::Failed(format!(
                        "Claude Code: {}",
                        if errors.is_empty() {
                            frame["result"]
                                .as_str()
                                .or(frame["subtype"].as_str())
                                .unwrap_or("turn failed")
                                .to_string()
                        } else {
                            errors.join("; ")
                        }
                    ))
                };
                if !turn.steers.is_empty() && !turn.interrupted {
                    turn.held = Some(end);
                } else {
                    turn.active = false;
                    turn.queue.push_back(Event::TurnEnded(end));
                }
            }
            _ => {}
        }
    }
}

/// An edit's result as the file changes Codex reports, `[{path, kind, diff}]` with a
/// unified diff, so the chat shows both agents' edits the same way. A new file's diff is
/// its content.
fn file_change(path: &str, result: &Value) -> String {
    let hunks = result["structuredPatch"].as_array().into_iter().flatten();
    let mut diff = String::new();
    for hunk in hunks {
        let number = |key: &str| hunk[key].as_u64().unwrap_or(0);
        diff.push_str(&format!(
            "@@ -{},{} +{},{} @@\n",
            number("oldStart"),
            number("oldLines"),
            number("newStart"),
            number("newLines")
        ));
        for line in hunk["lines"].as_array().into_iter().flatten() {
            diff.push_str(line.as_str().unwrap_or_default());
            diff.push('\n');
        }
    }
    let created = result["type"] == "create";
    if created && diff.is_empty() {
        diff = result["content"].as_str().unwrap_or_default().into();
    }
    let kind = if created { "add" } else { "update" };
    json!([{"path": path, "kind": {"type": kind}, "diff": diff}]).to_string()
}

/// Why heffatron2000 declines Claude Code's AskUserQuestion tool.
const ASK_IN_CHAT: &str = "heffatron2000 cannot show this question form. Write your questions in your final message as plain text and end your turn now; the user answers in their next message.";

fn tool_started(id: &str, block: &Value, cwd: &str) -> (Tool, Event) {
    let name = block["name"].as_str().unwrap_or("tool");
    let input = &block["input"];
    match name {
        "Bash" | "PowerShell" => {
            let command = display(&input["command"]);
            (
                Tool::Command(command.clone()),
                Event::CommandStarted {
                    item: id.into(),
                    command,
                    cwd: Some(cwd.into()),
                },
            )
        }
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => {
            let path = input["file_path"]
                .as_str()
                .or(input["notebook_path"].as_str())
                .unwrap_or_default();
            (Tool::Edit(path.into()), Event::FileChange { summary: None })
        }
        _ => {
            let detail = [
                "file_path",
                "pattern",
                "path",
                "url",
                "query",
                "description",
            ]
            .iter()
            .find_map(|key| input[key].as_str())
            .map(String::from)
            .unwrap_or_else(|| display(input));
            let mut summary = format!("{name} {detail}");
            if summary.len() > 300 {
                let mut end = 300;
                while !summary.is_char_boundary(end) {
                    end -= 1;
                }
                summary.truncate(end);
                summary.push('…');
            }
            (Tool::Other, Event::ToolUsed { summary })
        }
    }
}

fn command_output(result: &Value, content: &Value) -> String {
    if let Some(stdout) = result["stdout"].as_str() {
        let stderr = result["stderr"].as_str().unwrap_or_default();
        return [stdout, stderr]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
    }
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|block| block["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// Claude Code reports a failing command's status only in its result text.
fn exit_code(output: &str) -> Option<i32> {
    let rest = &output[output.find("Exit code ")? + "Exit code ".len()..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

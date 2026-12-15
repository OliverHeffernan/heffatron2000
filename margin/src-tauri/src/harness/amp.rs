//! Amp through `amp -x --stream-json --stream-json-input`, which writes Claude Code's
//! stream-json messages but reads only user messages (developed against Amp CLI
//! 0.0.1797321638). With no control channel, Amp applies its own permission rules
//! and never asks the app for approval, a turn is stopped by stopping the CLI, and a
//! turn ends with the assistant's `end_turn` message: Amp writes its `result` only
//! when its input closes.
use super::{
    claude::content_json, display, process, Event, Harness, Input, Session, SessionConfig, TurnEnd,
};
use crate::model::{HarnessInfo, ModelOption};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    path::Path,
    process::Stdio,
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin},
    sync::{mpsc, Mutex},
};

pub struct Amp;

/// What the official npm `amp.cmd` shim launches on Windows.
const NPM_ENTRY: &str = "node_modules/@sourcegraph/amp/node_modules/@ampcode/cli/bin/amp.exe";
const NOT_SIGNED_IN: &str = "Amp is not signed in. Run amp login in your terminal, then retry from the app. heffatron2000 uses your existing local Amp login.";

async fn output(executable: &str, args: &[&str]) -> Result<String, String> {
    let output = tokio::time::timeout(
        Duration::from_secs(20),
        process::command(executable, NPM_ENTRY)?.args(args).output(),
    )
    .await
    .map_err(|_| format!("amp {} timed out", args.join(" ")))?
    .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "amp {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[async_trait]
impl Harness for Amp {
    fn info(&self) -> HarnessInfo {
        HarnessInfo {
            id: "amp".into(),
            name: "Amp".into(),
            default_executable: "amp".into(),
            setup_hint: "Install the Amp CLI (curl -fsSL https://ampcode.com/install.sh | bash), then run amp login in a terminal.".into(),
            icon: include_str!("../../icons/agents/amp.svg").into(),
        }
    }
    async fn version(&self, executable: &str) -> Result<String, String> {
        // Such as "0.0.1797321638-gbd5d08 (released 2026-12-15T08:00:38.000Z, 38m ago)".
        let text = output(executable, &["--version"]).await?;
        text.split_whitespace()
            .next()
            .map(String::from)
            .ok_or_else(|| "amp --version failed. Check the executable path.".into())
    }
    async fn account(
        &self,
        executable: &str,
        _cwd: &Path,
    ) -> Result<(bool, Option<String>), String> {
        if std::env::var_os("AMP_API_KEY").is_some_and(|key| !key.is_empty()) {
            return Ok((true, Some("AMP_API_KEY".into())));
        }
        // The current account is starred: "* dev@example.com (user_…)".
        let text = output(executable, &["account", "list"]).await?;
        let current = text.lines().find_map(|line| line.trim().strip_prefix("* "));
        Ok((
            current.is_some(),
            current.map(|line| line.split(" (").next().unwrap_or(line).trim().to_string()),
        ))
    }
    async fn models(&self, executable: &str, _cwd: &Path) -> Result<Vec<ModelOption>, String> {
        let text = output(executable, &["models", "--json"]).await?;
        let catalog: Value =
            serde_json::from_str(&text).map_err(|e| format!("Invalid amp models output: {e}"))?;
        let strings = |value: &Value| -> Vec<String> {
            value
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| Some(v.as_str()?.to_string()))
                .collect()
        };
        Ok(catalog["models"]
            .as_array()
            .ok_or("Amp did not report its models.")?
            .iter()
            .filter(|model| model["available"] != false)
            .filter_map(|model| {
                Some(ModelOption {
                    id: model["id"].as_str().filter(|id| !id.is_empty())?.into(),
                    name: model["name"].as_str().unwrap_or_default().into(),
                    description: model["description"].as_str().unwrap_or_default().into(),
                    is_default: model["startsNewThreads"] == true,
                    efforts: strings(&model["efforts"]),
                    default_effort: model["defaultEffort"].as_str().map(String::from),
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
        if !self.account(executable, cwd).await?.0 {
            return Err(NOT_SIGNED_IN.into());
        }
        let mut args: Vec<String> = Vec::new();
        // Amp keeps a thread's model and effort, and accepts them only when creating it.
        match config.resume {
            Some(thread) => args.extend(["threads".into(), "continue".into(), thread.into()]),
            None => {
                // Execute mode archives the threads it creates, and archived threads
                // cannot be continued.
                args.push("--no-archive-after-execute".into());
                if let Some(model) = config.model {
                    args.extend(["--model".into(), model.into()]);
                }
                if let Some(effort) = config.effort {
                    args.extend(["--effort".into(), effort.into()]);
                }
            }
        }
        args.extend(["-x", "--stream-json", "--stream-json-input", "--no-ide"].map(String::from));
        let mut child = process::command(executable, NPM_ENTRY)?
            .args(&args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Cannot start Amp: {e}"))?;
        let pid = child.id().ok_or("Amp process has no ID")?;
        let stdin = child.stdin.take().ok_or("Amp stdin unavailable")?;
        let stdout = child.stdout.take().ok_or("Amp stdout unavailable")?;
        let errors = process::StderrTail::new(child.stderr.take().ok_or("Amp stderr unavailable")?);
        let (tx, rx) = mpsc::channel(256);
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                // Skip anything that is not a protocol message, such as a stray warning.
                let Ok(message) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                if tx.send(message).await.is_err() {
                    return;
                }
            }
            let reason = errors.exit_reason("Amp").await;
            let _ = tx
                .send(json!({"type":"margin/disconnected","message":reason}))
                .await;
        });
        Ok(Arc::new(AmpSession {
            stdin: Mutex::new(stdin),
            child: Mutex::new(child),
            pid,
            events: Mutex::new(rx),
            thread: std::sync::Mutex::new(config.resume.unwrap_or_default().into()),
            cwd: cwd.to_string_lossy().into(),
            turn: Mutex::new(Turn::default()),
        }))
    }
}

enum Tool {
    Command {
        command: String,
        cwd: Option<String>,
    },
    /// A file edit, by the path it edits and, for a new file, its content.
    Edit {
        path: String,
        created: Option<String>,
    },
    Other,
}

#[derive(Default)]
struct Turn {
    active: bool,
    interrupted: bool,
    /// Messages sent that the CLI has not yet echoed, which it reads as soon as the
    /// running turn ends and continues with, so the turn ends only once all are read.
    unread: usize,
    tools: HashMap<String, Tool>,
    queue: VecDeque<Event>,
}

struct AmpSession {
    stdin: Mutex<ChildStdin>,
    child: Mutex<Child>,
    pid: u32,
    events: Mutex<mpsc::Receiver<Value>>,
    /// Empty until the CLI names a new thread, which it does when it reads the first message.
    thread: std::sync::Mutex<String>,
    cwd: String,
    turn: Mutex<Turn>,
}

impl AmpSession {
    async fn write(&self, input: &[Input]) -> Result<(), String> {
        let content = content_json(input)?;
        let mut bytes = serde_json::to_vec(
            &json!({"type":"user","message":{"role":"user","content":content},"parent_tool_use_id":null}),
        )
        .map_err(|e| e.to_string())?;
        bytes.push(b'\n');
        let mut stdin = self.stdin.lock().await;
        stdin.write_all(&bytes).await.map_err(|e| {
            format!("Amp connection failed: {e}. The request may have run; it was not replayed.")
        })?;
        stdin.flush().await.map_err(|e| e.to_string())
    }
    fn end(turn: &mut Turn, end: TurnEnd) {
        turn.active = false;
        turn.queue.push_back(Event::TurnEnded(end));
    }
    /// Queues the events one stream-json frame describes.
    async fn translate(&self, frame: Value) {
        let mut turn = self.turn.lock().await;
        let top_level = frame["parent_tool_use_id"].is_null();
        match frame["type"].as_str().unwrap_or_default() {
            "margin/disconnected" if turn.active => {
                let end = if turn.interrupted {
                    TurnEnd::Interrupted
                } else {
                    TurnEnd::Disconnected(frame["message"].as_str().unwrap_or("Amp exited.").into())
                };
                Self::end(&mut turn, end);
            }
            "system" if frame["subtype"] == "init" => {
                if let Some(id) = frame["session_id"].as_str() {
                    let mut thread = self.thread.lock().unwrap();
                    if thread.is_empty() {
                        *thread = id.into();
                    }
                }
            }
            "user" if turn.active => {
                let blocks = frame["message"]["content"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                if top_level && blocks.iter().all(|block| block["type"] != "tool_result") {
                    turn.unread = turn.unread.saturating_sub(1);
                }
                for block in blocks.iter().filter(|block| block["type"] == "tool_result") {
                    let id = block["tool_use_id"].as_str().unwrap_or_default();
                    let failed = block["is_error"] == true;
                    let text = result_text(&block["content"]);
                    match turn.tools.remove(id) {
                        Some(Tool::Command { command, cwd }) => {
                            // Amp reports {"output", "exitCode"} as JSON text.
                            let result: Value = serde_json::from_str(&text).unwrap_or_default();
                            let exit_code = result["exitCode"].as_i64().map(|code| code as i32);
                            turn.queue.push_back(Event::CommandCompleted {
                                item: id.into(),
                                command,
                                cwd,
                                exit_code,
                                output: Some(result["output"].as_str().map_or(text, String::from)),
                            });
                        }
                        Some(Tool::Edit { path, created }) if !failed => {
                            turn.queue.push_back(Event::FileChange {
                                summary: Some(file_change(&path, created, &text)),
                            });
                        }
                        _ => {}
                    }
                }
            }
            "assistant" if turn.active => {
                let message = &frame["message"];
                let mut text = Vec::new();
                let item = uuid::Uuid::new_v4();
                for (index, block) in message["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .enumerate()
                {
                    match block["type"].as_str().unwrap_or_default() {
                        "text" if top_level => {
                            let block = block["text"].as_str().unwrap_or_default();
                            text.push(block.to_string());
                            turn.queue.push_back(Event::AssistantMessage {
                                item: format!("{item}:{index}"),
                                text: block.into(),
                            });
                        }
                        "tool_use" if top_level && block["name"] == "ask_user_choice" => {
                            // Execute mode waits on this dialog forever. The app has no
                            // question form, so the question becomes the final answer and
                            // the user answers in chat.
                            let question = question(&block["input"]);
                            text.push(question.clone());
                            turn.queue.push_back(Event::AssistantMessage {
                                item: format!("{item}:{index}"),
                                text: question,
                            });
                            turn.queue.push_back(Event::AskedUser);
                            Self::end(&mut turn, TurnEnd::Completed(text.join("\n\n")));
                            return;
                        }
                        "tool_use" => {
                            let id = block["id"].as_str().unwrap_or_default().to_string();
                            let (tool, events) = self.tool_started(&id, block);
                            turn.tools.insert(id, tool);
                            turn.queue.extend(events);
                        }
                        _ => {}
                    }
                }
                let stop = message["stop_reason"].as_str();
                if top_level && stop.is_some_and(|stop| stop != "tool_use") && turn.unread == 0 {
                    Self::end(&mut turn, TurnEnd::Completed(text.join("\n\n")));
                }
            }
            "result" if turn.active => {
                let end = if turn.interrupted {
                    TurnEnd::Interrupted
                } else if frame["is_error"] == true {
                    TurnEnd::Failed(format!(
                        "Amp: {}",
                        frame["error"]
                            .as_str()
                            .or(frame["subtype"].as_str())
                            .unwrap_or("turn failed")
                    ))
                } else {
                    TurnEnd::Completed(frame["result"].as_str().unwrap_or_default().into())
                };
                Self::end(&mut turn, end);
            }
            _ => {}
        }
    }
    fn tool_started(&self, id: &str, block: &Value) -> (Tool, Vec<Event>) {
        let name = block["name"].as_str().unwrap_or("tool");
        let input = &block["input"];
        match name {
            "shell_command" | "Bash" => {
                let command = display(&input["command"]);
                let cwd = Some(input["workdir"].as_str().unwrap_or(&self.cwd).to_string());
                let event = Event::CommandStarted {
                    item: id.into(),
                    command: command.clone(),
                    cwd: cwd.clone(),
                };
                (Tool::Command { command, cwd }, vec![event])
            }
            "edit_file" | "create_file" => {
                let path = input["path"].as_str().unwrap_or_default().to_string();
                let created = (name == "create_file")
                    .then(|| input["content"].as_str().unwrap_or_default().to_string());
                (
                    Tool::Edit { path, created },
                    vec![Event::FileChange { summary: None }],
                )
            }
            _ => {
                let detail = ["path", "pattern", "url", "query", "description", "prompt"]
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
                let mut events = vec![Event::ToolUsed { summary }];
                // GPT models edit with patches, whose files the summary names.
                if name == "apply_patch" {
                    events.push(Event::FileChange { summary: None });
                }
                (Tool::Other, events)
            }
        }
    }
}

#[async_trait]
impl Session for AmpSession {
    fn thread_id(&self) -> String {
        self.thread.lock().unwrap().clone()
    }
    async fn send(&self, input: &[Input]) -> Result<(), String> {
        *self.turn.lock().await = Turn {
            active: true,
            unread: 1,
            ..Turn::default()
        };
        self.write(input).await?;
        // A new thread is named only once the CLI reads its first message.
        let mut events = self.events.lock().await;
        while self.thread.lock().unwrap().is_empty() {
            let frame = tokio::time::timeout(Duration::from_secs(60), events.recv())
                .await
                .map_err(|_| "Amp did not start the thread.".to_string())?
                .ok_or("Amp exited before starting the thread.")?;
            let disconnected = frame["type"] == "margin/disconnected" || frame["type"] == "result";
            self.translate(frame).await;
            if disconnected && self.thread.lock().unwrap().is_empty() {
                // The turn's end is already queued with the reason.
                break;
            }
        }
        Ok(())
    }
    async fn steer(&self, input: &[Input]) -> Result<(), String> {
        {
            let mut turn = self.turn.lock().await;
            if !turn.active {
                return Err("The turn has already finished. Send the message instead.".into());
            }
            turn.unread += 1;
        }
        self.write(input).await
    }
    async fn next_event(&self) -> Event {
        loop {
            if let Some(event) = self.turn.lock().await.queue.pop_front() {
                return event;
            }
            let frame = self.events.lock().await.recv().await;
            let Some(frame) = frame else {
                return Event::TurnEnded(TurnEnd::Disconnected("Amp exited.".into()));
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
        // Amp ends the turn on SIGTERM and keeps the thread for the next session.
        process::kill_tree(self.pid).await;
        Ok(())
    }
    async fn respond(&self, _approval_id: &str, _accept: bool) -> Result<(), String> {
        Err(
            "Amp applies its own permission rules and does not ask heffatron2000 for approval."
                .into(),
        )
    }
    async fn close(&self) {
        process::kill_tree(self.pid).await;
        let mut child = self.child.lock().await;
        let _ = child.kill().await;
        let _ = child.wait().await;
    }
}

impl Drop for AmpSession {
    fn drop(&mut self) {
        // Only while it runs: once closed and reaped, its ID may belong to another process.
        if matches!(self.child.get_mut().try_wait(), Ok(None)) {
            process::signal_tree(self.pid);
        }
    }
}

fn result_text(content: &Value) -> String {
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

/// An edit's result as the file changes Codex reports, `[{path, kind, diff}]`, so the
/// chat shows every agent's edits the same way. edit_file reports a fenced unified diff
/// as JSON text; a new file's diff is its content.
fn file_change(path: &str, created: Option<String>, result: &str) -> String {
    let (kind, diff) = match created {
        Some(content) => ("add", content),
        None => {
            let result: Value = serde_json::from_str(result).unwrap_or_default();
            let diff = result["diff"].as_str().unwrap_or_default().trim_end();
            let diff = diff.strip_suffix("```").unwrap_or(diff);
            // From the first hunk, without the fence and file headers.
            let diff = diff.find("@@ ").map_or("", |start| &diff[start..]);
            ("update", diff.to_string())
        }
    };
    json!([{"path": path, "kind": {"type": kind}, "diff": diff}]).to_string()
}

/// An ask_user_choice call as a question the user answers in chat.
fn question(input: &Value) -> String {
    let mut text = input["question"].as_str().unwrap_or_default().to_string();
    for option in input["options"].as_array().into_iter().flatten() {
        text.push_str(&format!("\n- {}", display(option)));
    }
    text
}

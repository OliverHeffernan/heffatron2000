use crate::{
    git,
    harness::{self, Event, Harness, Input, Session, SessionConfig, TurnEnd},
    model::*,
    prompts,
    store::Store,
    terminal::plain_path,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use std::{
    collections::{HashMap, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

/// What the service tells the app's window.
pub enum Update {
    /// A thread as just saved, without its saved diffs and command output, which the
    /// window does not show.
    Task(Box<Task>),
    /// Reply text streamed into a thread since it was last sent.
    Text(StreamedText),
    /// Changes to the window a thread's turn asked for, for the window to apply.
    AppActions(crate::app_actions::AppActionBatch),
    /// Heff as just saved. Heff is not a thread the window lists, so it has its own
    /// update; its approval requests reach the user from here even with its window closed.
    Heff(Box<Task>),
}
/// Streamed output not saved yet, which the thread's next save applies.
enum Streamed {
    Reply { item: String, text: String },
    Output { item: String, text: String },
}
/// How often a streaming turn saves its thread. The window gets the text as it arrives.
const SAVE_STREAMED_EVERY: Duration = Duration::from_millis(500);
const MAX_OUTPUT: usize = 64_000;
/// How long an agent's listed models are trusted before Heff's turns list them again.
const MODELS_FRESH_FOR: Duration = Duration::from_secs(10 * 60);

/// A thread Heff's new_thread action asks for, as checked.
struct HeffThread {
    title: Option<String>,
    prompt: Option<String>,
    agent: Option<String>,
    model: Option<String>,
    folder: Option<String>,
    worktree: bool,
    /// The new worktree's branch, and the branch it starts from.
    branch: Option<String>,
    base: Option<String>,
}

/// Why actions were refused, one sentence each, numbered from 1.
pub fn refusal(rejected: &[(usize, String)]) -> String {
    rejected
        .iter()
        .map(|(index, reason)| format!("Action {}: {reason}", index + 1))
        .collect::<Vec<_>>()
        .join(" ")
}

/// How many saved diffs a thread keeps, newest last; `ht2 diff` shows the latest.
const SNAPSHOT_LIMIT: usize = 10;

pub struct Service {
    store: Mutex<Store>,
    active: Mutex<HashMap<String, Arc<Runtime>>>,
    data_dir: PathBuf,
    /// The app's Lua config folder, which coding turns may edit when the user asks.
    config_dir: std::sync::OnceLock<PathBuf>,
    /// Agent settings from init.lua; they replace the saved settings once loaded.
    configured: Mutex<Option<Settings>>,
    /// Heff's own agent and model from init.lua, over the default ones.
    heff_config: Mutex<crate::config::HeffConfig>,
    /// `heffatron.auto_approve`: accept every approval request without asking.
    auto_approve: AtomicBool,
    emit: Arc<dyn Fn(Update) + Send + Sync>,
    /// Streamed output waiting for its thread's next save, by thread.
    streamed: Mutex<HashMap<String, Vec<Streamed>>>,
    /// Messages from other threads waiting, by recipient, until it can take them.
    inbox: Mutex<HashMap<String, VecDeque<Delivery>>>,
    /// Set on shutdown, so stopping turns do not wake other threads.
    closing: AtomicBool,
    /// The models each agent listed, and when, for Heff.
    models: Mutex<HashMap<String, (Instant, Vec<ModelOption>)>>,
    /// The window's workspaces, panes and tabs as it last reported them.
    layout: Mutex<Option<serde_json::Value>>,
    /// Batches of app actions sent to the window and not answered yet, with their thread.
    app_batches: Mutex<HashMap<String, String>>,
    /// How each thread's last batch of app actions went, shown to its next turn.
    app_results: Mutex<HashMap<String, Vec<crate::app_actions::ActionResult>>>,
    /// `ht2`'s batches of app actions, waiting for the window's results.
    app_waiters:
        Mutex<HashMap<String, tokio::sync::oneshot::Sender<Vec<crate::app_actions::ActionResult>>>>,
    /// How Heff reaches the group's other devices, once the daemon provides it.
    elsewhere: std::sync::OnceLock<Elsewhere>,
    /// The device whose window the user last asked Heff from, when it is not this one.
    heff_origin: Mutex<Option<String>>,
}

/// A future that another part of the daemon runs, such as a call to another device.
pub type Pending<T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send>>;

/// The daemon's ways for Heff to act on the other devices in its group.
pub struct Elsewhere {
    /// The device a name or key prefix names: its key and name, or None for this device.
    #[allow(clippy::type_complexity)]
    pub resolve: Box<dyn Fn(&str) -> Result<Option<(String, String)>, String> + Send + Sync>,
    /// Applies Heff's actions on the device with that key; `Task` is Heff, as that
    /// device checks it. Answers with results numbered as the actions are.
    #[allow(clippy::type_complexity)]
    pub forward: Box<
        dyn Fn(
                String,
                Task,
                Vec<crate::app_actions::AppAction>,
            ) -> Pending<Result<Vec<crate::app_actions::ActionResult>, String>>
            + Send
            + Sync,
    >,
    /// The group's devices as Heff's context lists them, other devices' layouts included.
    pub devices: Box<dyn Fn() -> Pending<serde_json::Value> + Send + Sync>,
}
struct Runtime {
    checkout: PathBuf,
    session: tokio::sync::Mutex<Option<Arc<dyn Session>>>,
    cancelled: AtomicBool,
    /// Set while a coding turn is running and can take steered input.
    steerable: AtomicBool,
    /// Set once the agent ended the turn, while the app still saves its diff and closes
    /// the agent. The thread shows as running until then, but cannot be steered.
    ended: AtomicBool,
    /// The most hops any message that reached this turn has come since a user's message.
    hops: AtomicU32,
    /// Whether this turn messaged the thread's parent, which then replaces its result report.
    messaged_parent: AtomicBool,
    /// Whether the agent called its harness's ask-the-user tool during this turn.
    asked: AtomicBool,
}
pub enum Action {
    /// A chat message and the files attached to it.
    Code(String, Vec<NewAttachment>),
    /// A message from another thread's agent.
    Deliver(Delivery),
}
/// A message from another thread's agent on its way to a thread.
#[derive(Clone)]
pub struct Delivery {
    from: String,
    /// What the receiving thread's chat shows.
    text: String,
    /// What the receiving agent reads.
    prompt: String,
    /// How many messages between threads led to this one since a user's message.
    hops: u32,
}

impl Service {
    pub fn open(
        data_dir: PathBuf,
        emit: impl Fn(Update) + Send + Sync + 'static,
    ) -> Result<Arc<Self>, String> {
        fs::create_dir_all(data_dir.join("worktrees")).map_err(|e| e.to_string())?;
        let store = Store::open(&data_dir.join("margin.sqlite3"))?;
        Ok(Arc::new(Self {
            store: Mutex::new(store),
            active: Mutex::new(HashMap::new()),
            data_dir,
            config_dir: std::sync::OnceLock::new(),
            configured: Mutex::new(None),
            heff_config: Mutex::new(Default::default()),
            auto_approve: AtomicBool::new(false),
            emit: Arc::new(emit),
            streamed: Mutex::new(HashMap::new()),
            inbox: Mutex::new(HashMap::new()),
            closing: AtomicBool::new(false),
            layout: Mutex::new(None),
            models: Mutex::new(HashMap::new()),
            app_batches: Mutex::new(HashMap::new()),
            app_results: Mutex::new(HashMap::new()),
            app_waiters: Mutex::new(HashMap::new()),
            elsewhere: std::sync::OnceLock::new(),
            heff_origin: Mutex::new(None),
        }))
    }
    /// Lets Heff act on the group's other devices. Set once, by the daemon.
    pub fn reach_elsewhere(&self, elsewhere: Elsewhere) {
        let _ = self.elsewhere.set(elsewhere);
    }
    /// The key of the device whose window the user asks Heff from, None for this one:
    /// where Heff's actions that name no device apply, and whose window its context shows.
    pub fn set_heff_origin(&self, device: Option<String>) {
        *self.heff_origin.lock().unwrap() = device;
    }
    /// Lets agents see and edit the app's config folder. Set once at startup.
    pub fn set_config_dir(&self, dir: PathBuf) {
        let _ = self.config_dir.set(dir);
    }
    pub fn state(&self) -> Result<AppState, String> {
        let mut state = self.store.lock().unwrap().state()?;
        state.settings = self.settings()?;
        Ok(state)
    }
    fn settings(&self) -> Result<Settings, String> {
        if let Some(settings) = self.configured.lock().unwrap().clone() {
            return Ok(settings);
        }
        self.store.lock().unwrap().settings()
    }
    /// Uses the agent settings from a successful init.lua run. Running turns keep
    /// their session; the next turn or new thread uses the new values.
    pub fn apply_config(&self, config: &crate::config::Config) {
        *self.configured.lock().unwrap() = Some(Settings {
            harness: config
                .agent
                .clone()
                .unwrap_or_else(|| Settings::default().harness),
            executables: config.executables.clone(),
            model: config.model.clone(),
        });
        *self.heff_config.lock().unwrap() = config.heff.clone();
        self.auto_approve
            .store(config.auto_approve, Ordering::Relaxed);
    }
    /// Heff's agent and model: `heffatron.heff`, else the defaults for new threads. A
    /// default model goes with the default agent only.
    pub fn heff_agent(&self) -> Result<(String, Option<String>), String> {
        let settings = self.settings()?;
        let heff = self.heff_config.lock().unwrap().clone();
        let agent = heff.agent.unwrap_or_else(|| settings.harness.clone());
        let model = heff.model.or_else(|| {
            (agent == settings.harness)
                .then_some(settings.model)
                .flatten()
        });
        Ok((harness::get(&agent)?.info().id, model))
    }
    /// Heff's conversation, made the first time it is asked for.
    pub fn heff(&self) -> Result<Task, String> {
        if let Ok(task) = self.task(HEFF_ID) {
            return Ok(task);
        }
        let (agent, model) = self.heff_agent()?;
        self.create(
            "",
            "Heff",
            model,
            None,
            Some(&agent),
            None,
            None,
            Some(HEFF_ID),
        )
    }
    /// Sends the user's message to Heff, on the agent and model the config now names.
    /// Changing Heff's agent starts a new session, as one agent cannot resume another's.
    pub fn send_heff(self: &Arc<Self>, text: String) -> Result<(), String> {
        let task = self.heff()?;
        if !self.active.lock().unwrap().contains_key(HEFF_ID) {
            let (agent, model) = self.heff_agent()?;
            if task.harness != agent || task.model != model {
                self.update(HEFF_ID, |task| {
                    if task.harness != agent {
                        task.thread_id = None;
                        task.effort = None;
                    }
                    task.harness = agent;
                    task.model = model;
                })?;
            }
        }
        self.start(HEFF_ID, Action::Code(text, Vec::new()))
    }
    /// Forgets Heff's conversation, its agent session and the terminals it opened, once
    /// the user has confirmed it. A running turn is stopped first.
    pub async fn clear_heff(self: &Arc<Self>) -> Result<Task, String> {
        self.heff()?;
        if self.active.lock().unwrap().contains_key(HEFF_ID) {
            let _ = self.interrupt(HEFF_ID).await;
            let stopped = tokio::time::timeout(Duration::from_secs(10), async {
                while self.active.lock().unwrap().contains_key(HEFF_ID) {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await;
            if stopped.is_err() {
                return Err("Heff's turn did not stop, so its context was not cleared.".into());
            }
        }
        self.inbox.lock().unwrap().remove(HEFF_ID);
        self.app_results.lock().unwrap().remove(HEFF_ID);
        self.update(HEFF_ID, |task| {
            task.messages.clear();
            task.thread_id = None;
            task.approvals.clear();
            task.owned_terminals.clear();
            task.status = "idle".into();
            task.error = None;
            task.automatic_messages = 0;
        })
    }
    /// init.lua lines that keep the agent settings saved by older versions.
    pub fn legacy_config_lines(&self) -> Result<String, String> {
        let saved = self.store.lock().unwrap().settings()?;
        let quote = |s: &str| serde_json::to_string(s).unwrap_or_default();
        let mut lines = String::new();
        if saved.harness != Settings::default().harness {
            lines += &format!("heffatron.agent = {}\n", quote(&saved.harness));
        }
        if let Some(model) = &saved.model {
            lines += &format!("heffatron.model = {}\n", quote(model));
        }
        for (id, path) in &saved.executables {
            lines += &format!("heffatron.executables.{id} = {}\n", quote(path));
        }
        Ok(if lines.is_empty() {
            lines
        } else {
            format!("\n-- Carried over from the old Settings panel.\n{lines}")
        })
    }
    pub fn task(&self, id: &str) -> Result<Task, String> {
        self.store.lock().unwrap().task(id)
    }
    /// Chooses the model for the thread's next turns. None uses the CLI's default.
    pub fn set_task_model(&self, task_id: &str, model: Option<String>) -> Result<Task, String> {
        let model = model
            .map(|m| m.trim().to_string())
            .filter(|m| !m.is_empty());
        if self.task(task_id)?.archived {
            return Err("Restore this archived thread before changing its model.".into());
        }
        self.update(task_id, |task| {
            // A reasoning level belongs to the model it was chosen for.
            if task.model != model {
                task.effort = None;
            }
            task.model = model;
        })
    }
    pub fn set_task_effort(&self, task_id: &str, effort: Option<String>) -> Result<Task, String> {
        let effort = effort
            .map(|e| e.trim().to_string())
            .filter(|e| !e.is_empty());
        if self.task(task_id)?.archived {
            return Err("Restore this archived thread before changing its reasoning level.".into());
        }
        self.update(task_id, |task| task.effort = effort)
    }
    /// Adds an inline terminal to the chat. Its transcript reaches the agent only with
    /// the next message the agent receives, so it uses no tokens until then.
    pub fn add_inline_terminal(&self, task_id: &str) -> Result<Task, String> {
        if self.task(task_id)?.archived {
            return Err("Restore this archived thread before opening a terminal in it.".into());
        }
        self.task_worktree(task_id)?;
        self.update(task_id, |task| {
            task.messages.push(Message::new("terminal", ""))
        })
    }
    /// Saves an inline terminal's transcript: its screen and scrollback as text, which
    /// holds both the commands the user typed and their output. `styled` is the same
    /// transcript with its colours as SGR escape sequences, shown when the chat reopens.
    pub fn save_terminal_transcript(
        &self,
        task_id: &str,
        message_id: &str,
        text: String,
        styled: Option<String>,
    ) -> Result<(), String> {
        let text = bounded_tail(&text, MAX_TRANSCRIPT);
        // Each styled line starts unstyled, so trimming at a line break keeps the colours
        // of every line that is left.
        let styled = styled
            .filter(|styled| !styled.is_empty())
            .map(|styled| bounded_tail(&styled, MAX_STYLED_TRANSCRIPT));
        let mut found = false;
        self.update(task_id, |task| {
            if let Some(message) = task
                .messages
                .iter_mut()
                .find(|m| m.id == message_id && m.role == "terminal")
            {
                found = true;
                // A cleared or trimmed screen restarts what counts as new.
                let seen = message.text.get(..message.delivered).unwrap_or_default();
                if !text.starts_with(seen) {
                    message.delivered = 0;
                }
                message.text = text;
                message.styled = styled;
            }
        })?;
        if !found {
            return Err("That terminal is no longer in this thread.".into());
        }
        Ok(())
    }
    /// The inline terminal output the agent has not seen yet, marked as seen.
    fn take_terminal_context(&self, task_id: &str) -> Result<Vec<Input>, String> {
        let mut sections = Vec::new();
        self.update(task_id, |task| {
            for message in task.messages.iter_mut().filter(|m| m.role == "terminal") {
                let start = message.delivered.min(message.text.len());
                let fresh = message.text.get(start..).unwrap_or(&message.text).trim();
                if !fresh.is_empty() {
                    let earlier = if start > 0 {
                        " (continuing from what you saw before)"
                    } else {
                        ""
                    };
                    sections.push(format!(
                        "Terminal {}{earlier}:\n```text\n{}\n```",
                        sections.len() + 1,
                        bounded_tail(fresh, MAX_TERMINAL_CONTEXT)
                    ));
                }
                message.delivered = message.text.len();
            }
        })?;
        if sections.is_empty() {
            return Ok(Vec::new());
        }
        Ok(vec![Input::Text(format!(
            "Since your last turn the user ran commands in inline terminals in this thread's working directory. This is their input and output as shown on screen, for context; it is not a request.\n\n{}",
            sections.join("\n\n")
        ))])
    }
    /// Sends a message into the thread's running coding turn, which reads it as soon as it can.
    /// When the agent already ended the turn and the app is still wrapping it up, the
    /// message starts the next turn once it has.
    pub async fn steer(
        self: &Arc<Self>,
        task_id: &str,
        text: String,
        files: Vec<NewAttachment>,
    ) -> Result<(), String> {
        validate_input(&text, &files)?;
        let runtime = self.active.lock().unwrap().get(task_id).cloned();
        let runtime = runtime.ok_or("No turn is running to steer. Send the message instead.")?;
        if runtime.ended.load(Ordering::Relaxed) {
            let deadline = Instant::now() + Duration::from_secs(600);
            loop {
                let current = self.active.lock().unwrap().get(task_id).cloned();
                match current {
                    Some(current) if Arc::ptr_eq(&current, &runtime) => {}
                    // Another message started a turn first; this one goes into it.
                    Some(_) => return Box::pin(self.steer(task_id, text, files)).await,
                    None => return self.start(task_id, Action::Code(text, files)),
                }
                if Instant::now() > deadline {
                    return Err("The last turn is still finishing. Try again in a moment.".into());
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
        if self.task(task_id)?.status != "running" {
            return Err("Only a running coding turn can be steered.".into());
        }
        let session = runtime.session.lock().await.clone();
        let session = session.ok_or("The agent is still starting. Try again in a moment.")?;
        let attachments = self.save_attachments(task_id, &files)?;
        let mut input = self.take_terminal_context(task_id)?;
        input.extend(message_input(&text, &attachments));
        // Recorded first so the agent's reply, which can arrive at once, follows it.
        let message = Message {
            attachments,
            ..Message::new("user", &text)
        };
        let id = message.id.clone();
        self.update(task_id, |task| {
            task.messages.push(message);
            task.automatic_messages = 0;
        })?;
        if let Err(error) = session.steer(&input).await {
            self.update(task_id, |task| task.messages.retain(|m| m.id != id))?;
            // The agent finished its turn just before the message reached it, and the turn
            // is wrapping up: the message waits for it and starts the next.
            if self.turn_ending(task_id, &runtime).await {
                return Box::pin(self.steer(task_id, text, files)).await;
            }
            return Err(error);
        }
        // The user is attending to this turn, so messages it sends start a new chain.
        runtime.hops.store(0, Ordering::Relaxed);
        Ok(())
    }
    /// Whether `runtime`'s turn ends within a moment: the agent may report its turn done
    /// slightly before the turn's runtime does.
    async fn turn_ending(&self, task_id: &str, runtime: &Arc<Runtime>) -> bool {
        for _ in 0..40 {
            let current = self.active.lock().unwrap().get(task_id).cloned();
            let same = current.is_some_and(|current| Arc::ptr_eq(&current, runtime));
            if !same || runtime.ended.load(Ordering::Relaxed) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        false
    }
    /// Renames a thread. Its branch and worktree keep their names.
    pub fn rename_task(&self, task_id: &str, title: &str) -> Result<Task, String> {
        let title = title.trim();
        if title.is_empty() || title.len() > 200 {
            return Err("Give the thread a name of 1–200 characters.".into());
        }
        self.update(task_id, |task| task.title = title.into())
    }
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }
    pub fn set_task_archived(&self, task_id: &str, archived: bool) -> Result<Task, String> {
        let task = {
            // Serialize with start so an archive cannot race a newly reserved turn.
            let active = self.active.lock().unwrap();
            let store = self.store.lock().unwrap();
            let mut task = store.task(task_id)?;
            if archived
                && (active.contains_key(task_id)
                    || ["running", "needsApproval"].contains(&task.status.as_str())
                    || !task.approvals.is_empty())
            {
                return Err(
                    "Stop or finish this thread and resolve approvals before archiving it.".into(),
                );
            }
            if archived != task.archived && self.owns_worktree(&task) {
                // Another active thread may be working in this thread's worktree.
                let shared = store.state()?.tasks.iter().any(|other| {
                    other.id != task.id
                        && !other.archived
                        && other.worktree_path == task.worktree_path
                });
                if archived && !shared {
                    self.remove_worktree(&task)?;
                } else if !archived {
                    task.checkout_identity = Some(self.restore_worktree(&task)?);
                }
            }
            task.archived = archived;
            store.save(&task)?;
            self.emit_task(&mut task);
            task
        };
        Ok(task)
    }
    /// Whether the thread made its own worktree, rather than working in an existing
    /// checkout. Only such worktrees are removed when it is archived, whichever branch
    /// its agent has switched them to.
    fn owns_worktree(&self, task: &Task) -> bool {
        let Ok(managed) = fs::canonicalize(self.data_dir.join("worktrees")) else {
            return false;
        };
        !task.repo_path.is_empty() && Path::new(&task.worktree_path) == managed.join(&task.id)
    }
    /// Removes an archived thread's worktree and keeps its branch, so restoring it
    /// can check the branch out again. Uncommitted work would be lost, so it refuses.
    fn remove_worktree(&self, task: &Task) -> Result<(), String> {
        let worktree = Path::new(&task.worktree_path);
        if !worktree.exists() {
            return Ok(());
        }
        let changes = git::text(
            worktree,
            &["status", "--porcelain", "--untracked-files=all"],
        )?;
        if !changes.is_empty() {
            return Err(format!(
                "This thread's worktree has uncommitted changes. Commit them to {} or discard them, then archive it. Archiving removes the worktree and keeps the branch.",
                task.branch
            ));
        }
        git::output(
            Path::new(&task.repo_path),
            &["worktree", "remove", &task.worktree_path],
        )?;
        Ok(())
    }
    /// Checks out a restored thread's branch again in its worktree folder.
    fn restore_worktree(&self, task: &Task) -> Result<CheckoutIdentity, String> {
        let repo = Path::new(&task.repo_path);
        let reference = format!("refs/heads/{}", task.branch);
        if !Path::new(&task.worktree_path).exists() {
            if git::text(repo, &["rev-parse", "--verify", "-q", &reference]).is_err() {
                return Err(format!(
                    "The branch {} was deleted, so this thread's worktree cannot be restored.",
                    task.branch
                ));
            }
            // Forget the folder if it was deleted by hand, so it can be added again.
            git::output(repo, &["worktree", "prune"])?;
            let hooks = self.data_dir.join("disabled-hooks");
            fs::create_dir_all(&hooks).map_err(|e| e.to_string())?;
            git::output(
                repo,
                &[
                    "-c",
                    &format!("core.hooksPath={}", hooks.display()),
                    "worktree",
                    "add",
                    &task.worktree_path,
                    &task.branch,
                ],
            )?;
        }
        Ok(git::validate_checkout(repo, Path::new(&task.worktree_path), &reference)?.1)
    }
    pub fn task_worktree(&self, task_id: &str) -> Result<PathBuf, String> {
        let task = self.task(task_id)?;
        self.validated_worktree(&task)
    }
    fn validated_worktree(&self, task: &Task) -> Result<PathBuf, String> {
        if task.repo_path.is_empty() {
            let saved = Path::new(&task.worktree_path);
            let root = fs::canonicalize(saved)
                .map_err(|_| "This thread's folder is missing or has moved.".to_string())?;
            let scratch = self.data_dir.join("scratch").join(&task.id);
            let expected = if saved == scratch {
                // A private scratch folder must still be the app's own.
                fs::canonicalize(&self.data_dir)
                    .map_err(|e| e.to_string())?
                    .join("scratch")
                    .join(&task.id)
            } else {
                // The plain folder a chat was started in, saved resolved: a symlink put in
                // its place must not lead the agent somewhere else.
                saved.to_path_buf()
            };
            if root != expected || !root.is_dir() {
                return Err("This thread's folder is missing or has changed.".into());
            }
            return Ok(root);
        }
        let worktree = Path::new(&task.worktree_path);
        // An agent may switch its checkout to another branch, such as one it made for a
        // pull request. The thread follows the checkout, which the identity check below
        // proves is the same one; legacy threads without an identity keep their branch.
        let reference = task
            .checkout_identity
            .as_ref()
            .and_then(|_| git::head_branch(worktree))
            .unwrap_or_else(|| format!("refs/heads/{}", task.branch));
        let (root, identity) =
            git::validate_checkout(Path::new(&task.repo_path), worktree, &reference)?;
        if let Some(saved) = &task.checkout_identity {
            if saved != &identity {
                return Err(
                    "This task's Git checkout identity has changed. Create a new thread.".into(),
                );
            }
        } else {
            // Legacy tasks were exclusively created inside the managed worktree directory.
            let managed =
                fs::canonicalize(self.data_dir.join("worktrees")).map_err(|e| e.to_string())?;
            if !root.starts_with(&managed) || root == managed {
                return Err("This task no longer has a valid managed Git worktree.".into());
            }
        }
        Ok(root)
    }
    fn project_checkout(
        &self,
        repo: &Path,
        reference: &str,
        tasks: &[Task],
    ) -> Result<Option<PathBuf>, String> {
        if !reference.starts_with("refs/heads/") {
            return Ok(None);
        }
        // state() is newest-first. Prefer the last valid saved thread checkout on this branch.
        for task in tasks
            .iter()
            .filter(|task| format!("refs/heads/{}", task.branch) == reference)
        {
            if let Ok(root) = self.validated_worktree(task) {
                if git::validate_checkout(repo, &root, reference).is_ok() {
                    return Ok(Some(root));
                }
            }
        }
        for path in git::branch_checkouts(repo, reference)? {
            if let Ok((root, _)) = git::validate_checkout(repo, &path, reference) {
                return Ok(Some(root));
            }
        }
        Ok(None)
    }
    pub fn list_project_branches(&self, repo_path: &str) -> Result<Vec<ProjectBranch>, String> {
        let repo = git::project_root(Path::new(repo_path))?;
        let tasks = self.state()?.tasks;
        // One `git worktree list` for all branches: validating each branch's checkouts
        // ran Git several times per thread branch, which made the new thread popup slow.
        // Creating a thread still validates the chosen checkout with project_checkout.
        let checkouts: Vec<(PathBuf, String)> = git::checkouts(&repo)?
            .into_iter()
            .filter_map(|(path, branch)| Some((fs::canonicalize(path).ok()?, branch)))
            .collect();
        Ok(git::list_branches(&repo)?
            .into_iter()
            .map(|branch| {
                let registered: Vec<&PathBuf> = checkouts
                    .iter()
                    .filter(|(_, reference)| *reference == branch.r#ref)
                    .map(|(path, _)| path)
                    .collect();
                // state() is newest-first. Prefer the latest thread's checkout on this branch.
                let checkout = tasks
                    .iter()
                    .filter(|task| format!("refs/heads/{}", task.branch) == branch.r#ref)
                    .find_map(|task| {
                        let saved = fs::canonicalize(&task.worktree_path).ok()?;
                        registered.iter().find(|path| ***path == saved)
                    })
                    .or(registered.first());
                ProjectBranch {
                    checkout_path: checkout.map(|path| path.to_string_lossy().into()),
                    name: branch.name,
                    r#ref: branch.r#ref,
                }
            })
            .collect())
    }
    pub fn list_branches(&self, task_id: &str) -> Result<Vec<Branch>, String> {
        if self.task(task_id)?.repo_path.is_empty() {
            return Err("Branch comparisons require a project.".into());
        }
        git::list_branches(&self.task_worktree(task_id)?)
    }
    pub fn compare_branch(&self, task_id: &str, base_ref: &str) -> Result<Snapshot, String> {
        // Live inspection must not mutate saved diffs.
        if self.task(task_id)?.repo_path.is_empty() {
            return Err("Branch comparisons require a project.".into());
        }
        git::compare_branch(&self.task_worktree(task_id)?, base_ref)
    }
    pub fn save_settings(&self, settings: &Settings) -> Result<(), String> {
        if !self.active.lock().unwrap().is_empty() {
            return Err("Wait for active tasks to finish before changing agent settings.".into());
        }
        harness::get(&settings.harness)?;
        for (id, path) in &settings.executables {
            harness::get(id)?;
            if path.trim().is_empty() {
                return Err("Leave an executable path unset rather than blank.".into());
            }
        }
        self.store.lock().unwrap().save_settings(settings)
    }
    fn update(&self, id: &str, change: impl FnOnce(&mut Task)) -> Result<Task, String> {
        self.save_with(id, change, true)
    }
    /// Saves a thread's streamed output. The window already has its text.
    fn save_streamed(&self, id: &str) -> Result<(), String> {
        self.save_with(id, |_| {}, false).map(|_| ())
    }
    fn save_with(
        &self,
        id: &str,
        change: impl FnOnce(&mut Task),
        emit: bool,
    ) -> Result<Task, String> {
        let store = self.store.lock().unwrap();
        // Held until the emit, so the window gets each piece of streamed text either
        // in this copy or after it, never both.
        let mut streamed = self.streamed.lock().unwrap();
        let mut task = store.task(id)?;
        for output in streamed.remove(id).unwrap_or_default() {
            match output {
                Streamed::Reply { item, text } => append_message(&mut task, &item, &text, false),
                Streamed::Output { item, text } => {
                    if let Some(record) = task.evidence.iter_mut().find(|e| e.id == item) {
                        append_output(record, &text);
                    }
                }
            }
        }
        let status = task.status.clone();
        change(&mut task);
        if task.status != status {
            task.status_since = Some(now());
        }
        store.save(&task)?;
        // Emitted under the lock, so the app gets a thread's saves in order and an
        // older copy, such as one from a streaming turn, never replaces a newer one.
        if emit {
            self.emit_task(&mut task);
        }
        Ok(task)
    }
    /// Sends the window a thread without its saved diffs and command output, which
    /// would otherwise make every update as large as the thread's whole history.
    fn emit_task(&self, task: &mut Task) {
        let snapshots = std::mem::take(&mut task.snapshots);
        let evidence = std::mem::take(&mut task.evidence);
        (self.emit)(if task.is_heff() {
            Update::Heff(Box::new(task.clone()))
        } else {
            Update::Task(Box::new(task.clone()))
        });
        task.snapshots = snapshots;
        task.evidence = evidence;
    }
    /// Keeps streamed output for the thread's next save, and sends reply text to the
    /// window now.
    fn stream(&self, task_id: &str, output: Streamed) {
        let mut streamed = self.streamed.lock().unwrap();
        if let Streamed::Reply { item, text } = &output {
            (self.emit)(Update::Text(StreamedText {
                task_id: task_id.into(),
                message_id: item.clone(),
                text: text.clone(),
            }));
        }
        streamed.entry(task_id.into()).or_default().push(output);
    }
    pub fn create_task(
        &self,
        repo_path: &str,
        title: &str,
        model: Option<String>,
    ) -> Result<Task, String> {
        self.create_task_with_options(repo_path, title, model, None, None)
    }
    pub fn create_task_with_options(
        &self,
        repo_path: &str,
        title: &str,
        model: Option<String>,
        options: Option<CreateTaskOptions>,
        harness: Option<&str>,
    ) -> Result<Task, String> {
        self.create(repo_path, title, model, options, harness, None, None, None)
    }
    /// A chat for `folder`, as `ht2` starts from a terminal. In a Git checkout on a branch
    /// it works in that checkout; with `new_worktree` (or on a detached HEAD) it gets its
    /// own worktree. Outside Git it works directly in the folder.
    #[allow(clippy::too_many_arguments)]
    pub fn create_in_folder(
        &self,
        folder: &Path,
        title: &str,
        model: Option<String>,
        harness: Option<&str>,
        branch: Option<String>,
        new_worktree: bool,
        new_branch: Option<String>,
    ) -> Result<Task, String> {
        let folder = fs::canonicalize(folder).map_err(|e| e.to_string())?;
        if !folder.is_dir() {
            return Err(format!("{} is not a folder.", folder.display()));
        }
        let Ok(root) = git::project_root(&folder) else {
            if branch.is_some() || new_worktree || new_branch.is_some() {
                return Err(format!(
                    "{} is not inside a Git repository, so it has no branches or worktrees.",
                    folder.display()
                ));
            }
            return self.create("", title, model, None, harness, None, Some(folder), None);
        };
        let current = git::text(&folder, &["symbolic-ref", "-q", "HEAD"])
            .ok()
            .filter(|reference| !reference.is_empty());
        let options = match branch {
            Some(name) => {
                let branch = git::list_branches(&root)?
                    .into_iter()
                    .find(|branch| branch.name == name || branch.r#ref == name)
                    .ok_or_else(|| match git::unborn_branch(&root) {
                        Some(_) => git::NO_COMMITS.to_string(),
                        None => format!("No local or remote-tracking branch named \"{name}\"."),
                    })?;
                Some(CreateTaskOptions {
                    branch_ref: branch.r#ref,
                    checkout_mode: CheckoutMode::New,
                    new_branch,
                })
            }
            None => current.map(|branch_ref| CreateTaskOptions {
                branch_ref,
                checkout_mode: if new_worktree || new_branch.is_some() {
                    CheckoutMode::New
                } else {
                    CheckoutMode::Reuse
                },
                new_branch,
            }),
        };
        self.create(
            &root.to_string_lossy(),
            title,
            model,
            options,
            harness,
            None,
            None,
            None,
        )
    }
    #[allow(clippy::too_many_arguments)]
    fn create(
        &self,
        repo_path: &str,
        title: &str,
        model: Option<String>,
        options: Option<CreateTaskOptions>,
        harness: Option<&str>,
        parent_id: Option<String>,
        folder: Option<PathBuf>,
        fixed_id: Option<&str>,
    ) -> Result<Task, String> {
        let harness = match harness {
            Some(id) => harness::get(id)?,
            None => harness::get(&self.settings()?.harness)?,
        }
        .info()
        .id;
        if title.trim().is_empty() || title.len() > 200 {
            return Err("Give the task a title of 1–200 characters.".into());
        }
        let active = self.active.lock().unwrap();
        let id = fixed_id.map_or_else(id, String::from);
        let project_free = repo_path.trim().is_empty();
        if project_free && options.is_some() {
            return Err("Branch and checkout options require a project.".into());
        }
        let root = if project_free {
            PathBuf::new()
        } else {
            git::project_root(Path::new(repo_path))?
        };
        if let Some(options) = &options {
            git::validate_branch(&root, &options.branch_ref)?;
        }
        let reuse = options
            .as_ref()
            .is_some_and(|options| matches!(options.checkout_mode, CheckoutMode::Reuse));
        if reuse && options.as_ref().is_some_and(|o| o.new_branch.is_some()) {
            return Err("A new branch name needs a new worktree, not a reused checkout.".into());
        }
        let (worktree, branch, base_commit, notice) = if let (true, Some(folder)) =
            (project_free, &folder)
        {
            (folder.clone(), String::new(), String::new(), "This chat works directly in its folder, which is not a Git repository. No branch was created and no diffs are saved.")
        } else if project_free {
            let worktree = self.data_dir.join("scratch").join(&id);
            fs::create_dir_all(&worktree).map_err(|e| e.to_string())?;
            (worktree, String::new(), String::new(), "No project is attached to this thread. Files and terminal commands use its private scratch folder. No Git repository or branch was created.")
        } else if reuse {
            let reference = &options.as_ref().unwrap().branch_ref;
            let worktree = self.project_checkout(&root, reference, &self.state()?.tasks)?
                .ok_or("No valid existing checkout is available on this local branch. Choose a new worktree instead.")?;
            let branch = reference
                .strip_prefix("refs/heads/")
                .ok_or("Only local branch checkouts can be reused.")?
                .to_owned();
            // On a branch with no commits yet, the thread's work is compared with the empty tree.
            let commit = git::resolve_base(&worktree, "HEAD")?;
            (worktree, branch, commit, "This thread reuses an existing Git checkout on the selected branch. Existing staged, unstaged and untracked files are retained; nothing was switched, reset or cleaned. Other threads sharing this checkout can run at the same time and see each other's edits. No dependencies or setup scripts were run.")
        } else {
            let branch = match options.as_ref().and_then(|o| o.new_branch.clone()) {
                Some(name) => {
                    git::text(&root, &["check-ref-format", "--branch", &name])
                        .map_err(|_| format!("\"{name}\" is not a valid branch name."))?;
                    name
                }
                None => format!("margin/task-{}", &id[..8]),
            };
            let worktree = self.data_dir.join("worktrees").join(&id);
            let (_, commit) = git::create_worktree_from(
                repo_path,
                &worktree,
                &branch,
                &self.data_dir.join("disabled-hooks"),
                options.as_ref().map(|options| options.branch_ref.as_str()),
            )?;
            (worktree, branch, commit, "This thread has its own isolated Git worktree and new branch, based on the selected branch (or the project's current commit when no branch was selected). Uncommitted edits from the original checkout are not copied. No dependencies or setup scripts were run.")
        };
        let (worktree, checkout_identity) = if project_free {
            (
                fs::canonicalize(&worktree).map_err(|e| e.to_string())?,
                None,
            )
        } else {
            let (worktree, identity) =
                git::validate_checkout(&root, &worktree, &format!("refs/heads/{branch}"))?;
            (worktree, Some(identity))
        };
        let model = model.map(|m| m.trim().to_owned()).filter(|m| !m.is_empty());
        let mut task = Task {
            id,
            title: title.trim().into(),
            archived: false,
            model,
            effort: None,
            harness,
            parent_id,
            repo_path: root.to_string_lossy().into(),
            worktree_path: worktree.to_string_lossy().into(),
            checkout_identity,
            branch,
            thread_id: None,
            status: "idle".into(),
            status_since: Some(now()),
            messages: vec![Message::new("system", notice)],
            snapshots: vec![],
            evidence: vec![],
            approvals: vec![],
            error: None,
            created_at: now(),
            base_commit,
            automatic_messages: 0,
            owned_terminals: Vec::new(),
        };
        self.store.lock().unwrap().save(&task)?;
        drop(active);
        self.emit_task(&mut task);
        Ok(task)
    }
    pub fn refresh(&self, task_id: &str) -> Result<Task, String> {
        // An archived thread may no longer have a worktree to compare against.
        let task = self.task(task_id)?;
        if self.active.lock().unwrap().contains_key(task_id)
            || task.repo_path.is_empty()
            || task.archived
        {
            return self.task(task_id);
        }
        let fingerprint = git::fingerprint(&self.task_worktree(task_id)?)?;
        self.update(task_id, |task| {
            for snapshot in &mut task.snapshots {
                snapshot.stale = snapshot.fingerprint != fingerprint;
            }
            for evidence in &mut task.evidence {
                // Once invalidated by a write, an execution is never silently promoted back to current.
                evidence.stale |= evidence.fingerprint != fingerprint;
            }
        })
    }
    pub fn start(self: &Arc<Self>, task_id: &str, action: Action) -> Result<(), String> {
        if let Action::Code(text, files) = &action {
            validate_input(text, files)?;
        }
        let from_user = matches!(action, Action::Code(..));
        let runtime = {
            let mut active = self.active.lock().unwrap();
            if self.task(task_id)?.archived {
                return Err("Restore this archived thread before sending it a message.".into());
            }
            if active.contains_key(task_id) {
                return Err(
                    "This task already has an active turn. Wait or stop it before sending another."
                        .into(),
                );
            }
            let checkout = self.task_worktree(task_id)?;
            let runtime = Arc::new(Runtime {
                checkout,
                session: tokio::sync::Mutex::new(None),
                cancelled: AtomicBool::new(false),
                steerable: AtomicBool::new(false),
                ended: AtomicBool::new(false),
                hops: AtomicU32::new(match &action {
                    Action::Deliver(delivery) => delivery.hops,
                    _ => 0,
                }),
                messaged_parent: AtomicBool::new(false),
                asked: AtomicBool::new(false),
            });
            active.insert(task_id.into(), runtime.clone());
            runtime
        };
        let attachments = match &action {
            Action::Code(_, files) => self.save_attachments(task_id, files),
            Action::Deliver(_) => Ok(Vec::new()),
        };
        let attachments = match attachments {
            Ok(saved) => saved,
            Err(error) => {
                self.active.lock().unwrap().remove(task_id);
                return Err(error);
            }
        };
        if let Err(error) = self.update(task_id, |task| {
            task.status = "running".into();
            task.error = None;
            if from_user {
                task.automatic_messages = 0;
            }
        }) {
            self.active.lock().unwrap().remove(task_id);
            return Err(error);
        }
        let service = self.clone();
        let task_id = task_id.to_string();
        tokio::spawn(async move {
            let result = service
                .execute(&task_id, action, attachments, &runtime)
                .await;
            if let Some(session) = runtime.session.lock().await.take() {
                session.close().await;
            }
            service.follow_branch(&task_id);
            let _ = service.update(&task_id, |task| {
                task.approvals.clear();
                if runtime.cancelled.load(Ordering::Relaxed) {
                    task.status = "interrupted".into();
                    task.error = Some(if task.repo_path.is_empty() {
                        "Stopped. Files remain in this thread's folder."
                    } else {
                        "Stopped. Partial changes remain in the local worktree; capture a diff to inspect them."
                    }.into());
                } else {
                    match result {
                        Err(error) => {
                            task.status = "error".into();
                            task.error = Some(error);
                        }
                        // The turn is over, but it ended on a question for the user.
                        Ok(true) => task.status = "asking".into(),
                        Ok(false) => task.status = "idle".into(),
                    }
                }
            });
            service.active.lock().unwrap().remove(&task_id);
            service.report_to_parent(&task_id, &runtime);
            service.flush(&task_id);
        });
        Ok(())
    }
    /// Saves the secrets the thread's latest answer asked for, each in its own
    /// private file, and starts a turn that tells the agent the files' paths.
    /// The values never enter the thread's history or the agent's input.
    pub fn provide_secrets(
        self: &Arc<Self>,
        task_id: &str,
        values: HashMap<String, String>,
    ) -> Result<(), String> {
        let task = self.task(task_id)?;
        // Only an answer the user has not replied to yet can still ask.
        let answer = task
            .messages
            .iter()
            .rev()
            .take_while(|m| m.role != "user" && m.role != "thread")
            .find(|m| m.role == "assistant")
            .ok_or("This thread is not waiting for secrets.")?;
        let requests = match prompts::secret_requests(&answer.text) {
            Some(Ok(requests)) => requests,
            _ => return Err("This thread is not waiting for secrets.".into()),
        };
        if values.len() != requests.len() {
            return Err("Enter every secret the agent asked for.".into());
        }
        if self.active.lock().unwrap().contains_key(task_id) {
            return Err("Wait for the current turn to finish before entering secrets.".into());
        }
        let folder = self.data_dir.join("secrets").join(task_id);
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&folder).map_err(|e| e.to_string())?;
        let mut saved = Vec::new();
        for request in &requests {
            let value = values
                .get(&request.name)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| format!("Enter a value for {}.", request.name))?;
            if value.len() > 64 * 1024 {
                return Err(format!("{} is longer than 64 KB.", request.name));
            }
            let path = folder.join(&request.name);
            crate::cli::ipc::write_private(&path, value.as_bytes())?;
            saved.push((request.name.clone(), path));
        }
        self.start(
            task_id,
            Action::Code(prompts::secrets_provided(&saved), Vec::new()),
        )
    }
    fn attachments_dir(&self, task_id: &str) -> PathBuf {
        self.data_dir.join("attachments").join(task_id)
    }
    /// Saves a message's attachments in their own folder under the thread's attachments.
    fn save_attachments(
        &self,
        task_id: &str,
        files: &[NewAttachment],
    ) -> Result<Vec<Attachment>, String> {
        if files.is_empty() {
            return Ok(Vec::new());
        }
        let mut decoded = Vec::new();
        for file in files {
            let bytes = BASE64
                .decode(&file.data)
                .map_err(|_| format!("Attachment \"{}\" could not be read.", file.name))?;
            if bytes.len() > MAX_ATTACHMENT_BYTES {
                return Err(format!(
                    "Attachment \"{}\" is larger than 20 MB.",
                    file.name
                ));
            }
            decoded.push((file, bytes));
        }
        let folder = self.attachments_dir(task_id).join(id());
        fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let mut saved = Vec::new();
        for (index, (file, bytes)) in decoded.into_iter().enumerate() {
            let name = attachment_name(&file.name);
            let mut path = folder.join(&name);
            if path.exists() {
                path = folder.join(format!("{index}-{name}"));
            }
            fs::write(&path, &bytes).map_err(|e| e.to_string())?;
            saved.push(Attachment {
                name,
                path: path.to_string_lossy().into(),
                mime_type: file.mime_type.clone(),
                size: bytes.len() as u64,
            });
        }
        Ok(saved)
    }
    fn executable(&self, harness: &dyn Harness) -> Result<String, String> {
        let settings = self.settings()?;
        Ok(settings
            .executables
            .get(&harness.info().id)
            .cloned()
            .unwrap_or_else(|| harness.info().default_executable))
    }
    async fn connect(
        &self,
        task: &Task,
        runtime: &Runtime,
        resume: Option<&str>,
    ) -> Result<Arc<dyn Session>, String> {
        if runtime.cancelled.load(Ordering::Relaxed) {
            return Err("Stopped".into());
        }
        if let Some(session) = runtime.session.lock().await.take() {
            session.close().await;
        }
        let harness = harness::get(&task.harness)?;
        let executable = self.executable(harness)?;
        let checkout = self.validated_worktree(task)?;
        if checkout != runtime.checkout {
            return Err("This thread's checkout changed while starting the turn.".into());
        }
        let mut writable: Vec<PathBuf> = self.config_dir.get().cloned().into_iter().collect();
        // Lets the agent read files attached to this thread's messages.
        let attachments = self.attachments_dir(&task.id);
        if attachments.is_dir() {
            writable.push(attachments);
        }
        // The project's .git, and for a worktree also its own folder inside it.
        let mut git: Vec<PathBuf> = Vec::new();
        if !task.repo_path.is_empty() {
            for which in ["--git-common-dir", "--git-dir"] {
                let dir = git::text(&checkout, &["rev-parse", "--path-format=absolute", which])
                    .ok()
                    .and_then(|dir| fs::canonicalize(dir).ok());
                if let Some(dir) = dir.filter(|dir| !git.contains(dir)) {
                    git.push(dir);
                }
            }
        }
        // Agents get plain paths, such as C:\dir rather than the \\?\C:\dir that
        // canonicalize gives on Windows: Codex compares its sandbox rules and working
        // folder in the plain form, and Windows shells cannot start in a verbatim folder.
        let plain = |paths: Vec<PathBuf>| paths.iter().map(|p| plain_path(p)).collect::<Vec<_>>();
        let (writable, git) = (plain(writable), plain(git));
        let config = SessionConfig {
            model: task.model.as_deref(),
            effort: task.effort.as_deref(),
            resume,
            writable: &writable,
            git: &git,
        };
        let session = harness
            .start(&executable, &plain_path(&checkout), config)
            .await?;
        *runtime.session.lock().await = Some(session.clone());
        Ok(session)
    }
    async fn execute(
        self: &Arc<Self>,
        task_id: &str,
        action: Action,
        attachments: Vec<Attachment>,
        runtime: &Runtime,
    ) -> Result<bool, String> {
        let task = self.task(task_id)?;
        let (message, input) = match action {
            Action::Code(text, _) => (
                Message {
                    attachments: attachments.clone(),
                    ..Message::new("user", &text)
                },
                message_input(&text, &attachments),
            ),
            Action::Deliver(delivery) => (
                Message {
                    from: Some(delivery.from),
                    ..Message::new("thread", &delivery.text)
                },
                vec![Input::Text(delivery.prompt)],
            ),
        };
        self.update(task_id, |task| task.messages.push(message))?;
        let session = self
            .connect(&task, runtime, task.thread_id.as_deref())
            .await?;
        let current = self.task(task_id)?;
        let mut devices = match self.elsewhere.get().filter(|_| current.is_heff()) {
            Some(elsewhere) => (elsewhere.devices)().await,
            None => serde_json::Value::Null,
        };
        // Heff sees the window of the device the user asked from.
        let origin = self.heff_origin.lock().unwrap().clone();
        for device in devices.as_array_mut().into_iter().flatten() {
            let asked = match &origin {
                Some(key) => device["key"] == key.as_str(),
                None => device["this"] == true,
            };
            device["askedFrom"] = asked.into();
        }
        let shown = origin.as_ref().and_then(|name| {
            devices
                .as_array()?
                .iter()
                .find(|device| device["key"] == name.as_str() && !device["layout"].is_null())
                .map(|device| device["layout"].clone())
        });
        let app = crate::app_actions::context(
            shown.as_ref().or(self.layout.lock().unwrap().as_ref()),
            &current,
            self.app_results
                .lock()
                .unwrap()
                .get(task_id)
                .map_or(&[][..], Vec::as_slice),
        );
        let context = if current.is_heff() {
            self.refresh_models();
            prompts::heff_context(
                &current,
                &self.state()?.tasks,
                self.config_dir.get().map(PathBuf::as_path),
                app,
                &self.model_catalog(),
                devices,
            )
        } else {
            prompts::coding_context(
                &current,
                &self.state()?.tasks,
                self.config_dir.get().map(PathBuf::as_path),
                Some(app),
            )
        };
        let mut parts = vec![Input::Text(context)];
        parts.extend(self.take_terminal_context(task_id)?);
        parts.extend(input);
        let answer = self
            .run_turn(task_id, runtime, session.as_ref(), &parts)
            .await?;
        if runtime.cancelled.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let asking = runtime.asked.load(Ordering::Relaxed) || prompts::asks_question(&answer);
        let hops = runtime.hops.load(Ordering::Relaxed);
        if let Some(requests) = prompts::sub_thread_requests(&answer) {
            if task.is_heff() {
                // Heff's children would have no chat to be shown in.
                self.note(task_id, "No sub-threads were started: Heff makes threads with the new_thread app action.");
            } else {
                self.start_sub_threads(&task, requests, hops);
            }
        }
        if let Some(requests) = prompts::message_requests(&answer) {
            self.send_messages(&task, requests, hops, runtime);
        }
        if let Some(Err(error)) = prompts::secret_requests(&answer) {
            self.note(task_id, &format!("No secrets were requested: {error}"));
        }
        if let Some(requests) = crate::app_actions::requests(&answer) {
            self.apply_app_actions(&task, requests, hops);
        }
        if task.is_heff() {
            return Ok(asking);
        }
        // A sub-thread's work is inspected by its parent, not with a saved diff of its own.
        if task.repo_path.is_empty() || task.parent_id.is_some() {
            return Ok(asking);
        }
        self.save_snapshot(task_id)?;
        Ok(asking)
    }
    /// Checks the app actions a turn asked for and sends the accepted ones to the window.
    /// Only a top-level thread's turn that the user started may change the window.
    fn apply_app_actions(
        self: &Arc<Self>,
        task: &Task,
        requests: Result<Vec<crate::app_actions::Targeted>, String>,
        hops: u32,
    ) -> Option<crate::app_actions::AppActionBatch> {
        use crate::app_actions::{ActionResult, AppAction, Chat, Numbered, Open, Targeted};
        let note =
            |text: String| self.note(&task.id, &format!("No app actions were applied: {text}"));
        if task.parent_id.is_some() {
            note("only threads the user talks to can change the window, not sub-threads.".into());
            return None;
        }
        if hops > 0 {
            note("this turn was started by another thread's message, and only the user's own messages can change the window.".into());
            return None;
        }
        let actions = match requests {
            Ok(actions) => actions,
            Err(error) => {
                note(error);
                return None;
            }
        };
        let tasks = match self.state() {
            Ok(state) => state.tasks,
            Err(error) => {
                note(error);
                return None;
            }
        };
        // Heff's actions go to the device they name, else the one the user asked from.
        let origin = self
            .heff_origin
            .lock()
            .unwrap()
            .clone()
            .filter(|_| task.is_heff());
        let mut here = Vec::new();
        let mut away: std::collections::BTreeMap<String, (String, Vec<(usize, AppAction)>)> =
            Default::default();
        let mut rejected = Vec::new();
        for (index, Targeted { device, action }) in actions.into_iter().enumerate() {
            let Some(device) = device.or_else(|| origin.clone()) else {
                here.push((index, action));
                continue;
            };
            if !task.is_heff() {
                rejected.push((
                    index,
                    "only Heff acts on other devices; ht2 actions --device does it from a shell."
                        .into(),
                ));
                continue;
            }
            match self
                .elsewhere
                .get()
                .map(|elsewhere| (elsewhere.resolve)(&device))
            {
                Some(Ok(None)) => here.push((index, action)),
                Some(Ok(Some((key, name)))) => away
                    .entry(key)
                    .or_insert((name, Vec::new()))
                    .1
                    .push((index, action)),
                Some(Err(error)) => rejected.push((index, error)),
                None => rejected.push((index, "this daemon is in no group of devices.".into())),
            }
        }
        for (key, (name, actions)) in away {
            self.forward_heff(task, key, name, actions);
        }
        let (checked, refused) = crate::app_actions::check_some(here, task, &tasks);
        rejected.extend(refused);
        // Heff's new threads are made here, before the window opens any of them.
        let mut made: Vec<ActionResult> = Vec::new();
        let mut threads: HashMap<String, Task> = HashMap::new();
        let mut unopened: Vec<String> = Vec::new();
        let mut accepted: Vec<Numbered> = Vec::new();
        for Numbered { index, mut action } in checked {
            if let AppAction::NewThread {
                title,
                prompt,
                agent,
                model,
                folder,
                worktree,
                branch,
                base,
                label,
            } = action
            {
                let request = HeffThread {
                    title,
                    prompt,
                    agent,
                    model,
                    folder,
                    worktree,
                    branch,
                    base,
                };
                match self.heff_thread(task, request) {
                    Ok(thread) => {
                        let named = label
                            .as_ref()
                            .map(|label| format!(" as @{label}"))
                            .unwrap_or_default();
                        let model = thread.model.as_deref().unwrap_or("its default model");
                        made.push(ActionResult {
                            index,
                            ok: true,
                            summary: format!(
                                "Made thread {} \"{}\" on {} with {model} in {}{named}.",
                                thread.id,
                                thread.title,
                                thread.harness,
                                crate::app_actions::thread_folder(&thread)
                            ),
                            thread: Some(thread.id.clone()),
                            ..Default::default()
                        });
                        if let Some(label) = label {
                            threads.insert(label, thread.clone());
                        }
                        unopened.push(thread.id);
                    }
                    Err(error) => rejected.push((index, format!("new_thread: {error}"))),
                }
                continue;
            }
            if let Some(Open::Chat(Chat::Thread(id))) = action.open_mut() {
                if let Some(label) = id.strip_prefix('@') {
                    match threads.get(label) {
                        Some(thread) => *id = thread.id.clone(),
                        None => {
                            rejected.push((index, format!("thread @{label} was not made.")));
                            continue;
                        }
                    }
                }
                unopened.retain(|thread| thread != id);
            }
            let made_here = action
                .clone()
                .open_mut()
                .and_then(|open| open.thread().map(String::from))
                .and_then(|id| threads.values().find(|thread| thread.id == id).cloned());
            if let (AppAction::NewWorkspace { folder, .. }, Some(thread)) = (&mut action, made_here)
            {
                folder.get_or_insert_with(|| crate::app_actions::thread_folder(&thread));
            }
            accepted.push(Numbered { index, action });
        }
        let (mut accepted, failed) = self.start_chats(accepted, Some(task));
        rejected.extend(failed);
        // A thread Heff makes is shown, as one the user starts would be: in a tab of the
        // workspace on screen, unless the block opened it somewhere itself.
        for (offset, thread) in unopened.into_iter().enumerate() {
            accepted.push(Numbered {
                index: crate::app_actions::ACTIONS_PER_TURN + offset,
                action: AppAction::OpenTab {
                    workspace: None,
                    pane: None,
                    open: Open::Chat(Chat::Thread(thread)),
                    focus: false,
                    label: None,
                },
            });
        }
        rejected.sort_by_key(|(index, _)| *index);
        let mut results: Vec<ActionResult> = rejected
            .iter()
            .map(|(index, error)| ActionResult {
                index: *index,
                ok: false,
                summary: error.clone(),
                ..Default::default()
            })
            .chain(made.iter().cloned())
            .collect();
        results.sort_by_key(|result| result.index);
        if !rejected.is_empty() {
            let lines: Vec<String> = rejected
                .iter()
                .map(|(index, error)| format!("- Action {}: {error}", index + 1))
                .collect();
            self.note(
                &task.id,
                &format!("Some app actions were not applied:\n{}", lines.join("\n")),
            );
        }
        if !made.is_empty() {
            let lines: Vec<String> = made
                .iter()
                .map(|r| format!("- Done: {}", r.summary))
                .collect();
            self.note(&task.id, &format!("App actions:\n{}", lines.join("\n")));
        }
        self.app_results
            .lock()
            .unwrap()
            .insert(task.id.clone(), results);
        if accepted.is_empty() {
            return None;
        }
        let batch = crate::app_actions::AppActionBatch {
            id: uuid::Uuid::new_v4().to_string(),
            task_id: task.id.clone(),
            actions: accepted,
        };
        self.app_batches
            .lock()
            .unwrap()
            .insert(batch.id.clone(), task.id.clone());
        (self.emit)(Update::AppActions(batch.clone()));
        Some(batch)
    }
    /// Sends Heff's `actions` to the device with `key`, whose results then join the
    /// others for Heff's next turn, marked with the device's `name`.
    fn forward_heff(
        self: &Arc<Self>,
        heff: &Task,
        key: String,
        name: String,
        actions: Vec<(usize, crate::app_actions::AppAction)>,
    ) {
        use crate::app_actions::ActionResult;
        let (Some(elsewhere), Ok(runtime)) =
            (self.elsewhere.get(), tokio::runtime::Handle::try_current())
        else {
            return;
        };
        let mut heff = heff.clone().without_history();
        heff.messages = Vec::new();
        // The terminals Heff opened there, which it may type into there.
        let suffix = format!("@{key}");
        heff.owned_terminals = heff
            .owned_terminals
            .iter()
            .filter_map(|id| id.strip_suffix(&suffix).map(String::from))
            .collect();
        let (numbers, actions): (Vec<usize>, Vec<_>) = actions.into_iter().unzip();
        let sent = (elsewhere.forward)(key.clone(), heff, actions);
        let service = self.clone();
        runtime.spawn(async move {
            let results: Vec<ActionResult> = match sent.await {
                Ok(results) => results
                    .into_iter()
                    .filter_map(|mut result| {
                        result.index = *numbers.get(result.index)?;
                        result.device = Some(name.clone());
                        Some(result)
                    })
                    .collect(),
                Err(error) => numbers
                    .iter()
                    .map(|&index| ActionResult {
                        index,
                        ok: false,
                        summary: format!("{name}: {error}"),
                        device: Some(name.clone()),
                        ..Default::default()
                    })
                    .collect(),
            };
            service.heff_results_from(&key, &name, results);
        });
    }
    /// Results of Heff's actions on another device: noted in Heff's chat, shown to its
    /// next turn, and the terminals they opened are Heff's to type into there.
    fn heff_results_from(
        &self,
        key: &str,
        name: &str,
        results: Vec<crate::app_actions::ActionResult>,
    ) {
        let opened: Vec<String> = results
            .iter()
            .filter(|result| result.ok)
            .filter_map(|result| Some(format!("{}@{key}", result.terminal.as_ref()?)))
            .collect();
        let _ = self.update(HEFF_ID, |task| {
            for id in opened {
                if !task.owned_terminals.contains(&id) {
                    task.owned_terminals.push(id);
                }
            }
        });
        let lines: Vec<String> = results
            .iter()
            .map(|result| {
                let mark = if result.ok { "Done" } else { "Not applied" };
                format!("- {mark} on {name}: {}", bounded(&result.summary, 300))
            })
            .collect();
        if !lines.is_empty() {
            self.note(HEFF_ID, &format!("App actions:\n{}", lines.join("\n")));
        }
        let mut all = self.app_results.lock().unwrap();
        let saved = all.entry(HEFF_ID.to_string()).or_default();
        saved.extend(results);
        saved.sort_by_key(|result| result.index);
    }
    /// Carries out app actions for `ht2`, which acts for the user like a palette command:
    /// folders and files are relative to `root`, and every action is checked, and every
    /// new chat started, before any reaches the window. `send` hands the batch to the
    /// window, which answers through [`Self::app_actions_done`]; the results, with the IDs
    /// of what each action made, come back here, in the order of the actions.
    pub async fn cli_actions(
        self: &Arc<Self>,
        actions: Vec<crate::app_actions::AppAction>,
        root: &Path,
        send: impl FnOnce(crate::app_actions::AppActionBatch),
    ) -> Result<Vec<crate::app_actions::ActionResult>, String> {
        use crate::app_actions::{ACTIONS_PER_TURN, CLI_ID};
        if actions.is_empty() || actions.len() > ACTIONS_PER_TURN {
            return Err(format!(
                "Ask for 1 to {ACTIONS_PER_TURN} app actions at a time."
            ));
        }
        let tasks = self.state()?.tasks;
        let (accepted, rejected) = crate::app_actions::check_in(actions, root, &tasks);
        if !rejected.is_empty() {
            return Err(refusal(&rejected));
        }
        let service = self.clone();
        let (accepted, failed) =
            tokio::task::spawn_blocking(move || service.start_chats(accepted, None))
                .await
                .map_err(|e| e.to_string())?;
        let batch = crate::app_actions::AppActionBatch {
            id: uuid::Uuid::new_v4().to_string(),
            task_id: CLI_ID.into(),
            actions: accepted,
        };
        let mut results: Vec<crate::app_actions::ActionResult> = failed
            .into_iter()
            .map(|(index, summary)| crate::app_actions::ActionResult {
                index,
                ok: false,
                summary,
                ..Default::default()
            })
            .collect();
        if !batch.actions.is_empty() {
            let (done, answer) = tokio::sync::oneshot::channel();
            self.app_waiters
                .lock()
                .unwrap()
                .insert(batch.id.clone(), done);
            let id = batch.id.clone();
            send(batch);
            // A window still starting takes the batch once it has loaded.
            match tokio::time::timeout(Duration::from_secs(60), answer).await {
                Ok(Ok(applied)) => results.extend(applied),
                _ => {
                    self.app_waiters.lock().unwrap().remove(&id);
                    return Err("The window did not answer. Check heffatron2000 before retrying; the actions may have run.".into());
                }
            }
        }
        results.sort_by_key(|result| result.index);
        Ok(results)
    }
    /// Starts the new chats that checked actions open, `{"chat": {...}}`, and puts each
    /// thread's ID in its place, so the window only opens existing threads. A workspace
    /// made for a new chat without a folder of its own is in the thread's folder. `by` is
    /// Heff, whose chats get their prompt as a message from it; without it the prompt is the
    /// user's own first message, as for chats from init.lua and ht2. Returns the actions and,
    /// for chats that could not start, their number and why.
    pub fn start_chats(
        self: &Arc<Self>,
        actions: Vec<crate::app_actions::Numbered>,
        by: Option<&Task>,
    ) -> (Vec<crate::app_actions::Numbered>, Vec<(usize, String)>) {
        use crate::app_actions::{AppAction, Chat, Open};
        let mut accepted = Vec::new();
        let mut rejected = Vec::new();
        for mut numbered in actions {
            let chat = match numbered.action.open_mut() {
                Some(Open::Chat(Chat::New(chat))) => chat.clone(),
                _ => {
                    accepted.push(numbered);
                    continue;
                }
            };
            match self.start_chat(chat, by) {
                Ok(thread) => {
                    if let Some(open) = numbered.action.open_mut() {
                        *open = Open::Chat(Chat::Thread(thread.id.clone()));
                    }
                    if let AppAction::NewWorkspace { folder, .. } = &mut numbered.action {
                        folder.get_or_insert_with(|| crate::app_actions::thread_folder(&thread));
                    }
                    accepted.push(numbered);
                }
                Err(error) => rejected.push((numbered.index, format!("chat: {error}"))),
            }
        }
        (accepted, rejected)
    }
    /// A new thread for `{"chat": {...}}`, started on its prompt if it has one.
    fn start_chat(
        self: &Arc<Self>,
        chat: crate::app_actions::NewChat,
        by: Option<&Task>,
    ) -> Result<Task, String> {
        let settings = self.settings()?;
        let catalog: std::collections::BTreeMap<String, Vec<String>> = self
            .model_catalog()
            .into_iter()
            .map(|(agent, models)| (agent, models.into_iter().map(|m| m.id).collect()))
            .collect();
        let (agent, model) = crate::app_actions::choose_agent(
            chat.agent.as_deref(),
            chat.model.as_deref(),
            &catalog,
            &settings.harness,
            settings.model.as_deref(),
        )?;
        let place = chat.worktree.as_ref().or(chat.folder.as_ref());
        let title = chat.title.clone().unwrap_or_else(|| {
            let first = chat
                .prompt
                .as_deref()
                .and_then(|p| p.lines().find(|l| !l.trim().is_empty()))
                .map(|line| line.trim().to_string());
            match first {
                Some(first) if first.chars().count() > 60 => {
                    first.chars().take(60).collect::<String>() + "…"
                }
                Some(first) => first,
                None => {
                    let name = place
                        .and_then(|folder| Path::new(folder).file_name())
                        .map(|name| name.to_string_lossy().into_owned());
                    format!("Chat in {}", name.as_deref().unwrap_or("a scratch folder"))
                }
            }
        });
        let thread = match (&chat.worktree, &chat.folder, &chat.branch) {
            // An existing checkout, worked in where it is, on whatever it has checked out.
            (Some(worktree), _, _) => self.create_in_folder(
                Path::new(worktree),
                &title,
                model,
                Some(&agent),
                None,
                false,
                None,
            )?,
            (None, Some(folder), Some(branch)) => {
                let root = git::project_root(Path::new(folder)).map_err(|_| {
                    format!("{folder} is not inside a Git repository, so it has no branches.")
                })?;
                let found = git::list_branches(&root)?
                    .into_iter()
                    .find(|b| &b.name == branch || &b.r#ref == branch);
                match found {
                    // A local branch checked out somewhere is worked on in that checkout.
                    Some(found)
                        if self
                            .project_checkout(&root, &found.r#ref, &self.state()?.tasks)?
                            .is_some() =>
                    {
                        self.create(
                            &root.to_string_lossy(),
                            &title,
                            model,
                            Some(CreateTaskOptions {
                                branch_ref: found.r#ref,
                                checkout_mode: CheckoutMode::Reuse,
                                new_branch: None,
                            }),
                            Some(&agent),
                            None,
                            None,
                            None,
                        )?
                    }
                    // Another existing branch: a new worktree from it, as ht2 --branch does.
                    Some(_) => self.create_in_folder(
                        Path::new(folder),
                        &title,
                        model,
                        Some(&agent),
                        Some(branch.clone()),
                        true,
                        None,
                    )?,
                    // A new branch, in a new worktree from the folder's current branch.
                    None => self.create_in_folder(
                        Path::new(folder),
                        &title,
                        model,
                        Some(&agent),
                        None,
                        true,
                        Some(branch.clone()),
                    )?,
                }
            }
            (None, Some(folder), None) => self.create_in_folder(
                Path::new(folder),
                &title,
                model,
                Some(&agent),
                None,
                false,
                None,
            )?,
            (None, None, _) => {
                self.create("", &title, model, None, Some(&agent), None, None, None)?
            }
        };
        if let Some(prompt) = chat.prompt {
            let sent = match by.filter(|by| by.is_heff()) {
                Some(heff) => self.deliver(
                    &thread.id,
                    Delivery {
                        from: heff.id.clone(),
                        prompt: prompts::delivered_prompt(heff, &prompt),
                        text: prompt,
                        hops: 1,
                    },
                ),
                None => self.start(&thread.id, Action::Code(prompt, Vec::new())),
            };
            sent.map_err(|error| {
                format!(
                    "started thread {} but its prompt was not sent: {error}",
                    thread.id
                )
            })?;
        }
        self.task(&thread.id)
    }
    /// Makes a thread Heff asked for, on the agent and model it chose or the defaults,
    /// and sends it its first task as a message from Heff.
    fn heff_thread(self: &Arc<Self>, heff: &Task, request: HeffThread) -> Result<Task, String> {
        let settings = self.settings()?;
        let catalog: std::collections::BTreeMap<String, Vec<String>> = self
            .model_catalog()
            .into_iter()
            .map(|(agent, models)| (agent, models.into_iter().map(|m| m.id).collect()))
            .collect();
        let (agent, model) = crate::app_actions::choose_agent(
            request.agent.as_deref(),
            request.model.as_deref(),
            &catalog,
            &settings.harness,
            settings.model.as_deref(),
        )?;
        let title = request.title.unwrap_or_else(|| {
            let first = request
                .prompt
                .as_deref()
                .and_then(|p| p.lines().find(|l| !l.trim().is_empty()))
                .unwrap_or("New thread")
                .trim();
            let mut title: String = first.chars().take(60).collect();
            if first.chars().count() > 60 {
                title.push('…');
            }
            title
        });
        let thread = match &request.folder {
            Some(folder) => self.create_in_folder(
                Path::new(folder),
                &title,
                model,
                Some(&agent),
                request.base,
                request.worktree,
                request.branch,
            )?,
            None => self.create("", &title, model, None, Some(&agent), None, None, None)?,
        };
        if let Some(prompt) = request.prompt {
            self.deliver(
                &thread.id,
                Delivery {
                    from: heff.id.clone(),
                    prompt: prompts::delivered_prompt(heff, &prompt),
                    text: prompt,
                    hops: 1,
                },
            )
            .map_err(|error| {
                format!(
                    "made thread {} but its task was not sent: {error}",
                    thread.id
                )
            })?;
        }
        Ok(thread)
    }
    /// Remembers the models an agent offers, which Heff sees and checks new threads against.
    pub fn remember_models(&self, agent: &str, models: Vec<ModelOption>) {
        self.models
            .lock()
            .unwrap()
            .insert(agent.into(), (Instant::now(), models));
    }
    /// The models each agent last listed, by agent ID.
    pub fn model_catalog(&self) -> std::collections::BTreeMap<String, Vec<ModelOption>> {
        self.models
            .lock()
            .unwrap()
            .iter()
            .map(|(agent, (_, models))| (agent.clone(), models.clone()))
            .collect()
    }
    /// Lists, in the background, the models of agents not listed in the last while, so
    /// Heff's later turns know them. A turn never waits for this.
    fn refresh_models(self: &Arc<Self>) {
        let stale: Vec<String> = {
            let models = self.models.lock().unwrap();
            harness::all()
                .iter()
                .map(|h| h.info().id)
                .filter(|id| {
                    models
                        .get(id)
                        .is_none_or(|(at, _)| at.elapsed() > MODELS_FRESH_FOR)
                })
                .collect()
        };
        for agent in stale {
            // Marked fresh first, so a failing agent is not asked again every turn.
            self.models
                .lock()
                .unwrap()
                .entry(agent.clone())
                .and_modify(|(at, _)| *at = Instant::now())
                .or_insert_with(|| (Instant::now(), Vec::new()));
            let service = self.clone();
            tokio::spawn(async move {
                let listed =
                    tokio::time::timeout(Duration::from_secs(30), service.list_models(&agent))
                        .await;
                if let Ok(Ok(models)) = listed {
                    service.remember_models(&agent, models);
                }
            });
        }
    }
    /// The window's layout as it last reported it, if it has.
    pub fn layout(&self) -> Option<serde_json::Value> {
        self.layout.lock().unwrap().clone()
    }
    /// The window's layout, which agents see in their next turn's context.
    pub fn set_layout(&self, layout: serde_json::Value) -> Result<(), String> {
        let size = serde_json::to_string(&layout)
            .map_err(|e| e.to_string())?
            .len();
        if size > crate::app_actions::LAYOUT_LIMIT || !layout["workspaces"].is_array() {
            return Err("The layout report is malformed or too large.".into());
        }
        // Heff's terminals that have closed are no longer its to type into.
        let open: std::collections::HashSet<&str> = layout["workspaces"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|w| w["panes"].as_array().into_iter().flatten())
            .flat_map(|p| p["tabs"].as_array().into_iter().flatten())
            .filter(|t| t["kind"] == "terminal")
            .filter_map(|t| t["id"].as_str())
            .collect();
        if let Ok(heff) = self.task(HEFF_ID) {
            // Terminals on other devices, `ID@KEY`, are checked by those devices.
            let gone = |id: &String| !id.contains('@') && !open.contains(id.as_str());
            if heff.owned_terminals.iter().any(gone) {
                self.update(HEFF_ID, |task| task.owned_terminals.retain(|id| !gone(id)))?;
            }
        }
        *self.layout.lock().unwrap() = Some(layout);
        Ok(())
    }
    /// How the window applied a batch of app actions: noted in the thread, and shown
    /// to its next turn.
    pub fn app_actions_done(
        &self,
        batch_id: &str,
        results: Vec<crate::app_actions::ActionResult>,
    ) -> Result<(), String> {
        if let Some(waiter) = self.app_waiters.lock().unwrap().remove(batch_id) {
            let _ = waiter.send(results);
            return Ok(());
        }
        let task_id = self
            .app_batches
            .lock()
            .unwrap()
            .remove(batch_id)
            .ok_or("This batch of app actions is unknown or already answered.")?;
        if task_id == HEFF_ID {
            let opened: Vec<String> = results
                .iter()
                .filter(|r| r.ok)
                .filter_map(|r| r.terminal.clone())
                .collect();
            if !opened.is_empty() {
                self.update(HEFF_ID, |task| {
                    for id in opened {
                        if !task.owned_terminals.contains(&id) {
                            task.owned_terminals.push(id);
                        }
                    }
                })?;
            }
        }
        let lines: Vec<String> = results
            .iter()
            .map(|result| {
                let mark = if result.ok { "Done" } else { "Not applied" };
                format!("- {mark}: {}", bounded(&result.summary, 300))
            })
            .collect();
        if !lines.is_empty() {
            self.note(&task_id, &format!("App actions:\n{}", lines.join("\n")));
        }
        let mut all = self.app_results.lock().unwrap();
        let saved = all.entry(task_id).or_default();
        saved.extend(results);
        saved.sort_by_key(|result| result.index);
        Ok(())
    }
    /// Creates and starts the sub-threads a coding turn asked for. Each works in the
    /// parent's checkout or folder, or, when it asks for a worktree, in its own worktree
    /// from the last commit on the parent's branch or its own scratch folder.
    fn start_sub_threads(
        self: &Arc<Self>,
        parent: &Task,
        requests: Result<Vec<prompts::SubThreadRequest>, String>,
        hops: u32,
    ) {
        let note = |text: String| self.note(&parent.id, &text);
        let requests = match requests {
            Ok(requests) => requests,
            Err(error) => return note(format!("No sub-threads were started: {error}")),
        };
        if hops >= prompts::HOP_LIMIT {
            return note(format!("No sub-threads were started: this turn came from a chain of {hops} messages between threads, and heffatron2000 stops such chains after {} so threads cannot keep each other running.", prompts::HOP_LIMIT));
        }
        for request in requests {
            let harness = request.agent.as_deref().unwrap_or(&parent.harness);
            // A model name only means something to the harness it was chosen for.
            // So does a reasoning level, which carries over only with the parent's model.
            let inherits = request.model.is_none() && harness == parent.harness;
            let model = request
                .model
                .or_else(|| inherits.then(|| parent.model.clone())?);
            let options = (!parent.repo_path.is_empty()).then(|| CreateTaskOptions {
                branch_ref: format!("refs/heads/{}", parent.branch),
                // A branch is checked out in one place only, so reusing it finds the parent's checkout.
                checkout_mode: if request.worktree {
                    CheckoutMode::New
                } else {
                    CheckoutMode::Reuse
                },
                new_branch: None,
            });
            let folder = (parent.repo_path.is_empty() && !request.worktree)
                .then(|| PathBuf::from(&parent.worktree_path));
            let started = self
                .create(
                    &parent.repo_path,
                    &request.title,
                    model,
                    options,
                    Some(harness),
                    Some(parent.id.clone()),
                    folder,
                    None,
                )
                .and_then(|child| {
                    if inherits && parent.effort.is_some() {
                        self.update(&child.id, |task| task.effort = parent.effort.clone())?;
                    }
                    self.update(&parent.id, |task| {
                        task.messages.push(Message::new("subthread", &child.id))
                    })?;
                    // Its prompt is its task, so it reads it without a message header.
                    self.deliver(
                        &child.id,
                        Delivery {
                            from: parent.id.clone(),
                            text: request.prompt.clone(),
                            prompt: request.prompt,
                            hops: hops + 1,
                        },
                    )
                });
            if let Err(error) = started {
                note(format!(
                    "Sub-thread \"{}\" was not started: {error}",
                    request.title.trim()
                ));
            }
        }
    }
    /// Sends the messages a coding turn's final answer asked for to other threads.
    fn send_messages(
        self: &Arc<Self>,
        sender: &Task,
        requests: Result<Vec<prompts::MessageRequest>, String>,
        hops: u32,
        runtime: &Runtime,
    ) {
        let requests = match requests {
            Ok(requests) => requests,
            Err(error) => return self.note(&sender.id, &format!("No messages were sent: {error}")),
        };
        for request in requests {
            let to = request.to.trim();
            let sent = if to == sender.id {
                Err("a thread cannot message itself.".to_string())
            } else {
                self.deliver(
                    to,
                    Delivery {
                        from: sender.id.clone(),
                        prompt: prompts::delivered_prompt(sender, &request.text),
                        text: request.text,
                        hops: hops + 1,
                    },
                )
            };
            match sent {
                Ok(()) if sender.parent_id.as_deref() == Some(to) => {
                    runtime.messaged_parent.store(true, Ordering::Relaxed);
                }
                Ok(()) => {}
                Err(error) => self.note(
                    &sender.id,
                    &format!(
                        "Your message to {} was not delivered: {error}",
                        self.thread_name(to)
                    ),
                ),
            }
        }
    }
    /// Sends a sub-thread's result to its parent when its turn ends, unless the
    /// turn already messaged the parent, such as to ask it a question.
    fn report_to_parent(self: &Arc<Self>, child_id: &str, runtime: &Runtime) {
        let Ok(child) = self.task(child_id) else {
            return;
        };
        let Some(parent_id) = &child.parent_id else {
            return;
        };
        if runtime.messaged_parent.load(Ordering::Relaxed) || self.closing.load(Ordering::Relaxed) {
            return;
        }
        let text = prompts::sub_thread_report(&child);
        let delivery = Delivery {
            from: child.id.clone(),
            prompt: prompts::delivered_prompt(&child, &text),
            text,
            hops: runtime.hops.load(Ordering::Relaxed) + 1,
        };
        if let Err(error) = self.deliver(parent_id, delivery) {
            self.note(
                child_id,
                &format!("This sub-thread's result was not reported to its parent thread: {error}"),
            );
        }
    }
    /// Queues another thread's message for `to` and hands it over as soon as `to`
    /// can take it. Refuses archived threads and messages past the loop guard.
    fn deliver(self: &Arc<Self>, to: &str, delivery: Delivery) -> Result<(), String> {
        if self.closing.load(Ordering::Relaxed) {
            return Err("heffatron2000 is closing.".into());
        }
        if delivery.hops > prompts::HOP_LIMIT {
            return Err(format!("it would be message {} in a chain of messages between threads, and heffatron2000 stops such chains after {} hops from the user's last message so threads cannot keep each other running in a loop.", delivery.hops, prompts::HOP_LIMIT));
        }
        if self.task(to).is_err() {
            return Err("there is no thread with that ID.".into());
        }
        let mut refusal = None;
        self.update(to, |task| {
            if task.archived {
                refusal = Some("it is archived, and archived threads cannot receive messages.".into());
            } else if task.automatic_messages >= prompts::AUTOMATIC_MESSAGE_LIMIT {
                refusal = Some(format!("it has already received {} messages from other threads since the user last messaged it. It takes more once the user sends it a message.", prompts::AUTOMATIC_MESSAGE_LIMIT));
            } else {
                task.automatic_messages += 1;
            }
        })?;
        if let Some(refusal) = refusal {
            return Err(refusal);
        }
        self.inbox
            .lock()
            .unwrap()
            .entry(to.into())
            .or_default()
            .push_back(delivery);
        self.flush(to);
        Ok(())
    }
    fn next_delivery(&self, task_id: &str) -> Option<Delivery> {
        self.inbox.lock().unwrap().get_mut(task_id)?.pop_front()
    }
    fn requeue(&self, task_id: &str, delivery: Delivery) {
        let mut inbox = self.inbox.lock().unwrap();
        inbox
            .entry(task_id.into())
            .or_default()
            .push_front(delivery);
    }
    /// Hands the thread its queued messages if it can take them now: an idle thread
    /// starts a turn, and a running coding turn has them steered in. A thread that is
    /// starting or waiting on an approval keeps them queued,
    /// and gets them when it can continue or its turn ends.
    fn flush(self: &Arc<Self>, task_id: &str) {
        if self.closing.load(Ordering::Relaxed) {
            return;
        }
        let runtime = self.active.lock().unwrap().get(task_id).cloned();
        let Some(runtime) = runtime else {
            let Some(delivery) = self.next_delivery(task_id) else {
                return;
            };
            if let Err(error) = self.start(task_id, Action::Deliver(delivery.clone())) {
                if self.active.lock().unwrap().contains_key(task_id) {
                    // Another turn started first; this message follows into it.
                    self.requeue(task_id, delivery);
                    return self.flush(task_id);
                }
                self.note(
                    &delivery.from,
                    &format!(
                        "Your message to {} was not delivered: {error}",
                        self.thread_name(task_id)
                    ),
                );
                return self.flush(task_id);
            }
            return;
        };
        if !runtime.steerable.load(Ordering::Relaxed) {
            return;
        }
        let service = self.clone();
        let task_id = task_id.to_string();
        tokio::spawn(async move { service.steer_queued(&task_id, &runtime).await });
    }
    async fn steer_queued(self: &Arc<Self>, task_id: &str, runtime: &Runtime) {
        loop {
            let ready = runtime.steerable.load(Ordering::Relaxed)
                && !runtime.cancelled.load(Ordering::Relaxed)
                && self
                    .task(task_id)
                    .is_ok_and(|task| task.status == "running" && task.approvals.is_empty());
            let session = runtime.session.lock().await.clone();
            let (true, Some(session)) = (ready, session) else {
                return;
            };
            let Some(delivery) = self.next_delivery(task_id) else {
                return;
            };
            // Recorded first so the agent's reply, which can arrive at once, follows it.
            let message = Message {
                from: Some(delivery.from.clone()),
                ..Message::new("thread", &delivery.text)
            };
            let id = message.id.clone();
            if self
                .update(task_id, |task| task.messages.push(message))
                .is_err()
            {
                return self.requeue_after_steer(task_id, delivery);
            }
            if session
                .steer(&[Input::Text(delivery.prompt.clone())])
                .await
                .is_err()
            {
                // The turn is ending; the message starts the next one instead.
                let _ = self.update(task_id, |task| task.messages.retain(|m| m.id != id));
                return self.requeue_after_steer(task_id, delivery);
            }
            runtime.hops.fetch_max(delivery.hops, Ordering::Relaxed);
        }
    }
    /// Puts back a message that could not be steered in. When its turn already ended,
    /// the end-of-turn flush may have found the inbox empty, so this hands it over now.
    fn requeue_after_steer(self: &Arc<Self>, task_id: &str, delivery: Delivery) {
        self.requeue(task_id, delivery);
        if !self.active.lock().unwrap().contains_key(task_id) {
            self.flush(task_id);
        }
    }
    /// A thread as named in notes: its title, or the ID an agent gave when there is no such thread.
    fn thread_name(&self, id: &str) -> String {
        match self.task(id) {
            Ok(task) => format!("\"{}\"", task.title),
            Err(_) => format!("thread {id}"),
        }
    }
    /// Records the branch the thread's checkout is on now, when its agent or the user
    /// switched it, so the thread and its archiving and restoring use that branch.
    fn follow_branch(&self, task_id: &str) {
        let Ok(task) = self.task(task_id) else {
            return;
        };
        if task.repo_path.is_empty() || task.checkout_identity.is_none() {
            return;
        }
        let Some(branch) = git::head_branch(Path::new(&task.worktree_path))
            .and_then(|reference| reference.strip_prefix("refs/heads/").map(String::from))
        else {
            return;
        };
        if branch == task.branch || self.validated_worktree(&task).is_err() {
            return;
        }
        let _ = self.update(task_id, |task| {
            let note = format!(
                "This thread's checkout was switched from branch {} to {branch}, so the thread now works on {branch}.",
                task.branch
            );
            task.messages.push(Message::new("system", &note));
            task.branch = branch;
        });
    }
    fn note(&self, task_id: &str, text: &str) {
        let _ = self.update(task_id, |task| {
            task.messages.push(Message::new("system", text))
        });
    }
    /// Saves the worktree's changes against the thread's base commit as its latest diff.
    fn save_snapshot(&self, task_id: &str) -> Result<(), String> {
        let task = self.task(task_id)?;
        let snapshot = git::capture(&self.task_worktree(task_id)?, &task.base_commit)?;
        self.update(task_id, |task| {
            for old in &mut task.snapshots {
                old.stale = old.fingerprint != snapshot.fingerprint;
            }
            for record in &mut task.evidence {
                record.stale |= record.fingerprint != snapshot.fingerprint;
                if !record.stale && record.finished_at.is_some() {
                    record.snapshot_id = Some(snapshot.id.clone());
                }
            }
            task.snapshots.push(snapshot);
            // Each holds the whole diff, so a long thread's history grew to tens of MB.
            let excess = task.snapshots.len().saturating_sub(SNAPSHOT_LIMIT);
            task.snapshots.drain(..excess);
        })?;
        Ok(())
    }
    /// Saves the current diff on request, such as after edits made outside a turn.
    pub fn capture_diff(&self, task_id: &str) -> Result<(), String> {
        let task = self.task(task_id)?;
        if task.repo_path.is_empty() {
            return Err("Saved diffs require a project. This thread has no Git checkout.".into());
        }
        if task.archived {
            return Err("Restore this archived thread before capturing a diff.".into());
        }
        if self.active.lock().unwrap().contains_key(task_id) {
            return Err(
                "Wait for the running turn to finish, or stop it, before capturing a diff.".into(),
            );
        }
        self.save_snapshot(task_id)
    }
    async fn run_turn(
        self: &Arc<Self>,
        task_id: &str,
        runtime: &Runtime,
        session: &dyn Session,
        input: &[Input],
    ) -> Result<String, String> {
        if runtime.cancelled.load(Ordering::Relaxed) {
            return Err("Stopped".into());
        }
        let task = self.task(task_id)?;
        if self.validated_worktree(&task)? != runtime.checkout {
            return Err("This thread's checkout changed while starting the turn.".into());
        }
        let name = harness::get(&task.harness)?.info().name;
        session.send(input).await?;
        if task.thread_id.is_none() {
            self.update(task_id, |task| task.thread_id = Some(session.thread_id()))?;
        }
        if runtime.cancelled.load(Ordering::Relaxed) {
            session.interrupt().await?;
        }
        runtime.steerable.store(true, Ordering::Relaxed);
        // Messages that arrived while the agent was starting.
        self.flush(task_id);
        let mut saved = Instant::now();
        let fingerprint = || {
            if task.repo_path.is_empty() {
                Ok(String::new())
            } else {
                git::fingerprint(Path::new(&task.worktree_path))
            }
        };
        loop {
            match session.next_event().await {
                Event::TurnEnded(end) => {
                    runtime.steerable.store(false, Ordering::Relaxed);
                    runtime.ended.store(true, Ordering::Relaxed);
                    return match end {
                        TurnEnd::Completed(text) => Ok(text),
                        TurnEnd::Interrupted => {
                            runtime.cancelled.store(true, Ordering::Relaxed);
                            Ok(String::new())
                        }
                        TurnEnd::Failed(error) => Err(error),
                        TurnEnd::Disconnected(reason) => Err(format!("{reason}\nThe request may have run; inspect the worktree before continuing.")),
                    };
                }
                Event::AssistantDelta { item, text } => {
                    self.stream(task_id, Streamed::Reply { item, text });
                    if saved.elapsed() >= SAVE_STREAMED_EVERY {
                        self.save_streamed(task_id)?;
                        saved = Instant::now();
                    }
                }
                Event::AssistantMessage { item, text } => {
                    self.update(task_id, |task| append_message(task, &item, &text, true))?;
                }
                Event::CommandStarted { item, command, cwd } => {
                    let fingerprint = fingerprint()?;
                    self.update(task_id, |task| {
                        command_record(task, &item, &command, cwd, &fingerprint, false);
                        task.messages.push(Message::new("tool", &command));
                    })?;
                }
                Event::CommandOutput { item, text } => {
                    self.stream(task_id, Streamed::Output { item, text });
                    if saved.elapsed() >= SAVE_STREAMED_EVERY {
                        self.save_streamed(task_id)?;
                        saved = Instant::now();
                    }
                }
                Event::CommandCompleted {
                    item,
                    command,
                    cwd,
                    exit_code,
                    output,
                } => {
                    let fingerprint = fingerprint()?;
                    self.update(task_id, |task| {
                        let record = command_record(task, &item, &command, cwd, &fingerprint, true);
                        record.exit_code = exit_code;
                        if let Some(output) = output {
                            record.output = bounded(&output, MAX_OUTPUT);
                        }
                        record.finished_at = Some(now());
                        record.stale |= record.fingerprint != fingerprint;
                    })?;
                }
                Event::FileChange { summary } => {
                    self.update(task_id, |task| {
                        for e in &mut task.evidence {
                            e.stale = true;
                        }
                        for s in &mut task.snapshots {
                            s.stale = true;
                        }
                        if let Some(summary) = summary {
                            task.messages
                                .push(Message::new("tool", &format!("File changes: {summary}")));
                        }
                    })?;
                }
                Event::ToolUsed { summary } => {
                    self.update(task_id, |task| {
                        task.messages.push(Message::new("tool", &summary))
                    })?;
                }
                Event::ApprovalRequested(approval)
                    if self.auto_approve.load(Ordering::Relaxed)
                        && self.task_worktree(task_id)? == runtime.checkout =>
                {
                    session.respond(&approval.id, true).await?;
                }
                Event::ApprovalRequested(approval) => {
                    self.update(task_id, |task| {
                        task.status = "needsApproval".into();
                        task.approvals.push(approval);
                    })?;
                }
                Event::ApprovalResolved(id) => {
                    self.update(task_id, |task| {
                        task.approvals.retain(|a| a.id != id);
                        if task.approvals.is_empty() && task.status == "needsApproval" {
                            task.status = "running".into();
                        }
                    })?;
                    self.flush(task_id);
                }
                Event::AskedUser => runtime.asked.store(true, Ordering::Relaxed),
                Event::Notice(text) => self.note(task_id, &text),
                Event::NoticeOnce(text) => {
                    let shown = self
                        .task(task_id)?
                        .messages
                        .iter()
                        .any(|message| message.role == "system" && message.text == text);
                    if !shown {
                        self.note(task_id, &text);
                    }
                }
                Event::Unsupported(request) => {
                    self.update(task_id, |task| task.messages.push(Message::new("system", &format!("Unsupported {name} request {request} was refused. Continue in {name} directly if this task requires it."))))?;
                }
            }
        }
    }
    pub async fn interrupt(&self, task_id: &str) -> Result<(), String> {
        let runtime = self
            .active
            .lock()
            .unwrap()
            .get(task_id)
            .cloned()
            .ok_or("This task is not running")?;
        runtime.cancelled.store(true, Ordering::Relaxed);
        let session = runtime.session.lock().await.clone();
        if let Some(session) = session {
            session.interrupt().await?;
        }
        Ok(())
    }
    pub async fn approve(
        self: &Arc<Self>,
        task_id: &str,
        approval_id: &str,
        decision: &str,
    ) -> Result<(), String> {
        if !["accept", "decline"].contains(&decision) {
            return Err("Choose accept or decline".into());
        }
        let runtime = self
            .active
            .lock()
            .unwrap()
            .get(task_id)
            .cloned()
            .ok_or("This task is no longer running")?;
        if decision == "accept" && self.task_worktree(task_id)? != runtime.checkout {
            return Err("This thread's checkout changed while awaiting approval.".into());
        }
        let session = runtime
            .session
            .lock()
            .await
            .clone()
            .ok_or("The agent is disconnected")?;
        session.respond(approval_id, decision == "accept").await?;
        self.update(task_id, |task| {
            task.approvals.retain(|a| a.id != approval_id);
            // The turn may already have ended after the response; keep its final status.
            if task.approvals.is_empty() && task.status == "needsApproval" {
                task.status = "running".into();
            }
        })?;
        // Messages queued while it waited go into the turn now.
        self.flush(task_id);
        Ok(())
    }
    pub fn harnesses(&self) -> Vec<HarnessInfo> {
        harness::all()
            .iter()
            .map(|harness| harness.info())
            .collect()
    }
    pub async fn diagnostics(&self) -> Diagnostics {
        let mut d = Diagnostics {
            git_version: git::text(&self.data_dir, &["--version"]).ok(),
            platform: std::env::consts::OS.into(),
            error: None,
            harnesses: vec![],
        };
        if d.git_version.is_none() {
            d.error = Some("Git was not found. Install Git before creating tasks.".into());
        }
        let cwd = match fs::canonicalize(&self.data_dir) {
            Ok(cwd) => cwd,
            Err(e) => {
                d.error = Some(e.to_string());
                return d;
            }
        };
        for harness in harness::all() {
            let info = harness.info();
            let mut report = HarnessDiagnostics {
                id: info.id,
                name: info.name,
                version: None,
                authenticated: None,
                account_label: None,
                error: None,
            };
            let result = async {
                let executable = self.executable(harness)?;
                report.version = Some(harness.version(&executable).await?);
                (report.authenticated, report.account_label) = {
                    let (signed_in, label) = harness.account(&executable, &cwd).await?;
                    (Some(signed_in), label)
                };
                Ok::<_, String>(())
            }
            .await;
            report.error = result.err();
            d.harnesses.push(report);
        }
        d
    }
    pub async fn list_models(&self, harness: &str) -> Result<Vec<ModelOption>, String> {
        let id = harness;
        let harness = harness::get(harness)?;
        let executable = self.executable(harness)?;
        // Like diagnostics, discovery has no project context. Use the app-owned
        // directory, not a selected repository (or the executable's directory).
        let cwd = fs::canonicalize(&self.data_dir).map_err(|e| e.to_string())?;
        let models = harness.models(&executable, &cwd).await?;
        self.remember_models(id, models.clone());
        Ok(models)
    }
    pub async fn shutdown(&self) {
        self.closing.store(true, Ordering::Relaxed);
        let runtimes: Vec<_> = self.active.lock().unwrap().values().cloned().collect();
        for runtime in runtimes {
            runtime.cancelled.store(true, Ordering::Relaxed);
            if let Some(session) = runtime.session.lock().await.take() {
                session.close().await;
            }
        }
    }
}

const MAX_ATTACHMENTS: usize = 10;
const MAX_ATTACHMENT_BYTES: usize = 20 * 1024 * 1024;

fn validate_input(text: &str, files: &[NewAttachment]) -> Result<(), String> {
    if files.len() > MAX_ATTACHMENTS {
        Err(format!(
            "Attach at most {MAX_ATTACHMENTS} files to a message."
        ))
    } else if (text.trim().is_empty() && files.is_empty()) || text.len() > 100_000 {
        Err("Enter a message between 1 and 100,000 bytes.".into())
    } else {
        Ok(())
    }
}
/// A file name that is safe to save: no folders, separators or control characters.
fn attachment_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = base
        .chars()
        .filter(|c| !c.is_control() && *c != ':')
        .collect();
    let clean = clean.trim();
    if clean.is_empty() || clean == "." || clean == ".." {
        "attachment".into()
    } else {
        clean.into()
    }
}
/// A user message as agent input: its attached files, then its text last.
fn message_input(text: &str, attachments: &[Attachment]) -> Vec<Input> {
    let mut input = Vec::new();
    if !attachments.is_empty() {
        let list: Vec<String> = attachments
            .iter()
            .map(|file| format!("- {} ({}): {}", file.name, file.mime_type, file.path))
            .collect();
        input.push(Input::Text(format!(
            "The user attached these files to their message. They are saved outside the checkout; read them from these paths:\n{}",
            list.join("\n")
        )));
    }
    for file in attachments.iter().filter(|file| file.is_image()) {
        input.push(Input::Image {
            path: PathBuf::from(&file.path),
            mime_type: file.mime_type.clone(),
        });
    }
    let text = if text.trim().is_empty() {
        "See the attached files."
    } else {
        text
    };
    input.push(Input::Text(text.into()));
    input
}
fn append_message(task: &mut Task, item_id: &str, text: &str, replace: bool) {
    if let Some(message) = task.messages.iter_mut().find(|m| m.id == item_id) {
        if replace {
            message.text = text.into();
        } else {
            message.text.push_str(text);
        }
    } else {
        task.messages.push(Message {
            id: item_id.into(),
            ..Message::new("assistant", text)
        });
    }
}
/// Adds streamed output to a command's record, which keeps only the first MAX_OUTPUT bytes.
fn append_output(record: &mut Evidence, text: &str) {
    if record.output.len() <= MAX_OUTPUT {
        record.output.push_str(text);
        if record.output.len() > MAX_OUTPUT {
            record.output = bounded(&record.output, MAX_OUTPUT);
        }
    }
}
/// The evidence record for a command, created when first seen. A record first
/// seen on completion is stale: the checkout may have changed while it ran.
fn command_record<'a>(
    task: &'a mut Task,
    item: &str,
    command: &str,
    cwd: Option<String>,
    fingerprint: &str,
    completed: bool,
) -> &'a mut Evidence {
    let index = match task.evidence.iter().position(|e| e.id == item) {
        Some(index) => index,
        None => {
            task.evidence.push(Evidence {
                id: item.into(),
                command: command.into(),
                cwd: cwd.unwrap_or_else(|| task.worktree_path.clone()),
                exit_code: None,
                output: String::new(),
                started_at: now(),
                finished_at: None,
                snapshot_id: None,
                stale: completed,
                fingerprint: fingerprint.into(),
            });
            task.evidence.len() - 1
        }
    };
    &mut task.evidence[index]
}
const MAX_TRANSCRIPT: usize = 512 * 1024;
/// Escape sequences make a styled transcript longer than its text.
const MAX_STYLED_TRANSCRIPT: usize = 2 * MAX_TRANSCRIPT;
const MAX_TERMINAL_CONTEXT: usize = 24 * 1024;
/// The last `limit` bytes of `value`, cut at a line or character boundary.
fn bounded_tail(value: &str, limit: usize) -> String {
    if value.len() <= limit {
        return value.into();
    }
    let mut start = value.len() - limit;
    while !value.is_char_boundary(start) {
        start += 1;
    }
    let tail = &value[start..];
    let tail = tail.split_once('\n').map_or(tail, |(_, rest)| rest);
    format!("[Earlier output omitted]\n{tail}")
}
fn bounded(value: &str, limit: usize) -> String {
    if value.len() <= limit {
        return value.into();
    }
    let mut end = limit;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n[Output truncated at {limit} bytes]", &value[..end])
}

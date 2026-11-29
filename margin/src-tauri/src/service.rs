use crate::{
    git,
    harness::{self, Event, Harness, Input, Mode, Session, SessionConfig, TurnEnd},
    model::*,
    review,
    store::Store,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

pub struct Service {
    store: Mutex<Store>,
    active: Mutex<HashMap<String, Arc<Runtime>>>,
    data_dir: PathBuf,
    /// The app's Lua config folder, which coding turns may edit when the user asks.
    config_dir: std::sync::OnceLock<PathBuf>,
    /// Agent settings from init.lua; they replace the saved settings once loaded.
    configured: Mutex<Option<Settings>>,
    emit: Arc<dyn Fn(Task) + Send + Sync>,
}
struct Runtime {
    checkout: PathBuf,
    session: tokio::sync::Mutex<Option<Arc<dyn Session>>>,
    cancelled: AtomicBool,
}
pub enum Action {
    /// A chat message and the files attached to it.
    Code(String, Vec<NewAttachment>),
    Review,
}
#[derive(Clone)]
enum Destination {
    Coding,
    Review,
}

impl Service {
    pub fn open(
        data_dir: PathBuf,
        emit: impl Fn(Task) + Send + Sync + 'static,
    ) -> Result<Arc<Self>, String> {
        fs::create_dir_all(data_dir.join("worktrees")).map_err(|e| e.to_string())?;
        let store = Store::open(&data_dir.join("margin.sqlite3"))?;
        Ok(Arc::new(Self {
            store: Mutex::new(store),
            active: Mutex::new(HashMap::new()),
            data_dir,
            config_dir: std::sync::OnceLock::new(),
            configured: Mutex::new(None),
            emit: Arc::new(emit),
        }))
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
        self.update(task_id, |task| task.model = model)
    }
    /// Sends a message into the thread's running coding turn, which reads it as soon as it can.
    pub async fn steer(
        &self,
        task_id: &str,
        text: String,
        files: Vec<NewAttachment>,
    ) -> Result<(), String> {
        validate_input(&text, &files)?;
        let runtime = self.active.lock().unwrap().get(task_id).cloned();
        let runtime = runtime.ok_or("No turn is running to steer. Send the message instead.")?;
        if self.task(task_id)?.status != "running" {
            return Err("Only a running coding turn can be steered.".into());
        }
        let session = runtime.session.lock().await.clone();
        let session = session.ok_or("The agent is still starting. Try again in a moment.")?;
        let attachments = self.save_attachments(task_id, &files)?;
        let input = message_input(&text, &attachments);
        // Recorded first so the agent's reply, which can arrive at once, follows it.
        let message = Message {
            attachments,
            ..Message::new("user", &text)
        };
        let id = message.id.clone();
        self.update(task_id, |task| task.messages.push(message))?;
        if let Err(error) = session.steer(&input).await {
            self.update(task_id, |task| task.messages.retain(|m| m.id != id))?;
            return Err(error);
        }
        Ok(())
    }
    pub fn set_task_archived(&self, task_id: &str, archived: bool) -> Result<Task, String> {
        let task = {
            // Serialize with start so an archive cannot race a newly reserved turn.
            let active = self.active.lock().unwrap();
            let store = self.store.lock().unwrap();
            let mut task = store.task(task_id)?;
            if archived
                && (active.contains_key(task_id)
                    || ["running", "reviewing", "asking", "needsApproval"]
                        .contains(&task.status.as_str())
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
            task
        };
        (self.emit)(task.clone());
        Ok(task)
    }
    /// Whether the thread made its own worktree and branch, rather than working in
    /// an existing checkout. Only such worktrees are removed when it is archived.
    fn owns_worktree(&self, task: &Task) -> bool {
        let Ok(managed) = fs::canonicalize(self.data_dir.join("worktrees")) else {
            return false;
        };
        !task.repo_path.is_empty()
            && task.branch == format!("margin/task-{}", &task.id[..8.min(task.id.len())])
            && Path::new(&task.worktree_path) == managed.join(&task.id)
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
            let expected = fs::canonicalize(&self.data_dir)
                .map_err(|e| e.to_string())?
                .join("scratch")
                .join(&task.id);
            let root = fs::canonicalize(&task.worktree_path).map_err(|e| e.to_string())?;
            if root != expected || !root.is_dir() {
                return Err("This thread's scratch folder is missing or has changed.".into());
            }
            return Ok(root);
        }
        let (root, identity) = git::validate_checkout(
            Path::new(&task.repo_path),
            Path::new(&task.worktree_path),
            &format!("refs/heads/{}", task.branch),
        )?;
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
        git::list_branches(&repo)?
            .into_iter()
            .map(|branch| {
                Ok(ProjectBranch {
                    checkout_path: self
                        .project_checkout(&repo, &branch.r#ref, &tasks)?
                        .map(|path| path.to_string_lossy().into()),
                    name: branch.name,
                    r#ref: branch.r#ref,
                })
            })
            .collect()
    }
    pub fn list_branches(&self, task_id: &str) -> Result<Vec<Branch>, String> {
        if self.task(task_id)?.repo_path.is_empty() {
            return Err("Branch comparisons require a project.".into());
        }
        git::list_branches(&self.task_worktree(task_id)?)
    }
    pub fn compare_branch(&self, task_id: &str, base_ref: &str) -> Result<Snapshot, String> {
        // Live inspection must not mutate saved reviews or their discussions.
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
        let task = {
            let store = self.store.lock().unwrap();
            let mut task = store.task(id)?;
            change(&mut task);
            store.save(&task)?;
            task
        };
        (self.emit)(task.clone());
        Ok(task)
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
        self.create(repo_path, title, model, options, harness, None)
    }
    fn create(
        &self,
        repo_path: &str,
        title: &str,
        model: Option<String>,
        options: Option<CreateTaskOptions>,
        harness: Option<&str>,
        parent_id: Option<String>,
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
        let id = id();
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
        let (worktree, branch, base_commit, notice) = if project_free {
            let worktree = self.data_dir.join("scratch").join(&id);
            fs::create_dir_all(&worktree).map_err(|e| e.to_string())?;
            (worktree, String::new(), String::new(), "No project is attached to this thread. Files and terminal commands use its private scratch folder. No Git repository or branch was created.")
        } else if reuse {
            let reference = &options.as_ref().unwrap().branch_ref;
            let worktree = self.project_checkout(&root, reference, &self.state()?.tasks)?
                .ok_or("No valid existing checkout is available on this local branch. Choose a new worktree instead.")?;
            Self::checkout_available(&active, &worktree)?;
            let branch = reference
                .strip_prefix("refs/heads/")
                .ok_or("Only local branch checkouts can be reused.")?
                .to_owned();
            let commit = git::text(&worktree, &["rev-parse", "--verify", "HEAD^{commit}"])?;
            (worktree, branch, commit, "This thread reuses an existing Git checkout on the selected branch. Existing staged, unstaged and untracked files are retained; nothing was switched, reset or cleaned. Other threads sharing this checkout cannot run at the same time. No dependencies or setup scripts were run.")
        } else {
            let branch = format!("margin/task-{}", &id[..8]);
            let worktree = self.data_dir.join("worktrees").join(&id);
            let (_, commit) = git::create_worktree_from(
                repo_path,
                &worktree,
                &branch,
                &self.data_dir.join("disabled-hooks"),
                options.as_ref().map(|options| options.branch_ref.as_str()),
            )?;
            (worktree, branch, commit, "This thread has its own isolated Git worktree and generated branch, based on the selected branch (or the project's current commit when no branch was selected). Uncommitted edits from the original checkout are not copied. No dependencies or setup scripts were run.")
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
        let task = Task {
            id,
            title: title.trim().into(),
            archived: false,
            model,
            harness,
            parent_id,
            repo_path: root.to_string_lossy().into(),
            worktree_path: worktree.to_string_lossy().into(),
            checkout_identity,
            branch,
            thread_id: None,
            status: "idle".into(),
            messages: vec![Message::new("system", notice)],
            snapshots: vec![],
            conversations: vec![],
            evidence: vec![],
            approvals: vec![],
            error: None,
            created_at: now(),
            base_commit,
        };
        self.store.lock().unwrap().save(&task)?;
        drop(active);
        (self.emit)(task.clone());
        Ok(task)
    }
    fn checkout_available(
        active: &HashMap<String, Arc<Runtime>>,
        checkout: &Path,
    ) -> Result<(), String> {
        if active.values().any(|runtime| runtime.checkout == checkout) {
            return Err("Another thread is active in this checkout. Wait or stop it before reusing or starting this thread.".into());
        }
        Ok(())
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
        if self.task(task_id)?.repo_path.is_empty() && matches!(action, Action::Review) {
            return Err("Change briefs require a project. Chat is available without one.".into());
        }
        let status = match &action {
            Action::Code(text, files) => {
                validate_input(text, files)?;
                "running"
            }
            Action::Review => "reviewing",
        };
        let runtime = {
            let mut active = self.active.lock().unwrap();
            if self.task(task_id)?.archived {
                return Err(
                    "Restore this archived thread before starting a message or review.".into(),
                );
            }
            if active.contains_key(task_id) {
                return Err(
                    "This task already has an active turn. Wait or stop it before sending another."
                        .into(),
                );
            }
            let checkout = self.task_worktree(task_id)?;
            Self::checkout_available(&active, &checkout)?;
            let runtime = Arc::new(Runtime {
                checkout,
                session: tokio::sync::Mutex::new(None),
                cancelled: AtomicBool::new(false),
            });
            active.insert(task_id.into(), runtime.clone());
            runtime
        };
        let attachments = match &action {
            Action::Code(_, files) => self.save_attachments(task_id, files),
            Action::Review => Ok(Vec::new()),
        };
        let attachments = match attachments {
            Ok(saved) => saved,
            Err(error) => {
                self.active.lock().unwrap().remove(task_id);
                return Err(error);
            }
        };
        if let Err(error) = self.update(task_id, |task| {
            task.status = status.into();
            task.error = None;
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
            let _ = service.update(&task_id, |task| {
                task.approvals.clear();
                if runtime.cancelled.load(Ordering::Relaxed) {
                    task.status = "interrupted".into();
                    task.error = Some(if task.repo_path.is_empty() {
                        "Stopped. Files remain in this thread's private scratch folder."
                    } else {
                        "Stopped. Partial changes remain in the local worktree; capture a review to inspect them."
                    }.into());
                } else if let Err(error) = result {
                    task.status = "error".into();
                    task.error = Some(error);
                } else {
                    task.status = "idle".into();
                }
            });
            service.active.lock().unwrap().remove(&task_id);
        });
        Ok(())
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
        mode: Mode<'_>,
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
        let config = SessionConfig {
            mode,
            model: task.model.as_deref(),
            resume,
            writable: &writable,
        };
        let session = harness.start(&executable, &checkout, config).await?;
        *runtime.session.lock().await = Some(session.clone());
        Ok(session)
    }
    async fn execute(
        self: &Arc<Self>,
        task_id: &str,
        action: Action,
        attachments: Vec<Attachment>,
        runtime: &Runtime,
    ) -> Result<(), String> {
        let task = self.task(task_id)?;
        match action {
            Action::Code(text, _) => {
                let message = Message {
                    attachments: attachments.clone(),
                    ..Message::new("user", &text)
                };
                self.update(task_id, |task| task.messages.push(message))?;
                let session = self
                    .connect(&task, runtime, Mode::Coding, task.thread_id.as_deref())
                    .await?;
                if task.thread_id.is_none() {
                    self.update(task_id, |task| task.thread_id = Some(session.thread_id()))?;
                }
                let sub_threads: Vec<Task> = self
                    .state()?
                    .tasks
                    .into_iter()
                    .filter(|t| t.parent_id.as_deref() == Some(task_id))
                    .collect();
                let context = review::coding_context(
                    &self.task(task_id)?,
                    &sub_threads,
                    self.config_dir.get().map(PathBuf::as_path),
                );
                let answer = self
                    .run_turn(
                        task_id,
                        runtime,
                        session.as_ref(),
                        &coding_input(context, &text, &attachments),
                        Destination::Coding,
                    )
                    .await?;
                if runtime.cancelled.load(Ordering::Relaxed) {
                    return Ok(());
                }
                if let Some(requests) = review::sub_thread_requests(&answer) {
                    self.start_sub_threads(&task, requests);
                }
                // A sub-thread's work is reviewed by its parent, not with a brief of its own.
                if task.repo_path.is_empty() || task.parent_id.is_some() {
                    return Ok(());
                }
                self.update(task_id, |task| task.status = "reviewing".into())?;
                self.generate_review(task_id, runtime).await
            }
            Action::Review => self.generate_review(task_id, runtime).await,
        }
    }
    /// Creates and starts the sub-threads a coding turn asked for. Each gets its own
    /// worktree from the last commit on the parent's branch, or its own scratch folder.
    fn start_sub_threads(
        self: &Arc<Self>,
        parent: &Task,
        requests: Result<Vec<review::SubThreadRequest>, String>,
    ) {
        let note = |text: String| {
            let _ = self.update(&parent.id, |task| {
                task.messages.push(Message::new("system", &text))
            });
        };
        let requests = match requests {
            Ok(requests) => requests,
            Err(error) => return note(format!("No sub-threads were started: {error}")),
        };
        for request in requests {
            let harness = request.agent.as_deref().unwrap_or(&parent.harness);
            // A model name only means something to the harness it was chosen for.
            let model = request
                .model
                .or_else(|| (harness == parent.harness).then(|| parent.model.clone())?);
            let options = (!parent.repo_path.is_empty()).then(|| CreateTaskOptions {
                branch_ref: format!("refs/heads/{}", parent.branch),
                checkout_mode: CheckoutMode::New,
            });
            let started = self
                .create(
                    &parent.repo_path,
                    &request.title,
                    model,
                    options,
                    Some(harness),
                    Some(parent.id.clone()),
                )
                .and_then(|child| {
                    self.update(&parent.id, |task| {
                        task.messages.push(Message::new("subthread", &child.id))
                    })?;
                    self.start(&child.id, Action::Code(request.prompt, Vec::new()))
                });
            if let Err(error) = started {
                note(format!(
                    "Sub-thread \"{}\" was not started: {error}",
                    request.title.trim()
                ));
            }
        }
    }
    fn mark_stale(&self, task_id: &str) -> Result<(), String> {
        let fingerprint = git::fingerprint(&self.task_worktree(task_id)?)?;
        self.update(task_id, |task| {
            for snapshot in &mut task.snapshots {
                snapshot.stale = snapshot.fingerprint != fingerprint;
            }
            for record in &mut task.evidence {
                record.stale |= record.fingerprint != fingerprint;
            }
        })?;
        Ok(())
    }
    async fn generate_review(&self, task_id: &str, runtime: &Runtime) -> Result<(), String> {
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
            task.snapshots.push(snapshot.clone());
        })?;
        if snapshot.hunks.is_empty() {
            return Ok(());
        }
        let prompt = review::generation_prompt(&snapshot, &task.title);
        if prompt.len() > 400_000 {
            return self.review_failed(task_id, &snapshot.id, "This patch is too large for a single explanation request. Inspect the saved full diff and omitted-file inventory.");
        }
        let result = async {
            let mode = Mode::Review {
                instructions: review::READ_ONLY_INSTRUCTIONS,
                schema: review::schema(),
            };
            let session = self.connect(&task, runtime, mode, None).await?;
            let text = self
                .run_turn(
                    task_id,
                    runtime,
                    session.as_ref(),
                    &[Input::Text(prompt)],
                    Destination::Review,
                )
                .await?;
            review::validate(&text, &snapshot)
        }
        .await;
        match result {
            Ok(review) => {
                self.update(task_id, |task| {
                    if let Some(s) = task.snapshots.iter_mut().find(|s| s.id == snapshot.id) {
                        s.review = Some(review);
                    }
                })?;
            }
            Err(error) => {
                self.review_failed(task_id, &snapshot.id, &error)?;
            }
        }
        self.mark_stale(task_id)?;
        Ok(())
    }
    fn review_failed(&self, task_id: &str, snapshot_id: &str, error: &str) -> Result<(), String> {
        self.update(task_id, |task| {
            if let Some(snapshot) = task.snapshots.iter_mut().find(|s| s.id == snapshot_id) {
                snapshot.review_error = Some(error.into());
            }
        })?;
        Ok(())
    }
    async fn run_turn(
        &self,
        task_id: &str,
        runtime: &Runtime,
        session: &dyn Session,
        input: &[Input],
        destination: Destination,
    ) -> Result<String, String> {
        if runtime.cancelled.load(Ordering::Relaxed) {
            return Err("Stopped".into());
        }
        let coding = matches!(destination, Destination::Coding);
        let task = self.task(task_id)?;
        if self.validated_worktree(&task)? != runtime.checkout {
            return Err("This thread's checkout changed while starting the turn.".into());
        }
        let name = harness::get(&task.harness)?.info().name;
        session.send(input).await?;
        if runtime.cancelled.load(Ordering::Relaxed) {
            session.interrupt().await?;
        }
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
                    return match end {
                        TurnEnd::Completed(text) => Ok(text),
                        TurnEnd::Interrupted => {
                            runtime.cancelled.store(true, Ordering::Relaxed);
                            Ok(String::new())
                        }
                        TurnEnd::Failed(error) => Err(error),
                        TurnEnd::Disconnected => Err(format!("{name} disconnected. The request may have run; inspect the worktree before continuing.")),
                    }
                }
                // Review turns only produce their final answer.
                _ if !coding => {}
                Event::AssistantDelta { item, text } => {
                    self.update(task_id, |task| append_message(task, &item, &text, false))?;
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
                    self.update(task_id, |task| {
                        if let Some(record) = task.evidence.iter_mut().find(|e| e.id == item) {
                            record.output = bounded(&format!("{}{text}", record.output), 64_000);
                        }
                    })?;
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
                        let record =
                            command_record(task, &item, &command, cwd, &fingerprint, true);
                        record.exit_code = exit_code;
                        if let Some(output) = output {
                            record.output = bounded(&output, 64_000);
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
        &self,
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
            if task.approvals.is_empty() {
                task.status = "running".into();
            }
        })?;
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
        let harness = harness::get(harness)?;
        let executable = self.executable(harness)?;
        // Like diagnostics, discovery has no project context. Use the app-owned
        // directory, not a selected repository (or the executable's directory).
        let cwd = fs::canonicalize(&self.data_dir).map_err(|e| e.to_string())?;
        harness.models(&executable, &cwd).await
    }
    pub async fn shutdown(&self) {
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
/// The parts of a coding turn: context, the attached files, then the user's message last.
fn coding_input(context: String, text: &str, attachments: &[Attachment]) -> Vec<Input> {
    let mut input = vec![Input::Text(context)];
    input.extend(message_input(text, attachments));
    input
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
        message.text = if replace {
            text.into()
        } else {
            format!("{}{text}", message.text)
        };
    } else {
        task.messages.push(Message {
            id: item_id.into(),
            role: "assistant".into(),
            text: text.into(),
            created_at: now(),
            attachments: Vec::new(),
        });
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

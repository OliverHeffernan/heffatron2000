use crate::{
    codex::{self, Client},
    git,
    model::*,
    review,
    store::Store,
};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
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
    emit: Arc<dyn Fn(Task) + Send + Sync>,
}
struct Runtime {
    checkout: PathBuf,
    client: tokio::sync::Mutex<Option<Arc<Client>>>,
    turn: tokio::sync::Mutex<Option<(String, String)>>,
    pending: tokio::sync::Mutex<HashMap<String, Value>>,
    cancelled: AtomicBool,
}
pub enum Action {
    Code(String),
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
            emit: Arc::new(emit),
        }))
    }
    pub fn state(&self) -> Result<AppState, String> {
        self.store.lock().unwrap().state()
    }
    pub fn task(&self, id: &str) -> Result<Task, String> {
        self.store.lock().unwrap().task(id)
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
            task.archived = archived;
            store.save(&task)?;
            task
        };
        (self.emit)(task.clone());
        Ok(task)
    }
    pub fn task_worktree(&self, task_id: &str) -> Result<PathBuf, String> {
        let task = self.task(task_id)?;
        self.validated_worktree(&task)
    }
    fn validated_worktree(&self, task: &Task) -> Result<PathBuf, String> {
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
        git::list_branches(&self.task_worktree(task_id)?)
    }
    pub fn compare_branch(&self, task_id: &str, base_ref: &str) -> Result<Snapshot, String> {
        // Live inspection must not mutate saved reviews or their discussions.
        git::compare_branch(&self.task_worktree(task_id)?, base_ref)
    }
    pub fn save_settings(&self, settings: &Settings) -> Result<(), String> {
        if !self.active.lock().unwrap().is_empty() {
            return Err(
                "Wait for active tasks to finish before changing the Codex connection.".into(),
            );
        }
        if settings.codex_path.trim().is_empty() {
            return Err("Set a Codex executable path or use codex.".into());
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
        self.create_task_with_options(repo_path, title, model, None)
    }
    pub fn create_task_with_options(
        &self,
        repo_path: &str,
        title: &str,
        model: Option<String>,
        options: Option<CreateTaskOptions>,
    ) -> Result<Task, String> {
        if title.trim().is_empty() || title.len() > 200 {
            return Err("Give the task a title of 1–200 characters.".into());
        }
        let active = self.active.lock().unwrap();
        let id = id();
        let root = git::project_root(Path::new(repo_path))?;
        if let Some(options) = &options {
            git::validate_branch(&root, &options.branch_ref)?;
        }
        let reuse = options
            .as_ref()
            .is_some_and(|options| matches!(options.checkout_mode, CheckoutMode::Reuse));
        let (worktree, branch, base_commit, notice) = if reuse {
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
        let (worktree, checkout_identity) =
            git::validate_checkout(&root, &worktree, &format!("refs/heads/{branch}"))?;
        let model = model.map(|m| m.trim().to_owned()).filter(|m| !m.is_empty());
        let task = Task {
            id,
            title: title.trim().into(),
            archived: false,
            model,
            repo_path: root.to_string_lossy().into(),
            worktree_path: worktree.to_string_lossy().into(),
            checkout_identity: Some(checkout_identity),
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
        if self.active.lock().unwrap().contains_key(task_id) {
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
        self.task(task_id)?;
        let status = match &action {
            Action::Code(text) => {
                validate_input(text)?;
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
            if active.len() >= 4 {
                return Err(
                    "Four tasks are already running. Wait or stop one before starting another."
                        .into(),
                );
            }
            let checkout = self.task_worktree(task_id)?;
            Self::checkout_available(&active, &checkout)?;
            let runtime = Arc::new(Runtime {
                checkout,
                client: tokio::sync::Mutex::new(None),
                turn: tokio::sync::Mutex::new(None),
                pending: tokio::sync::Mutex::new(HashMap::new()),
                cancelled: AtomicBool::new(false),
            });
            active.insert(task_id.into(), runtime.clone());
            runtime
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
            let result = service.execute(&task_id, action, &runtime).await;
            if let Some(client) = runtime.client.lock().await.take() {
                client.close().await;
            }
            let _ = service.update(&task_id, |task| {
                task.approvals.clear();
                if runtime.cancelled.load(Ordering::Relaxed) { task.status = "interrupted".into(); task.error = Some("Stopped. Partial changes remain in the local worktree; capture a review to inspect them.".into()); }
                else if let Err(error) = result { task.status = "error".into(); task.error = Some(error); }
                else { task.status = "idle".into(); }
            });
            service.active.lock().unwrap().remove(&task_id);
        });
        Ok(())
    }
    async fn connect(
        &self,
        task: &Task,
        runtime: &Runtime,
        read_only: bool,
    ) -> Result<Arc<Client>, String> {
        if runtime.cancelled.load(Ordering::Relaxed) {
            return Err("Stopped".into());
        }
        if let Some(client) = runtime.client.lock().await.take() {
            client.close().await;
        }
        let settings = self.store.lock().unwrap().settings()?;
        let checkout = self.validated_worktree(task)?;
        if checkout != runtime.checkout {
            return Err("This thread's checkout changed while starting the turn.".into());
        }
        let client = Client::start_with_mode(&settings.codex_path, &checkout, read_only).await?;
        *runtime.client.lock().await = Some(client.clone());
        let account = client
            .request("account/read", json!({"refreshToken":false}))
            .await?;
        if account["account"].is_null() && account["requiresOpenaiAuth"].as_bool().unwrap_or(true) {
            return Err("Codex is not signed in. Run codex login in your terminal, then retry from the app. heffatron2000 uses your existing local Codex login.".into());
        }
        Ok(client)
    }
    async fn new_thread(
        &self,
        client: &Client,
        task: &Task,
        read_only: bool,
    ) -> Result<String, String> {
        let mut params = json!({"cwd":task.worktree_path,"sandbox":if read_only {"read-only"}else{"workspace-write"},"approvalPolicy":if read_only {"never"}else{"on-request"}});
        params["model"] = json!(task.model);
        if read_only {
            params["developerInstructions"] = json!(review::READ_ONLY_INSTRUCTIONS);
            params["ephemeral"] = json!(true);
        }
        let response = client.request("thread/start", params).await?;
        response["thread"]["id"]
            .as_str()
            .map(String::from)
            .ok_or("Codex did not return a thread ID".into())
    }
    async fn execute(
        &self,
        task_id: &str,
        action: Action,
        runtime: &Runtime,
    ) -> Result<(), String> {
        let task = self.task(task_id)?;
        match action {
            Action::Code(text) => {
                self.update(task_id, |task| {
                    task.messages.push(Message::new("user", &text))
                })?;
                let client = self.connect(&task, runtime, false).await?;
                let thread = if let Some(thread) = &task.thread_id {
                    client.request("thread/resume", json!({"threadId":thread,"cwd":task.worktree_path,"model":task.model,"sandbox":"workspace-write","approvalPolicy":"on-request"})).await?;
                    thread.clone()
                } else {
                    let thread = self.new_thread(&client, &task, false).await?;
                    self.update(task_id, |task| task.thread_id = Some(thread.clone()))?;
                    thread
                };
                self.run_turn(
                    task_id,
                    runtime,
                    &client,
                    &thread,
                    &text,
                    Destination::Coding,
                )
                .await?;
                if runtime.cancelled.load(Ordering::Relaxed) {
                    return Ok(());
                }
                self.update(task_id, |task| task.status = "reviewing".into())?;
                self.generate_review(task_id, runtime).await
            }
            Action::Review => self.generate_review(task_id, runtime).await,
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
            let client = self.connect(&task, runtime, true).await?;
            let thread = self.new_thread(&client, &task, true).await?;
            let text = self
                .run_turn(
                    task_id,
                    runtime,
                    &client,
                    &thread,
                    &prompt,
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
        client: &Client,
        thread: &str,
        text: &str,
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
        let mut params = json!({"threadId":thread,"input":[{"type":"text","text":text}],"approvalPolicy":if coding {"on-request"}else{"never"},"sandboxPolicy": if coding {json!({"type":"workspaceWrite","writableRoots":[task.worktree_path],"networkAccess":false})}else{json!({"type":"readOnly","networkAccess":false})}});
        if coding {
            params["input"] = json!([
                {"type":"text","text":review::coding_context(&task)},
                {"type":"text","text":text}
            ]);
        }
        params["model"] = json!(task.model);
        if matches!(destination, Destination::Review) {
            params["outputSchema"] = review::schema();
        }
        let response = client.request("turn/start", params).await?;
        let turn = response["turn"]["id"]
            .as_str()
            .ok_or("Codex did not return a turn ID")?
            .to_string();
        *runtime.turn.lock().await = Some((thread.into(), turn.clone()));
        if runtime.cancelled.load(Ordering::Relaxed) {
            client
                .request("turn/interrupt", json!({"threadId":thread,"turnId":turn}))
                .await?;
        }
        let mut events = client.events.lock().await;
        let mut final_text = String::new();
        while let Some(event) = events.recv().await {
            let method = event["method"].as_str().unwrap_or_default();
            let p = &event["params"];
            if method == "margin/disconnected" || method == "margin/protocolError" {
                return Err("Codex disconnected. The request may have run; inspect the worktree before continuing.".into());
            }
            if p["threadId"].as_str().is_some_and(|t| t != thread) {
                continue;
            }
            if p["turnId"].as_str().is_some_and(|t| t != turn) {
                continue;
            }
            if let Some(request_id) = event.get("id") {
                if coding
                    && [
                        "item/commandExecution/requestApproval",
                        "item/fileChange/requestApproval",
                    ]
                    .contains(&method)
                {
                    let key = request_id.to_string();
                    runtime
                        .pending
                        .lock()
                        .await
                        .insert(key.clone(), request_id.clone());
                    let approval = Approval {
                        id: key,
                        method: method.into(),
                        command: display(&p["command"]),
                        cwd: p["cwd"].as_str().unwrap_or(&task.worktree_path).into(),
                        reason: p["reason"]
                            .as_str()
                            .unwrap_or("Codex requests your permission")
                            .into(),
                        details: serde_json::to_string_pretty(p).unwrap_or_default(),
                    };
                    self.update(task_id, |task| {
                        task.status = "needsApproval".into();
                        task.approvals.push(approval);
                    })?;
                } else {
                    // Unknown capabilities are refused, never treated as generic approvals.
                    client.send(json!({"id":request_id,"error":{"code":-32601,"message":"heffatron2000 does not support this request in this context"}})).await?;
                    if coding {
                        self.update(task_id, |task| task.messages.push(Message::new("system", &format!("Unsupported Codex request {method} was refused. Continue in Codex CLI if this task requires it."))))?;
                    }
                }
                continue;
            }
            match method {
                "serverRequest/resolved" => {
                    let key = p["requestId"].to_string();
                    runtime.pending.lock().await.remove(&key);
                    self.update(task_id, |task| {
                        task.approvals.retain(|a| a.id != key);
                        if task.approvals.is_empty() && task.status == "needsApproval" {
                            task.status = "running".into();
                        }
                    })?;
                }
                "item/agentMessage/delta" => {
                    let delta = p["delta"].as_str().unwrap_or_default();
                    let item_id = format!(
                        "{thread}:{turn}:{}",
                        p["itemId"].as_str().unwrap_or("assistant")
                    );
                    if !matches!(destination, Destination::Review) {
                        self.update(task_id, |task| {
                            append_message(task, &destination, &item_id, delta, false)
                        })?;
                    }
                }
                "item/started" | "item/completed" => {
                    let item = &p["item"];
                    let completed = method == "item/completed";
                    let item_id =
                        format!("{thread}:{turn}:{}", item["id"].as_str().unwrap_or("item"));
                    match item["type"].as_str().unwrap_or_default() {
                        "agentMessage" if completed => {
                            let text = item["text"].as_str().unwrap_or_default();
                            if item["phase"].as_str() != Some("commentary") {
                                final_text = text.into();
                            }
                            if !matches!(destination, Destination::Review) {
                                self.update(task_id, |task| {
                                    append_message(task, &destination, &item_id, text, true)
                                })?;
                            }
                        }
                        "commandExecution" if coding => {
                            let fingerprint = git::fingerprint(Path::new(&task.worktree_path))?;
                            self.update(task_id, |task| {
                                let existing = task.evidence.iter().position(|e| e.id == item_id);
                                let index = existing.unwrap_or_else(|| {
                                    task.evidence.push(Evidence {
                                        id: item_id.clone(),
                                        command: display(&item["command"]),
                                        cwd: item["cwd"]
                                            .as_str()
                                            .unwrap_or(&task.worktree_path)
                                            .into(),
                                        exit_code: None,
                                        output: String::new(),
                                        started_at: now(),
                                        finished_at: None,
                                        snapshot_id: None,
                                        stale: completed,
                                        fingerprint: fingerprint.clone(),
                                    });
                                    task.evidence.len() - 1
                                });
                                let record = &mut task.evidence[index];
                                if completed {
                                    record.exit_code = item["exitCode"].as_i64().map(|n| n as i32);
                                    record.output = bounded(
                                        item["aggregatedOutput"].as_str().unwrap_or(&record.output),
                                        64_000,
                                    );
                                    record.finished_at = Some(now());
                                    record.stale |= record.fingerprint != fingerprint;
                                }
                                if !completed {
                                    task.messages
                                        .push(Message::new("tool", &display(&item["command"])));
                                }
                            })?;
                        }
                        "fileChange" if coding => {
                            self.update(task_id, |task| {
                                for e in &mut task.evidence {
                                    e.stale = true;
                                }
                                for s in &mut task.snapshots {
                                    s.stale = true;
                                }
                                if completed {
                                    task.messages.push(Message::new(
                                        "tool",
                                        &format!("File changes: {}", display(&item["changes"])),
                                    ));
                                }
                            })?;
                        }
                        _ => {}
                    }
                }
                "item/commandExecution/outputDelta" if coding => {
                    let item_id = format!(
                        "{thread}:{turn}:{}",
                        p["itemId"].as_str().unwrap_or_default()
                    );
                    let delta = p["delta"].as_str().unwrap_or_default();
                    self.update(task_id, |task| {
                        if let Some(record) = task.evidence.iter_mut().find(|e| e.id == item_id) {
                            record.output = bounded(&format!("{}{delta}", record.output), 64_000);
                        }
                    })?;
                }
                "error" => {
                    if !p["willRetry"].as_bool().unwrap_or(false) {
                        return Err(format!(
                            "Codex: {}",
                            p["error"]["message"].as_str().unwrap_or("turn failed")
                        ));
                    }
                }
                "turn/completed" if p["turn"]["id"].as_str() == Some(&turn) => {
                    *runtime.turn.lock().await = None;
                    match p["turn"]["status"].as_str() {
                        Some("completed") => return Ok(final_text),
                        Some("interrupted") => {
                            runtime.cancelled.store(true, Ordering::Relaxed);
                            return Ok(final_text);
                        }
                        _ => {
                            return Err(format!(
                                "Codex turn failed: {}",
                                p["turn"]["error"]["message"]
                                    .as_str()
                                    .unwrap_or("unknown error")
                            ))
                        }
                    }
                }
                _ => {}
            }
        }
        Err("Codex stopped sending events. Inspect the worktree before continuing.".into())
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
        let target = runtime.turn.lock().await.clone();
        let client = runtime.client.lock().await.clone();
        if let (Some((thread, turn)), Some(client)) = (target, client) {
            client
                .request("turn/interrupt", json!({"threadId":thread,"turnId":turn}))
                .await?;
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
        let request = runtime
            .pending
            .lock()
            .await
            .remove(approval_id)
            .ok_or("This approval has already been resolved")?;
        let client = runtime
            .client
            .lock()
            .await
            .clone()
            .ok_or("Codex is disconnected")?;
        client
            .send(json!({"id":request,"result":{"decision":decision}}))
            .await?;
        self.update(task_id, |task| {
            task.approvals.retain(|a| a.id != approval_id);
            if task.approvals.is_empty() {
                task.status = "running".into();
            }
        })?;
        Ok(())
    }
    pub async fn diagnostics(&self) -> Diagnostics {
        let settings = match self.store.lock().unwrap().settings() {
            Ok(s) => s,
            Err(e) => {
                return Diagnostics {
                    git_version: None,
                    codex_version: None,
                    authenticated: None,
                    account_label: None,
                    platform: std::env::consts::OS.into(),
                    error: Some(e),
                }
            }
        };
        let mut d = Diagnostics {
            git_version: git::text(&self.data_dir, &["--version"]).ok(),
            codex_version: None,
            authenticated: None,
            account_label: None,
            platform: std::env::consts::OS.into(),
            error: None,
        };
        match codex::version(&settings.codex_path).await {
            Ok(version) => {
                d.codex_version = Some(version);
                match Client::start(&settings.codex_path, &self.data_dir).await {
                    Ok(client) => {
                        match client
                            .request("account/read", json!({"refreshToken":false}))
                            .await
                        {
                            Ok(account) => {
                                d.authenticated = Some(
                                    !account["account"].is_null()
                                        || !account["requiresOpenaiAuth"].as_bool().unwrap_or(true),
                                );
                                d.account_label =
                                    account["account"]["type"].as_str().map(String::from);
                            }
                            Err(e) => d.error = Some(e),
                        }
                        client.close().await;
                    }
                    Err(e) => d.error = Some(e),
                }
            }
            Err(e) => d.error = Some(e),
        }
        if d.git_version.is_none() {
            d.error = Some(format!(
                "Git was not found. Install Git before creating tasks. {}",
                d.error.unwrap_or_default()
            ));
        }
        d
    }
    pub async fn list_models(&self) -> Result<Vec<ModelOption>, String> {
        let settings = self.store.lock().unwrap().settings()?;
        // Like diagnostics, discovery has no project context. Use the app-owned
        // directory, not a selected repository (or the executable's directory).
        // Client resolves a configured relative CLI path before changing cwd.
        let cwd = fs::canonicalize(&self.data_dir).map_err(|e| e.to_string())?;
        let client = Client::start(&settings.codex_path, &cwd).await?;
        let result = async {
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
        .await;
        client.close().await;
        result
    }
    pub async fn shutdown(&self) {
        let runtimes: Vec<_> = self.active.lock().unwrap().values().cloned().collect();
        for runtime in runtimes {
            runtime.cancelled.store(true, Ordering::Relaxed);
            if let Some(client) = runtime.client.lock().await.take() {
                client.close().await;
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
}

fn validate_input(text: &str) -> Result<(), String> {
    if text.trim().is_empty() || text.len() > 100_000 {
        Err("Enter a message between 1 and 100,000 bytes.".into())
    } else {
        Ok(())
    }
}
fn append_message(
    task: &mut Task,
    destination: &Destination,
    item_id: &str,
    text: &str,
    replace: bool,
) {
    let messages = match destination {
        Destination::Coding => &mut task.messages,
        Destination::Review => return,
    };
    if let Some(message) = messages.iter_mut().find(|m| m.id == item_id) {
        message.text = if replace {
            text.into()
        } else {
            format!("{}{text}", message.text)
        };
    } else {
        messages.push(Message {
            id: item_id.into(),
            role: "assistant".into(),
            text: text.into(),
            created_at: now(),
        });
    }
}
fn display(value: &Value) -> String {
    value
        .as_str()
        .map(String::from)
        .unwrap_or_else(|| serde_json::to_string(value).unwrap_or_default())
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

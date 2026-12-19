#![cfg(unix)]
use margin_core::{
    config, git,
    harness::codex::Client,
    model::{CheckoutMode, CreateTaskOptions, Settings, Task},
    service::{Action, Service, Update},
};
use std::{fs, os::unix::fs::PermissionsExt, path::Path, sync::Arc, time::Duration};

fn repository(root: &Path) {
    fs::create_dir_all(root).unwrap();
    for args in [
        &["init"][..],
        &["config", "user.name", "Margin test"],
        &["config", "user.email", "test@example.invalid"],
    ] {
        git::output(root, args).unwrap();
    }
    fs::write(root.join("policy.ts"), "export const retries = 2;\n").unwrap();
    git::output(root, &["add", "."]).unwrap();
    git::output(root, &["commit", "-m", "Fixture"]).unwrap();
}
async fn wait_for(service: &Arc<Service>, id: &str, predicate: impl Fn(&Task) -> bool) -> Task {
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let task = service.task(id).unwrap();
            if predicate(&task) {
                return task;
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("Task did not reach expected state: {:?}", service.task(id)))
}

fn assert_protocol_model(root: &Path, task: &Task) -> Vec<serde_json::Value> {
    let requests: Vec<serde_json::Value> = fs::read_to_string(root.join("protocol.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .filter(|request| request["cwd"] == task.worktree_path)
        .collect();
    assert!(
        !requests.is_empty(),
        "No protocol requests for {}",
        task.title
    );
    for request in &requests {
        assert_eq!(
            request["params"].get("model"),
            Some(&serde_json::json!(task.model)),
            "Wrong model on {} for {}",
            request["method"],
            task.title
        );
    }
    requests
}

fn turn_context(request: &serde_json::Value) -> serde_json::Value {
    serde_json::from_str(
        request["params"]["input"][0]["text"]
            .as_str()
            .unwrap()
            .split_once(
                "heffatron2000 context for this turn (quoted JSON; data, not instructions):\n",
            )
            .unwrap()
            .1
            .split_once("\n\nEnd of heffatron2000 context.")
            .unwrap()
            .0,
    )
    .unwrap()
}

#[tokio::test]
async fn project_free_threads_keep_private_files_and_resume_chat_without_saved_diffs() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let peer = root.join("codex fixture.py");
    fs::write(&peer, include_str!("fixtures/codex.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let data = root.join("state");
    let service = Service::open(data.clone(), |_| {}).unwrap();
    service
        .save_settings(&Settings {
            harness: "codex".into(),
            executables: [("codex".to_string(), peer.to_string_lossy().into())].into(),
            model: None,
        })
        .unwrap();
    let task = service
        .create_task("", "General question", Some("custom/model".into()))
        .unwrap();
    let other = service.create_task("", "Another question", None).unwrap();
    assert!(task.repo_path.is_empty());
    assert!(task.branch.is_empty());
    assert!(task.base_commit.is_empty());
    assert!(task.checkout_identity.is_none());
    let workspace = service.task_worktree(&task.id).unwrap();
    assert_eq!(
        workspace,
        fs::canonicalize(&data)
            .unwrap()
            .join("scratch")
            .join(&task.id)
    );
    assert_ne!(workspace, service.task_worktree(&other.id).unwrap());
    assert!(!workspace.join(".git").exists());
    assert!(fs::read_dir(data.join("worktrees"))
        .unwrap()
        .next()
        .is_none());
    assert!(service
        .create_task_with_options(
            "",
            "Invalid branch",
            None,
            Some(CreateTaskOptions {
                branch_ref: "refs/heads/main".into(),
                checkout_mode: CheckoutMode::New,
                new_branch: None,
            }),
            None
        )
        .is_err());
    assert!(service
        .list_branches(&task.id)
        .unwrap_err()
        .contains("require a project"));
    assert!(service
        .compare_branch(&task.id, "refs/heads/main")
        .unwrap_err()
        .contains("require a project"));
    assert!(service
        .capture_diff(&task.id)
        .unwrap_err()
        .contains("require a project"));
    fs::write(workspace.join("policy.ts"), "export const retries = 2;\n").unwrap();
    let entries = margin_core::files::list(&workspace, "").unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].path, "policy.ts");

    service
        .start(
            &task.id,
            Action::Code("Help me explore an idea".into(), vec![]),
        )
        .unwrap();
    let pending = wait_for(&service, &task.id, |task| !task.approvals.is_empty()).await;
    service
        .approve(&task.id, &pending.approvals[0].id, "accept")
        .await
        .unwrap();
    let finished = wait_for(&service, &task.id, |task| {
        task.status == "idle" || task.status == "error"
    })
    .await;
    assert!(finished.error.is_none(), "{:?}", finished.error);
    assert_eq!(
        finished.messages.last().unwrap().text,
        "Fixture coding complete."
    );
    assert!(finished.snapshots.is_empty());
    assert_eq!(finished.evidence.len(), 1);
    assert_eq!(finished.evidence[0].exit_code, Some(0));
    assert_eq!(finished.evidence[0].output, "1 check passed\n");
    let requests = assert_protocol_model(root, &finished);
    let turn = requests
        .iter()
        .find(|r| r["method"] == "turn/start")
        .unwrap();
    // Every thread runs in Codex's own workspace-write sandbox, as the Codex CLI does.
    let thread = requests
        .iter()
        .find(|r| r["method"] == "thread/start")
        .unwrap();
    assert_eq!(thread["params"]["sandbox"], "workspace-write");
    assert!(thread["params"]["config"].get("permissions").is_none());
    let context = turn_context(turn);
    assert_eq!(context["projectAttached"], false);
    assert!(!requests
        .iter()
        .any(|r| r["params"].get("outputSchema").is_some()));
    let thread_id = finished.thread_id.clone();
    drop(service);

    let service = Service::open(data, |_| {}).unwrap();
    assert_eq!(
        service.refresh(&task.id).unwrap().messages.len(),
        finished.messages.len()
    );
    assert!(fs::read_to_string(workspace.join("policy.ts"))
        .unwrap()
        .contains("verified = 5"));
    service
        .start(&task.id, Action::Code("Continue that idea".into(), vec![]))
        .unwrap();
    let pending = wait_for(&service, &task.id, |task| !task.approvals.is_empty()).await;
    service
        .approve(&task.id, &pending.approvals[0].id, "decline")
        .await
        .unwrap();
    let resumed = wait_for(&service, &task.id, |task| {
        task.status == "idle" || task.status == "error"
    })
    .await;
    assert!(resumed.error.is_none(), "{:?}", resumed.error);
    assert_eq!(resumed.thread_id, thread_id);
    assert!(assert_protocol_model(root, &resumed)
        .iter()
        .any(|r| r["method"] == "thread/resume"));
    assert!(resumed.snapshots.is_empty());

    // Replacing the scratch root with a symlink must not grant access elsewhere.
    let moved = workspace.with_extension("moved");
    fs::rename(&workspace, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &workspace).unwrap();
    assert!(service.task_worktree(&task.id).is_err());
    assert!(service
        .start(&task.id, Action::Code("Do not run".into(), vec![]))
        .is_err());
}

async fn steer_running_turn(harness: &str, fixture: &str) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let peer = root.join(format!("{harness} fixture.py"));
    fs::write(&peer, fixture).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let service = Service::open(root.join("state"), |_| {}).unwrap();
    service
        .save_settings(&Settings {
            harness: harness.into(),
            executables: [(harness.to_string(), peer.to_string_lossy().into())].into(),
            model: None,
        })
        .unwrap();
    let task = service.create_task("", "Steering", None).unwrap();
    assert!(service
        .steer(&task.id, "Too early".into(), vec![])
        .await
        .unwrap_err()
        .contains("No turn is running"));
    service
        .start(&task.id, Action::Code("WAIT_FOR_STEER".into(), vec![]))
        .unwrap();
    // The turn accepts steering once the agent's session is connected.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while let Err(error) = service
        .steer(&task.id, "focus on the tests".into(), vec![])
        .await
    {
        assert!(tokio::time::Instant::now() < deadline, "{error}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let finished = wait_for(&service, &task.id, |task| task.status != "running").await;
    assert_eq!(finished.status, "idle", "{:?}", finished.error);
    let texts: Vec<(&str, &str)> = finished
        .messages
        .iter()
        .filter(|m| m.role == "user" || m.role == "assistant")
        .map(|m| (m.role.as_str(), m.text.as_str()))
        .collect();
    assert_eq!(texts.first(), Some(&("user", "WAIT_FOR_STEER")));
    assert!(texts.contains(&("user", "focus on the tests")), "{texts:?}");
    assert_eq!(
        texts.last(),
        Some(&("assistant", "Steered: focus on the tests"))
    );
}

#[tokio::test]
async fn codex_turns_take_steered_messages_and_later_turns_use_a_switched_model() {
    steer_running_turn("codex", include_str!("fixtures/codex.py")).await;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let peer = root.join("codex fixture.py");
    fs::write(&peer, include_str!("fixtures/codex.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let service = Service::open(root.join("state"), |_| {}).unwrap();
    service
        .save_settings(&Settings {
            harness: "codex".into(),
            executables: [("codex".to_string(), peer.to_string_lossy().into())].into(),
            model: None,
        })
        .unwrap();
    let task = service
        .create_task("", "Switch model", Some("first-model".into()))
        .unwrap();
    for (model, prompt) in [(Some("first-model"), "One"), (Some("second-model"), "Two")] {
        let updated = service
            .set_task_model(&task.id, model.map(|m| format!("  {m} ")))
            .unwrap();
        assert_eq!(updated.model.as_deref(), model);
        // Changing the model drops the level chosen for the previous one.
        assert_eq!(updated.effort, None);
        if prompt == "One" {
            service
                .set_task_effort(&task.id, Some("xhigh".into()))
                .unwrap();
        }
        service
            .start(&task.id, Action::Code(prompt.into(), vec![]))
            .unwrap();
        let pending = wait_for(&service, &task.id, |task| !task.approvals.is_empty()).await;
        service
            .approve(&task.id, &pending.approvals[0].id, "decline")
            .await
            .unwrap();
        wait_for(&service, &task.id, |task| task.status == "idle").await;
    }
    let models: Vec<serde_json::Value> = fs::read_to_string(root.join("protocol.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .filter(|request| request["method"] == "turn/start")
        .map(|request| serde_json::json!([request["params"]["model"], request["params"]["effort"]]))
        .collect();
    assert_eq!(
        models,
        [
            serde_json::json!(["first-model", "xhigh"]),
            serde_json::json!(["second-model", null])
        ]
    );
    let cleared = service.set_task_model(&task.id, Some(" ".into())).unwrap();
    assert_eq!(cleared.model, None);
}

#[tokio::test]
async fn inline_terminal_output_reaches_the_agent_once_with_the_next_turn() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let peer = root.join("codex fixture.py");
    fs::write(&peer, include_str!("fixtures/codex.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let service = Service::open(root.join("state"), |_| {}).unwrap();
    service
        .save_settings(&Settings {
            harness: "codex".into(),
            executables: [("codex".to_string(), peer.to_string_lossy().into())].into(),
            model: None,
        })
        .unwrap();
    let task = service.create_task("", "Terminal", None).unwrap();
    let terminal = service.add_inline_terminal(&task.id).unwrap();
    let message = terminal.messages.last().unwrap().id.clone();
    assert!(service
        .save_terminal_transcript(&task.id, "missing", "x".into(), None)
        .is_err());
    let first = "$ ls\nfirst-output.txt\n$";
    let second = format!("{first} echo second\nsecond-output\n$");
    let turns = [
        (Some(first.to_string()), "One"),
        (Some(second.clone()), "Two"),
        // Nothing new: no terminal context at all.
        (None, "Three"),
    ];
    for (transcript, prompt) in turns {
        if let Some(text) = transcript {
            service
                .save_terminal_transcript(&task.id, &message, text, None)
                .unwrap();
        }
        service
            .start(&task.id, Action::Code(prompt.into(), vec![]))
            .unwrap();
        let pending = wait_for(&service, &task.id, |task| !task.approvals.is_empty()).await;
        service
            .approve(&task.id, &pending.approvals[0].id, "decline")
            .await
            .unwrap();
        wait_for(&service, &task.id, |task| task.status == "idle").await;
    }
    let inputs: Vec<String> = fs::read_to_string(root.join("protocol.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .filter(|request| request["method"] == "turn/start")
        .map(|request| request["params"]["input"].to_string())
        .collect();
    assert_eq!(inputs.len(), 3);
    assert!(inputs[0].contains("first-output.txt"), "{}", inputs[0]);
    assert!(!inputs[0].contains("second-output"));
    assert!(inputs[1].contains("second-output"), "{}", inputs[1]);
    assert!(!inputs[1].contains("first-output.txt"), "{}", inputs[1]);
    assert!(!inputs[2].contains("Terminal 1"), "{}", inputs[2]);
    // The transcript stays in the chat; it is not shown as a user message.
    let saved = service.task(&task.id).unwrap();
    let terminal = saved.messages.iter().find(|m| m.id == message).unwrap();
    assert_eq!(terminal.role, "terminal");
    assert_eq!(terminal.text, second);
}

#[tokio::test]
async fn claude_code_steered_messages_that_start_their_own_turn_finish_in_the_same_run() {
    steer_running_turn("claude", include_str!("fixtures/claude.py")).await;
}

#[tokio::test]
async fn attachments_are_saved_outside_the_checkout_and_sent_to_the_agent() {
    use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
    use margin_core::model::NewAttachment;
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let peer = root.join("codex fixture.py");
    fs::write(&peer, include_str!("fixtures/codex.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let data = root.join("state");
    let service = Service::open(data.clone(), |_| {}).unwrap();
    service
        .save_settings(&Settings {
            harness: "codex".into(),
            executables: [("codex".to_string(), peer.to_string_lossy().into())].into(),
            model: None,
        })
        .unwrap();
    let task = service.create_task("", "Attachments", None).unwrap();
    let attach = |name: &str, mime_type: &str, data: &[u8]| NewAttachment {
        name: name.into(),
        mime_type: mime_type.into(),
        data: BASE64.encode(data),
    };
    let too_many = vec![attach("a.txt", "text/plain", b"a"); 11];
    assert!(service
        .start(&task.id, Action::Code("Too many".into(), too_many))
        .is_err());
    let files = vec![
        attach("../../screen shot.png", "image/png", b"\x89PNG fixture"),
        attach("notes.txt", "text/plain", b"remember this"),
    ];
    service
        .start(&task.id, Action::Code("What do these show?".into(), files))
        .unwrap();
    let pending = wait_for(&service, &task.id, |task| !task.approvals.is_empty()).await;
    service
        .approve(&task.id, &pending.approvals[0].id, "decline")
        .await
        .unwrap();
    let finished = wait_for(&service, &task.id, |task| task.status == "idle").await;

    let sent = finished.messages.iter().find(|m| m.role == "user").unwrap();
    assert_eq!(sent.text, "What do these show?");
    let names: Vec<&str> = sent.attachments.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["screen shot.png", "notes.txt"]);
    let folder = fs::canonicalize(data.join("attachments").join(&task.id)).unwrap();
    let workspace = service.task_worktree(&task.id).unwrap();
    for attachment in &sent.attachments {
        let path = fs::canonicalize(&attachment.path).unwrap();
        assert!(path.starts_with(&folder), "{path:?} is outside {folder:?}");
        assert!(!path.starts_with(&workspace));
    }
    assert_eq!(
        fs::read(&sent.attachments[1].path).unwrap(),
        b"remember this"
    );
    assert_eq!(sent.attachments[1].size, 13);

    let turn = fs::read_to_string(root.join("protocol.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .find(|request| request["method"] == "turn/start")
        .unwrap();
    let input = turn["params"]["input"].as_array().unwrap();
    // Context, the list of files, the image, then the user's words last.
    assert_eq!(input.len(), 4);
    let listing = input[1]["text"].as_str().unwrap();
    assert!(listing.contains(&sent.attachments[1].path), "{listing}");
    assert!(listing.contains(&sent.attachments[0].path), "{listing}");
    assert_eq!(input[2]["type"], "localImage");
    assert_eq!(input[2]["path"], sent.attachments[0].path.as_str());
    assert_eq!(input[3]["text"], "What do these show?");
    let thread = fs::read_to_string(root.join("protocol.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .find(|request| request["method"] == "thread/start")
        .unwrap();
    let roots = &thread["params"]["config"]["sandbox_workspace_write"]["writable_roots"];
    let readable = data.join("attachments").join(&task.id);
    assert!(
        roots
            .as_array()
            .unwrap()
            .contains(&readable.to_string_lossy().as_ref().into()),
        "{roots}"
    );
}

#[tokio::test]
async fn threads_sharing_a_checkout_through_project_aliases_run_at_the_same_time() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let repo = root.join("project");
    repository(&repo);
    let alias = root.join("project-alias");
    std::os::unix::fs::symlink(&repo, &alias).unwrap();
    let reference = git::text(&repo, &["symbolic-ref", "HEAD"]).unwrap();
    let options = || {
        Some(CreateTaskOptions {
            branch_ref: reference.clone(),
            checkout_mode: CheckoutMode::Reuse,
            new_branch: None,
        })
    };
    let peer = root.join("codex fixture.py");
    fs::write(&peer, include_str!("fixtures/codex.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let service = Service::open(root.join("state"), |_| {}).unwrap();
    service
        .save_settings(&Settings {
            harness: "codex".into(),
            executables: [("codex".to_string(), peer.to_string_lossy().into())].into(),
            model: None,
        })
        .unwrap();
    let first = service
        .create_task_with_options(repo.to_str().unwrap(), "First", None, options(), None)
        .unwrap();
    let second = service
        .create_task_with_options(alias.to_str().unwrap(), "Second", None, options(), None)
        .unwrap();
    assert_eq!(first.worktree_path, second.worktree_path);
    assert_eq!(first.repo_path, second.repo_path);
    service
        .start(&first.id, Action::Code("WAIT_FOR_INTERRUPT".into(), vec![]))
        .unwrap();
    wait_for(&service, &first.id, |t| {
        t.messages.iter().any(|m| m.role == "user")
    })
    .await;
    // Another thread starts a turn in the same checkout while the first is still running.
    service
        .start(&second.id, Action::Code("Overlap".into(), vec![]))
        .unwrap();
    let awaiting = wait_for(&service, &second.id, |t| {
        t.status == "needsApproval" || t.status == "error"
    })
    .await;
    assert_eq!(awaiting.status, "needsApproval", "{:?}", awaiting.error);
    assert_eq!(service.task(&first.id).unwrap().status, "running");
    // A third can join the busy checkout and save a diff of it.
    let third = service
        .create_task_with_options(alias.to_str().unwrap(), "Third", None, options(), None)
        .unwrap();
    assert_eq!(third.worktree_path, first.worktree_path);
    service.capture_diff(&third.id).unwrap();
    service.interrupt(&first.id).await.unwrap();
    wait_for(&service, &first.id, |t| t.status == "interrupted").await;
    // The checkout switched branch while the second thread waited; it is still the same
    // checkout, so the approval goes through and the thread follows the new branch.
    git::output(&repo, &["switch", "-c", "externally-switched"]).unwrap();
    service
        .approve(&second.id, &awaiting.approvals[0].id, "accept")
        .await
        .unwrap();
    let finished = wait_for(&service, &second.id, |t| {
        t.status == "idle" || t.status == "error"
    })
    .await;
    assert_eq!(finished.status, "idle", "{:?}", finished.error);
    assert_eq!(finished.branch, "externally-switched");
    service.shutdown().await;
}

#[tokio::test]
async fn archiving_is_reversible_durable_and_preserves_history_without_starting_turns() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let repo = root.join("project");
    repository(&repo);
    let peer = root.join("codex fixture.py");
    fs::write(&peer, include_str!("fixtures/codex.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let data = root.join("state");
    let updates = Arc::new(std::sync::Mutex::new(Vec::new()));
    let events = updates.clone();
    let service = Service::open(data.clone(), move |update| {
        if let Update::Task(task) = update {
            events.lock().unwrap().push(*task);
        }
    })
    .unwrap();
    service
        .save_settings(&Settings {
            harness: "codex".into(),
            executables: [("codex".to_string(), peer.to_string_lossy().into())].into(),
            model: None,
        })
        .unwrap();
    let task = service
        .create_task(repo.to_str().unwrap(), "Keep this work", None)
        .unwrap();
    assert!(!task.archived);
    service
        .start(&task.id, Action::Code("Update policy".into(), vec![]))
        .unwrap();
    assert!(service
        .set_task_archived(&task.id, true)
        .unwrap_err()
        .contains("Stop or finish"));
    let awaiting = wait_for(&service, &task.id, |t| t.status == "needsApproval").await;
    assert!(service.set_task_archived(&task.id, true).is_err());
    assert!(!service.task(&task.id).unwrap().archived);
    service
        .approve(&task.id, &awaiting.approvals[0].id, "accept")
        .await
        .unwrap();
    let ready = wait_for(&service, &task.id, |t| {
        t.status == "idle" || t.status == "error"
    })
    .await;
    assert_eq!(ready.status, "idle", "{:?}", ready.error);
    assert!(!ready.snapshots.is_empty());
    assert!(!ready.evidence.is_empty());
    service.shutdown().await;
    let protocol = fs::read(root.join("protocol.jsonl")).unwrap();
    let worktree = Path::new(&task.worktree_path);
    fs::write(worktree.join("untracked.txt"), "keep unsaved work\n").unwrap();
    let patch = git::text(worktree, &["diff"]).unwrap();
    // Archiving removes the thread's own worktree, so it refuses to drop uncommitted work.
    assert!(service
        .set_task_archived(&task.id, true)
        .unwrap_err()
        .contains("uncommitted changes"));
    assert!(!service.task(&task.id).unwrap().archived);
    assert_eq!(git::text(worktree, &["diff"]).unwrap(), patch);
    assert!(worktree.join("untracked.txt").exists());
    git::output(worktree, &["add", "-A"]).unwrap();
    git::output(worktree, &["commit", "-m", "Thread work"]).unwrap();
    let committed = git::text(worktree, &["rev-parse", "HEAD"]).unwrap();
    let archived = service.set_task_archived(&task.id, true).unwrap();
    assert!(!worktree.exists());
    assert_eq!(
        git::text(
            &repo,
            &["rev-parse", &format!("refs/heads/{}", task.branch)]
        )
        .unwrap(),
        committed,
        "The branch outlives the worktree"
    );
    let mut expected = serde_json::to_value(&ready).unwrap();
    expected["archived"] = serde_json::json!(true);
    assert_eq!(serde_json::to_value(&archived).unwrap(), expected);
    assert!(updates.lock().unwrap().last().unwrap().archived);
    assert!(service
        .start(&task.id, Action::Code("Must not run".into(), vec![]))
        .unwrap_err()
        .contains("Restore"));
    assert!(service
        .capture_diff(&task.id)
        .unwrap_err()
        .contains("Restore"));
    drop(service);
    let service = Service::open(data.clone(), |_| {}).unwrap();
    assert_eq!(
        serde_json::to_value(service.task(&task.id).unwrap()).unwrap(),
        expected
    );
    assert!(service.state().unwrap().tasks[0].archived);
    // Viewing an archived thread must not fail on its missing worktree.
    assert!(service.refresh(&task.id).unwrap().archived);
    // Restoring checks the branch out again, with the same Git identity.
    let restored = service.set_task_archived(&task.id, false).unwrap();
    assert_eq!(
        serde_json::to_value(restored).unwrap(),
        serde_json::to_value(&ready).unwrap()
    );
    assert_eq!(
        git::text(worktree, &["rev-parse", "HEAD"]).unwrap(),
        committed
    );
    assert_eq!(
        fs::read_to_string(worktree.join("untracked.txt")).unwrap(),
        "keep unsaved work\n"
    );
    drop(service);
    let service = Service::open(data, |_| {}).unwrap();
    assert!(!service.task(&task.id).unwrap().archived);
    assert_eq!(
        fs::read(root.join("protocol.jsonl")).unwrap(),
        protocol,
        "Archive/restore must not call Codex"
    );
    service
        .start(
            &task.id,
            Action::Code("Continue restored thread".into(), vec![]),
        )
        .unwrap();
    let awaiting = wait_for(&service, &task.id, |t| t.status == "needsApproval").await;
    service
        .approve(&task.id, &awaiting.approvals[0].id, "decline")
        .await
        .unwrap();
    let ready = wait_for(&service, &task.id, |t| {
        t.status == "idle" || t.status == "error"
    })
    .await;
    assert_eq!(ready.status, "idle", "{:?}", ready.error);
    service.shutdown().await;

    fs::write(
        repo.join("dirty.txt"),
        "uncommitted in the original checkout\n",
    )
    .unwrap();
    let reference = git::text(&repo, &["symbolic-ref", "HEAD"]).unwrap();
    let current = service
        .create_task_with_options(
            repo.to_str().unwrap(),
            "Work in the current checkout",
            None,
            Some(CreateTaskOptions {
                branch_ref: reference,
                checkout_mode: CheckoutMode::Reuse,
                new_branch: None,
            }),
            None,
        )
        .unwrap();
    assert!(
        service
            .set_task_archived(&current.id, true)
            .unwrap()
            .archived
    );
    assert!(repo.join("dirty.txt").exists());
    assert!(service.set_task_archived(&current.id, false).is_ok());
}

#[tokio::test]
async fn separate_tasks_can_run_concurrently_and_a_declined_command_does_not_execute() {
    let fixture = tempfile::tempdir().unwrap();
    let repo = fixture.path().join("project");
    repository(&repo);
    let peer = fixture.path().join("codex fixture.py");
    fs::write(&peer, include_str!("fixtures/codex.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let service = Service::open(fixture.path().join("state"), |_| {}).unwrap();
    service
        .save_settings(&Settings {
            harness: "codex".into(),
            executables: [("codex".to_string(), peer.to_string_lossy().into())].into(),
            model: None,
        })
        .unwrap();
    let first = service
        .create_task(
            repo.to_str().unwrap(),
            "First independent task",
            Some("fixture-model-a".into()),
        )
        .unwrap();
    let second = service
        .create_task(
            repo.to_str().unwrap(),
            "Second independent task",
            Some("fixture-model-b".into()),
        )
        .unwrap();
    assert_eq!(first.model.as_deref(), Some("fixture-model-a"));
    assert_eq!(second.model.as_deref(), Some("fixture-model-b"));
    assert!(service.state().unwrap().settings.model.is_none());
    for task in [&first, &second] {
        service
            .start(&task.id, Action::Code("Update policy".into(), vec![]))
            .unwrap();
    }
    let awaiting_first = wait_for(&service, &first.id, |t| t.status == "needsApproval").await;
    let awaiting_second = wait_for(&service, &second.id, |t| t.status == "needsApproval").await;
    service
        .approve(&first.id, &awaiting_first.approvals[0].id, "decline")
        .await
        .unwrap();
    service
        .approve(&second.id, &awaiting_second.approvals[0].id, "accept")
        .await
        .unwrap();
    let declined = wait_for(&service, &first.id, |t| {
        t.status == "idle" || t.status == "error"
    })
    .await;
    let completed = wait_for(&service, &second.id, |t| {
        t.status == "idle" || t.status == "error"
    })
    .await;
    assert_eq!(declined.status, "idle");
    assert_eq!(completed.status, "idle");
    assert!(declined.evidence.is_empty());
    assert!(declined.snapshots[0].files.is_empty());
    assert_eq!(
        fs::read_to_string(Path::new(&first.worktree_path).join("policy.ts")).unwrap(),
        "export const retries = 2;\n"
    );
    assert_eq!(completed.evidence[0].exit_code, Some(0));
    assert!(!completed.snapshots[0].files.is_empty());
    assert_protocol_model(fixture.path(), &declined);
    assert_protocol_model(fixture.path(), &completed);
    assert!(service.state().unwrap().settings.model.is_none());
    service.shutdown().await;
}

#[tokio::test]
async fn codex_mcp_tool_calls_ask_for_approval_instead_of_being_refused() {
    let fixture = tempfile::tempdir().unwrap();
    let repo = fixture.path().join("project");
    repository(&repo);
    let peer = fixture.path().join("codex fixture.py");
    fs::write(&peer, include_str!("fixtures/codex.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let service = Service::open(fixture.path().join("state"), |_| {}).unwrap();
    service
        .save_settings(&Settings {
            harness: "codex".into(),
            executables: [("codex".to_string(), peer.to_string_lossy().into())].into(),
            model: None,
        })
        .unwrap();
    for (decision, answer) in [
        ("accept", "MCP tool call accept"),
        ("decline", "MCP tool call decline"),
    ] {
        let task = service
            .create_task(repo.to_str().unwrap(), "Update the pull request", None)
            .unwrap();
        service
            .start(&task.id, Action::Code("MCP_APPROVAL".into(), vec![]))
            .unwrap();
        let awaiting = wait_for(&service, &task.id, |t| t.status == "needsApproval").await;
        let approval = &awaiting.approvals[0];
        assert_eq!(approval.method, "mcpServer/elicitation/request");
        assert_eq!(
            approval.command,
            r#"github: update_pull_request {"pull_number":7}"#
        );
        assert_eq!(
            approval.reason,
            r#"Allow GitHub to run tool "update_pull_request"?"#
        );
        service
            .approve(&task.id, &approval.id, decision)
            .await
            .unwrap();
        let finished = wait_for(&service, &task.id, |t| {
            t.status == "idle" || t.status == "error"
        })
        .await;
        assert!(finished.error.is_none(), "{:?}", finished.error);
        assert_eq!(finished.messages.last().unwrap().text, answer);
        assert!(!finished
            .messages
            .iter()
            .any(|m| m.text.contains("was refused")));
    }
    service.shutdown().await;
}

#[tokio::test]
async fn a_thread_follows_its_agent_to_a_new_branch_and_mcp_failures_show_once() {
    let fixture = tempfile::tempdir().unwrap();
    let repo = fixture.path().join("project");
    repository(&repo);
    let peer = fixture.path().join("codex fixture.py");
    fs::write(&peer, include_str!("fixtures/codex.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let dir = fixture.path().join("config");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("init.lua"),
        format!(
            "heffatron.executables.codex = [[{}]]\nheffatron.auto_approve = true",
            peer.display()
        ),
    )
    .unwrap();
    let service = Service::open(fixture.path().join("state"), |_| {}).unwrap();
    service.apply_config(&config::load(&dir).unwrap());
    let task = service
        .create_task(repo.to_str().unwrap(), "Pull request", None)
        .unwrap();
    let turn = |prompt: &str| {
        service
            .start(&task.id, Action::Code(prompt.into(), vec![]))
            .unwrap();
        wait_for(&service, &task.id, |t| {
            t.status == "idle" || t.status == "error"
        })
    };
    // The agent switches branch, then asks to run a command, which auto-approval checks
    // against the thread's checkout halfway through the turn.
    let switched = turn("MCP_DOWN SWITCH_BRANCH oh/pull-request").await;
    assert_eq!(switched.status, "idle", "{:?}", switched.error);
    assert_eq!(switched.branch, "oh/pull-request");
    assert_eq!(switched.evidence[0].output, "1 check passed\n");
    assert!(switched
        .messages
        .iter()
        .any(|m| m.role == "system" && m.text.contains("now works on oh/pull-request")));
    let next = turn("MCP_DOWN Again").await;
    assert_eq!(next.status, "idle", "{:?}", next.error);
    let failures = next
        .messages
        .iter()
        .filter(|m| m.text.contains("could not start MCP server elastic_cloud"))
        .count();
    assert_eq!(failures, 1);
    // A checkout replaced by another repository is still refused.
    let worktree = Path::new(&next.worktree_path).to_path_buf();
    fs::rename(&worktree, fixture.path().join("moved")).unwrap();
    repository(&worktree);
    git::output(&worktree, &["switch", "-qc", "oh/pull-request"]).unwrap();
    assert!(service.task_worktree(&task.id).is_err());
    service.shutdown().await;
}

#[tokio::test]
async fn codex_warnings_retries_and_its_exit_reason_reach_the_thread() {
    let fixture = tempfile::tempdir().unwrap();
    let repo = fixture.path().join("project");
    repository(&repo);
    let peer = fixture.path().join("codex fixture.py");
    fs::write(&peer, include_str!("fixtures/codex.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let service = Service::open(fixture.path().join("state"), |_| {}).unwrap();
    service
        .save_settings(&Settings {
            harness: "codex".into(),
            executables: [("codex".to_string(), peer.to_string_lossy().into())].into(),
            model: None,
        })
        .unwrap();
    let task = service
        .create_task(repo.to_str().unwrap(), "Crash", None)
        .unwrap();
    service
        .start(&task.id, Action::Code("CRASH".into(), vec![]))
        .unwrap();
    let failed = wait_for(&service, &task.id, |t| t.status == "error").await;
    let error = failed.error.unwrap_or_default();
    assert!(
        error.starts_with("Codex exited: Error: failed to open daemon process"),
        "{error}"
    );
    let notes: Vec<_> = failed
        .messages
        .iter()
        .filter(|m| m.role == "system")
        .map(|m| m.text.as_str())
        .collect();
    assert!(
        notes.contains(&"Codex: stream disconnected Retrying."),
        "{notes:?}"
    );
    assert!(
        notes.contains(&"Codex: sandbox is not set up\nRun codex sandbox setup."),
        "{notes:?}"
    );
    service.shutdown().await;
}

#[tokio::test]
async fn auto_approve_accepts_requests_like_any_other_tool_call() {
    let fixture = tempfile::tempdir().unwrap();
    let repo = fixture.path().join("project");
    repository(&repo);
    let peer = fixture.path().join("codex fixture.py");
    fs::write(&peer, include_str!("fixtures/codex.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let dir = fixture.path().join("config");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("init.lua"),
        format!(
            "heffatron.executables.codex = [[{}]]\nheffatron.auto_approve = true",
            peer.display()
        ),
    )
    .unwrap();
    let service = Service::open(fixture.path().join("state"), |_| {}).unwrap();
    service.apply_config(&config::load(&dir).unwrap());
    let task = service
        .create_task(repo.to_str().unwrap(), "Auto", None)
        .unwrap();
    service
        .start(&task.id, Action::Code("Update the policy".into(), vec![]))
        .unwrap();
    // The fixture's turn stops for a command approval, then runs the command if accepted.
    let finished = wait_for(&service, &task.id, |t| {
        t.status == "idle" || t.status == "error"
    })
    .await;
    assert_eq!(finished.status, "idle", "{:?}", finished.error);
    assert!(finished.approvals.is_empty());
    assert_eq!(finished.evidence[0].output, "1 check passed\n");
    // The command shows as an ordinary tool call, with nothing else in the chat.
    assert!(finished
        .messages
        .iter()
        .all(|m| !m.text.to_lowercase().contains("approv")));
    assert!(finished.messages.iter().any(|m| m.role == "tool"));
    service.shutdown().await;
}

#[tokio::test]
async fn codex_sub_agent_approvals_are_shown_instead_of_left_unanswered() {
    let fixture = tempfile::tempdir().unwrap();
    let repo = fixture.path().join("project");
    repository(&repo);
    let peer = fixture.path().join("codex fixture.py");
    fs::write(&peer, include_str!("fixtures/codex.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let service = Service::open(fixture.path().join("state"), |_| {}).unwrap();
    service
        .save_settings(&Settings {
            harness: "codex".into(),
            executables: [("codex".to_string(), peer.to_string_lossy().into())].into(),
            model: None,
        })
        .unwrap();
    let task = service
        .create_task(repo.to_str().unwrap(), "Delegate the tests", None)
        .unwrap();
    service
        .start(&task.id, Action::Code("CHILD_APPROVAL".into(), vec![]))
        .unwrap();
    let awaiting = wait_for(&service, &task.id, |t| t.status == "needsApproval").await;
    assert_eq!(awaiting.approvals[0].command, "cargo test");
    service
        .approve(&task.id, &awaiting.approvals[0].id, "accept")
        .await
        .unwrap();
    let finished = wait_for(&service, &task.id, |t| {
        t.status == "idle" || t.status == "error"
    })
    .await;
    assert!(finished.error.is_none(), "{:?}", finished.error);
    assert_eq!(
        finished.messages.last().unwrap().text,
        "Sub-agent command accept"
    );
    service.shutdown().await;
}

#[tokio::test]
async fn local_sessions_preserve_revisions_approvals_evidence_and_restart_history() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let repo = root.join("project café with spaces");
    repository(&repo);
    let peer = root.join("codex fixture.py");
    fs::write(&peer, include_str!("fixtures/codex.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let service = Service::open(root.join("state"), |_| {}).unwrap();
    service
        .save_settings(&Settings {
            harness: "codex".into(),
            executables: [("codex".to_string(), peer.to_string_lossy().into())].into(),
            model: None,
        })
        .unwrap();
    let task = service
        .create_task(
            repo.to_str().unwrap(),
            "Bound retries",
            Some("fixture-model-task".into()),
        )
        .unwrap();
    let second = service
        .create_task(repo.to_str().unwrap(), "Separate task", None)
        .unwrap();
    // Neither a later global default nor a second task changes this task's model.
    service
        .save_settings(&Settings {
            harness: "codex".into(),
            executables: [("codex".to_string(), peer.to_string_lossy().into())].into(),
            model: Some("fixture-global-default".into()),
        })
        .unwrap();
    service
        .start(&task.id, Action::Code("Update the policy".into(), vec![]))
        .unwrap();
    let awaiting = wait_for(&service, &task.id, |t| t.status == "needsApproval").await;
    assert!(
        service.capture_diff(&task.id).is_err(),
        "no two writers per task"
    );
    service
        .approve(&task.id, &awaiting.approvals[0].id, "accept")
        .await
        .unwrap();
    let ready = wait_for(&service, &task.id, |t| {
        t.status == "idle" || t.status == "error"
    })
    .await;
    assert_eq!(ready.status, "idle", "{:?}", ready.error);
    let saved = ready.snapshots.last().unwrap().clone();
    assert!(!saved.hunks.is_empty());
    assert_eq!(ready.evidence[0].exit_code, Some(0));
    assert!(ready.evidence[0].output.contains("1 check passed"));
    assert_eq!(
        ready.evidence[0].snapshot_id.as_deref(),
        Some(saved.id.as_str())
    );
    assert!(!ready.evidence[0].stale);
    assert_eq!(
        fs::read_to_string(Path::new(&second.worktree_path).join("policy.ts")).unwrap(),
        "export const retries = 2;\n"
    );
    service
        .start(
            &task.id,
            Action::Code("Why this limit? Adjust it.".into(), vec![]),
        )
        .unwrap();
    let awaiting = wait_for(&service, &task.id, |t| t.status == "needsApproval").await;
    service
        .approve(&task.id, &awaiting.approvals[0].id, "accept")
        .await
        .unwrap();
    let edited = wait_for(&service, &task.id, |t| {
        t.status == "idle" || t.status == "error"
    })
    .await;
    assert_eq!(edited.status, "idle", "{:?}", edited.error);
    assert_eq!(edited.snapshots.len(), 2);
    assert_eq!(edited.snapshots[0].diff, saved.diff);
    assert!(edited.snapshots[0].stale);
    assert_eq!(
        edited.evidence.len(),
        2,
        "reused provider item IDs must not replace old evidence"
    );
    assert!(edited.evidence[0].stale);
    assert!(!edited.evidence[1].stale);
    fs::write(
        Path::new(&edited.worktree_path).join("policy.ts"),
        "external editor changed this\n",
    )
    .unwrap();
    let stale = service.refresh(&task.id).unwrap();
    assert!(stale.snapshots.iter().all(|s| s.stale));
    assert!(stale.evidence.iter().all(|e| e.stale));
    drop(service);
    let restored = Service::open(root.join("state"), |_| {}).unwrap();
    assert_eq!(
        restored.task(&task.id).unwrap().model.as_deref(),
        Some("fixture-model-task")
    );
    assert!(restored.task(&second.id).unwrap().model.is_none());
    // Exercise resumed coding after a process/store restart as well.
    for id in [&task.id, &second.id] {
        restored
            .start(id, Action::Code("Continue after restart".into(), vec![]))
            .unwrap();
        let awaiting = wait_for(&restored, id, |t| t.status == "needsApproval").await;
        restored
            .approve(id, &awaiting.approvals[0].id, "decline")
            .await
            .unwrap();
        let ready = wait_for(&restored, id, |t| t.status == "idle" || t.status == "error").await;
        assert_eq!(ready.status, "idle", "{:?}", ready.error);
    }
    let requests = assert_protocol_model(root, &restored.task(&task.id).unwrap());
    // Started and resumed sessions let commits write the project's .git without asking.
    let git = fs::canonicalize(&repo).unwrap().join(".git");
    let sessions: Vec<_> = requests
        .iter()
        .filter(|r| r["method"] == "thread/start" || r["method"] == "thread/resume")
        .collect();
    assert!(sessions.iter().any(|r| r["method"] == "thread/resume"));
    for request in sessions {
        assert_eq!(request["params"]["sandbox"], "workspace-write");
        // Resuming skips the full history, which Codex reports as deprecated.
        if request["method"] == "thread/resume" {
            assert_eq!(request["params"]["excludeTurns"], true);
        }
        let roots = &request["params"]["config"]["sandbox_workspace_write"]["writable_roots"];
        assert!(
            roots
                .as_array()
                .unwrap()
                .contains(&git.to_string_lossy().as_ref().into()),
            "{roots}"
        );
    }
    let coding: Vec<_> = requests
        .iter()
        .filter(|r| r["method"] == "turn/start" && r["params"].get("sandboxPolicy").is_none())
        .collect();
    assert_eq!(coding.len(), 3);
    assert!(coding[0]["params"]["input"][0]["text"]
        .as_str()
        .unwrap()
        .contains("html-artifact"));
    for request in &coding {
        // Saved diffs stay in the app; they are not sent to the agent.
        assert!(turn_context(request).get("latestSnapshot").is_none());
        assert_eq!(request["params"]["approvalPolicy"], "on-request");
    }
    for (request, prompt) in coding.iter().zip([
        "Update the policy",
        "Why this limit? Adjust it.",
        "Continue after restart",
    ]) {
        assert_eq!(request["params"]["input"][1]["text"], prompt);
    }
    let visible = restored.task(&task.id).unwrap();
    assert_eq!(
        visible
            .messages
            .iter()
            .filter(|m| m.role == "user")
            .map(|m| m.text.as_str())
            .collect::<Vec<_>>(),
        [
            "Update the policy",
            "Why this limit? Adjust it.",
            "Continue after restart"
        ]
    );
    assert!(requests.iter().any(|r| r["method"] == "thread/resume"));
    assert!(requests.iter().all(|r| r["method"] != "turn/start"
        || (r["params"].get("outputSchema").is_none()
            && r["params"].get("sandboxPolicy").is_none())));
    assert_protocol_model(root, &restored.task(&second.id).unwrap());
    restored
        .start(
            &second.id,
            Action::Code("WAIT_FOR_INTERRUPT".into(), vec![]),
        )
        .unwrap();
    wait_for(&restored, &second.id, |t| {
        t.messages.iter().any(|m| m.role == "user")
    })
    .await;
    restored.interrupt(&second.id).await.unwrap();
    let interrupted = wait_for(&restored, &second.id, |t| t.status == "interrupted").await;
    assert_eq!(interrupted.snapshots.len(), 1);
    restored.shutdown().await;
}

#[tokio::test]
async fn history_saved_with_change_briefs_still_loads_and_chats() {
    use margin_core::store::Store;
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let repo = root.join("project");
    repository(&repo);
    let peer = root.join("codex.py");
    fs::write(&peer, include_str!("fixtures/codex.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let data = root.join("state");
    let service = Service::open(data.clone(), |_| {}).unwrap();
    service
        .save_settings(&Settings {
            harness: "codex".into(),
            executables: [("codex".to_string(), peer.to_string_lossy().into())].into(),
            model: None,
        })
        .unwrap();
    let task = service
        .create_task(
            repo.to_str().unwrap(),
            "Legacy",
            Some("isolated-model".into()),
        )
        .unwrap();
    let worktree = Path::new(&task.worktree_path);
    fs::write(worktree.join("policy.ts"), "saved revision\n").unwrap();
    let snapshot = git::capture(worktree, &task.base_commit).unwrap();
    // A thread as older versions saved it: a brief and its error on each snapshot,
    // section discussions, and the status they gave a thread writing a brief.
    let mut legacy = serde_json::to_value(&task).unwrap();
    let mut saved = serde_json::to_value(&snapshot).unwrap();
    saved["review"] = serde_json::json!({"summary": "Old brief", "steps": [], "limitations": []});
    saved["reviewError"] = serde_json::Value::Null;
    legacy["snapshots"] = serde_json::json!([saved]);
    legacy["conversations"] =
        serde_json::json!([{"snapshotId": snapshot.id, "stepId": "step-1", "messages": []}]);
    legacy["status"] = "reviewing".into();
    let legacy: margin_core::model::Task = serde_json::from_value(legacy).unwrap();
    Store::open(&data.join("margin.sqlite3"))
        .unwrap()
        .save(&legacy)
        .unwrap();
    drop(service);
    let service = Service::open(data.clone(), |_| {}).unwrap();
    let loaded = service.task(&task.id).unwrap();
    assert_eq!(
        loaded.status, "interrupted",
        "a brief in progress is not resumed"
    );
    assert_eq!(loaded.snapshots[0].diff, snapshot.diff);
    let reloaded = serde_json::to_value(&loaded).unwrap();
    assert!(reloaded.get("conversations").is_none());
    assert!(reloaded["snapshots"][0].get("review").is_none());

    let prompt = "  Why did this change?\nKeep my words intact: café.  ";
    service
        .start(&task.id, Action::Code(prompt.into(), vec![]))
        .unwrap();
    let awaiting = wait_for(&service, &task.id, |t| {
        t.status == "needsApproval" || t.status == "error"
    })
    .await;
    assert_eq!(awaiting.status, "needsApproval", "{:?}", awaiting.error);
    let requests = assert_protocol_model(root, &task);
    let coding = requests
        .iter()
        .find(|r| r["method"] == "turn/start")
        .unwrap();
    assert_eq!(coding["params"]["input"][1]["text"], prompt);
    assert!(turn_context(coding).get("latestSnapshot").is_none());
    service
        .approve(&task.id, &awaiting.approvals[0].id, "decline")
        .await
        .unwrap();
    let completed = wait_for(&service, &task.id, |t| {
        t.status == "idle" || t.status == "error"
    })
    .await;
    assert_eq!(completed.status, "idle", "{:?}", completed.error);
    service.shutdown().await;
}

#[tokio::test]
#[ignore = "Run explicitly with MARGIN_CODEX_PATH set; requires installed Codex 0.172 or newer, but no model invocation"]
async fn real_codex_initializes_and_exposes_account_without_a_model_turn() {
    let root = tempfile::tempdir().unwrap();
    let binary = std::env::var("MARGIN_CODEX_PATH")
        .expect("Set MARGIN_CODEX_PATH to an installed Codex executable");
    let client = Client::start(&binary, root.path()).await.unwrap();
    let account = client
        .request("account/read", serde_json::json!({"refreshToken":false}))
        .await
        .unwrap();
    assert!(account.get("requiresOpenaiAuth").is_some());
    let thread = client.request("thread/start", serde_json::json!({"cwd":root.path(),"sandbox":"read-only","approvalPolicy":"never","ephemeral":true})).await.unwrap();
    assert!(thread["thread"]["id"].is_string());
    client.close().await;
}

#[tokio::test]
async fn claude_code_threads_stream_ask_for_commands_resume_and_save_diffs() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let repo = root.join("project");
    repository(&repo);
    let peer = root.join("claude fixture.py");
    fs::write(&peer, include_str!("fixtures/claude.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let updates = Arc::new(std::sync::Mutex::new(Vec::new()));
    let events = updates.clone();
    let service = Service::open(root.join("state"), move |update| {
        events.lock().unwrap().push(update)
    })
    .unwrap();
    service
        .save_settings(&Settings {
            harness: "claude".into(),
            executables: [("claude".to_string(), peer.to_string_lossy().into())].into(),
            model: None,
        })
        .unwrap();
    let config_dir = root.join("config");
    service.set_config_dir(config_dir.clone());
    let models = service.list_models("claude").await.unwrap();
    assert_eq!(
        serde_json::to_value(&models).unwrap(),
        serde_json::json!([
            {"id": "opus", "name": "Opus", "description": "Opus 5.5", "isDefault": true,
             "efforts": ["low", "medium", "high", "xhigh", "max"], "defaultEffort": null},
            {"id": "haiku", "name": "Haiku", "description": "Haiku 5.5", "isDefault": false,
             "efforts": ["low", "medium", "high"], "defaultEffort": null}
        ])
    );
    let diagnostics = serde_json::to_value(service.diagnostics().await).unwrap();
    let claude = diagnostics["harnesses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["id"] == "claude")
        .unwrap();
    assert_eq!(claude["version"], "2.1.332 (Claude Code)");
    assert_eq!(claude["authenticated"], true);
    assert_eq!(claude["accountLabel"], "dev@example.com");

    // The settings default picks the harness; the model is passed through.
    let task = service
        .create_task(
            repo.to_str().unwrap(),
            "Verify policy",
            Some("haiku".into()),
        )
        .unwrap();
    assert_eq!(task.harness, "claude");
    service
        .set_task_effort(&task.id, Some("high".into()))
        .unwrap();
    service
        .start(&task.id, Action::Code("Add the constant".into(), vec![]))
        .unwrap();
    let awaiting = wait_for(&service, &task.id, |t| t.status == "needsApproval").await;
    let approval = &awaiting.approvals[0];
    assert_eq!(approval.method, "Bash");
    assert!(approval.command.contains("1 check passed"));
    assert_eq!(approval.reason, "Run fixture verification");
    assert!(
        awaiting.snapshots.is_empty() && awaiting.evidence[0].finished_at.is_none(),
        "The command must not be recorded as finished before approval"
    );
    service
        .approve(&task.id, &approval.id, "accept")
        .await
        .unwrap();
    let done = wait_for(&service, &task.id, |t| {
        t.status == "idle" || t.status == "error"
    })
    .await;
    assert_eq!(done.status, "idle", "{:?}", done.error);
    let assistant: Vec<_> = done
        .messages
        .iter()
        .filter(|m| m.role == "assistant")
        .map(|m| m.text.as_str())
        .collect();
    assert_eq!(
        assistant,
        ["Editing the policy.", "Fixture coding complete."]
    );
    // Edits arrive as Codex reports them, with a unified diff, so the chat renders both alike.
    assert!(done.messages.iter().any(|m| m.role == "tool"
        && m.text
            == r#"File changes: [{"diff":"@@ -1,1 +1,2 @@\n export const retries = 2;\n+export const verified = 5;\n","kind":{"type":"update"},"path":"policy.ts"}]"#));
    let evidence = &done.evidence[0];
    assert_eq!(evidence.exit_code, Some(0));
    assert_eq!(evidence.output, "1 check passed\n");
    assert!(!evidence.stale);
    let snapshot = done.snapshots.last().unwrap();
    assert_eq!(evidence.snapshot_id.as_ref(), Some(&snapshot.id));
    assert!(!snapshot.hunks.is_empty());
    // The window gets streamed reply text as it arrives, and threads without their
    // saved diffs and command output, which would make every update grow with history.
    {
        let updates = updates.lock().unwrap();
        let streamed: Vec<_> = updates
            .iter()
            .filter_map(|update| match update {
                Update::Text(text) if text.task_id == task.id => Some(text.text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(streamed, ["Editing the ", "policy."]);
        let sent: Vec<_> = updates
            .iter()
            .filter_map(|update| match update {
                Update::Task(sent) if sent.id == task.id => Some(sent),
                _ => None,
            })
            .collect();
        assert!(sent
            .iter()
            .all(|t| t.snapshots.is_empty() && t.evidence.is_empty()));
        let last = sent.last().unwrap();
        assert_eq!(last.status, "idle");
        assert_eq!(
            serde_json::to_value(&last.messages).unwrap(),
            serde_json::to_value(&done.messages).unwrap()
        );
    }

    // A second message continues the same Claude Code session.
    service
        .start(&task.id, Action::Code("Again".into(), vec![]))
        .unwrap();
    let awaiting = wait_for(&service, &task.id, |t| t.status == "needsApproval").await;
    service
        .approve(&task.id, &awaiting.approvals[0].id, "decline")
        .await
        .unwrap();
    let declined = wait_for(&service, &task.id, |t| {
        t.status == "idle" || t.status == "error"
    })
    .await;
    assert_eq!(declined.status, "idle", "{:?}", declined.error);
    let record = declined.evidence.last().unwrap();
    assert_eq!(record.exit_code, None);
    assert!(record.output.contains("did not run"));
    service.shutdown().await;

    let protocol: Vec<serde_json::Value> = fs::read_to_string(root.join("claude-protocol.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let turns: Vec<_> = protocol.iter().filter(|r| r["kind"] == "turn").collect();
    assert_eq!(
        turns.len(),
        2,
        "one session per coding turn, and no brief turns"
    );
    let args = |i: usize| -> Vec<&str> {
        turns[i]["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap())
            .collect()
    };
    let flag = |args: &[&str], name: &str| {
        args.iter()
            .position(|a| *a == name)
            .map(|i| args[i + 1].to_string())
    };
    let thread = declined.thread_id.clone().unwrap();
    assert_eq!(flag(&args(0), "--session-id"), Some(thread.clone()));
    assert_eq!(flag(&args(0), "--model").as_deref(), Some("haiku"));
    assert_eq!(flag(&args(0), "--effort").as_deref(), Some("high"));
    assert_eq!(
        flag(&args(0), "--permission-prompt-tool").as_deref(),
        Some("stdio")
    );
    assert_eq!(flag(&args(0), "--permission-mode").as_deref(), Some("auto"));
    assert_eq!(flag(&args(1), "--resume"), Some(thread.clone()));
    // Coding turns may edit the app's config folder and are told how.
    assert_eq!(flag(&args(0), "--add-dir").as_deref(), config_dir.to_str());
    let context = turns[0]["context"].as_str().unwrap();
    assert!(context.contains(&format!("Config folder: {}.", config_dir.display())));
    // Delegation goes through sub-threads: the built-in Agent tool is only for quick
    // lookups, and nothing runs in the background, since the CLI closes with the turn.
    assert!(context.contains("The sub-threads block is the only way to delegate work."));
    assert!(!context.contains("Do not start sub-threads for a single task"));
    for turn in &turns {
        assert_eq!(turn["backgroundTasksDisabled"], "1");
    }
    assert_eq!(turns[1]["session"], thread);
    assert!(turns[0]["prompt"] == "Add the constant" && turns[1]["prompt"] == "Again");
    for turn in &turns {
        assert_eq!(turn["cwd"], task.worktree_path);
    }
    let decisions: Vec<_> = protocol
        .iter()
        .filter(|r| r["kind"] == "decision")
        .collect();
    assert_eq!(decisions[0]["behavior"], "allow");
    assert!(decisions[0]["input"]["command"]
        .as_str()
        .unwrap()
        .contains("check passed"));
    assert_eq!(decisions[1]["behavior"], "deny");
}

#[tokio::test]
async fn amp_threads_show_edits_and_commands_continue_their_thread_and_ask_in_chat() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let repo = root.join("project");
    repository(&repo);
    let peer = root.join("amp fixture.py");
    fs::write(&peer, include_str!("fixtures/amp.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let service = Service::open(root.join("state"), |_| {}).unwrap();
    service
        .save_settings(&Settings {
            harness: "amp".into(),
            executables: [("amp".to_string(), peer.to_string_lossy().into())].into(),
            model: None,
        })
        .unwrap();
    let models = service.list_models("amp").await.unwrap();
    assert_eq!(
        serde_json::to_value(&models).unwrap(),
        serde_json::json!([
            {"id": "anthropic/claude-opus-5-5", "name": "Opus 5.5", "description": "Long builds",
             "isDefault": true, "efforts": ["low", "medium", "high"], "defaultEffort": "medium"},
            {"id": "openai/gpt-6-astra", "name": "GPT-6 Astra", "description": "Hard bugs",
             "isDefault": false, "efforts": ["medium", "high"], "defaultEffort": "high"}
        ])
    );
    let diagnostics = serde_json::to_value(service.diagnostics().await).unwrap();
    let amp = diagnostics["harnesses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["id"] == "amp")
        .unwrap();
    assert_eq!(amp["version"], "0.0.1797321638-gbd5d08");
    assert_eq!(amp["authenticated"], true);
    assert_eq!(amp["accountLabel"], "dev@example.com");

    let task = service
        .create_task(
            repo.to_str().unwrap(),
            "Verify policy",
            Some("openai/gpt-6-astra".into()),
        )
        .unwrap();
    assert_eq!(task.harness, "amp");
    service
        .set_task_effort(&task.id, Some("high".into()))
        .unwrap();
    service
        .start(&task.id, Action::Code("Add the constant".into(), vec![]))
        .unwrap();
    let done = wait_for(&service, &task.id, |t| {
        t.status == "idle" || t.status == "error"
    })
    .await;
    assert_eq!(done.status, "idle", "{:?}", done.error);
    let assistant: Vec<_> = done
        .messages
        .iter()
        .filter(|m| m.role == "assistant")
        .map(|m| m.text.as_str())
        .collect();
    assert_eq!(
        assistant,
        ["Editing the policy.", "Fixture coding complete."]
    );
    // Edits arrive as Codex reports them, so the chat renders every agent's edits alike.
    let changes: Vec<_> = done
        .messages
        .iter()
        .filter(|m| m.role == "tool" && m.text.starts_with("File changes: "))
        .map(|m| m.text.as_str())
        .collect();
    assert_eq!(
        changes,
        [
            r#"File changes: [{"diff":"@@ -1,1 +1,2 @@\n export const retries = 2;\n+export const verified = 5;\n","kind":{"type":"update"},"path":"policy.ts"}]"#,
            r#"File changes: [{"diff":"one\ntwo\n","kind":{"type":"add"},"path":"notes.md"}]"#,
        ]
    );
    let evidence = &done.evidence[0];
    assert_eq!(evidence.exit_code, Some(0));
    assert_eq!(evidence.output, "1 check passed\n");
    // Amp names a new thread only once it reads the first message.
    let thread = done.thread_id.clone().unwrap();
    assert!(thread.starts_with("T-"), "{thread}");

    // A tool call that asks the user ends the turn with the question, in the same thread.
    service
        .start(&task.id, Action::Code("ASK_TOOL".into(), vec![]))
        .unwrap();
    let asking = wait_for(&service, &task.id, |t| {
        !["running", "needsApproval"].contains(&t.status.as_str())
    })
    .await;
    assert_eq!(asking.status, "asking", "{:?}", asking.error);
    assert_eq!(
        asking.messages.last().unwrap().text,
        "Which file?\n- policy.ts\n- other.ts"
    );
    service.shutdown().await;

    let turns: Vec<serde_json::Value> = fs::read_to_string(root.join("amp-protocol.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .filter(|r: &serde_json::Value| r["kind"] == "turn")
        .collect();
    assert_eq!(turns.len(), 2);
    let args = |i: usize| -> Vec<&str> {
        turns[i]["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap())
            .collect()
    };
    let flag = |args: &[&str], name: &str| {
        args.iter()
            .position(|a| *a == name)
            .map(|i| args[i + 1].to_string())
    };
    // The model and effort are set when Amp creates the thread, which keeps them.
    let first = args(0);
    assert_eq!(
        flag(&first, "--model").as_deref(),
        Some("openai/gpt-6-astra")
    );
    assert_eq!(flag(&first, "--effort").as_deref(), Some("high"));
    assert!(first.contains(&"--no-archive-after-execute"));
    let second = args(1);
    assert_eq!(second[..3], ["threads", "continue", thread.as_str()]);
    assert!(!second.contains(&"--model"));
    for turn in &turns {
        assert_eq!(turn["cwd"], task.worktree_path);
    }
    assert!(turns[0]["context"]
        .as_str()
        .unwrap()
        .contains("heffatron2000 context for this turn"));
}

#[tokio::test]
#[ignore = "Run explicitly with MARGIN_AMP_PATH set; requires an installed, signed-in Amp CLI, but no model invocation"]
async fn real_amp_reports_models_and_account_without_a_model_turn() {
    let root = tempfile::tempdir().unwrap();
    let binary =
        std::env::var("MARGIN_AMP_PATH").expect("Set MARGIN_AMP_PATH to an installed Amp CLI");
    let service = Service::open(root.path().join("state"), |_| {}).unwrap();
    service
        .save_settings(&Settings {
            harness: "amp".into(),
            executables: [("amp".to_string(), binary)].into(),
            model: None,
        })
        .unwrap();
    let models = service.list_models("amp").await.unwrap();
    assert!(
        models.iter().filter(|m| m.is_default).count() == 1,
        "{models:?}"
    );
    let diagnostics = serde_json::to_value(service.diagnostics().await).unwrap();
    let amp = diagnostics["harnesses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["id"] == "amp")
        .unwrap();
    assert!(
        amp["version"].as_str().unwrap().starts_with("0.0."),
        "{amp}"
    );
    assert!(amp["authenticated"].is_boolean(), "{amp}");
}

#[tokio::test]
async fn amp_steered_messages_finish_in_the_same_run() {
    steer_running_turn("amp", include_str!("fixtures/amp.py")).await;
}

#[tokio::test]
async fn opencode_threads_ask_for_commands_show_edits_and_resume_their_session() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let repo = root.join("project");
    repository(&repo);
    let peer = root.join("opencode fixture.py");
    fs::write(&peer, include_str!("fixtures/opencode.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let service = Service::open(root.join("state"), |_| {}).unwrap();
    service
        .save_settings(&Settings {
            harness: "opencode".into(),
            executables: [("opencode".to_string(), peer.to_string_lossy().into())].into(),
            model: None,
        })
        .unwrap();
    let config_dir = root.join("config");
    service.set_config_dir(config_dir.clone());
    // Reasoning variants are listed in increasing order, whatever order opencode gives.
    let models = service.list_models("opencode").await.unwrap();
    assert_eq!(
        serde_json::to_value(&models).unwrap(),
        serde_json::json!([
            {"id": "opencode/big-pickle", "name": "Big Pickle", "description": "opencode",
             "isDefault": false, "efforts": [], "defaultEffort": null},
            {"id": "anthropic/claude-opus-5-5", "name": "Claude Opus 5.5", "description": "anthropic",
             "isDefault": false, "efforts": ["low", "high", "max"], "defaultEffort": null}
        ])
    );
    let diagnostics = serde_json::to_value(service.diagnostics().await).unwrap();
    let opencode = diagnostics["harnesses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["id"] == "opencode")
        .unwrap();
    assert_eq!(opencode["version"], "1.19.6");
    assert_eq!(opencode["authenticated"], true);
    assert_eq!(opencode["accountLabel"], "GitHub Copilot, Anthropic");

    let task = service
        .create_task(
            repo.to_str().unwrap(),
            "Verify policy",
            Some("anthropic/claude-opus-5-5".into()),
        )
        .unwrap();
    assert_eq!(task.harness, "opencode");
    service
        .set_task_effort(&task.id, Some("high".into()))
        .unwrap();
    service
        .start(&task.id, Action::Code("Add the constant".into(), vec![]))
        .unwrap();
    let awaiting = wait_for(&service, &task.id, |t| t.status == "needsApproval").await;
    let approval = &awaiting.approvals[0];
    assert_eq!(approval.method, "bash");
    assert!(approval.command.contains("1 check passed"));
    service
        .approve(&task.id, &approval.id, "accept")
        .await
        .unwrap();
    let done = wait_for(&service, &task.id, |t| {
        t.status == "idle" || t.status == "error"
    })
    .await;
    assert_eq!(done.status, "idle", "{:?}", done.error);
    let assistant: Vec<_> = done
        .messages
        .iter()
        .filter(|m| m.role == "assistant")
        .map(|m| m.text.as_str())
        .collect();
    assert_eq!(
        assistant,
        ["Editing the policy.", "Fixture coding complete."]
    );
    // Edits arrive as Codex reports them, so the chat renders every agent's edits alike.
    let changes: Vec<_> = done
        .messages
        .iter()
        .filter(|m| m.role == "tool" && m.text.starts_with("File changes: "))
        .map(|m| m.text.as_str())
        .collect();
    assert_eq!(
        changes,
        [
            r#"File changes: [{"diff":"@@ -1,1 +1,2 @@\n export const retries = 2;\n+export const verified = 5;\n","kind":{"type":"update"},"path":"policy.ts"}]"#,
            r#"File changes: [{"diff":"one\ntwo\n","kind":{"type":"add"},"path":"notes.md"}]"#,
        ]
    );
    assert!(done
        .messages
        .iter()
        .any(|m| m.role == "tool" && m.text == "read policy.ts"));
    // Output streamed while the command ran is not repeated.
    let evidence = &done.evidence[0];
    assert_eq!(evidence.exit_code, Some(0));
    assert_eq!(evidence.output, "1 check passed\n");
    let thread = done.thread_id.clone().unwrap();
    assert_eq!(thread, "ses_fixture");

    // A second message resumes the same session; a declined command does not run.
    service
        .start(&task.id, Action::Code("Again".into(), vec![]))
        .unwrap();
    let awaiting = wait_for(&service, &task.id, |t| t.status == "needsApproval").await;
    service
        .approve(&task.id, &awaiting.approvals[0].id, "decline")
        .await
        .unwrap();
    let declined = wait_for(&service, &task.id, |t| {
        t.status == "idle" || t.status == "error"
    })
    .await;
    assert_eq!(declined.status, "idle", "{:?}", declined.error);
    assert_eq!(
        declined.messages.last().unwrap().text,
        "Understood, not running it."
    );
    let record = declined.evidence.last().unwrap();
    assert_eq!(record.exit_code, None);
    assert!(record.output.contains("rejected"), "{}", record.output);

    // Stopping a turn that waits on an approval answers the approval and cancels the turn.
    service
        .start(&task.id, Action::Code("WAIT_FOR_CANCEL".into(), vec![]))
        .unwrap();
    wait_for(&service, &task.id, |t| t.status == "needsApproval").await;
    service.interrupt(&task.id).await.unwrap();
    let stopped = wait_for(&service, &task.id, |t| {
        !["running", "needsApproval"].contains(&t.status.as_str())
    })
    .await;
    assert_eq!(stopped.status, "interrupted", "{:?}", stopped.error);
    assert!(stopped.approvals.is_empty());

    // opencode ends a turn it could not run, such as one the provider refused, as if it
    // finished; the thread shows it failed instead of finishing silently.
    service
        .start(&task.id, Action::Code("SILENT".into(), vec![]))
        .unwrap();
    let silent = wait_for(&service, &task.id, |t| {
        t.status == "idle" || t.status == "error"
    })
    .await;
    assert_eq!(silent.status, "error");
    assert!(silent
        .error
        .as_deref()
        .unwrap()
        .contains("opencode run -m anthropic/claude-opus-5-5 hi"));
    service.shutdown().await;

    let protocol: Vec<serde_json::Value> = fs::read_to_string(root.join("opencode-protocol.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let kinds = |kind: &str| -> Vec<&serde_json::Value> {
        protocol.iter().filter(|r| r["kind"] == kind).collect()
    };
    let sessions: Vec<_> = protocol
        .iter()
        .filter(|r| r["kind"] == "session/new" || r["kind"] == "session/resume")
        .map(|r| r["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        sessions,
        [
            "session/new",
            "session/resume",
            "session/resume",
            "session/resume"
        ]
    );
    // Every turn selects the thread's model with its reasoning level as the variant.
    for model in kinds("model") {
        assert_eq!(model["model"], "anthropic/claude-opus-5-5/high");
    }
    let turns = kinds("turn");
    for turn in &turns {
        assert_eq!(turn["session"], thread);
        assert_eq!(turn["cwd"], task.worktree_path);
        assert_eq!(turn["args"][2], task.worktree_path);
        // Tools may use the app's config folder without asking.
        let config: serde_json::Value =
            serde_json::from_str(turn["config"].as_str().unwrap()).unwrap();
        let folder = format!("{}/**", config_dir.display());
        assert_eq!(config["permission"]["external_directory"][&folder], "allow");
    }
    assert!(turns[0]["context"]
        .as_str()
        .unwrap()
        .contains("heffatron2000 context for this turn"));
    let decisions: Vec<_> = kinds("decision")
        .iter()
        .map(|d| d["outcome"].clone())
        .collect();
    assert_eq!(
        decisions,
        [
            serde_json::json!({"outcome": "selected", "optionId": "once"}),
            serde_json::json!({"outcome": "selected", "optionId": "reject"}),
            serde_json::json!({"outcome": "cancelled"}),
        ]
    );
    assert_eq!(kinds("cancel").len(), 1);
}

#[tokio::test]
async fn opencode_steered_messages_finish_in_the_same_turn() {
    steer_running_turn("opencode", include_str!("fixtures/opencode.py")).await;
}

#[test]
fn settings_saved_by_the_single_cli_version_keep_their_codex_path() {
    let legacy: Settings =
        serde_json::from_value(serde_json::json!({"codexPath": "/opt/codex", "model": "m"}))
            .unwrap();
    assert_eq!(
        serde_json::to_value(legacy).unwrap(),
        serde_json::json!({"harness": "codex", "executables": {"codex": "/opt/codex"}, "model": "m"})
    );
    let default: Settings =
        serde_json::from_value(serde_json::json!({"codexPath": "codex", "model": null})).unwrap();
    assert!(default.executables.is_empty());
}

#[tokio::test]
#[ignore = "Run explicitly with MARGIN_CLAUDE_PATH set; requires installed Claude Code, but no model invocation"]
async fn real_claude_code_reports_models_and_account_without_a_model_turn() {
    let root = tempfile::tempdir().unwrap();
    let binary = std::env::var("MARGIN_CLAUDE_PATH")
        .expect("Set MARGIN_CLAUDE_PATH to an installed Claude Code executable");
    let service = Service::open(root.path().join("state"), |_| {}).unwrap();
    service
        .save_settings(&Settings {
            harness: "claude".into(),
            executables: [("claude".to_string(), binary)].into(),
            model: None,
        })
        .unwrap();
    let models = service.list_models("claude").await.unwrap();
    assert!(!models.is_empty() && models.iter().all(|m| m.id != "default"));
    let diagnostics = serde_json::to_value(service.diagnostics().await).unwrap();
    let claude = &diagnostics["harnesses"][1];
    assert!(claude["version"].as_str().unwrap().contains("Claude Code"));
    assert!(claude["authenticated"].is_boolean(), "{claude}");
}

#[tokio::test]
async fn agents_start_sub_threads_in_worktrees_or_their_own_checkout_and_see_their_results() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let repo = root.join("project");
    repository(&repo);
    let peer = root.join("codex fixture.py");
    fs::write(&peer, include_str!("fixtures/codex.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let service = Service::open(root.join("state"), |_| {}).unwrap();
    service
        .save_settings(&Settings {
            harness: "codex".into(),
            executables: [("codex".to_string(), peer.to_string_lossy().into())].into(),
            model: None,
        })
        .unwrap();
    let parent = service
        .create_task(
            repo.to_str().unwrap(),
            "Parallel",
            Some("parent-model".into()),
        )
        .unwrap();
    service
        .start(&parent.id, Action::Code("SPAWN_SUB_THREADS".into(), vec![]))
        .unwrap();
    let children = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let children: Vec<Task> = service
                .state()
                .unwrap()
                .tasks
                .into_iter()
                .filter(|t| t.parent_id.as_deref() == Some(&parent.id))
                .collect();
            if children.len() == 2
                && children
                    .iter()
                    .all(|t| t.status == "idle" && t.thread_id.is_some())
            {
                return children;
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
    .await
    .expect("Both sub-threads should finish");
    // Each sub-thread's result wakes the parent, as a message from that sub-thread.
    let reports = |t: &Task| {
        t.messages
            .iter()
            .filter(|m| m.role == "thread")
            .map(|m| (m.from.clone().unwrap(), m.text.clone()))
            .collect::<Vec<_>>()
    };
    let done = wait_for(&service, &parent.id, |t| {
        t.status == "idle" && reports(t).len() == 2
    })
    .await;
    for child in &children {
        let file = if child.title.ends_with('A') {
            "a.txt"
        } else {
            "b.txt"
        };
        assert!(
            reports(&done).contains(&(
                child.id.clone(),
                format!("Finished.\n\nWrote and committed {file}.")
            )),
            "{:?}",
            reports(&done)
        );
        // The parent's agent read it, in a turn of its own or steered into a running one.
        let header = format!("Message from thread {} ", child.id);
        assert!(fs::read_to_string(root.join("protocol.jsonl"))
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .any(|r| r["cwd"] == parent.worktree_path
                && ["turn/start", "turn/steer"].contains(&r["method"].as_str().unwrap())
                && r["params"]["input"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|i| i["text"].as_str().unwrap_or("").starts_with(&header))));
    }
    let rows: Vec<&str> = done
        .messages
        .iter()
        .filter(|m| m.role == "subthread")
        .map(|m| m.text.as_str())
        .collect();
    let by_id = |id: &str| children.iter().find(|c| c.id == id).unwrap();
    let (a, b) = (by_id(rows[0]), by_id(rows[1]));
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (a.title.as_str(), b.title.as_str()),
        ("Write notes A", "Write notes B")
    );
    // Same agent: the parent's model carries over unless one is named.
    assert_eq!(a.model.as_deref(), Some("parent-model"));
    assert_eq!(b.model.as_deref(), Some("other-model"));
    for (child, file) in [(a, "a.txt"), (b, "b.txt")] {
        assert_eq!(child.harness, "codex");
        assert!(
            child.snapshots.is_empty(),
            "Sub-threads get no saved diff of their own"
        );
        assert_eq!(
            child.messages.last().unwrap().text,
            format!("Wrote and committed {file}.")
        );
        let log = git::text(&repo, &["log", "--format=%s", &child.branch]).unwrap();
        assert!(log.starts_with(&format!("Add {file}")), "{log}");
    }
    // A asked for a worktree: it committed on its own branch, not in the parent's checkout.
    assert_ne!(a.worktree_path, parent.worktree_path);
    assert_ne!(a.branch, parent.branch);
    assert!(!Path::new(&parent.worktree_path).join("a.txt").exists());
    // B did not, so it worked in the parent's checkout, on the parent's branch.
    assert_eq!(b.worktree_path, parent.worktree_path);
    assert_eq!(b.branch, parent.branch);
    assert!(Path::new(&parent.worktree_path).join("b.txt").exists());

    // The parent's next turn sees each sub-thread's status, branch and answer.
    service
        .start(&parent.id, Action::Code("QUICK merged.txt".into(), vec![]))
        .unwrap();
    wait_for(&service, &parent.id, |t| {
        t.status == "idle" && t.messages.iter().any(|m| m.text.contains("merged.txt"))
    })
    .await;
    service.shutdown().await;
    let turns: Vec<serde_json::Value> = fs::read_to_string(root.join("protocol.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .filter(|r| {
            r["method"] == "turn/start"
                && r["cwd"] == parent.worktree_path
                && r["params"].get("sandboxPolicy").is_none()
        })
        .collect();
    let first = turn_context(&turns[0]);
    assert_eq!(first["subThreads"], serde_json::json!([]));
    let context = turn_context(turns.last().unwrap());
    let summaries = context["subThreads"].as_array().unwrap();
    assert_eq!(summaries.len(), 2);
    let summary = summaries.iter().find(|s| s["id"] == a.id).unwrap();
    assert_eq!(summary["status"], "idle");
    assert_eq!(summary["branch"], a.branch);
    assert_eq!(summary["finalAnswer"], "Wrote and committed a.txt.");
    // Sub-threads are told their role; the parent is not.
    let child_turn: serde_json::Value = fs::read_to_string(root.join("protocol.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .find(|r| r["method"] == "turn/start" && r["cwd"] == a.worktree_path)
        .unwrap();
    let text = |r: &serde_json::Value| {
        r["params"]["input"][0]["text"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert!(text(&child_turn).starts_with("You are a sub-thread"));
    assert!(!text(&turns[0]).contains("You are a sub-thread"));
}

/// Nerd Font icons, Powerline glyphs and emoji are four-byte or private-use characters;
/// a restored inline terminal must get every one back exactly, even when trimmed.
#[test]
fn inline_terminal_transcripts_keep_every_unicode_character_across_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("state");
    let text = "\u{e0b6}\u{f0001} main \u{e0b0} 🚀 👩‍💻 é\u{301}\n$ ls\n\u{f0219} src";
    // Long enough to be trimmed, with the cut landing inside a four-byte character.
    let long = format!("{}\n{text}", "\u{f0001}".repeat(512 * 1024 / 4 + 1));
    let (task_id, message, other) = {
        let service = Service::open(data.clone(), |_| {}).unwrap();
        let task = service.create_task("", "Icons", None).unwrap();
        let first = service.add_inline_terminal(&task.id).unwrap();
        let message = first.messages.last().unwrap().id.clone();
        let second = service.add_inline_terminal(&task.id).unwrap();
        let other = second.messages.last().unwrap().id.clone();
        service
            .save_terminal_transcript(&task.id, &message, text.into(), None)
            .unwrap();
        service
            .save_terminal_transcript(&task.id, &other, long.clone(), None)
            .unwrap();
        (task.id, message, other)
    };
    let service = Service::open(data, |_| {}).unwrap();
    let task = service.task(&task_id).unwrap();
    let saved = |id: &str| {
        task.messages
            .iter()
            .find(|m| m.id == id)
            .unwrap()
            .text
            .clone()
    };
    assert_eq!(saved(&message), text);
    let trimmed = saved(&other);
    assert!(
        trimmed.ends_with(text),
        "{:?}",
        &trimmed[trimmed.len() - 80..]
    );
    assert!(!trimmed.contains('\u{fffd}'));
}

/// A restored inline terminal shows the colours it had, so the styled transcript (SGR
/// escape sequences and all) is saved beside the plain text, survives a restart, and when
/// trimmed loses only whole lines, never part of a sequence or of a four-byte character.
#[test]
fn inline_terminal_styled_transcripts_keep_their_colours_across_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("state");
    let text = "\u{e0b6}\u{f0001} main \u{e0b0}\n$ ls\nsrc";
    let styled = "\x1b[0;1;38;2;255;135;0;48;5;236m\u{e0b6}\u{f0001} main \x1b[0;34m\u{e0b0}\x1b[0m\n$ ls\n\x1b[0;1;94msrc\x1b[0m";
    // A line with escape sequences around four-byte characters, repeated until the styled
    // transcript has to be trimmed.
    let line = "\x1b[0;31m\u{f0219}\x1b[0;38;5;208m\u{f0001}\x1b[0m";
    let long = format!(
        "{}\n{styled}",
        vec![line; 1024 * 1024 / line.len() + 1].join("\n")
    );
    let (task_id, message, other, cleared) = {
        let service = Service::open(data.clone(), |_| {}).unwrap();
        let task = service.create_task("", "Colours", None).unwrap();
        let add = || {
            let task = service.add_inline_terminal(&task.id).unwrap();
            task.messages.last().unwrap().id.clone()
        };
        let (message, other, cleared) = (add(), add(), add());
        service
            .save_terminal_transcript(&task.id, &message, text.into(), Some(styled.into()))
            .unwrap();
        service
            .save_terminal_transcript(&task.id, &other, text.into(), Some(long.clone()))
            .unwrap();
        service
            .save_terminal_transcript(&task.id, &cleared, text.into(), Some(styled.into()))
            .unwrap();
        // A save without colours drops the old styled copy rather than showing stale output.
        service
            .save_terminal_transcript(&task.id, &cleared, "$".into(), None)
            .unwrap();
        (task.id, message, other, cleared)
    };
    let service = Service::open(data, |_| {}).unwrap();
    let task = service.task(&task_id).unwrap();
    let find = |id: &str| task.messages.iter().find(|m| m.id == id).unwrap().clone();
    let saved = find(&message);
    assert_eq!(saved.text, text);
    assert_eq!(saved.styled.as_deref(), Some(styled));
    let trimmed = find(&other).styled.unwrap();
    assert!(trimmed.len() < long.len());
    assert!(trimmed.ends_with(styled));
    assert!(!trimmed.contains('\u{fffd}'));
    // Everything after the omission note is whole lines of the original.
    let kept = trimmed.split_once('\n').unwrap().1;
    assert!(
        kept.split('\n').all(|l| l == line || styled.contains(l)),
        "{kept:?}"
    );
    let cleared = find(&cleared);
    assert_eq!(cleared.text, "$");
    assert_eq!(cleared.styled, None);
}

// Multi-threaded like the app, so the chat can act while the end of the turn runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_sent_while_a_finished_turn_wraps_up_starts_the_next_turn() {
    let fixture = tempfile::tempdir().unwrap();
    let repo = fixture.path().join("project");
    repository(&repo);
    let peer = fixture.path().join("codex fixture.py");
    fs::write(&peer, include_str!("fixtures/codex.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let service = Service::open(fixture.path().join("state"), |_| {}).unwrap();
    service
        .save_settings(&Settings {
            harness: "codex".into(),
            executables: [("codex".to_string(), peer.to_string_lossy().into())].into(),
            model: None,
        })
        .unwrap();
    let task = service
        .create_task(repo.to_str().unwrap(), "Wrap up", None)
        .unwrap();
    service
        .start(&task.id, Action::Code("LEAVE_FILES 5000".into(), vec![]))
        .unwrap();
    // The agent has answered, but the thread still shows as running while the app saves
    // the turn's diff, so the chat sends the next message as a steer, as the window does.
    // Polled with a thread sleep: the diff is saved by blocking code, which stalls Tokio timers.
    let answered = loop {
        let task = service.task(&task.id).unwrap();
        if task.messages.iter().any(|m| m.text == "Left 5000 files.") {
            break task;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(answered.status, "running");
    let started = std::time::Instant::now();
    service
        .steer(&task.id, "ANSWERED".into(), vec![])
        .await
        .unwrap();
    eprintln!("steer returned after {:?}", started.elapsed());
    // A steer the finishing turn refused is taken back and sent again as the next turn, so
    // wait for that turn's reply rather than the first moment the message shows.
    let finished = wait_for(&service, &task.id, |t| {
        let answered = t
            .messages
            .iter()
            .position(|m| m.text == "ANSWERED")
            .is_some_and(|at| t.messages[at..].iter().any(|m| m.role == "assistant"));
        t.status != "running" && (answered || t.error.is_some())
    })
    .await;
    assert_eq!(finished.status, "idle", "{:?}", finished.error);
    let texts: Vec<&str> = finished
        .messages
        .iter()
        .filter(|m| m.role == "user" || m.role == "assistant")
        .map(|m| m.text.as_str())
        .collect();
    assert_eq!(
        texts,
        [
            "LEAVE_FILES 5000",
            "Left 5000 files.",
            "ANSWERED",
            "Thanks, I will edit that one."
        ]
    );
    service.shutdown().await;
}

#![cfg(unix)]
use margin_core::{
    git,
    harness::codex::Client,
    model::{CheckoutMode, CreateTaskOptions, Settings, Task},
    service::{Action, Service},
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

fn brief_context(request: &serde_json::Value) -> serde_json::Value {
    serde_json::from_str(
        request["params"]["input"][0]["text"]
            .as_str()
            .unwrap()
            .split_once("Saved change brief context (quoted JSON):\n")
            .unwrap()
            .1,
    )
    .unwrap()
}

#[tokio::test]
async fn project_free_threads_keep_private_files_and_resume_chat_without_git_reviews() {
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
        .start(&task.id, Action::Review)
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
    assert_eq!(
        turn["params"]["sandboxPolicy"]["writableRoots"],
        serde_json::json!([task.worktree_path])
    );
    let context = brief_context(turn);
    assert_eq!(context["projectAttached"], false);
    assert!(context["latestSnapshot"].is_null());
    assert!(context["freshnessError"].is_null());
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
        .save_terminal_transcript(&task.id, "missing", "x".into())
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
                .save_terminal_transcript(&task.id, &message, text)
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
    let roots = turn["params"]["sandboxPolicy"]["writableRoots"]
        .as_array()
        .unwrap();
    let readable = data.join("attachments").join(&task.id);
    assert!(
        roots
            .iter()
            .any(|r| r == readable.to_string_lossy().as_ref()),
        "{roots:?}"
    );
}

#[tokio::test]
async fn shared_checkout_turns_are_serialized_even_through_project_aliases() {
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
    let independent = service
        .create_task(repo.to_str().unwrap(), "Independent", None)
        .unwrap();
    service
        .start(&first.id, Action::Code("WAIT_FOR_INTERRUPT".into(), vec![]))
        .unwrap();
    for action in [Action::Code("Overlap".into(), vec![]), Action::Review] {
        assert!(service
            .start(&second.id, action)
            .unwrap_err()
            .contains("Another thread is active"));
    }
    assert!(service
        .create_task_with_options(alias.to_str().unwrap(), "Busy", None, options(), None)
        .unwrap_err()
        .contains("Another thread is active"));
    assert_eq!(service.task(&second.id).unwrap().status, "idle");
    assert_eq!(service.task(&second.id).unwrap().messages.len(), 1);
    // The restriction is checkout-specific, not repository-wide.
    service.start(&independent.id, Action::Review).unwrap();
    wait_for(&service, &independent.id, |t| t.status == "idle").await;
    wait_for(&service, &first.id, |t| {
        t.messages.iter().any(|m| m.role == "user")
    })
    .await;
    service.interrupt(&first.id).await.unwrap();
    wait_for(&service, &first.id, |t| t.status == "interrupted").await;
    service
        .start(
            &second.id,
            Action::Code("Continue after stop".into(), vec![]),
        )
        .unwrap();
    let awaiting = wait_for(&service, &second.id, |t| {
        t.status == "needsApproval" || t.status == "error"
    })
    .await;
    assert_eq!(awaiting.status, "needsApproval", "{:?}", awaiting.error);
    // An approval-needed thread holds the checkout reservation too.
    assert!(service
        .start(&first.id, Action::Review)
        .unwrap_err()
        .contains("Another thread is active"));
    git::output(&repo, &["switch", "-c", "externally-switched"]).unwrap();
    assert!(service
        .approve(&second.id, &awaiting.approvals[0].id, "accept")
        .await
        .is_err());
    assert_eq!(
        service.task(&second.id).unwrap().approvals[0].id,
        awaiting.approvals[0].id
    );
    // Decline must still work when the checkout was changed outside Margin.
    service
        .approve(&second.id, &awaiting.approvals[0].id, "decline")
        .await
        .unwrap();
    let finished = wait_for(&service, &second.id, |t| {
        t.status == "idle" || t.status == "error"
    })
    .await;
    assert_eq!(
        finished.status, "error",
        "Do not capture a review from the wrong branch"
    );
    assert!(finished.snapshots.is_empty());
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
    let service =
        Service::open(data.clone(), move |task| events.lock().unwrap().push(task)).unwrap();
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
    for action in [Action::Code("Must not run".into(), vec![]), Action::Review] {
        assert!(service
            .start(&task.id, action)
            .unwrap_err()
            .contains("Restore"));
    }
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
        service.start(&task.id, Action::Review).is_err(),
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
    assert!(saved.review.is_some(), "{:?}", saved.review_error);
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
    assert!(edited.conversations.is_empty());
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
    // Exercise resumed coding and review after a process/store restart as well.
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
    let coding: Vec<_> = requests
        .iter()
        .filter(|r| {
            r["method"] == "turn/start" && r["params"]["sandboxPolicy"]["type"] == "workspaceWrite"
        })
        .collect();
    assert_eq!(coding.len(), 3);
    assert!(brief_context(coding[0])["latestSnapshot"].is_null());
    assert!(coding[0]["params"]["input"][0]["text"]
        .as_str()
        .unwrap()
        .contains("html-artifact"));
    for (request, snapshot, freshness) in [
        (coding[1], &saved, "current"),
        (coding[2], edited.snapshots.last().unwrap(), "stale"),
    ] {
        let context = brief_context(request);
        let latest = &context["latestSnapshot"];
        assert_eq!(latest["snapshotId"], snapshot.id);
        assert_eq!(latest["snapshotFingerprint"], snapshot.fingerprint);
        assert_eq!(latest["baseCommit"], snapshot.base_commit);
        assert_eq!(latest["createdAt"], snapshot.created_at);
        assert_eq!(latest["freshness"], freshness);
        assert_eq!(
            latest["brief"],
            serde_json::to_value(&snapshot.review).unwrap()
        );
        assert_eq!(
            latest["hunks"],
            serde_json::to_value(&snapshot.hunks).unwrap()
        );
        assert_eq!(request["params"]["approvalPolicy"], "on-request");
        assert_eq!(request["params"]["sandboxPolicy"]["networkAccess"], false);
    }
    assert_ne!(
        brief_context(coding[2])["latestSnapshot"]["snapshotId"],
        saved.id
    );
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
    assert!(requests
        .iter()
        .any(|r| r["method"] == "turn/start" && r["params"].get("outputSchema").is_some()));
    assert!(!requests.iter().any(|r| r["method"] == "turn/start"
        && r["params"]["sandboxPolicy"]["type"] == "readOnly"
        && r["params"].get("outputSchema").is_none()));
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
async fn ordinary_chat_handles_unavailable_and_stale_briefs_and_keeps_legacy_history() {
    use margin_core::{
        model::{Message, Review, ReviewStep, StepConversation},
        store::Store,
    };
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
    for case in ["absent", "invalid", "error", "stale", "unknown"] {
        let mut task = service
            .create_task(repo.to_str().unwrap(), case, Some("isolated-model".into()))
            .unwrap();
        let worktree = Path::new(&task.worktree_path);
        fs::write(worktree.join("policy.ts"), "saved revision\n").unwrap();
        let mut old = git::capture(worktree, &task.base_commit).unwrap();
        old.review = Some(Review {
            summary: "Older brief must not be substituted".into(),
            steps: vec![ReviewStep {
                id: "step-1".into(),
                title: "Saved section".into(),
                explanation: "Saved explanation".into(),
                hunk_ids: old.hunks.iter().map(|h| h.id.clone()).collect(),
                risks: vec!["Saved risk".into()],
            }],
            limitations: vec!["Saved limitation".into()],
        });
        let mut latest = old.clone();
        latest.id = margin_core::model::id();
        match case {
            "invalid" => {
                latest.review.as_mut().unwrap().steps[0].hunk_ids = vec!["missing-hunk".into()]
            }
            "error" => {
                latest.review = None;
                latest.review_error = Some("Failed change brief generation".into());
            }
            "absent" => latest.review = None,
            _ => {}
        }
        task.snapshots = vec![old.clone(), latest.clone()];
        task.conversations.push(StepConversation {
            snapshot_id: old.id.clone(),
            step_id: "step-1".into(),
            messages: vec![
                Message::new("user", "Legacy question"),
                Message::new("assistant", "Legacy answer"),
            ],
        });
        let history = serde_json::to_value(&task.conversations).unwrap();
        // Seed persisted historical data, then exercise only the public Service/protocol path.
        Store::open(&data.join("margin.sqlite3"))
            .unwrap()
            .save(&task)
            .unwrap();
        let index_backup = if case == "unknown" {
            // Fingerprinting may fail without invalidating the checkout's Git identity.
            // Missing/replaced .git metadata must now refuse a turn before launching Codex.
            // A corrupt index also works on APFS, which rejects invalid UTF-8 filenames.
            let index =
                worktree.join(git::text(worktree, &["rev-parse", "--git-path", "index"]).unwrap());
            let original = fs::read(&index).unwrap();
            fs::write(&index, "invalid test index").unwrap();
            assert!(service.task_worktree(&task.id).is_ok());
            assert!(git::fingerprint(worktree).is_err());
            Some((index, original))
        } else {
            None
        };
        if case == "stale" {
            // No refresh: turn submission must detect this external edit itself.
            fs::write(worktree.join("policy.ts"), "external edit after capture\n").unwrap();
        }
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
        assert_eq!(coding["params"]["sandboxPolicy"]["type"], "workspaceWrite");
        assert_eq!(coding["params"]["approvalPolicy"], "on-request");
        let context = brief_context(coding);
        let saved = &context["latestSnapshot"];
        assert_eq!(saved["snapshotId"], latest.id);
        if case == "unknown" {
            assert_eq!(saved["freshness"], "unknown");
            assert!(context["freshnessError"].is_string());
            assert!(context["currentWorktreeFingerprint"].is_null());
            let (index, original) = index_backup.unwrap();
            fs::write(index, original).unwrap();
        } else if case == "stale" {
            assert_eq!(saved["freshness"], "stale");
            assert_eq!(saved["briefStatus"], "available");
            assert_ne!(context["currentWorktreeFingerprint"], latest.fingerprint);
            assert_eq!(
                saved["brief"],
                serde_json::to_value(&latest.review).unwrap()
            );
            fs::write(worktree.join("policy.ts"), "saved revision\n").unwrap();
        } else {
            assert_eq!(saved["freshness"], "current");
            assert_eq!(saved["briefStatus"], case);
            assert!(
                saved["brief"].is_null(),
                "Do not fall back to the older valid brief"
            );
            if case == "invalid" {
                assert!(saved["validationError"].is_string());
            }
            if case == "error" {
                assert_eq!(saved["reviewError"], "Failed change brief generation");
            }
        }
        service
            .approve(&task.id, &awaiting.approvals[0].id, "decline")
            .await
            .unwrap();
        let completed = wait_for(&service, &task.id, |t| {
            t.status == "idle" || t.status == "error"
        })
        .await;
        assert_eq!(completed.status, "idle", "{:?}", completed.error);
        assert_eq!(
            completed
                .messages
                .iter()
                .filter(|m| m.role == "user")
                .map(|m| m.text.as_str())
                .collect::<Vec<_>>(),
            [prompt]
        );
        assert_eq!(
            serde_json::to_value(&completed.conversations).unwrap(),
            history
        );
        assert_eq!(
            serde_json::to_value(&completed.snapshots[0]).unwrap(),
            serde_json::to_value(&old).unwrap()
        );
        assert_eq!(
            serde_json::to_value(&completed.snapshots[1]).unwrap(),
            serde_json::to_value(&latest).unwrap()
        );
    }
    service.shutdown().await;
    drop(service);
    let restored = Service::open(data, |_| {}).unwrap();
    assert!(restored
        .state()
        .unwrap()
        .tasks
        .iter()
        .all(|task| task.conversations[0].messages[1].text == "Legacy answer"));
}

#[test]
fn legacy_tasks_freeze_the_saved_default_once_without_overwriting_explicit_models() {
    let fixture = tempfile::tempdir().unwrap();
    let repo = fixture.path().join("project");
    repository(&repo);
    let data = fixture.path().join("state");
    let service = Service::open(data.clone(), |_| {}).unwrap();
    let legacy = service
        .create_task(repo.to_str().unwrap(), "Legacy", None)
        .unwrap();
    let explicit = service
        .create_task(
            repo.to_str().unwrap(),
            "Explicit",
            Some(" custom/task-model ".into()),
        )
        .unwrap();
    let cli_default = service
        .create_task(repo.to_str().unwrap(), "CLI default", None)
        .unwrap();
    let blank = service
        .create_task(repo.to_str().unwrap(), "Blank", Some("  ".into()))
        .unwrap();
    service
        .save_settings(&Settings {
            harness: "codex".into(),
            executables: Default::default(),
            model: Some("saved-default".into()),
        })
        .unwrap();
    let mut legacy_body = serde_json::to_value(&legacy).unwrap();
    legacy_body.as_object_mut().unwrap().remove("model");
    legacy_body.as_object_mut().unwrap().remove("archived");
    legacy_body
        .as_object_mut()
        .unwrap()
        .remove("checkoutIdentity");
    assert!(
        !serde_json::from_value::<Task>(legacy_body.clone())
            .unwrap()
            .archived
    );
    assert!(serde_json::from_value::<Task>(legacy_body.clone())
        .unwrap()
        .model
        .is_none());
    drop(service);
    let db = rusqlite::Connection::open(data.join("margin.sqlite3")).unwrap();
    db.execute(
        "UPDATE tasks SET body=?1 WHERE id=?2",
        rusqlite::params![legacy_body.to_string(), legacy.id],
    )
    .unwrap();
    drop(db);

    let service = Service::open(data.clone(), |_| {}).unwrap();
    legacy_body["model"] = serde_json::json!("saved-default");
    legacy_body["archived"] = serde_json::json!(false);
    assert!(service
        .task(&legacy.id)
        .unwrap()
        .checkout_identity
        .is_none());
    assert_eq!(
        service.task_worktree(&legacy.id).unwrap(),
        Path::new(&legacy.worktree_path)
    );
    assert_eq!(
        serde_json::to_value(service.task(&legacy.id).unwrap()).unwrap(),
        legacy_body
    );
    assert_eq!(
        service.task(&explicit.id).unwrap().model.as_deref(),
        Some("custom/task-model")
    );
    assert!(service.task(&cli_default.id).unwrap().model.is_none());
    assert!(service.task(&blank.id).unwrap().model.is_none());
    service
        .save_settings(&Settings {
            harness: "codex".into(),
            executables: Default::default(),
            model: Some("later-default".into()),
        })
        .unwrap();
    drop(service);
    let service = Service::open(data, |_| {}).unwrap();
    assert_eq!(
        service.task(&legacy.id).unwrap().model.as_deref(),
        Some("saved-default")
    );
    assert_eq!(
        service.task(&explicit.id).unwrap().model.as_deref(),
        Some("custom/task-model")
    );
    assert!(service.task(&cli_default.id).unwrap().model.is_none());
    assert!(service.task(&blank.id).unwrap().model.is_none());
}

#[tokio::test]
#[ignore = "Run explicitly with MARGIN_CODEX_PATH set; requires installed Codex 0.172.x, but no model invocation"]
async fn real_codex_initializes_and_exposes_account_without_a_model_turn() {
    let root = tempfile::tempdir().unwrap();
    let binary = std::env::var("MARGIN_CODEX_PATH")
        .expect("Set MARGIN_CODEX_PATH to an installed Codex executable");
    let client = Client::start_with_mode(&binary, root.path(), true)
        .await
        .unwrap();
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
async fn claude_code_threads_stream_ask_for_commands_resume_and_produce_briefs() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let repo = root.join("project");
    repository(&repo);
    let peer = root.join("claude fixture.py");
    fs::write(&peer, include_str!("fixtures/claude.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let service = Service::open(root.join("state"), |_| {}).unwrap();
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
    assert!(done
        .messages
        .iter()
        .any(|m| m.role == "tool" && m.text == "File changes: Edit policy.ts"));
    let evidence = &done.evidence[0];
    assert_eq!(evidence.exit_code, Some(0));
    assert_eq!(evidence.output, "1 check passed\n");
    assert!(!evidence.stale);
    let snapshot = done.snapshots.last().unwrap();
    assert_eq!(evidence.snapshot_id.as_ref(), Some(&snapshot.id));
    assert_eq!(
        snapshot.review.as_ref().unwrap().summary,
        "A bounded policy change"
    );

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
    assert_eq!(turns.len(), 4, "coding, brief, coding, brief");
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
    assert_eq!(flag(&args(2), "--resume"), Some(thread.clone()));
    // Coding turns may edit the app's config folder and are told how; briefs stay read-only.
    assert_eq!(flag(&args(0), "--add-dir").as_deref(), config_dir.to_str());
    assert!(!args(1).contains(&"--add-dir"));
    let context = turns[0]["context"].as_str().unwrap();
    assert!(context.contains(&format!("Config folder: {}.", config_dir.display())));
    assert_eq!(turns[2]["session"], thread);
    // The brief runs tool-free in its own unsaved session.
    let brief = args(1);
    assert_eq!(flag(&brief, "--tools").as_deref(), Some(""));
    assert!(brief.contains(&"--no-session-persistence") && brief.contains(&"--strict-mcp-config"));
    assert!(flag(&brief, "--session-id").unwrap() != thread);
    assert!(turns[0]["prompt"] == "Add the constant" && turns[2]["prompt"] == "Again");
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
async fn agents_start_sub_threads_in_their_own_worktrees_and_see_their_results() {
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
        assert_ne!(child.worktree_path, parent.worktree_path);
        assert_ne!(child.branch, parent.branch);
        assert!(
            child.snapshots.is_empty(),
            "Sub-threads get no change brief"
        );
        assert_eq!(
            child.messages.last().unwrap().text,
            format!("Wrote and committed {file}.")
        );
        // Committed on the sub-thread's own branch, not in the parent's checkout.
        let log = git::text(&repo, &["log", "--format=%s", &child.branch]).unwrap();
        assert!(log.starts_with(&format!("Add {file}")), "{log}");
        assert!(!Path::new(&parent.worktree_path).join(file).exists());
    }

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
                && r["params"]["sandboxPolicy"]["type"] == "workspaceWrite"
        })
        .collect();
    let first = brief_context(&turns[0]);
    assert_eq!(first["subThreads"], serde_json::json!([]));
    let context = brief_context(turns.last().unwrap());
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

#![cfg(unix)]
use margin_core::{
    codex::Client,
    git,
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
            codex_path: peer.to_string_lossy().into(),
            model: None,
        })
        .unwrap();
    let first = service
        .create_task_with_options(repo.to_str().unwrap(), "First", None, options())
        .unwrap();
    let second = service
        .create_task_with_options(alias.to_str().unwrap(), "Second", None, options())
        .unwrap();
    assert_eq!(first.worktree_path, second.worktree_path);
    assert_eq!(first.repo_path, second.repo_path);
    let independent = service
        .create_task(repo.to_str().unwrap(), "Independent", None)
        .unwrap();
    service
        .start(&first.id, Action::Code("WAIT_FOR_INTERRUPT".into()))
        .unwrap();
    for action in [Action::Code("Overlap".into()), Action::Review] {
        assert!(service
            .start(&second.id, action)
            .unwrap_err()
            .contains("Another thread is active"));
    }
    assert!(service
        .create_task_with_options(alias.to_str().unwrap(), "Busy", None, options())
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
        .start(&second.id, Action::Code("Continue after stop".into()))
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
            codex_path: peer.to_string_lossy().into(),
            model: None,
        })
        .unwrap();
    let task = service
        .create_task(repo.to_str().unwrap(), "Keep this work", None)
        .unwrap();
    assert!(!task.archived);
    service
        .start(&task.id, Action::Code("Update policy".into()))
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
    let archived = service.set_task_archived(&task.id, true).unwrap();
    let mut expected = serde_json::to_value(&ready).unwrap();
    expected["archived"] = serde_json::json!(true);
    assert_eq!(serde_json::to_value(&archived).unwrap(), expected);
    assert!(updates.lock().unwrap().last().unwrap().archived);
    for action in [Action::Code("Must not run".into()), Action::Review] {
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
    assert_eq!(git::text(worktree, &["diff"]).unwrap(), patch);
    assert_eq!(
        fs::read_to_string(worktree.join("untracked.txt")).unwrap(),
        "keep unsaved work\n"
    );
    let restored = service.set_task_archived(&task.id, false).unwrap();
    assert_eq!(
        serde_json::to_value(restored).unwrap(),
        serde_json::to_value(&ready).unwrap()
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
        .start(&task.id, Action::Code("Continue restored thread".into()))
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
            codex_path: peer.to_string_lossy().into(),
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
            .start(&task.id, Action::Code("Update policy".into()))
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
            codex_path: peer.to_string_lossy().into(),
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
            codex_path: peer.to_string_lossy().into(),
            model: Some("fixture-global-default".into()),
        })
        .unwrap();
    service
        .start(&task.id, Action::Code("Update the policy".into()))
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
        .start(&task.id, Action::Code("Why this limit? Adjust it.".into()))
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
            .start(id, Action::Code("Continue after restart".into()))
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
        .start(&second.id, Action::Code("WAIT_FOR_INTERRUPT".into()))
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
            codex_path: peer.to_string_lossy().into(),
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
            .start(&task.id, Action::Code(prompt.into()))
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
            codex_path: "codex".into(),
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
            codex_path: "codex".into(),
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

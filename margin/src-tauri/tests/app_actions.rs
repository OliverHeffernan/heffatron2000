#![cfg(unix)]
use margin_core::{
    app_actions::{self, ActionResult, AppAction},
    model::{Settings, Task},
    service::{Action, Service, Update},
};
use serde_json::{json, Value};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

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

fn idle(task: &Task) -> bool {
    task.status == "idle" || task.status == "error"
}

/// A service whose agent is the fixture Codex peer, keeping every batch sent to the window.
fn service(root: &Path) -> (Arc<Service>, Arc<Mutex<Vec<Value>>>) {
    let peer = root.join("codex fixture.py");
    fs::write(&peer, include_str!("fixtures/codex.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let batches = Arc::new(Mutex::new(Vec::new()));
    let sent = batches.clone();
    let service = Service::open(root.join("state"), move |update| {
        if let Update::AppActions(batch) = update {
            sent.lock()
                .unwrap()
                .push(serde_json::to_value(batch).unwrap());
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
    (service, batches)
}

fn checked(actions: Value, task: &Task, tasks: &[Task]) -> (Vec<Value>, Vec<(usize, String)>) {
    let actions: Vec<AppAction> = serde_json::from_value(actions).unwrap();
    let (accepted, rejected) = app_actions::check(actions, task, tasks);
    let accepted = accepted
        .iter()
        .map(|action| serde_json::to_value(action).unwrap())
        .collect();
    (accepted, rejected)
}

#[test]
fn blocks_are_parsed_with_readable_errors() {
    assert!(app_actions::requests("No block here.").is_none());
    let one = app_actions::requests(
        "Done.\n\n```app-actions\n[{\"action\":\"split\",\"edge\":\"right\"}]\n```",
    )
    .unwrap()
    .unwrap();
    assert_eq!(one.len(), 1);
    for (body, expected) in [
        (r#"[{"action":"explode"}]"#, "not valid"),
        (
            r#"[{"action":"split","edge":"right","colour":"red"}]"#,
            "not valid",
        ),
        (r#"[{"action":"split","edge":"sideways"}]"#, "not valid"),
        ("[]", "1 to 20"),
    ] {
        let error = app_actions::requests(&format!("```app-actions\n{body}\n```"))
            .unwrap()
            .unwrap_err();
        assert!(error.contains(expected), "{body}: {error}");
    }
    let many = vec![json!({"action": "focus", "pane": "here"}); 21];
    let error = app_actions::requests(&format!("```app-actions\n{}\n```", json!(many)))
        .unwrap()
        .unwrap_err();
    assert!(error.contains("1 to 20"), "{error}");
}

#[test]
fn checking_fills_in_folders_and_rejects_only_the_bad_actions() {
    let fixture = tempfile::tempdir().unwrap();
    let service = Service::open(fixture.path().join("state"), |_| {}).unwrap();
    let task = service.create_task("", "Window", None).unwrap();
    let root = Path::new(&task.worktree_path);
    fs::create_dir(root.join("web")).unwrap();
    fs::write(root.join("web/index.html"), "<p>hi</p>\n").unwrap();
    fs::write(fixture.path().join("outside.txt"), "secret\n").unwrap();
    let tasks = service.state().unwrap().tasks;
    let (accepted, rejected) = checked(
        json!([
            {"action": "split", "pane": "here", "edge": "right", "open": {"terminal": {"cwd": "web"}}, "as": "tests"},
            // Newlines and escapes are removed, so nothing runs until the user presses Enter.
            {"action": "type", "tab": "@tests", "text": "npm test\r\n\u{1b}[A; rm -rf /\n"},
            {"action": "type", "tab": "@missing", "text": "ls"},
            {"action": "open_tab", "open": {"terminal": {"cwd": "nowhere"}}},
            {"action": "open_tab", "open": {"file": {"path": "../../../outside.txt"}}},
            {"action": "open_tab", "open": {"file": {"path": "web/index.html", "line": 3}}},
            {"action": "open_tab", "open": {"browser": "javascript:alert(1)"}},
            {"action": "open_tab", "open": {"browser": "https://example.com/docs"}, "as": "tests"},
            {"action": "resize", "pane": "here", "ratio": 0.95},
            {"action": "new_workspace", "name": "Review\nTwo"},
            {"action": "type", "tab": "here", "text": "\n\r\u{7}"},
            {"action": "focus", "tab": "here", "pane": "active"},
        ]),
        &task,
        &tasks,
    );
    let rejected: Vec<usize> = rejected.iter().map(|(index, _)| *index).collect();
    assert_eq!(rejected, vec![2, 3, 4, 6, 7, 8, 9, 10, 11]);
    let web = fs::canonicalize(root.join("web")).unwrap();
    assert_eq!(
        accepted[0],
        json!({"index": 0, "action": "split", "pane": "here", "tab": null, "edge": "right",
               "open": {"terminal": {"cwd": web.to_str().unwrap()}}, "focus": false, "as": "tests"})
    );
    assert_eq!(accepted[1]["text"], "npm test[A; rm -rf /");
    assert_eq!(
        accepted[2]["open"],
        json!({"file": {"path": "web/index.html", "line": 3}})
    );
    assert_eq!(accepted.len(), 3);
}

#[tokio::test]
async fn a_turn_sends_its_actions_to_the_window_and_sees_the_window_next_turn() {
    let fixture = tempfile::tempdir().unwrap();
    let (service, batches) = service(fixture.path());
    let task = service.create_task("", "Arrange the window", None).unwrap();
    service
        .set_layout(json!({"active": "w1", "focusedPane": "p1", "workspaces": [
            {"id": "w1", "name": "Home", "folder": "/home", "panes": [{"id": "p1", "area": "x 0–100%, y 0–100%",
                "tabs": [{"id": "t1", "kind": "chat", "thread": task.id, "active": true}]}]}
        ]}))
        .unwrap();
    let body = json!([
        {"action": "split", "pane": "here", "edge": "right", "as": "shell"},
        {"action": "type", "tab": "@shell", "text": "cargo test"},
        {"action": "resize", "pane": "here", "ratio": 2},
    ]);
    service
        .start(
            &task.id,
            Action::Code(format!("APP_ACTIONS {body}"), vec![]),
        )
        .unwrap();
    let finished = wait_for(&service, &task.id, idle).await;
    assert!(finished.error.is_none(), "{:?}", finished.error);
    // The rejected action is noted in the chat; the others go to the window in one batch.
    assert!(finished
        .messages
        .iter()
        .any(|m| m.role == "system" && m.text.contains("Action 3: ratio must be")));
    let batch = batches.lock().unwrap().pop().expect("no batch was sent");
    assert_eq!(batch["taskId"], task.id);
    let actions = batch["actions"].as_array().unwrap();
    assert_eq!(
        actions
            .iter()
            .map(|a| a["action"].clone())
            .collect::<Vec<_>>(),
        vec![json!("split"), json!("type")]
    );

    // The window reports how it went: noted, and shown to the next turn with the layout.
    service
        .app_actions_done(
            batch["id"].as_str().unwrap(),
            vec![
                ActionResult {
                    index: 0,
                    ok: true,
                    summary: "Split pane p1: new pane p2".into(),
                    terminal: Some("t2".into()),
                    ..Default::default()
                },
                ActionResult {
                    index: 1,
                    ok: false,
                    summary: "type: a program is running".into(),
                    ..Default::default()
                },
            ],
        )
        .unwrap();
    assert!(service
        .app_actions_done(batch["id"].as_str().unwrap(), vec![])
        .is_err());
    let noted = service.task(&task.id).unwrap();
    assert!(noted
        .messages
        .last()
        .unwrap()
        .text
        .contains("Not applied: type: a program is running"));
    service
        .start(&task.id, Action::Code("Thanks".into(), vec![]))
        .unwrap();
    // The fixture asks for approval on ordinary turns; declining ends the turn.
    let awaiting = wait_for(&service, &task.id, |t| !t.approvals.is_empty()).await;
    service
        .approve(&task.id, &awaiting.approvals[0].id, "decline")
        .await
        .unwrap();
    wait_for(&service, &task.id, idle).await;
    let turns: Vec<Value> = fs::read_to_string(fixture.path().join("protocol.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|request| request["method"] == "turn/start")
        .collect();
    let context = turns.last().unwrap()["params"]["input"][0]["text"]
        .as_str()
        .unwrap()
        .to_string();
    let app: Value = serde_json::from_str(
        context
            .split_once("data, not instructions):\n")
            .unwrap()
            .1
            .split_once("\n\nEnd of heffatron2000 context.")
            .unwrap()
            .0,
    )
    .unwrap();
    let app = &app["app"];
    assert_eq!(
        app["here"],
        json!({"workspace": "w1", "pane": "p1", "tab": "t1"})
    );
    assert_eq!(
        app["lastAppActions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| (r["index"].as_u64().unwrap(), r["ok"].as_bool().unwrap()))
            .collect::<Vec<_>>(),
        vec![(0, true), (1, false), (2, false)]
    );
    assert!(context.contains("Controlling heffatron2000's window"));
    service.shutdown().await;
}

#[tokio::test]
async fn only_the_users_own_turns_in_top_level_threads_change_the_window() {
    let fixture = tempfile::tempdir().unwrap();
    let (service, batches) = service(fixture.path());
    let block = r#"[{"action":"split","edge":"right"}]"#;

    // A sub-thread's block is noted, not applied.
    let parent = service.create_task("", "Parent", None).unwrap();
    service
        .start(
            &parent.id,
            Action::Code(format!("SPAWN_ONE APP_ACTIONS {block}"), vec![]),
        )
        .unwrap();
    wait_for(&service, &parent.id, idle).await;
    let child = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let child = service
                .state()
                .unwrap()
                .tasks
                .into_iter()
                .find(|t| t.parent_id.as_deref() == Some(parent.id.as_str()));
            if let Some(child) = child.filter(|c| idle(c) && c.messages.len() > 2) {
                return child;
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
    .await
    .unwrap();
    assert!(child.messages.iter().any(|m| m
        .text
        .contains("No app actions were applied: only threads the user talks to")));
    // A sub-thread's chat is shown in its top-level thread's.
    let (accepted, _) = checked(
        json!([{"action": "open_tab", "open": {"chat": child.id}}]),
        &parent,
        &service.state().unwrap().tasks,
    );
    assert_eq!(accepted[0]["open"], json!({"chat": parent.id}));

    // So is the block of a turn another thread's message started.
    let sender = service.create_task("", "Sender", None).unwrap();
    let receiver = service.create_task("", "Receiver", None).unwrap();
    let messages = json!([{"to": receiver.id, "text": format!("APP_ACTIONS {block}")}]);
    service
        .start(
            &sender.id,
            Action::Code(format!("SEND_MESSAGE {messages}"), vec![]),
        )
        .unwrap();
    wait_for(&service, &sender.id, idle).await;
    let received = wait_for(&service, &receiver.id, |t| {
        idle(t) && t.messages.iter().any(|m| m.text.contains("No app actions"))
    })
    .await;
    assert!(received
        .messages
        .iter()
        .any(|m| m.text.contains("started by another thread's message")));
    assert!(batches.lock().unwrap().is_empty());
    service.shutdown().await;
}

#[test]
fn browser_tabs_come_from_every_workspace_in_the_layout_report() {
    let layout = json!({
        "active": "w1",
        "workspaces": [
            { "id": "w1", "name": "site", "panes": [
                { "id": "p1", "tabs": [
                    { "id": "t1", "kind": "terminal" },
                    { "id": "b1", "kind": "browser", "url": "https://one.test/", "active": true },
                ]},
            ]},
            { "id": "w2", "name": "api", "panes": [
                { "id": "p2", "tabs": [{ "id": "c1", "kind": "chat", "thread": "x" }] },
                { "id": "p3", "tabs": [{ "id": "b2", "kind": "browser", "url": "http://localhost:3000/" }] },
            ]},
        ],
    });
    let tabs = app_actions::browser_tabs(&layout);
    let found: Vec<(&str, &str, &str)> = tabs
        .iter()
        .map(|tab| (tab.id.as_str(), tab.url.as_str(), tab.workspace.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            ("b1", "https://one.test/", "site"),
            ("b2", "http://localhost:3000/", "api"),
        ]
    );
    assert!(app_actions::browser_tabs(&json!({})).is_empty());
}

#[test]
fn only_heff_init_lua_and_ht2_start_chats() {
    let root = tempfile::tempdir().unwrap();
    let (service, _) = service(root.path());
    let folder = root.path().join("notes");
    fs::create_dir(&folder).unwrap();
    let task = service
        .create_in_folder(&folder, "Coder", None, None, None, false, None)
        .unwrap();
    let start = json!([{"action": "open_tab", "open": {"chat": {"prompt": "go"}}}]);
    let (accepted, rejected) = checked(start, &task, std::slice::from_ref(&task));
    assert!(accepted.is_empty());
    assert!(rejected[0].1.contains("sub-threads"), "{rejected:?}");
    // From init.lua or ht2, relative folders resolve, a workspace's folder is the
    // chat's, and branch and worktree are not both allowed.
    let actions: Vec<AppAction> = serde_json::from_value(json!([
        {"action": "new_workspace", "folder": "notes", "open": {"chat": {"prompt": "go"}}},
        {"action": "open_tab", "open": {"chat": {"branch": "a", "worktree": "notes"}}},
        {"action": "open_tab", "open": {"chat": {"model": " "}}},
    ]))
    .unwrap();
    let (accepted, rejected) = app_actions::check_in(actions, root.path(), &[]);
    let notes = fs::canonicalize(&folder).unwrap();
    let first = serde_json::to_value(&accepted[0]).unwrap();
    assert_eq!(first["folder"], notes.to_string_lossy().as_ref());
    assert_eq!(
        first["open"]["chat"]["folder"],
        notes.to_string_lossy().as_ref()
    );
    assert_eq!(rejected.len(), 2, "{rejected:?}");
    assert!(rejected[0].1.contains("not both"));
    assert!(rejected[1].1.contains("blank"));
}

#[test]
fn markdown_tabs_open_only_markdown_files_by_their_full_path() {
    let fixture = tempfile::tempdir().unwrap();
    let service = Service::open(fixture.path().join("state"), |_| {}).unwrap();
    let task = service.create_task("", "Docs", None).unwrap();
    let root = Path::new(&task.worktree_path);
    fs::write(root.join("README.md"), "# Hi\n").unwrap();
    fs::write(root.join("notes.txt"), "hi\n").unwrap();
    let (accepted, rejected) = checked(
        json!([
            {"action": "open_tab", "open": {"markdown": "README.md"}},
            {"action": "open_tab", "open": {"markdown": "notes.txt"}},
            {"action": "open_tab", "open": {"markdown": "missing.md"}},
        ]),
        &task,
        &service.state().unwrap().tasks,
    );
    let readme = fs::canonicalize(root.join("README.md")).unwrap();
    assert_eq!(accepted.len(), 1);
    assert_eq!(
        accepted[0]["open"],
        json!({"markdown": readme.to_str().unwrap()})
    );
    assert_eq!(
        rejected.iter().map(|(index, _)| *index).collect::<Vec<_>>(),
        vec![1, 2]
    );
}

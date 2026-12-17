#![cfg(unix)]
//! Heff, the floating meta-agent: its config, its one persistent conversation, the
//! terminals it may type into, the threads it makes, clearing it, and where its approval
//! requests go.
use margin_core::{
    app_actions::{self, ActionResult, AppAction},
    config,
    model::{ModelOption, Settings, Task, HEFF_ID},
    service::{Service, Update},
};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

/// What the service told the window: ("heff" | "task" | "actions", body).
type Sent = Arc<Mutex<Vec<(&'static str, Value)>>>;

fn service(root: &Path) -> (Arc<Service>, Sent) {
    let peer = root.join("codex fixture.py");
    fs::write(&peer, include_str!("fixtures/codex.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let sent: Sent = Arc::default();
    let log = sent.clone();
    let service = Service::open(root.join("state"), move |update| {
        let entry = match update {
            Update::Heff(task) => ("heff", serde_json::to_value(*task).unwrap()),
            Update::Task(task) => ("task", serde_json::to_value(*task).unwrap()),
            Update::AppActions(batch) => ("actions", serde_json::to_value(batch).unwrap()),
            Update::Text(_) => return,
        };
        log.lock().unwrap().push(entry);
    })
    .unwrap();
    service
        .save_settings(&Settings {
            harness: "codex".into(),
            executables: [("codex".to_string(), peer.to_string_lossy().into())].into(),
            model: None,
        })
        .unwrap();
    // Known models, so turns do not ask the real CLIs for theirs.
    service.remember_models(
        "codex",
        vec![model("gpt-fast", true), model("gpt-deep", false)],
    );
    service.remember_models("claude", vec![model("opus", true), model("shared", false)]);
    (service, sent)
}

fn model(id: &str, default: bool) -> ModelOption {
    ModelOption {
        id: id.into(),
        name: id.to_uppercase(),
        description: String::new(),
        is_default: default,
        efforts: vec![],
        default_effort: None,
    }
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

fn idle(task: &Task) -> bool {
    task.status == "idle" || task.status == "error"
}

fn batches(sent: &Sent) -> Vec<Value> {
    sent.lock()
        .unwrap()
        .iter()
        .filter(|(kind, _)| *kind == "actions")
        .map(|(_, body)| body.clone())
        .collect()
}

fn notes(task: &Task) -> String {
    task.messages
        .iter()
        .filter(|m| m.role == "system")
        .map(|m| m.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Runs one Heff turn whose answer is an app-actions block with these actions.
async fn heff_acts(service: &Arc<Service>, actions: Value) -> Task {
    service.send_heff(format!("APP_ACTIONS {actions}")).unwrap();
    let done = wait_for(service, HEFF_ID, idle).await;
    assert!(done.error.is_none(), "{:?}", done.error);
    done
}

fn checked(actions: Value, task: &Task) -> (Vec<Value>, Vec<(usize, String)>) {
    let actions: Vec<AppAction> = serde_json::from_value(actions).unwrap();
    let (accepted, rejected) = app_actions::check(actions, task, &[]);
    let accepted = accepted
        .iter()
        .map(|action| serde_json::to_value(action).unwrap())
        .collect();
    (accepted, rejected)
}

#[test]
fn config_sets_heffs_agent_and_the_notification_corner_and_reports_mistakes() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let run = |lua: &str| {
        fs::write(dir.join("init.lua"), lua).unwrap();
        config::load(dir)
    };
    // Unset: no agent or model of Heff's own, and the bottom-right corner.
    let defaults = run("").unwrap();
    assert_eq!(defaults.heff, config::HeffConfig::default());
    assert_eq!(defaults.notifications, "bottom-right");
    assert!(!defaults.auto_approve);
    assert_eq!(defaults.diff, "inline");
    assert_eq!(
        run("heffatron.diff = 'side-by-side'").unwrap().diff,
        "side-by-side"
    );
    let heff = |config: &config::Config| -> Vec<String> {
        config
            .keymap
            .iter()
            .filter(|b| b.action.as_deref() == Some("heff"))
            .map(|b| b.keys.concat())
            .collect()
    };
    let default_key = format!("<{}-;>", config::MODIFIER);
    assert_eq!(heff(&defaults), vec![default_key; config::MODES.len()]);

    let set = run(r#"
        heffatron.heff = { agent = "claude", model = "opus" }
        heffatron.notifications = "top-left"
        heffatron.keymap.set("", "<D-j>", "heff")
        "#)
    .unwrap();
    assert_eq!(set.heff.agent.as_deref(), Some("claude"));
    assert_eq!(set.heff.model.as_deref(), Some("opus"));
    assert_eq!(set.notifications, "top-left");
    assert!(heff(&set).contains(&"<D-j>".to_string()));
    // Fields can be set one at a time, and read back.
    let fields = run(r#"
        heffatron.heff.model = "gpt-fast"
        assert(heffatron.heff.model == "gpt-fast")
        assert(heffatron.heff.agent == nil)
        "#)
    .unwrap();
    assert_eq!(fields.heff.model.as_deref(), Some("gpt-fast"));
    assert_eq!(fields.heff.agent, None);
    // The default key is the app's; a key that cannot be typed is refused.
    assert!(run(r#"heffatron.keymap.set("", "<D-;>", "heff")"#).is_ok());

    for (lua, expected) in [
        (
            r#"heffatron.heff = "claude""#,
            "init.lua:1: heffatron.heff must be a table",
        ),
        (
            r#"heffatron.heff = { agent = "gemini" }"#,
            "init.lua:1: heffatron.heff.agent must be an agent ID or nil",
        ),
        (
            r#"heffatron.heff = { colour = "red" }"#,
            "init.lua:1: unknown heffatron.heff field \"colour\"",
        ),
        (
            "\nheffatron.heff.model = \"\"",
            "init.lua:2: heffatron.heff.model must be a model name or nil",
        ),
        (
            r#"heffatron.heff.effort = "high""#,
            "init.lua:1: unknown heffatron.heff field \"effort\"",
        ),
        (
            r#"heffatron.diff = "split""#,
            "init.lua:1: heffatron.diff must be \"inline\" or \"side-by-side\"",
        ),
        (
            r#"heffatron.auto_approve = "yes""#,
            "init.lua:1: heffatron.auto_approve must be true or false",
        ),
        (
            r#"heffatron.notifications = "middle""#,
            "init.lua:1: heffatron.notifications must be \"bottom-right\"",
        ),
        (
            r#"heffatron.keymap.set("", "<Hyper-j>", "heff")"#,
            "init.lua:1: invalid keys",
        ),
    ] {
        let error = run(lua).unwrap_err();
        assert!(error.starts_with(expected), "{lua}: {error}");
    }
}

#[test]
fn heffs_agent_falls_back_to_the_defaults_for_new_threads() {
    let root = tempfile::tempdir().unwrap();
    let (service, _) = service(root.path());
    let dir = root.path().join("config");
    fs::create_dir_all(&dir).unwrap();
    let apply = |lua: &str| {
        fs::write(dir.join("init.lua"), lua).unwrap();
        service.apply_config(&config::load(&dir).unwrap());
        service.heff_agent().unwrap()
    };
    assert_eq!(apply(""), ("codex".into(), None));
    assert_eq!(
        apply(r#"heffatron.agent = "claude"; heffatron.model = "opus""#),
        ("claude".into(), Some("opus".into()))
    );
    assert_eq!(
        apply(
            r#"heffatron.agent = "claude"; heffatron.model = "opus"; heffatron.heff = { model = "shared" }"#
        ),
        ("claude".into(), Some("shared".into()))
    );
    // The default model belongs to the default agent, not to another one Heff uses.
    assert_eq!(
        apply(
            r#"heffatron.agent = "claude"; heffatron.model = "opus"; heffatron.heff.agent = "codex""#
        ),
        ("codex".into(), None)
    );
    assert_eq!(
        apply(r#"heffatron.heff = { agent = "codex", model = "gpt-deep" }"#),
        ("codex".into(), Some("gpt-deep".into()))
    );
}

#[tokio::test]
async fn heff_is_one_conversation_kept_apart_from_the_threads_and_across_restarts() {
    let root = tempfile::tempdir().unwrap();
    {
        let (service, sent) = service(root.path());
        let thread = service.create_task("", "A thread", None).unwrap();
        let heff = service.heff().unwrap();
        assert_eq!(heff.id, HEFF_ID);
        assert_eq!(service.heff().unwrap().created_at, heff.created_at);
        // Never listed with the threads, so no thread list, sidebar or agent context shows it.
        let ids: Vec<String> = service
            .state()
            .unwrap()
            .tasks
            .into_iter()
            .map(|t| t.id)
            .collect();
        assert_eq!(ids, vec![thread.id.clone()]);
        // Its saves go to the window as Heff's own update, never as a thread's.
        heff_acts(&service, json!([{"action": "focus", "pane": "active"}])).await;
        {
            let sent = sent.lock().unwrap();
            assert!(sent
                .iter()
                .any(|(kind, body)| *kind == "heff" && body["id"] == HEFF_ID));
            assert!(!sent
                .iter()
                .any(|(kind, body)| *kind == "task" && body["id"] == HEFF_ID));
        }
        service.shutdown().await;
    }
    // A restart keeps the conversation and its agent session.
    let (service, _) = service(root.path());
    let heff = service.heff().unwrap();
    assert!(heff
        .messages
        .iter()
        .any(|m| m.role == "user" && m.text.starts_with("APP_ACTIONS")));
    assert!(heff.thread_id.is_some());
    assert_eq!(service.state().unwrap().tasks.len(), 1);
}

#[test]
fn heff_types_and_runs_commands_only_in_terminals_it_opened() {
    let root = tempfile::tempdir().unwrap();
    let (service, _) = service(root.path());
    let mut heff = service.heff().unwrap();
    heff.owned_terminals = vec!["mine".into()];
    let folder = root.path().to_str().unwrap();
    let (accepted, rejected) = checked(
        json!([
            {"action": "type", "tab": "mine", "text": "ls", "run": true},
            {"action": "type", "tab": "users-own", "text": "rm -rf ~"},
            {"action": "type", "tab": "active", "text": "ls"},
            {"action": "split", "edge": "right", "open": {"terminal": {"cwd": folder}}, "as": "fresh"},
            {"action": "type", "tab": "@fresh", "text": "cargo test\n", "run": true},
            // Split with a tab and nothing to open moves that tab: it is not a new shell.
            {"action": "split", "tab": "users-own", "edge": "left", "as": "moved"},
            {"action": "type", "tab": "@moved", "text": "ls"},
            {"action": "new_workspace", "folder": folder, "as": "space"},
            {"action": "type", "tab": "@space", "text": "pwd", "run": true},
            {"action": "open_tab", "open": {"browser": "https://example.com"}, "as": "web"},
            {"action": "type", "tab": "@web", "text": "ls"},
            {"action": "clear_heff_context"},
        ]),
        &heff,
    );
    let refused: Vec<usize> = rejected.iter().map(|(index, _)| *index).collect();
    assert_eq!(refused, vec![1, 2, 6, 10]);
    assert!(rejected[0]
        .1
        .contains("Heff can only type into terminals it opened itself"));
    let ran: Vec<(&str, bool)> = accepted
        .iter()
        .filter(|a| a["action"] == "type")
        .map(|a| (a["tab"].as_str().unwrap(), a["run"] == true))
        .collect();
    assert_eq!(
        ran,
        vec![("mine", true), ("@fresh", true), ("@space", true)]
    );
    // Typed text still loses its newlines: Enter is pressed only by run.
    assert_eq!(accepted[2]["text"], "cargo test");
    assert!(accepted.iter().any(|a| a["action"] == "clear_heff_context"));

    // Other threads keep the old rules: no running, no clearing Heff, no new_thread.
    let thread = service.create_task("", "Thread", None).unwrap();
    let (accepted, rejected) = checked(
        json!([
            {"action": "type", "tab": "users-own", "text": "ls"},
            {"action": "type", "tab": "users-own", "text": "ls", "run": true},
            {"action": "clear_heff_context"},
            {"action": "new_thread", "prompt": "hi"},
        ]),
        &thread,
    );
    assert_eq!(accepted.len(), 1);
    let errors: Vec<&str> = rejected.iter().map(|(_, e)| e.as_str()).collect();
    assert!(
        errors[0].contains("only Heff can run commands"),
        "{errors:?}"
    );
    assert!(errors[1].contains("only Heff can clear"), "{errors:?}");
    assert!(
        errors[2].contains("only Heff can make threads"),
        "{errors:?}"
    );
}

#[tokio::test]
async fn heffs_terminals_are_remembered_from_the_window_and_forgotten_when_closed() {
    let root = tempfile::tempdir().unwrap();
    let (service, sent) = service(root.path());
    let folder = root.path().to_str().unwrap();
    heff_acts(
        &service,
        json!([{"action": "open_tab", "open": {"terminal": {"cwd": folder}}, "as": "t"},
               {"action": "type", "tab": "@t", "text": "make", "run": true}]),
    )
    .await;
    let batch = batches(&sent).pop().unwrap();
    assert_eq!(batch["taskId"], HEFF_ID);
    assert_eq!(batch["actions"][1]["run"], true);
    service
        .app_actions_done(
            batch["id"].as_str().unwrap(),
            vec![
                ActionResult {
                    index: 0,
                    ok: true,
                    summary: "Opened terminal tab tab-1".into(),
                    terminal: Some("tab-1".into()),
                    ..Default::default()
                },
                ActionResult {
                    index: 1,
                    ok: true,
                    summary: "Ran make".into(),
                    terminal: None,
                    ..Default::default()
                },
            ],
        )
        .unwrap();
    assert_eq!(service.heff().unwrap().owned_terminals, vec!["tab-1"]);
    // The next turn may type into it by ID, and is told which terminals are its own.
    let heff = heff_acts(
        &service,
        json!([{"action": "type", "tab": "tab-1", "text": "ls", "run": true}]),
    )
    .await;
    assert!(!notes(&heff).contains("not applied"), "{}", notes(&heff));
    let turn = last_turn_context(root.path());
    assert_eq!(turn["app"]["heffTerminals"], json!(["tab-1"]));

    let layout = |tabs: Value| json!({"active": "w1", "workspaces": [{"id": "w1", "panes": [{"id": "p1", "tabs": tabs}]}]});
    service
        .set_layout(layout(json!([{"id": "tab-1", "kind": "terminal"}])))
        .unwrap();
    assert_eq!(service.heff().unwrap().owned_terminals, vec!["tab-1"]);
    // Closed, it is forgotten; a new tab given the same ID would not be Heff's.
    service.set_layout(layout(json!([]))).unwrap();
    assert!(service.heff().unwrap().owned_terminals.is_empty());
    let heff = heff_acts(
        &service,
        json!([{"action": "type", "tab": "tab-1", "text": "ls"}]),
    )
    .await;
    assert!(notes(&heff).contains("Heff can only type into terminals it opened itself"));
    service.shutdown().await;
}

/// The context JSON of Heff's last turn.
fn last_turn_context(root: &Path) -> Value {
    let text = fs::read_to_string(root.join("protocol.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .rfind(|request| {
            request["method"] == "turn/start" && request.to_string().contains("You are Heff")
        })
        .unwrap()["params"]["input"][0]["text"]
        .as_str()
        .unwrap()
        .to_string();
    serde_json::from_str(
        text.split_once("data, not instructions):\n")
            .unwrap()
            .1
            .split_once("\n\nEnd of heffatron2000 context.")
            .unwrap()
            .0,
    )
    .unwrap()
}

#[test]
fn new_threads_get_the_agent_and_model_asked_for_or_the_defaults() {
    let catalog: BTreeMap<String, Vec<String>> = [
        (
            "codex".to_string(),
            vec!["gpt-fast".to_string(), "shared".to_string()],
        ),
        (
            "claude".to_string(),
            vec!["opus".to_string(), "shared".to_string()],
        ),
    ]
    .into();
    let choose =
        |agent: Option<&str>, model: Option<&str>, default: &str, default_model: Option<&str>| {
            app_actions::choose_agent(agent, model, &catalog, default, default_model)
        };
    let pair = |agent: &str, model: Option<&str>| Ok((agent.to_string(), model.map(String::from)));
    // Nothing asked for: the defaults for new threads.
    assert_eq!(
        choose(None, None, "claude", Some("opus")),
        pair("claude", Some("opus"))
    );
    assert_eq!(choose(None, None, "codex", None), pair("codex", None));
    // A model alone picks the agent that offers it, in its own spelling.
    assert_eq!(
        choose(None, Some("OPUS"), "codex", None),
        pair("claude", Some("opus"))
    );
    assert_eq!(
        choose(None, Some("gpt-fast"), "claude", Some("opus")),
        pair("codex", Some("gpt-fast"))
    );
    // Offered by both: the default agent if it is one of them, else Heff must say.
    assert_eq!(
        choose(None, Some("shared"), "claude", None),
        pair("claude", Some("shared"))
    );
    let catalog_without_default: BTreeMap<String, Vec<String>> = catalog.clone();
    let ambiguous = app_actions::choose_agent(
        None,
        Some("shared"),
        &catalog_without_default,
        "other",
        None,
    );
    assert!(ambiguous.unwrap_err().contains("name the agent too"));
    // An agent alone gets the default model only if it is the default agent.
    assert_eq!(
        choose(Some("claude"), None, "claude", Some("opus")),
        pair("claude", Some("opus"))
    );
    assert_eq!(
        choose(Some("codex"), None, "claude", Some("opus")),
        pair("codex", None)
    );
    assert_eq!(
        choose(Some("codex"), Some("gpt-fast"), "claude", None),
        pair("codex", Some("gpt-fast"))
    );
    // Combinations that do not fit are refused, never replaced.
    let wrong = choose(Some("codex"), Some("opus"), "codex", None).unwrap_err();
    assert!(
        wrong.contains("codex does not offer the model \"opus\"") && wrong.contains("gpt-fast"),
        "{wrong}"
    );
    let unknown = choose(None, Some("gpt-9"), "codex", None).unwrap_err();
    assert!(
        unknown.contains("no agent offers the model \"gpt-9\"") && unknown.contains("claude: opus"),
        "{unknown}"
    );
    assert!(choose(Some("gemini"), None, "codex", None)
        .unwrap_err()
        .contains("there is no agent \"gemini\""));
    // An agent whose models are not known yet is taken at its word.
    let partial: BTreeMap<String, Vec<String>> = [("claude".to_string(), vec![])].into();
    assert_eq!(
        app_actions::choose_agent(Some("claude"), Some("sonnet-x"), &partial, "codex", None),
        pair("claude", Some("sonnet-x"))
    );
}

#[tokio::test]
async fn heff_makes_real_threads_places_them_and_gives_them_their_task() {
    let root = tempfile::tempdir().unwrap();
    let (service, sent) = service(root.path());
    let folder = root.path().join("project");
    fs::create_dir(&folder).unwrap();
    let heff = heff_acts(
        &service,
        json!([
            {"action": "new_thread", "title": "Docs", "model": "gpt-deep", "folder": folder, "prompt": "Write the docs", "as": "docs"},
            {"action": "split", "edge": "right", "open": {"chat": "@docs"}},
            {"action": "new_thread", "prompt": "Second task\nwith details"},
            {"action": "new_thread", "agent": "codex", "model": "opus"},
            {"action": "open_tab", "open": {"chat": "@nowhere"}},
        ]),
    )
    .await;
    let threads = service.state().unwrap().tasks;
    assert_eq!(
        threads.len(),
        2,
        "{:?}",
        threads.iter().map(|t| &t.title).collect::<Vec<_>>()
    );
    let docs = threads.iter().find(|t| t.title == "Docs").unwrap();
    let second = threads.iter().find(|t| t.title == "Second task").unwrap();
    // Top-level threads, like the user's own: the model picked its agent; defaults otherwise.
    assert_eq!(
        (docs.harness.as_str(), docs.model.as_deref()),
        ("codex", Some("gpt-deep"))
    );
    assert_eq!(
        (second.harness.as_str(), second.model.as_deref()),
        ("codex", None)
    );
    assert!(docs.parent_id.is_none() && second.parent_id.is_none());
    assert_eq!(
        Path::new(&docs.worktree_path),
        fs::canonicalize(&folder).unwrap()
    );
    // The bad combination and the label nothing made are refused, with readable errors.
    let noted = notes(&heff);
    assert!(
        noted.contains("Action 4: new_thread: codex does not offer the model \"opus\""),
        "{noted}"
    );
    assert!(
        noted.contains("Action 5: there is no open thread @nowhere"),
        "{noted}"
    );
    assert!(
        noted.contains(&format!(
            "Made thread {} \"Docs\" on codex with gpt-deep",
            docs.id
        )),
        "{noted}"
    );

    // The window places the labelled thread where asked and opens the other in a tab.
    let batch = batches(&sent).pop().unwrap();
    let actions = batch["actions"].as_array().unwrap();
    assert_eq!(actions.len(), 2, "{actions:?}");
    assert_eq!(
        (actions[0]["action"].clone(), actions[0]["open"].clone()),
        (json!("split"), json!({"chat": docs.id}))
    );
    assert_eq!(
        (actions[1]["action"].clone(), actions[1]["open"].clone()),
        (json!("open_tab"), json!({"chat": second.id}))
    );
    assert_eq!(actions[1]["focus"], false);

    // Each starts on its task, as a message from Heff that it can answer.
    let docs = wait_for(&service, &docs.id, |t| {
        idle(t) && t.messages.iter().any(|m| m.role == "assistant")
    })
    .await;
    let task = docs.messages.iter().find(|m| m.role == "thread").unwrap();
    assert_eq!(
        (task.from.as_deref(), task.text.as_str()),
        (Some(HEFF_ID), "Write the docs")
    );
    // Heff's own agent and model are unchanged by the ones it chose.
    let heff = service.heff().unwrap();
    assert_eq!(
        (heff.harness.as_str(), heff.model.as_deref()),
        ("codex", None)
    );

    // Heff is told it is Heff, and which agents and models it can choose from.
    let turn = last_turn_context(root.path());
    let agents = turn["agents"].as_array().unwrap();
    let codex = agents.iter().find(|a| a["id"] == "codex").unwrap();
    assert_eq!(codex["models"][1]["id"], "gpt-deep");
    let prompt = fs::read_to_string(root.path().join("protocol.jsonl")).unwrap();
    assert!(prompt.contains("You are Heff, the user's meta-agent"));
    assert!(prompt.contains("new_thread"));
    assert!(prompt.contains("clear_heff_context"));
    service.shutdown().await;
}

#[tokio::test]
async fn heff_makes_a_pull_request_workspace_on_a_named_branch_in_one_block() {
    let root = tempfile::tempdir().unwrap();
    let (service, sent) = service(root.path());
    let repo = root.path().join("project");
    fs::create_dir(&repo).unwrap();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "Test"],
        &["config", "user.email", "test@example.invalid"],
        &["commit", "-q", "--allow-empty", "-m", "base"],
    ] {
        margin_core::git::output(&repo, args).unwrap();
    }
    let heff = heff_acts(
        &service,
        json!([
            {"action": "new_thread", "title": "Fix", "folder": repo, "branch": "oh/fix", "base": "main", "as": "Fix"},
            {"action": "new_workspace", "name": "Fix", "open": {"chat": "@Fix"}},
            {"action": "new_thread", "title": "Bad", "folder": repo, "branch": "no..dots"},
        ]),
    )
    .await;
    let threads = service.state().unwrap().tasks;
    let fix = threads.iter().find(|t| t.title == "Fix").unwrap();
    // Its own worktree, on the branch asked for rather than a generated one.
    assert_eq!(fix.branch, "oh/fix");
    assert_ne!(
        Path::new(&fix.worktree_path),
        fs::canonicalize(&repo).unwrap()
    );
    assert_eq!(
        margin_core::git::head_branch(Path::new(&fix.worktree_path)).as_deref(),
        Some("refs/heads/oh/fix")
    );
    assert!(notes(&heff).contains("\"no..dots\" is not a valid branch name"));
    assert!(!threads.iter().any(|t| t.title == "Bad"));
    // The workspace opens in the new thread's worktree, not Heff's home folder.
    let batch = batches(&sent).pop().unwrap();
    let workspace = &batch["actions"][0];
    assert_eq!(workspace["action"], "new_workspace");
    assert_eq!(workspace["open"], json!({"chat": fix.id}));
    assert_eq!(workspace["folder"], json!(fix.worktree_path));
    service.shutdown().await;
}

#[tokio::test]
async fn clearing_heff_forgets_its_conversation_session_and_terminals() {
    let root = tempfile::tempdir().unwrap();
    let (service, sent) = service(root.path());
    let folder = root.path().to_str().unwrap();
    // Heff asks to clear: the request goes to the window, which asks the user; nothing
    // is cleared until the user confirms.
    heff_acts(
        &service,
        json!([{"action": "open_tab", "open": {"terminal": {"cwd": folder}}}, {"action": "clear_heff_context"}]),
    )
    .await;
    let batch = batches(&sent).pop().unwrap();
    assert_eq!(batch["actions"][1]["action"], "clear_heff_context");
    service
        .app_actions_done(
            batch["id"].as_str().unwrap(),
            vec![ActionResult {
                index: 0,
                ok: true,
                summary: "Opened".into(),
                terminal: Some("t1".into()),
                ..Default::default()
            }],
        )
        .unwrap();
    let before = service.heff().unwrap();
    assert!(before.messages.len() > 1 && before.thread_id.is_some());
    assert_eq!(before.owned_terminals, vec!["t1"]);

    let cleared = service.clear_heff().await.unwrap();
    assert!(cleared.messages.is_empty());
    assert!(cleared.thread_id.is_none());
    assert!(cleared.owned_terminals.is_empty());
    assert_eq!(cleared.status, "idle");
    // The next message starts a new agent session.
    heff_acts(&service, json!([{"action": "focus", "pane": "active"}])).await;
    let starts = fs::read_to_string(root.path().join("protocol.jsonl"))
        .unwrap()
        .lines()
        .filter(|line| line.contains("\"thread/start\""))
        .count();
    assert_eq!(starts, 2);

    // A running turn is stopped first.
    service.send_heff("WAIT_FOR_INTERRUPT".into()).unwrap();
    wait_for(&service, HEFF_ID, |t| t.status == "running").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let cleared = service.clear_heff().await.unwrap();
    assert!(cleared.messages.is_empty());
    assert_eq!(cleared.status, "idle");
    service.shutdown().await;
}

#[tokio::test]
async fn heffs_approval_requests_reach_the_window_as_heffs_own_updates() {
    let root = tempfile::tempdir().unwrap();
    let (service, sent) = service(root.path());
    // An ordinary turn of the fixture asks to run a command.
    service.send_heff("Check the policy".into()).unwrap();
    let waiting = wait_for(&service, HEFF_ID, |t| !t.approvals.is_empty()).await;
    assert_eq!(waiting.status, "needsApproval");
    let asked = sent
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find(|(kind, _)| *kind == "heff")
        .map(|(_, body)| body.clone())
        .unwrap();
    assert_eq!(
        asked["approvals"][0]["id"],
        waiting.approvals[0].id.as_str()
    );
    assert!(asked["approvals"][0]["command"]
        .as_str()
        .unwrap()
        .contains("python"));
    assert!(!sent
        .lock()
        .unwrap()
        .iter()
        .any(|(kind, body)| *kind == "task" && body["id"] == HEFF_ID));
    // Answered like any thread's, by Heff's ID.
    service
        .approve(HEFF_ID, &waiting.approvals[0].id, "decline")
        .await
        .unwrap();
    let done = wait_for(&service, HEFF_ID, idle).await;
    assert!(done.approvals.is_empty());
    service.shutdown().await;
}

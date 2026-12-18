//! Workspaces as the daemon keeps them, and app actions applied to them.
use ht2_client::layout::*;
use margin_core::{
    app_actions::{ActionResult, AppActionBatch, Numbered},
    apply::{apply, Home, Options},
};
use serde_json::json;

fn pane(tabs: &[&str]) -> Node {
    Node::Pane(Pane {
        id: format!("p-{}", tabs[0]),
        active_tab: Some(tabs[0].into()),
        tabs: tabs
            .iter()
            .map(|id| Tab {
                id: (*id).into(),
                ..Tab::terminal(None)
            })
            .collect(),
    })
}

#[test]
fn layouts_read_what_the_desktop_saved() {
    let saved = r#"{"id":"s","axis":"horizontal","ratio":0.3,
        "first":{"id":"a","tabs":[{"id":"t1","widget":"terminal","cwd":"/x"}],"activeTab":"t1"},
        "second":{"id":"b","tabs":[{"id":"t2","widget":"chat","taskId":"k","openedBy":"k"}],"activeTab":"t2"}}"#;
    let node: Node = serde_json::from_str(saved).unwrap();
    let areas = pane_areas(Some(&node));
    assert_eq!(areas[1].1.x, 30.0);
    assert_eq!(areas[1].0.tabs[0].chat_of(), Some("k"));
    let back = serde_json::to_value(&node).unwrap();
    assert_eq!(back["second"]["tabs"][0]["openedBy"], "k");
    assert!(back["first"]["tabs"][0].get("file").is_none());
}

#[test]
fn closing_a_panes_last_tab_gives_its_place_to_the_other_side() {
    let root = split_pane(
        Some(&pane(&["a"])),
        "p-a",
        Edge::Left,
        "new".into(),
        Tab {
            id: "b".into(),
            ..Tab::terminal(None)
        },
    );
    let Some(Node::Split(split)) = &root else {
        panic!("split")
    };
    assert_eq!(split.first.id(), "new");
    let closed = close_tab(root.as_ref(), "new", "b").unwrap();
    assert_eq!(closed.id(), "p-a");
    assert!(close_tab(Some(&closed), "p-a", "a").is_none());
}

#[test]
fn closing_the_shown_tab_shows_the_next_one() {
    let root = select_tab(Some(&pane(&["a", "b", "c"])), "b");
    let closed = close_tab(root.as_ref(), "p-a", "b");
    assert_eq!(panes(closed.as_ref())[0].active_tab.as_deref(), Some("c"));
    let closed = close_tab(closed.as_ref(), "p-a", "c");
    assert_eq!(panes(closed.as_ref())[0].active_tab.as_deref(), Some("a"));
}

#[test]
fn a_ratio_is_the_named_panes_share() {
    let root = split_pane(
        Some(&pane(&["a"])),
        "p-a",
        Edge::Right,
        "new".into(),
        Tab::terminal(None),
    );
    let root = set_ratio(root.as_ref(), "new", 0.7);
    let Some(Node::Split(split)) = root else {
        panic!("split")
    };
    assert!((split.ratio - 0.3).abs() < 1e-9);
}

#[test]
fn the_closest_folder_wins_and_prefixes_do_not_count() {
    let space = |id: &str, folder: &str| Workspace {
        id: id.into(),
        name: id.into(),
        folder: folder.into(),
        layout: None,
        opened_by: None,
    };
    let all = [
        space("code", "/code"),
        space("app", "/code/app"),
        space("apple", "/code/apple"),
    ];
    assert_eq!(workspace_for(&all, "/code/app/src").unwrap().id, "app");
    assert_eq!(workspace_for(&all, "/code/applesauce").unwrap().id, "code");
    assert!(workspace_for(&all, "/other").is_none());
    assert_eq!(folder_name("/code/app/"), "app");
}

fn tab(id: &str) -> Tab {
    Tab {
        id: id.into(),
        ..Tab::terminal(None)
    }
}

/// Two workspaces: "w1" on screen, with pane "p1" showing "t1" beside "t2", and "w2".
fn two() -> Workspaces {
    let mut first = new_workspace("/code/app", tab("t1"));
    first.id = "w1".into();
    let mut layout = first.layout.take();
    if let Some(Node::Pane(pane)) = &mut layout {
        pane.id = "p1".into();
        pane.tabs.push(tab("t2"));
    }
    first.layout = layout;
    let mut second = new_workspace("/code/api", tab("t3"));
    second.id = "w2".into();
    Workspaces {
        workspaces: vec![first, second],
        active: "w1".into(),
    }
}

fn batch(owner: &str, actions: serde_json::Value) -> AppActionBatch {
    let actions: Vec<serde_json::Value> = actions.as_array().unwrap().clone();
    AppActionBatch {
        id: "b".into(),
        task_id: owner.into(),
        actions: actions
            .into_iter()
            .enumerate()
            .map(|(index, mut action)| {
                action["index"] = json!(index);
                serde_json::from_value::<Numbered>(action).unwrap()
            })
            .collect(),
    }
}

fn run(
    owner: &str,
    trusted: bool,
    state: &Workspaces,
    actions: serde_json::Value,
) -> (Workspaces, Vec<ActionResult>) {
    let idle = |_: &[&Tab]| Vec::new();
    let options = Options {
        trusted,
        home: Home::Thread,
        focused_pane: Some("p1".into()),
        busy: &idle,
    };
    let applied = apply(&batch(owner, actions), state, &options);
    (applied.state, applied.results)
}

#[test]
fn a_tab_opened_beside_one_on_screen_waits_behind_it_unless_focused() {
    let start = two();
    let open =
        json!([{ "action": "open_tab", "pane": "p1", "open": { "browser": "https://a.test" } }]);
    let (state, results) = run("thread", false, &start, open);
    assert!(results[0].ok, "{:?}", results);
    let pane = find_pane(state.get("w1").unwrap().layout.as_ref(), "p1").unwrap();
    assert_eq!(pane.tabs.len(), 3);
    assert_eq!(pane.active_tab.as_deref(), Some("t1"));
    assert_eq!(pane.tabs[2].opened_by.as_deref(), Some("thread"));

    let focused = json!([{ "action": "open_tab", "workspace": "w2", "open": { "browser": "https://b.test" }, "focus": true }]);
    let (state, results) = run("thread", false, &start, focused);
    assert_eq!(state.active, "w2");
    let shown = &panes(state.get("w2").unwrap().layout.as_ref())[0];
    assert_eq!(shown.active_tab, results[0].tab);
}

#[test]
fn threads_close_only_what_they_opened_and_the_user_closes_anything() {
    let (state, results) = run(
        "thread",
        false,
        &two(),
        json!([
            { "action": "close_tab", "tab": "t2" },
            { "action": "open_tab", "pane": "p1", "open": { "terminal": {} }, "as": "mine" },
            { "action": "close_tab", "tab": "@mine" },
        ]),
    );
    assert!(
        !results[0].ok && results[0].summary.contains("only tabs this thread"),
        "{results:?}"
    );
    assert!(results[1].ok && results[2].ok, "{results:?}");
    assert_eq!(tabs(state.get("w1").unwrap().layout.as_ref()).len(), 2);

    // Closing the last tab closes the workspace, and the user may.
    let (state, results) = run(
        "",
        true,
        &two(),
        json!([{ "action": "close_tab", "tab": "t3" }]),
    );
    assert!(results[0].ok, "{results:?}");
    assert!(state.get("w2").is_none());
    assert_eq!(state.active, "w1");
}

#[test]
fn opening_an_open_chat_moves_it_and_an_emptied_workspace_closes() {
    let mut start = two();
    start.workspaces[1].layout = Some(leaf(Tab {
        id: "c".into(),
        ..Tab::chat("k")
    }));
    let (state, results) = run(
        "",
        true,
        &start,
        json!([{ "action": "split", "pane": "p1", "edge": "right", "open": { "chat": "k" } }]),
    );
    assert!(results[0].ok, "{results:?}");
    assert!(results[0].summary.contains("Moved the chat"), "{results:?}");
    assert!(state.get("w2").is_none());
    let (_, found) =
        find_tab(state.get("w1").unwrap().layout.as_ref(), "c").expect("the same tab moved");
    assert_eq!(found.chat_of(), Some("k"));
}

#[test]
fn type_names_its_tab_and_refuses_what_is_not_a_shell() {
    let idle = |_: &[&Tab]| Vec::new();
    let options = Options {
        trusted: true,
        home: Home::Thread,
        focused_pane: None,
        busy: &idle,
    };
    let mut start = two();
    start.workspaces[1].layout = Some(leaf(Tab {
        id: "page".into(),
        ..Tab::browser("https://a.test")
    }));
    let applied = apply(
        &batch(
            "",
            json!([
                { "action": "type", "tab": "t2", "text": "ls" },
                { "action": "type", "tab": "page", "text": "ls" },
            ]),
        ),
        &start,
        &options,
    );
    assert_eq!(applied.typing.len(), 1);
    assert_eq!(applied.typing[0].tab, "t2");
    assert!(!applied.results[0].ok);
    assert_eq!(applied.results[0].index, 1);
}

#[test]
fn busy_tabs_close_only_when_the_user_does() {
    let busy = |tabs: &[&Tab]| {
        tabs.iter()
            .filter(|tab| tab.id == "t3")
            .map(|_| "vim is running in a terminal".to_string())
            .collect()
    };
    let options = Options {
        trusted: true,
        home: Home::Thread,
        focused_pane: None,
        busy: &busy,
    };
    let applied = apply(
        &batch(
            "",
            json!([{ "action": "close_workspace", "workspace": "w2" }]),
        ),
        &two(),
        &options,
    );
    assert!(
        applied.results[0].summary.contains("vim is running"),
        "{:?}",
        applied.results
    );
    assert!(applied.state.get("w2").is_some());
}

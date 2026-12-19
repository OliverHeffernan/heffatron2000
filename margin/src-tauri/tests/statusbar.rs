use margin_core::config::{self, Session};
use serde_json::{json, Value};
use std::{fs, path::Path};

fn session(dir: &Path, init: &str) -> Session {
    fs::write(dir.join("init.lua"), init).unwrap();
    config::load_session(dir)
        .map(|(_, session)| session)
        .unwrap()
}

/// The window as the frontend sends it: two workspaces, one with a chat on a thread that
/// has a sub-thread, and the other one focused.
fn screen(mode: &str, chord: &[&str], focused: Option<&str>) -> Value {
    json!({
        "state": {
            "mode": mode,
            "chord": chord,
            "chord_text": chord.join(""),
            "workspaces": [
                {
                    "id": "w1", "name": "app", "folder": "/code/app",
                    "order": 1, "status": "running", "label": "1 working", "detail": "1 terminal · 1 chat",
                    "git": { "branch": "main", "detached": false, "base": "origin/main", "ahead": 1, "files_changed": 2, "added": 10, "removed": 3, "untracked": 0, "pr": null },
                    "panes": [{ "id": "p1", "tabs": [
                        { "id": "t1", "kind": "chat", "thread": "th1", "status": "working" },
                        { "id": "t2", "kind": "terminal", "program": "nvim", "cwd": "/code/app/src" }
                    ] }]
                },
                { "id": "w2", "name": "docs", "folder": "/code/docs", "status": "idle", "label": "Empty", "detail": "", "panes": [{ "id": "p2", "tabs": [] }] }
            ],
            "threads": [
                {
                    "id": "th1", "title": "Fix login", "status": "running", "status_text": "Working", "working": true,
                    "archived": false, "subthreads": ["th2", "th3"],
                    "git": { "branch": "fix-login", "detached": false, "base": null, "ahead": 0, "files_changed": 0, "added": 0, "removed": 0, "untracked": 0,
                             "pr": { "number": 42, "url": "https://github.com/o/r/pull/42", "state": "open" } }
                },
                { "id": "th2", "title": "Write tests", "status": "running", "status_text": "Working", "working": true, "approvals": 0, "archived": false, "subthreads": [] },
                { "id": "th3", "title": "Old", "status": "idle", "status_text": "Done", "working": false, "approvals": 0, "archived": true, "subthreads": [] }
            ]
        },
        "focused": { "workspace": focused, "pane": null, "tab": null }
    })
}

fn render(session: &Session, screen: Value, cards: &[&str], tooltips: &[&str]) -> Value {
    let cards: Vec<String> = cards.iter().map(|id| id.to_string()).collect();
    let tooltips: Vec<String> = tooltips.iter().map(|id| id.to_string()).collect();
    serde_json::to_value(session.render(screen, &cards, &tooltips)).unwrap()
}

/// Each segment's parts as compact text: the part's text, `[icon]`, and `.style`,
/// `:colour` and nested parts in parentheses, so a test reads like the bar looks.
fn shown(segments: &Value) -> Vec<String> {
    fn describe(part: &Value) -> String {
        let mut text = String::new();
        if let Some(icon) = part["icon"].as_str() {
            text.push_str(&format!("[{icon}]"));
        }
        text.push_str(part["text"].as_str().unwrap_or(""));
        let nested: Vec<String> = part["parts"]
            .as_array()
            .unwrap()
            .iter()
            .map(describe)
            .collect();
        if !nested.is_empty() {
            text.push_str(&format!("({})", nested.join("")));
        }
        if let Some(style) = part["style"].as_str() {
            text.push_str(&format!(".{style}"));
        }
        if let Some(color) = part["fg"].as_str() {
            text.push_str(&format!(":{color}"));
        }
        if let Some(color) = part["bg"].as_str() {
            text.push_str(&format!(" on {color}"));
        }
        text
    }
    segments
        .as_array()
        .unwrap()
        .iter()
        .map(|segment| match segment["error"].as_str() {
            Some(error) => format!("error: {error}"),
            None => segment["parts"]
                .as_array()
                .unwrap()
                .iter()
                .map(describe)
                .collect::<Vec<_>>()
                .join(" | "),
        })
        .collect()
}

#[test]
fn the_default_status_bar_shows_the_mode_the_focused_workspace_and_a_pending_chord() {
    let root = tempfile::tempdir().unwrap();
    let session = session(root.path(), "");

    let drawn = render(&session, screen("PANES", &[], Some("w2")), &[], &[]);
    assert_eq!(
        shown(&drawn["statusbar"]["left"]),
        ["PANES.mode", "docs | [chevron-right]:faint | /code/docs:fg"]
    );
    assert_eq!(shown(&drawn["statusbar"]["right"]), Vec::<String>::new());

    // Focus decides the workspace shown; a chord appears on the right.
    let drawn = render(
        &session,
        screen("TERMINAL", &["<C-s>"], Some("w1")),
        &[],
        &[],
    );
    assert_eq!(
        shown(&drawn["statusbar"]["left"]),
        [
            "TERMINAL.mode",
            "app | [chevron-right]:faint | /code/app:fg"
        ]
    );
    assert_eq!(shown(&drawn["statusbar"]["right"]), ["<C-s>.keys"]);

    // With no workspace on screen only the mode shows.
    let drawn = render(&session, screen("WORKSPACES", &[], None), &[], &[]);
    assert_eq!(shown(&drawn["statusbar"]["left"]), ["WORKSPACES.mode"]);
}

#[test]
fn custom_segments_style_both_sides_and_a_failing_one_shows_its_error_in_place() {
    let root = tempfile::tempdir().unwrap();
    let session = session(
        root.path(),
        r##"
        local defaults = heffatron.ui.defaults
        heffatron.statusbar.left = {
          function(state) return { text = state.mode, style = "pill", bg = "accent", fg = "#000000", bold = true } end,
          "static",
          function(state)
            local count = 0
            for _, thread in ipairs(state.threads) do if thread.working then count = count + 1 end end
            if count == 0 then return nil end
            return { { icon = "\u{f0e7}", fg = "green" }, count .. " working" }
          end,
          function() return { text = "x", fg = "purple" } end,
        }
        heffatron.statusbar.right = { defaults.chord, function() return { icon = "spinner" } end, "far right" }
        table.insert(heffatron.statusbar.left, function() error("boom") end)
        "##,
    );
    let drawn = render(&session, screen("CHAT", &["g"], Some("w1")), &[], &[]);
    let left = shown(&drawn["statusbar"]["left"]);
    assert_eq!(
        left[..3],
        [
            "CHAT.pill:#000000 on accent",
            "static",
            "[\u{f0e7}]:green | 2 working"
        ]
    );
    assert!(
        left[3].starts_with("error: statusbar.left: fg must be a theme colour"),
        "{}",
        left[3]
    );
    assert!(left[4].contains("init.lua:15: boom"), "{}", left[4]);
    // Right starts from the right edge: the first item is right-most.
    assert_eq!(
        shown(&drawn["statusbar"]["right"]),
        ["g.keys", "[spinner]", "far right"]
    );
    assert_eq!(drawn["statusbar"]["left"][0]["parts"][0]["bold"], true);
}

#[test]
fn bad_status_bar_settings_are_config_errors() {
    let root = tempfile::tempdir().unwrap();
    for (init, error) in [
        (
            "heffatron.statusbar.middle = {}",
            "init.lua:1: unknown heffatron.statusbar side \"middle\"",
        ),
        (
            "heffatron.statusbar.left = \"mode\"",
            "init.lua:1: heffatron.statusbar.left must be a list",
        ),
        (
            "heffatron.statusbar = { top = {} }",
            "init.lua:1: unknown heffatron.statusbar side \"top\"",
        ),
        (
            "heffatron.ui.chat_card = { }",
            "init.lua:1: heffatron.ui.chat_card must be a function",
        ),
        (
            "heffatron.ui.input = 1",
            "init.lua:1: heffatron.ui.input cannot be set",
        ),
    ] {
        fs::write(root.path().join("init.lua"), init).unwrap();
        let got = config::load_session(root.path()).err().expect(init);
        assert!(got.starts_with(error), "{init}: {got}");
    }
    // Replacing the whole bar keeps a side left out empty.
    let session = session(root.path(), "heffatron.statusbar = { right = { \"r\" } }");
    let drawn = render(&session, screen("PANES", &[], Some("w1")), &[], &[]);
    assert_eq!(shown(&drawn["statusbar"]["left"]), Vec::<String>::new());
    assert_eq!(shown(&drawn["statusbar"]["right"]), ["r"]);
}

#[test]
fn the_title_band_uses_the_status_bar_api_with_a_centre_and_a_layout() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    // By default the window buttons line up with the islands and the band, when chosen,
    // shows the focused workspace's name in its middle.
    let band = session(dir, "");
    assert_eq!(config::load(dir).unwrap().titlebar, "align");
    let drawn = render(&band, screen("PANES", &[], Some("w2")), &[], &[]);
    assert_eq!(shown(&drawn["titlebar"]["center"]), ["docs:muted"]);
    assert_eq!(shown(&drawn["titlebar"]["left"]), Vec::<String>::new());

    let band = session(
        dir,
        r#"
        heffatron.titlebar.layout = "band"
        heffatron.titlebar.left = { heffatron.ui.defaults.mode }
        heffatron.titlebar.right = { "far right", function() error("boom") end }
        "#,
    );
    assert_eq!(config::load(dir).unwrap().titlebar, "band");
    let drawn = render(&band, screen("CHAT", &[], Some("w1")), &[], &[]);
    assert_eq!(shown(&drawn["titlebar"]["left"]), ["CHAT.mode"]);
    assert_eq!(shown(&drawn["titlebar"]["center"]), ["app:muted"]);
    let right = shown(&drawn["titlebar"]["right"]);
    assert_eq!(right[0], "far right");
    assert!(
        right[1].starts_with("error: titlebar.right:"),
        "{}",
        right[1]
    );
    // The status bar is drawn as before beside it.
    assert_eq!(shown(&drawn["statusbar"]["left"])[0], "CHAT.mode");

    // A whole table resets what it leaves out, the layout included.
    let band = session(dir, "heffatron.titlebar = { right = { \"r\" } }");
    assert_eq!(config::load(dir).unwrap().titlebar, "align");
    let drawn = render(&band, screen("PANES", &[], Some("w1")), &[], &[]);
    assert_eq!(shown(&drawn["titlebar"]["center"]), Vec::<String>::new());
    assert_eq!(shown(&drawn["titlebar"]["right"]), ["r"]);

    for (init, error) in [
        (
            "heffatron.titlebar.layout = \"today\"",
            "init.lua:1: heffatron.titlebar.layout must be \"align\", \"band\" or \"inside\"",
        ),
        (
            "heffatron.titlebar.middle = {}",
            "init.lua:1: unknown heffatron.titlebar side \"middle\": use layout, sidebar_button, left, center or right",
        ),
        (
            "heffatron.titlebar = { center = \"x\" }",
            "init.lua:1: heffatron.titlebar.center must be a list",
        ),
        (
            "heffatron.titlebar.sidebar_button = \"no\"",
            "init.lua:1: heffatron.titlebar.sidebar_button must be true or false",
        ),
        (
            "heffatron.sidebar_header.center = {}",
            "init.lua:1: unknown heffatron.sidebar_header side \"center\": use left or right",
        ),
        (
            "heffatron.statusbar.center = {}",
            "init.lua:1: unknown heffatron.statusbar side \"center\"",
        ),
    ] {
        fs::write(dir.join("init.lua"), init).unwrap();
        let got = config::load_session(dir).err().expect(init);
        assert!(got.starts_with(error), "{init}: {got}");
    }
}

#[test]
fn the_sidebar_header_holds_clickable_buttons_drawn_like_status_bar_segments() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    // By default: New workspace, then Hide right-most, as buttons that run palette commands.
    let header = session(dir, "");
    assert!(config::load(dir).unwrap().titlebar_sidebar_button);
    let drawn = render(&header, screen("PANES", &[], Some("w1")), &[], &[]);
    assert_eq!(
        shown(&drawn["sidebarHeader"]["right"]),
        ["[minus].button", "[folder-plus].button"]
    );
    for part in drawn["sidebarHeader"]["right"].as_array().unwrap() {
        let part = &part["parts"][0];
        assert_eq!(part["style"], "button");
        assert!(part["click"].is_number(), "{part}");
        assert!(part["tooltip"].is_object(), "{part}");
    }

    let header = session(
        dir,
        r#"
        heffatron.titlebar.sidebar_button = false
        heffatron.sidebar_header = {
          left = { heffatron.ui.part():icon("plus"):style("button"):on_click(function() end) },
        }
        "#,
    );
    assert!(!config::load(dir).unwrap().titlebar_sidebar_button);
    let drawn = render(&header, screen("PANES", &[], Some("w1")), &[], &[]);
    assert_eq!(shown(&drawn["sidebarHeader"]["left"]), ["[plus].button"]);
    assert_eq!(
        shown(&drawn["sidebarHeader"]["right"]),
        Vec::<String>::new()
    );
}

#[test]
fn the_default_chat_card_and_tooltip_show_git_and_live_sub_threads() {
    let root = tempfile::tempdir().unwrap();
    let session = session(root.path(), "");
    let drawn = render(
        &session,
        screen("CHAT", &[], Some("w1")),
        &["th1", "th2", "gone"],
        &["w1", "w2"],
    );

    let card = &drawn["chatCards"]["th1"];
    assert_eq!(
        shown(card),
        [
            "[git-branch] | fix-login.code",
            "[git-pull-request] | #42:accent | Open.badge:green",
            "Sub-threads | 1 of 1 working:faint",
            "Write tests:fg | [spinner]Working:faint",
        ]
    );
    assert_eq!(
        card[1]["parts"][1]["link"],
        "https://github.com/o/r/pull/42"
    );
    assert_eq!(card[2]["style"], "heading");
    assert_eq!(card[2]["separator"], true);
    assert_eq!(card[3]["thread"], "th2");
    // A thread with nothing to show has no rows, which hides its card.
    assert_eq!(drawn["chatCards"]["th2"], json!([]));
    assert_eq!(drawn["chatCards"]["gone"], json!([]));

    assert_eq!(
        shown(&drawn["workspaceTooltips"]["w1"]),
        [
            "[folder] | /code/app.code:muted",
            "[git-branch] | main.code",
            "(+10:green −3:red · 2 files:faint) | 1 commit ahead:faint",
        ]
    );
    assert_eq!(drawn["workspaceTooltips"]["w1"][2]["indent"], true);
    assert_eq!(
        drawn["workspaceTooltips"]["w1"][2]["tooltip"]["text"],
        "Compared with origin/main, including uncommitted changes"
    );
    assert_eq!(
        shown(&drawn["workspaceTooltips"]["w2"]),
        ["[folder] | /code/docs.code:muted"]
    );
}

#[test]
fn custom_cards_get_their_thread_or_workspace_with_lookups_by_id() {
    let root = tempfile::tempdir().unwrap();
    let session = session(
        root.path(),
        r#"
        heffatron.ui.chat_card = function(thread)
          local tab = heffatron.app.tab(thread.tabs[1])
          local pane = heffatron.app.pane(tab.pane)
          return {
            { { icon = "message" }, { text = thread.title, style = "pill", bg = "panel" } },
            { thread.workspaces[1] .. "/" .. pane.workspace .. "/" .. tab.pane .. "/" .. tab.status },
          }
        end
        heffatron.ui.workspace_tooltip = function(workspace)
          local rows = { { workspace.name, separator = true } }
          for _, tab in ipairs(workspace.panes[1].tabs) do
            if tab.program then rows[#rows + 1] = { tab.program .. " in " .. tab.cwd } end
          end
          if heffatron.app.thread("missing") == nil then rows[#rows + 1] = { "no such thread" } end
          return rows
        end
        "#,
    );
    let drawn = render(&session, screen("CHAT", &[], None), &["th1"], &["w1"]);
    assert_eq!(
        shown(&drawn["chatCards"]["th1"]),
        ["[message] | Fix login.pill on panel", "w1/w1/p1/working"]
    );
    assert_eq!(
        shown(&drawn["workspaceTooltips"]["w1"]),
        ["app", "nvim in /code/app/src", "no such thread"]
    );
    assert_eq!(drawn["workspaceTooltips"]["w1"][0]["separator"], true);

    // Git is refused while drawing, since the bar redraws often.
    let session = self::session(
        root.path(),
        "heffatron.ui.chat_card = function() return { heffatron.git.branches(\".\")[1].name } end",
    );
    let drawn = render(&session, screen("CHAT", &[], None), &["th1"], &[]);
    let error = drawn["chatCards"]["th1"][0]["error"].as_str().unwrap();
    assert!(
        error.contains("heffatron.git.branches: only works in palette commands"),
        "{error}"
    );
}

/// The first click ID found in rendered JSON, depth first.
fn find(value: &Value, key: &str) -> Option<u64> {
    match value {
        Value::Object(map) => map
            .get(key)
            .and_then(Value::as_u64)
            .or_else(|| map.values().find_map(|v| find(v, key))),
        Value::Array(items) => items.iter().find_map(|v| find(v, key)),
        _ => None,
    }
}

#[test]
fn clicks_menus_and_tooltips_run_their_lua_functions_and_stale_ones_do_nothing() {
    let root = tempfile::tempdir().unwrap();
    let session = session(
        root.path(),
        r#"
        local ui = heffatron.ui
        heffatron.statusbar.left = {
          function(state)
            return ui.part(state.mode):style("pill")
              :on_click(function(event)
                heffatron.app.rename_workspace({ workspace = "w1", name = event.button .. (event.shift and "+shift" or "") })
              end)
              :menu(function()
                local ws = heffatron.app.workspace("w1")
                return ui.menu()
                  :item("Copy folder", function() heffatron.app.copy(ws.folder) end)
                  :separator()
                  :submenu("More", ui.menu():item("Off", nil, { enabled = false, checked = true }))
              end)
              :tooltip(ui.card():heading("Mode"):separator():row(ui.part("deep"):tooltip(ui.card():row("deeper"))))
          end,
          { text = "lazy", tooltip = function() return { { heffatron.app.focused().workspace or "none" } } end },
        }
        "#,
    );
    let drawn = render(&session, screen("PANES", &[], Some("w2")), &[], &[]);
    let pill = &drawn["statusbar"]["left"][0]["parts"][0];
    let tooltip = &pill["tooltip"];
    assert_eq!(tooltip["kind"], "rows");
    assert_eq!(tooltip["rows"][0]["style"], "heading");
    assert_eq!(tooltip["rows"][1]["separator"], true);
    assert_eq!(
        tooltip["rows"][1]["parts"][0]["tooltip"]["rows"][0]["parts"][0]["text"],
        "deeper"
    );

    // A left click with Shift runs on_click with the event.
    let click = pill["click"].as_u64().unwrap();
    let run = session
        .click(
            click,
            Some(json!({ "button": "left", "shift": true })),
            Some(screen("PANES", &[], None)),
        )
        .unwrap();
    assert_eq!(
        serde_json::to_value(&run.actions[0]).unwrap()["name"],
        "left+shift"
    );

    // The menu is built when it opens; its item copies.
    let menu = session
        .menu(
            pill["menu"].as_u64().unwrap(),
            Some(screen("PANES", &[], None)),
        )
        .unwrap();
    let menu = serde_json::to_value(&menu).unwrap();
    assert_eq!(menu[0]["text"], "Copy folder");
    assert_eq!(menu[1]["kind"], "separator");
    assert_eq!(menu[2]["items"][0]["enabled"], false);
    assert_eq!(menu[2]["items"][0]["checked"], true);
    assert_eq!(menu[2]["items"][0]["run"], Value::Null);
    let copied = session
        .click(
            menu[0]["run"].as_u64().unwrap(),
            None,
            Some(screen("PANES", &[], None)),
        )
        .unwrap();
    assert_eq!(copied.copy.as_deref(), Some("/code/app"));
    assert!(copied.actions.is_empty());

    // A function tooltip runs when it opens, seeing the screen then.
    let lazy = find(&drawn["statusbar"]["left"][1], "id").unwrap();
    let shown = serde_json::to_value(
        session
            .tooltip(lazy, Some(screen("PANES", &[], Some("w1"))))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(shown["rows"][0]["parts"][0]["text"], "w1");

    // A click and a menu are kinds apart, and IDs from long-gone drawings are refused.
    assert!(session.menu(click, None).is_err());
    for _ in 0..5 {
        render(&session, screen("PANES", &[], None), &[], &[]);
    }
    let error = session.click(click, None, None).unwrap_err();
    assert!(error.contains("changed since it was drawn"), "{error}");
}

#[test]
fn builders_draw_the_same_as_tables_and_report_mistakes() {
    let root = tempfile::tempdir().unwrap();
    let session = session(
        root.path(),
        r#"
        local ui = heffatron.ui
        heffatron.statusbar.left = {
          ui.row(ui.part("a"):fg("red"):bold(), ui.part():icon("git-branch"):add("x", ui.part("y"):fg("green"))):tooltip("t"),
          { { text = "a", fg = "red", bold = true }, { icon = "git-branch", parts = { "x", { text = "y", fg = "green" } } }, tooltip = "t" },
          { text = "old", title = "gone" },
          { text = "bad", on_click = "nope" },
        }
        "#,
    );
    let drawn = render(&session, screen("PANES", &[], None), &[], &[]);
    let left = drawn["statusbar"]["left"].as_array().unwrap();
    assert_eq!(left[0], left[1]);
    assert_eq!(
        shown(&json!([left[0].clone()])),
        ["a:red | [git-branch](xy:green)"]
    );
    assert!(left[2]["error"]
        .as_str()
        .unwrap()
        .contains("title is now tooltip"));
    assert!(left[3]["error"]
        .as_str()
        .unwrap()
        .contains("on_click must be a function"));
}

#[test]
fn the_sidebar_entry_shows_name_folder_and_status_and_init_lua_can_replace_it() {
    let root = tempfile::tempdir().unwrap();
    let session = session(root.path(), "");
    let drawn = render(&session, screen("PANES", &[], None), &[], &["w1", "w2"]);
    let rows = &drawn["workspaceRows"];
    assert_eq!(
        shown(&rows["w1"]),
        [
            "app",
            "app",
            "[dot]:accent | 1 working | 1 terminal · 1 chat:faint"
        ]
    );
    assert_eq!(rows["w1"][0]["style"], "heading");
    assert_eq!(rows["w1"][1]["style"], "code");
    assert_eq!(rows["w1"][2]["parts"][2]["small"], true);
    // Nothing after the label when there is no detail.
    assert_eq!(shown(&rows["w2"]), ["docs", "docs", "[dot]:faint | Empty"]);

    let session = self::session(
        root.path(),
        r#"
        local ui = heffatron.ui
        heffatron.ui.workspace_row = function(ws)
          return ui.card():heading(ui.part(ws.name):bold())
            :row(ui.row(ws.order .. "", ui.part("open"):on_click(function() end)):menu(ui.menu():item("Hi", function() end)))
        end
        "#,
    );
    let drawn = render(&session, screen("PANES", &[], None), &[], &["w1"]);
    let rows = &drawn["workspaceRows"]["w1"];
    assert_eq!(shown(rows), ["app", "1 | open"]);
    assert!(rows[1]["menu"].is_u64() && rows[1]["parts"][1]["click"].is_u64());
}

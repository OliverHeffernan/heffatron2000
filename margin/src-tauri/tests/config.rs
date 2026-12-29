use margin_core::config::{self, ACTIONS, COLORS, KEYMAP, OPTIONAL_COLORS, TERMINAL};
use std::fs;

#[test]
fn starter_config_runs_the_dark_theme_and_every_shipped_theme_sets_every_colour() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("heffatron2000");
    let loaded = config::read(&dir);
    assert!(loaded.error.is_none(), "{:?}", loaded.error);
    let config = loaded.config.unwrap();
    assert_eq!(config.scheme, "dark");
    assert_eq!(config.colors["bg"], "#191a1c");
    for theme in ["dark", "light", "icecold"] {
        fs::write(dir.join("init.lua"), format!("require(\"themes.{theme}\")")).unwrap();
        let config = config::load(&dir).unwrap();
        // Optional colours are left unset so they are derived from the others.
        for name in COLORS.iter().filter(|name| !OPTIONAL_COLORS.contains(name)) {
            assert!(config.colors.contains_key(*name), "{theme} {name}");
        }
        assert_eq!(config.terminal.len(), TERMINAL.len(), "{theme}");
    }
    assert_eq!(config::load(&dir).unwrap().colors["accent"], "#77f1fc");
    // An existing config is never replaced by the starter files.
    fs::write(dir.join("init.lua"), "heffatron.scheme = \"light\"").unwrap();
    assert_eq!(config::read(&dir).config.unwrap().scheme, "light");

    // A built-in theme an older version wrote is updated, even with Windows newlines;
    // one the user edited is left alone.
    let old_dark = include_str!("../config/templates/themes/previous/dark.lua");
    let edited_light =
        include_str!("../config/templates/themes/previous/light.lua").replace("#faf9f5", "#123456");
    fs::write(dir.join("themes/dark.lua"), old_dark.replace('\n', "\r\n")).unwrap();
    fs::write(dir.join("themes/light.lua"), &edited_light).unwrap();
    fs::write(dir.join("init.lua"), "require(\"themes.dark\")").unwrap();
    assert_eq!(config::read(&dir).config.unwrap().colors["bg"], "#191a1c");
    assert_eq!(
        fs::read_to_string(dir.join("themes/light.lua")).unwrap(),
        edited_light
    );
}

#[test]
fn example_themes_load_and_reach_existing_configs_once_without_overwriting() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("heffatron2000");
    assert!(config::read(&dir).error.is_none());
    // A new config gets every example, and each one, like the built-in themes, loads
    // and sets every colour itself.
    let names = config::themes(&dir).names;
    for theme in ["dark", "light", "icecold"].into_iter().chain(
        config::EXAMPLES
            .iter()
            .map(|path| &path["themes/".len()..path.len() - ".lua".len()]),
    ) {
        assert!(names.iter().any(|name| name == theme), "{theme}");
        fs::write(dir.join("init.lua"), format!("require(\"themes.{theme}\")")).unwrap();
        let config = config::load(&dir).unwrap_or_else(|e| panic!("{theme}: {e}"));
        for name in COLORS.iter().filter(|name| !OPTIONAL_COLORS.contains(name)) {
            assert!(config.colors.contains_key(*name), "{theme} {name}");
        }
        assert_eq!(config.terminal.len(), TERMINAL.len(), "{theme}");
    }

    // A config from before the examples, without the record of offered ones, gets the
    // missing examples; one the user already has a file of that name for is kept.
    let paper = dir.join("themes/paper.lua");
    let hacker = dir.join("themes/hacker.lua");
    fs::remove_file(dir.join(config::OFFERED_EXAMPLES)).unwrap();
    fs::remove_file(&paper).unwrap();
    fs::write(&hacker, "heffatron.scheme = \"dark\" -- mine").unwrap();
    assert!(config::read(&dir).error.is_none());
    assert!(fs::read_to_string(&paper).unwrap().starts_with("-- Paper"));
    assert_eq!(
        fs::read_to_string(&hacker).unwrap(),
        "heffatron.scheme = \"dark\" -- mine"
    );

    // An example the user deleted stays deleted, and edits survive later runs.
    fs::remove_file(&paper).unwrap();
    fs::write(&hacker, "-- edited").unwrap();
    assert!(config::read(&dir).error.is_none());
    assert!(!paper.exists());
    assert_eq!(fs::read_to_string(&hacker).unwrap(), "-- edited");

    // An example added to a later version reaches a config that has been offered the rest.
    let record = dir.join(config::OFFERED_EXAMPLES);
    let offered = fs::read_to_string(&record).unwrap();
    fs::write(&record, offered.replace("themes/crayon.lua\n", "")).unwrap();
    fs::remove_file(dir.join("themes/crayon.lua")).unwrap();
    assert!(config::read(&dir).error.is_none());
    assert!(dir.join("themes/crayon.lua").exists());
    assert!(!paper.exists());
    assert!(fs::read_to_string(&record)
        .unwrap()
        .lines()
        .any(|line| line == "themes/crayon.lua"));
}

#[test]
fn default_bindings_use_the_same_api_and_init_lua_can_replace_or_delete_them() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("heffatron2000");
    let config = config::read(&dir).config.unwrap();
    assert_eq!(fs::read_to_string(dir.join("keymap.lua")).unwrap(), KEYMAP);
    let find = |config: &config::Config, mode: &str, keys: &[&str]| {
        config
            .keymap
            .iter()
            .find(|b| b.mode == mode && b.keys == keys)
            .and_then(|b| b.action.clone())
    };
    // Every built-in action but these has a default binding somewhere.
    let unbound = [
        "rename_tab",
        "new_terminal_tab",
        "new_chat_tab",
        "new_browser_tab",
    ];
    for action in ACTIONS.iter().filter(|action| !unbound.contains(action)) {
        assert!(
            config
                .keymap
                .iter()
                .any(|b| b.action.as_deref() == Some(*action)),
            "{action}"
        );
    }
    let close = format!("<{}-w>", config::MODIFIER);
    for (mode, _) in config::MODES {
        assert_eq!(find(&config, mode, &[&close]).as_deref(), Some("close_tab"));
    }
    assert_eq!(find(&config, "c", &["g", "g"]).as_deref(), Some("chat_top"));
    assert_eq!(find(&config, "c", &["G"]).as_deref(), Some("chat_bottom"));
    assert_eq!(find(&config, "t", &["<S-Esc>"]).as_deref(), Some("back"));
    assert_eq!(find(&config, "t", &["<Esc>"]), None);
    for action in unbound {
        assert!(
            !config
                .keymap
                .iter()
                .any(|b| b.action.as_deref() == Some(action)),
            "{action} is unbound by default"
        );
    }
    assert!(config.panes_mode);
    assert_eq!(config.chord_timeout, None);

    // An unedited keymap.lua from before chords is replaced, so the config still loads.
    for old in [
        include_str!("../config/templates/keymaps/previous/mac.lua"),
        include_str!("../config/templates/keymaps/previous/windows-before-rename.lua"),
    ] {
        fs::write(dir.join("keymap.lua"), old).unwrap();
        assert!(config::read(&dir).error.is_none());
        assert_eq!(fs::read_to_string(dir.join("keymap.lua")).unwrap(), KEYMAP);
    }

    // init.lua replaces a default with the same keys, and deletes one to free its prefix.
    fs::write(
        dir.join("init.lua"),
        r#"
        heffatron.keymap.set("p", "h", "pane_right")
        heffatron.keymap.set("p", "r", "rename_tab")
        heffatron.keymap.set("", "<A-t>", "new_terminal_tab")
        heffatron.keymap.set("", "<A-c>", "new_chat_tab")
        heffatron.keymap.set("", "<A-b>", "new_browser_tab")
        heffatron.keymap.del("c", "gg")
        heffatron.keymap.set("c", "g", "chat_top")
        heffatron.panes_mode = false
        heffatron.chord_timeout = 800
        "#,
    )
    .unwrap();
    let config = config::load(&dir).unwrap();
    assert_eq!(find(&config, "p", &["h"]).as_deref(), Some("pane_right"));
    assert_eq!(find(&config, "p", &["r"]).as_deref(), Some("rename_tab"));
    for (keys, action) in [
        ("<A-t>", "new_terminal_tab"),
        ("<A-c>", "new_chat_tab"),
        ("<A-b>", "new_browser_tab"),
    ] {
        for (mode, _) in config::MODES {
            assert_eq!(find(&config, mode, &[keys]).as_deref(), Some(action));
        }
    }
    assert_eq!(find(&config, "c", &["g"]).as_deref(), Some("chat_top"));
    assert_eq!(find(&config, "c", &["g", "g"]), None);
    assert!(!config.panes_mode);
    assert_eq!(config.chord_timeout, Some(800));
}

#[test]
fn vim_notation_parses_into_one_canonical_name_per_key() {
    for (text, keys) in [
        ("<C-s>h", &["<C-s>", "h"][..]),
        // Ctrl ignores case, as in Vim; Ctrl+Shift needs S-.
        ("<C-S>", &["<C-s>"]),
        ("<c-S-s>", &["<C-S-s>"]),
        (" ff", &["<Space>", "f", "f"]),
        ("gG", &["g", "G"]),
        ("<S-g>", &["G"]),
        ("<S-A-x><D-p>", &["<A-S-x>", "<D-p>"]),
        ("<M-x>", &["<A-x>"]),
        ("<enter><ESC><s-esc>", &["<CR>", "<Esc>", "<S-Esc>"]),
        ("<lt>a<", &["<lt>", "a", "<lt>"]),
        ("<S-?>", &["?"]),
        ("<D-;>", &["<D-;>"]),
        ("<F5>", &["<F5>"]),
        ("<>", &["<lt>", ">"]),
        (
            "abcdefghij",
            &["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"],
        ),
    ] {
        assert_eq!(config::parse_keys(text).unwrap(), keys, "{text}");
    }
    for text in ["", "<Hyper-j>", "<Nope>", "<X-a>", "\u{1}"] {
        assert!(config::parse_keys(text).is_err(), "{text}");
    }
}

/// Key presses a browser page swallows get the names their bindings were given.
#[test]
fn key_presses_are_named_like_bindings() {
    const NONE: [bool; 4] = [false; 4];
    const CMD_SHIFT: [bool; 4] = [false, false, true, true];
    const SHIFT: [bool; 4] = [false, false, false, true];
    const CTRL: [bool; 4] = [true, false, false, false];
    for (named, text, modifiers, name) in [
        (None, "g", NONE, "g"),
        (None, "G", SHIFT, "G"),
        (None, "P", CMD_SHIFT, "<D-S-p>"),
        (None, "?", SHIFT, "?"),
        (None, "?", [true, false, false, true], "<C-?>"),
        (None, "<", SHIFT, "<lt>"),
        (None, ">", CTRL, "<C-gt>"),
        (None, "-", CTRL, "<C-->"),
        (None, ";", [false, false, true, false], "<D-;>"),
        (Some("Esc"), "", SHIFT, "<S-Esc>"),
        (Some("Space"), "", NONE, "<Space>"),
        (Some("CR"), "", CMD_SHIFT, "<D-S-CR>"),
    ] {
        let parsed = config::parse_keys(name).unwrap();
        assert_eq!(parsed, [name], "{name} is canonical");
        assert_eq!(
            config::key_name(named, text, modifiers).as_deref(),
            Some(name),
            "{named:?} {text:?} {modifiers:?}"
        );
    }
    assert_eq!(config::key_name(None, "\u{1b}", NONE), None);

    // A page that has the keyboard is in PROMPT mode: it gives up shortcuts that start a
    // PROMPT binding, never the keys it types, and never BROWSER ones, which are for when
    // the app has the keyboard.
    let binding = |mode: &str, keys: &[&str]| config::Binding {
        mode: mode.into(),
        keys: keys.iter().map(|k| k.to_string()).collect(),
        action: Some("back".into()),
        function: None,
        desc: None,
    };
    let keymap = [
        binding("i", &["<C-s>", "h"]),
        binding("i", &["<Esc>"]),
        binding("i", &["<F5>"]),
        binding("i", &["g", "g"]),
        binding("i", &["<CR>"]),
        binding("i", &["<C-->"]),
        binding("b", &["<C-d>"]),
        binding("t", &["<D-k>"]),
    ];
    for name in ["<C-s>", "<Esc>", "<F5>", "<C-->"] {
        assert!(config::page_shortcut(&keymap, name), "{name}");
    }
    for name in ["h", "g", "<CR>", "<C-d>", "<D-k>", "<C-x>", "<S-Esc>"] {
        assert!(!config::page_shortcut(&keymap, name), "{name}");
    }
}

#[test]
fn bindings_form_a_tree_in_each_mode() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let load = |source: &str| {
        fs::write(dir.join("init.lua"), source).unwrap();
        config::load(dir)
    };
    // The same prefix in different modes is fine, and so are siblings under one prefix.
    let config = load(
        r#"
        heffatron.keymap.set("t", "<C-s>", "back")
        heffatron.keymap.set("p", "<C-s>h", "pane_left")
        heffatron.keymap.set("p", "<C-s>l", "pane_right")
        "#,
    )
    .unwrap();
    assert!(config
        .keymap
        .iter()
        .any(|b| b.mode == "p" && b.keys == ["<C-s>", "l"]));
    for (source, expected) in [
        (
            "heffatron.keymap.set('', '<C-s>h', 'pane_left')\nheffatron.keymap.set('p', '<C-s>', 'back')",
            "init.lua:2: <C-s> in PANES mode: \"<C-s>\" is the start of \"<C-s>h\"",
        ),
        // A default binding counts too: "gg" is CHAT's chat_top.
        ("heffatron.keymap.set('c', 'g', 'chat_top')", "\"g\" is the start of \"gg\""),
        ("heffatron.keymap.set('c', 'ggx', 'chat_top')", "\"gg\" is the start of \"ggx\""),
        ("heffatron.keymap.set('x', 'a', 'back')", "init.lua:1: unknown mode \"x\""),
        ("heffatron.keymap.set('p', 'a', 'fly')", "unknown keymap action \"fly\""),
        ("heffatron.keymap.set('p', 'a')", "needs an action name or a function"),
        ("heffatron.keymap.set('back', 'a')", "takes a mode, the keys and the action"),
        ("heffatron.keymap.set('p', 'a', 'back', { silent = true })", "unknown keymap option \"silent\""),
        ("heffatron.keymap.del('p', 'zz')", "no binding for \"zz\""),
        ("heffatron.chord_timeout = 0", "heffatron.chord_timeout must be"),
        ("heffatron.panes_mode = 'no'", "heffatron.panes_mode must be true or false"),
    ] {
        let error = load(source).unwrap_err();
        assert!(error.contains(expected), "{source}: {error}");
    }
}

#[test]
fn lua_drives_themes_keymaps_and_files_and_each_run_starts_fresh() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    fs::create_dir_all(dir.join("themes/mine")).unwrap();
    fs::write(
        dir.join("themes/mine/ocean.lua"),
        "heffatron.colors.bg = \"#0A1B2C\"\nheffatron.colors[\"input-focus\"] = heffatron.colors.bg\nreturn 'ocean'",
    )
    .unwrap();
    fs::write(
        dir.join("init.lua"),
        r##"
        local name = require("themes.mine.ocean")
        assert(require("themes.mine.ocean") == name)
        heffatron.scheme = "light"
        heffatron.terminal.brightBlue = "#123456"
        heffatron.system_notifications = false
        for _, key in ipairs({"<A-t>", "<A-y>"}) do heffatron.keymap.set("p", key, "pane_right") end
        assert(heffatron.config_dir ~= nil and io == nil and os == nil and load == nil)
        "##,
    )
    .unwrap();
    let config = config::load(dir).unwrap();
    assert_eq!(config.scheme, "light");
    assert_eq!(config.colors["bg"], "#0a1b2c");
    assert_eq!(config.colors["input-focus"], "#0a1b2c");
    assert_eq!(config.terminal["brightBlue"], "#123456");
    assert!(!config.system_notifications);
    let custom = |config: &config::Config| {
        config
            .keymap
            .iter()
            .filter(|b| b.keys == ["<A-t>"] || b.keys == ["<A-y>"])
            .count()
    };
    assert_eq!(custom(&config), 2);
    // Removing a line removes the setting on the next run.
    fs::write(dir.join("init.lua"), "heffatron.colors.fg = \"#ffffff\"").unwrap();
    let config = config::load(dir).unwrap();
    assert_eq!(config.scheme, "dark");
    assert!(config.system_notifications);
    assert_eq!(config.colors.keys().collect::<Vec<_>>(), ["fg"]);
    assert_eq!(custom(&config), 0);
}

#[test]
fn optional_colours_are_accepted_and_optional() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    fs::write(
        dir.join("init.lua"),
        "heffatron.colors.canvas = \"#0B0C0D\"\nheffatron.colors.hint_fg = \"#ABCDEF\"",
    )
    .unwrap();
    let loaded = config::read(dir);
    assert!(loaded.error.is_none(), "{:?}", loaded.error);
    let colors = loaded.config.unwrap().colors;
    assert_eq!(colors["canvas"], "#0b0c0d");
    assert_eq!(colors["hint_fg"], "#abcdef");
    fs::write(dir.join("init.lua"), "heffatron.colors.bg = \"#000000\"").unwrap();
    let colors = config::load(dir).unwrap().colors;
    for name in ["canvas", "hint", "hint_fg", "hint_border"] {
        assert!(!colors.contains_key(name), "{name}");
    }
}

#[test]
fn mistakes_are_reported_with_their_file_and_line_and_files_stay_in_the_folder() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("config");
    fs::create_dir_all(dir.join("themes")).unwrap();
    fs::write(
        root.path().join("outside.lua"),
        "heffatron.scheme = 'light'",
    )
    .unwrap();
    fs::write(
        dir.join("themes/bad.lua"),
        "\n\nheffatron.colors.bgg = \"#000000\"",
    )
    .unwrap();
    for (source, expected) in [
        (
            "require('themes.bad')",
            "themes/bad.lua:3: unknown heffatron.colors name \"bgg\"",
        ),
        (
            "\nheffatron.colors.bg = 'red'",
            "init.lua:2: heffatron.colors.bg must be a colour",
        ),
        (
            "heffatron.keymap.set('', 'f', 'fly')",
            "init.lua:1: unknown keymap action \"fly\"",
        ),
        (
            "heffatron.keymap.set('p', '<Hyper-q>', 'back')",
            "invalid keys \"<Hyper-q>\": unknown key <Hyper-q>",
        ),
        ("heffatron.scheme = 'blue'", "must be \"dark\" or \"light\""),
        ("heffatron.colors = {}", "heffatron.colors cannot be set"),
        ("dofile('../outside.lua')", "outside the config folder"),
        ("require('missing')", "cannot open missing.lua"),
        ("local x = ", "init.lua:1:"),
        ("while true do end", "took too long"),
    ] {
        fs::write(dir.join("init.lua"), source).unwrap();
        let error = config::load(&dir).unwrap_err();
        assert!(error.contains(expected), "{source}: {error}");
        assert!(!error.contains("stack traceback"), "{error}");
    }
}

#[test]
fn init_lua_replaces_the_settings_panel_and_keeps_paths_saved_by_older_versions() {
    use margin_core::{model::Settings, service::Service};
    let root = tempfile::tempdir().unwrap();
    let repo = root.path().join("project");
    fs::create_dir_all(&repo).unwrap();
    for args in [&["init"][..], &["commit", "--allow-empty", "-m", "x"]] {
        let ok = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .current_dir(&repo)
            .status()
            .unwrap();
        assert!(ok.success());
    }
    let service = Service::open(root.path().join("state"), |_| {}).unwrap();
    service
        .save_settings(&Settings {
            harness: "codex".into(),
            executables: [("codex".to_string(), "/opt/my \"codex\"".to_string())].into(),
            model: Some("saved-model".into()),
        })
        .unwrap();
    let dir = root.path().join("config");
    config::ensure(&dir, &service.legacy_config_lines().unwrap()).unwrap();
    let loaded = config::load(&dir).unwrap();
    assert_eq!(loaded.executables["codex"], "/opt/my \"codex\"");
    assert_eq!(loaded.model.as_deref(), Some("saved-model"));
    assert_eq!(loaded.sidebar, "left");
    assert_eq!(loaded.font_scale, 1.1);
    assert_eq!(
        (loaded.corner_scale, loaded.island_gap, loaded.shadows),
        (1.0, 10.0, true)
    );

    fs::write(
        dir.join("init.lua"),
        "heffatron.agent = 'claude'\nheffatron.sidebar = 'right'\nheffatron.font_scale = 1.25\nheffatron.corner_scale = 0\nheffatron.island_gap = 2.5\nheffatron.shadows = false",
    )
    .unwrap();
    let loaded = config::load(&dir).unwrap();
    assert_eq!(loaded.font_scale, 1.25);
    assert_eq!(
        (loaded.corner_scale, loaded.island_gap, loaded.shadows),
        (0.0, 2.5, false)
    );
    service.apply_config(&loaded);
    let state = service.state().unwrap();
    assert_eq!(state.settings.harness, "claude");
    assert!(state.settings.model.is_none() && state.settings.executables.is_empty());
    let task = service
        .create_task(repo.to_str().unwrap(), "Uses config agent", None)
        .unwrap();
    assert_eq!(task.harness, "claude");
    for (source, expected) in [
        (
            "heffatron.agent = 'gpt'",
            "heffatron.agent must be an agent ID",
        ),
        ("heffatron.executables.vim = '/x'", "unknown agent \"vim\""),
        ("heffatron.sidebar = 'top'", "\"left\" or \"right\""),
        ("heffatron.font_scale = 3", "a number from 0.5 to 2"),
        ("heffatron.font_scale = 'big'", "a number from 0.5 to 2"),
        (
            "heffatron.corner_scale = -1",
            "a number from 0 (square) to 3",
        ),
        (
            "heffatron.island_gap = 41",
            "a number of pixels from 0 to 40",
        ),
        ("heffatron.shadows = 'no'", "true or false"),
    ] {
        fs::write(dir.join("init.lua"), source).unwrap();
        let error = config::load(&dir).unwrap_err();
        assert!(error.contains(expected), "{source}: {error}");
    }
}

#[test]
fn terminal_options_and_font_features_start_from_defaults_and_reject_bad_values() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let run = |lua: &str| {
        fs::write(dir.join("init.lua"), lua).unwrap();
        config::load(dir)
    };
    let defaults = run("").unwrap();
    assert_eq!(
        defaults.terminal_options,
        config::TerminalOptions {
            cursor: "block".into(),
            cursor_blink: true,
            line_height: 1.0,
            padding: 8.0,
            font_weight: "normal".into(),
            font_size: None,
        }
    );
    assert_eq!(defaults.font_features, None);

    // A whole table resets the fields it leaves out to their defaults.
    let set = run(r#"
        heffatron.terminal_options.padding = 20
        heffatron.terminal_options = { cursor = "bar", font_weight = 500 }
        heffatron.terminal_options.font_size = 15
        assert(heffatron.terminal_options.cursor == "bar")
        local features = { "ss02", "-calt" }
        heffatron.font_features = features
        features[1] = "not a tag"
        "#)
    .unwrap();
    assert_eq!(
        set.terminal_options,
        config::TerminalOptions {
            cursor: "bar".into(),
            cursor_blink: true,
            line_height: 1.0,
            padding: 8.0,
            font_weight: "500".into(),
            font_size: Some(15.0),
        }
    );
    assert_eq!(
        set.font_features,
        Some(vec!["ss02".to_string(), "-calt".to_string()])
    );

    for (lua, expected) in [
        (
            "heffatron.terminal_options.cursor = 'beam'",
            "\"block\", \"bar\" or \"underline\"",
        ),
        (
            "heffatron.terminal_options = { blink = true }",
            "unknown heffatron.terminal_options field \"blink\"",
        ),
        (
            "heffatron.terminal_options.font_weight = 450",
            "a weight from 100 to 900 in hundreds",
        ),
        (
            "heffatron.font_features = { 'ss1' }",
            "a list of OpenType feature tags",
        ),
        (
            "heffatron.font_features = { 'ss01; color: red' }",
            "a list of OpenType feature tags",
        ),
        (
            "heffatron.tab_style = 'folder'",
            "\"pill\" or \"underline\"",
        ),
        ("heffatron.chat_width = 100", "from 320 to 4000"),
        ("heffatron.motion_scale = -1", "from 0 (no animation) to 3"),
    ] {
        let error = run(lua).unwrap_err();
        assert!(error.contains(expected), "{lua}: {error}");
    }
}

#[test]
fn fonts_are_set_whole_or_one_field_at_a_time_and_bad_names_are_reported() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let run = |lua: &str| {
        fs::write(dir.join("init.lua"), lua).unwrap();
        config::load(dir)
    };
    assert_eq!(run("").unwrap().fonts, config::Fonts::default());

    let whole = run(r#"heffatron.fonts = { ui = "SF Pro Text", mono = "  Fira Code ", terminal = "MesloLGS NF" }"#)
        .unwrap()
        .fonts;
    assert_eq!(whole.ui.as_deref(), Some("SF Pro Text"));
    assert_eq!(whole.mono.as_deref(), Some("Fira Code"));
    assert_eq!(whole.terminal.as_deref(), Some("MesloLGS NF"));

    // A table replaces every field; single fields change only themselves and read back.
    let fields = run(r#"
        heffatron.fonts = { ui = "Avenir", terminal = "Menlo" }
        heffatron.fonts = { mono = "Iosevka" }
        heffatron.fonts.terminal = "Hack"
        assert(heffatron.fonts.mono == "Iosevka" and heffatron.fonts.ui == nil)
        heffatron.fonts.mono = nil
        "#)
    .unwrap()
    .fonts;
    assert_eq!(
        fields,
        config::Fonts {
            ui: None,
            mono: None,
            terminal: Some("Hack".into()),
        }
    );

    for (lua, expected) in [
        (
            r#"heffatron.fonts = "Fira Code""#,
            "init.lua:1: heffatron.fonts must be a table",
        ),
        (
            r#"heffatron.fonts = { code = "Fira Code" }"#,
            "init.lua:1: unknown heffatron.fonts field \"code\": use ui, mono or terminal",
        ),
        (
            "\nheffatron.fonts.sans = 'Inter'",
            "init.lua:2: unknown heffatron.fonts field \"sans\"",
        ),
        (
            "heffatron.fonts.ui = 12",
            "heffatron.fonts.ui must be one font's name",
        ),
        (
            "heffatron.fonts.ui = '  '",
            "heffatron.fonts.ui must be one font's name",
        ),
        // A list or anything that could end the CSS value is refused, not half-applied.
        (
            "heffatron.fonts.mono = 'Fira Code, Menlo'",
            "heffatron.fonts.mono must be one font's name",
        ),
        (
            r#"heffatron.fonts.terminal = 'Menlo"; color: red'"#,
            "heffatron.fonts.terminal must be one font's name",
        ),
    ] {
        let error = run(lua).unwrap_err();
        assert!(error.contains(expected), "{lua}: {error}");
    }
}

#[test]
fn a_phones_config_folder_mirrors_the_daemons_and_nothing_outside_it() {
    use ht2_client::protocol::{ConfigFile, ConfigFiles};
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("config");
    let file = |path: &str, text: &str| ConfigFile {
        path: path.into(),
        text: text.into(),
    };
    config::mirror(
        &dir,
        &ConfigFiles {
            commit: None,
            files: vec![
                file("init.lua", "require(\"themes.mine\")"),
                file("themes/mine.lua", "heffatron.scheme = \"light\""),
                file("themes/old.lua", ""),
            ],
        },
    )
    .unwrap();
    assert_eq!(config::load(&dir).unwrap().scheme, "light");

    // The daemon dropped a theme and renamed another; a path out of the folder is ignored.
    config::mirror(
        &dir,
        &ConfigFiles {
            commit: None,
            files: vec![
                file("init.lua", "require(\"themes.new\")"),
                file("themes/new.lua", "heffatron.scheme = \"dark\""),
                file("../escaped.lua", "x"),
            ],
        },
    )
    .unwrap();
    assert!(!dir.join("themes/old.lua").exists());
    assert!(!dir.join("themes/mine.lua").exists());
    assert!(!root.path().join("escaped.lua").exists());
    assert_eq!(config::load(&dir).unwrap().scheme, "dark");
}

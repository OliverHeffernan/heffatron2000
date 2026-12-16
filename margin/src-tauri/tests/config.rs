use margin_core::config::{self, ACTIONS, COLORS, KEYMAP, TERMINAL};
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
        // canvas is optional: themes leave it unset so it is derived from bg.
        for name in COLORS.iter().filter(|name| **name != "canvas") {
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
    let old_dark = include_str!("../config-templates/themes/previous/dark.lua");
    let edited_light =
        include_str!("../config-templates/themes/previous/light.lua").replace("#faf9f5", "#123456");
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
fn starter_keymaps_bind_every_action_with_the_platform_modifier_and_spare_existing_configs() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("heffatron2000");
    let config = config::read(&dir).config.unwrap();
    assert_eq!(fs::read_to_string(dir.join("keymap.lua")).unwrap(), KEYMAP);
    // Every action but rename_tab, which has no default binding.
    assert_eq!(config.keymap.len(), ACTIONS.len() - 1);
    let close = if cfg!(target_os = "macos") {
        "cmd+w"
    } else {
        "ctrl+w"
    };
    assert_eq!(config.keymap["close_tab"], close);

    for (file, modifier) in [("mac", "cmd"), ("windows", "ctrl")] {
        let body = fs::read_to_string(format!("config-templates/keymaps/{file}.lua")).unwrap();
        fs::write(dir.join("keymap.lua"), body).unwrap();
        let keymap = config::load(&dir).unwrap().keymap;
        for action in ACTIONS.iter().filter(|action| **action != "rename_tab") {
            assert!(keymap.contains_key(*action), "{file} {action}");
        }
        for action in [
            "command_palette",
            "heff",
            "new_workspace",
            "new_tab",
            "close_tab",
            "copy_message",
            "open_split_right",
        ] {
            assert!(
                keymap[action].starts_with(&format!("{modifier}+")),
                "{file} {action}"
            );
        }
        // Vim-style keys stay on Ctrl everywhere.
        assert_eq!(keymap["split_down"], "ctrl+j");
        assert_eq!(keymap["list_down"], "ctrl+j");
    }

    // A config made before keymap.lua existed keeps its own init.lua and gets no keymap.
    let old = root.path().join("old");
    fs::create_dir_all(&old).unwrap();
    fs::write(
        old.join("init.lua"),
        "heffatron.keymap.set(\"heff\", \"ctrl+j\")",
    )
    .unwrap();
    let config = config::read(&old).config.unwrap();
    assert!(!old.join("keymap.lua").exists());
    assert_eq!(config.keymap.len(), 1);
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
        heffatron.keymap.set("terminal_back", "Ctrl+G")
        heffatron.keymap.set("chat_top", "Shift+K  g")
        heffatron.keymap.set("chat_search", "?")
        heffatron.keymap.set("rename_tab", "cmd+r")
        heffatron.keymap.set("next_workspace", "n")
        heffatron.keymap.set("previous_thread", "p")
        for _, action in ipairs({"pane_left", "pane_right"}) do heffatron.keymap.set(action, "alt+" .. action:sub(-1)) end
        assert(heffatron.config_dir ~= nil and io == nil and os == nil and load == nil)
        "##,
    )
    .unwrap();
    let config = config::load(dir).unwrap();
    assert_eq!(config.scheme, "light");
    assert_eq!(config.colors["bg"], "#0a1b2c");
    assert_eq!(config.colors["input-focus"], "#0a1b2c");
    assert_eq!(config.terminal["brightBlue"], "#123456");
    assert_eq!(config.keymap["terminal_back"], "ctrl+g");
    assert_eq!(config.keymap["pane_right"], "alt+t");
    assert_eq!(config.keymap["chat_top"], "shift+k  g");
    assert_eq!(config.keymap["chat_search"], "?");
    assert_eq!(config.keymap["rename_tab"], "cmd+r");
    // The names from before workspaces replaced threads still work.
    assert_eq!(config.keymap["next_workspace"], "n");
    assert_eq!(config.keymap["previous_workspace"], "p");
    assert!(!config.keymap.contains_key("previous_thread"));
    // Removing a line removes the setting on the next run.
    fs::write(dir.join("init.lua"), "heffatron.colors.fg = \"#ffffff\"").unwrap();
    let config = config::load(dir).unwrap();
    assert_eq!(config.scheme, "dark");
    assert_eq!(config.colors.keys().collect::<Vec<_>>(), ["fg"]);
    assert!(config.keymap.is_empty());
}

#[test]
fn canvas_colour_is_accepted_and_optional() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    fs::write(
        dir.join("init.lua"),
        "heffatron.colors.canvas = \"#0B0C0D\"",
    )
    .unwrap();
    let loaded = config::read(dir);
    assert!(loaded.error.is_none(), "{:?}", loaded.error);
    assert_eq!(loaded.config.unwrap().colors["canvas"], "#0b0c0d");
    fs::write(dir.join("init.lua"), "heffatron.colors.bg = \"#000000\"").unwrap();
    assert!(!config::load(dir).unwrap().colors.contains_key("canvas"));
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
            "heffatron.keymap.set('fly', 'f')",
            "init.lua:1: unknown keymap action \"fly\"",
        ),
        (
            "heffatron.keymap.set('back', 'hyper+q')",
            "invalid key \"hyper+q\" for back",
        ),
        (
            "heffatron.keymap.set('chat_top', 'g hyper+g')",
            "invalid key \"g hyper+g\" for chat_top",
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

    fs::write(
        dir.join("init.lua"),
        "heffatron.agent = 'claude'\nheffatron.sidebar = 'right'\nheffatron.font_scale = 1.25",
    )
    .unwrap();
    let loaded = config::load(&dir).unwrap();
    assert_eq!(loaded.font_scale, 1.25);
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
    ] {
        fs::write(dir.join("init.lua"), source).unwrap();
        let error = config::load(&dir).unwrap_err();
        assert!(error.contains(expected), "{source}: {error}");
    }
}

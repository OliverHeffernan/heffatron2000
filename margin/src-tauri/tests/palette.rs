use margin_core::{
    app_actions::{self, AppAction, Edge, Open},
    config::{self, Session, Setting, UserCommand},
    paths, terminal,
};
use serde_json::{json, Value};
use std::{fs, path::Path};

fn session(dir: &Path, init: &str) -> Session {
    fs::write(dir.join("init.lua"), init).unwrap();
    config::load_session(dir)
        .map(|(_, session)| session)
        .unwrap()
}

fn load_error(dir: &Path, init: &str) -> String {
    fs::write(dir.join("init.lua"), init).unwrap();
    config::load_session(dir).err().expect(init)
}

fn titles(commands: &[UserCommand]) -> Vec<&str> {
    commands
        .iter()
        .map(|command| command.title.as_str())
        .collect()
}

#[test]
fn nested_lua_commands_list_lazily_and_run_into_checked_app_actions() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let session = session(
        dir,
        r#"
        heffatron.keymap.set("", "<D-k>", "command_palette")
        heffatron.palette.add({ title = "Projects", children = { { title = "heffatron", run = function() heffatron.app.split({ edge = "right", open = { terminal = { cwd = "~/code" } } }) end } } })
        heffatron.palette.add({
          title = "Tabs here",
          description = "one per pane",
          children = function()
            local list = {}
            for _, space in ipairs(heffatron.app.state().workspaces) do
              for _, pane in ipairs(space.panes) do
                list[#list + 1] = { title = pane.id, run = function()
                  heffatron.app.focus({ pane = pane.id })
                  heffatron.app.open_tab({ pane = pane.id, open = { browser = "https://example.com" }, focus = true, as = "page" })
                  heffatron.app.type({ tab = "@page", text = "hi" })
                end }
              end
            end
            return list
          end,
        })
        "#,
    );
    let (config, _) = config::load_session(dir).unwrap();
    assert!(config
        .keymap
        .iter()
        .any(|b| b.keys == ["<D-k>"] && b.action.as_deref() == Some("command_palette")));

    let top = session.commands(None, None).unwrap();
    assert_eq!(titles(&top), ["Projects", "Tabs here"]);
    assert!(top.iter().all(|command| command.has_children));
    assert_eq!(top[1].description.as_deref(), Some("one per pane"));

    let projects = session.commands(Some(top[0].id), None).unwrap();
    assert_eq!(titles(&projects), ["heffatron"]);
    assert!(!projects[0].has_children);
    let actions = session.run(projects[0].id, None).unwrap().actions;
    assert_eq!(
        actions,
        [AppAction::Split {
            pane: None,
            tab: None,
            edge: Edge::Right,
            open: Some(Open::Terminal {
                cwd: Some("~/code".into())
            }),
            focus: false,
            label: None,
        }]
    );
    // Running again starts with no changes recorded.
    assert_eq!(session.run(projects[0].id, None).unwrap().actions.len(), 1);

    // A children function runs when its level opens, seeing the window's layout.
    let layout = json!({"workspaces": [{"id": "w1", "panes": [{"id": "p1"}, {"id": "p2"}]}]});
    let panes = session.commands(Some(top[1].id), Some(layout)).unwrap();
    assert_eq!(titles(&panes), ["p1", "p2"]);
    let actions = session.run(panes[1].id, None).unwrap().actions;
    let names: Vec<&str> = actions.iter().map(AppAction::name).collect();
    assert_eq!(names, ["focus", "open_tab", "type"]);

    // Listing the top level again forgets earlier IDs.
    session.commands(None, None).unwrap();
    assert!(session.run(panes[1].id, None).unwrap_err().contains("gone"));
}

#[test]
fn palette_actions_are_checked_relative_to_the_workspace_and_home() {
    let root = tempfile::tempdir().unwrap();
    let workspace = root.path().join("project");
    fs::create_dir_all(workspace.join("src")).unwrap();
    let action = |cwd: &str| AppAction::OpenTab {
        workspace: None,
        pane: None,
        open: Open::Terminal {
            cwd: Some(cwd.into()),
        },
        focus: false,
        label: None,
    };
    let (accepted, rejected) = app_actions::check_in(
        vec![action("src"), action("~"), action("missing")],
        &workspace,
        &[],
    );
    let cwd = |index: usize| match &accepted[index].action {
        AppAction::OpenTab {
            open: Open::Terminal { cwd },
            ..
        } => cwd.clone().unwrap(),
        other => panic!("{other:?}"),
    };
    // The plain form, without the `\\?\` prefix fs::canonicalize adds on Windows.
    let canonical = |path: &Path| {
        terminal::plain_path(&fs::canonicalize(path).unwrap())
            .to_string_lossy()
            .into_owned()
    };
    assert_eq!(cwd(0), canonical(&workspace.join("src")));
    assert_eq!(cwd(1), canonical(&paths::home().unwrap()));
    assert_eq!(rejected.len(), 1);
    assert_eq!(rejected[0].0, 2);
    assert!(rejected[0].1.contains("is not a folder"), "{rejected:?}");
}

#[test]
fn bad_palette_specs_are_config_errors_with_file_and_line() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    for (source, expected) in [
        ("heffatron.palette.add('x')", "init.lua:1: heffatron.palette.add: a palette command must be a table"),
        ("heffatron.palette.add({ run = function() end })", "init.lua:1: heffatron.palette.add: a palette command needs a title"),
        ("\nheffatron.palette.add({ title = 'A' })", "init.lua:2: heffatron.palette.add: palette command \"A\" needs run or children"),
        (
            "heffatron.palette.add({ title = 'A', run = function() end, children = {} })",
            "has both run and children",
        ),
        ("heffatron.palette.add({ title = 'A', run = 'go' })", "run must be a function"),
        ("heffatron.palette.add({ title = 'A', runn = print })", "unknown palette command field \"runn\""),
        ("heffatron.palette.add({ title = 'A', description = 3, run = function() end })", "description must be a string"),
        ("heffatron.palette.add({ title = 'A', children = 'B' })", "children must be a list of commands or a function"),
        (
            "heffatron.palette.add({ title = 'A', children = { { title = 'B' } } })",
            "palette command \"B\" needs run or children",
        ),
        ("heffatron.palette.add({ title = 'A', children = { x = { title = 'B', run = function() end } } })", "children must be a list"),
        ("heffatron.palette = {}", "heffatron.palette cannot be set"),
        ("heffatron.app.split = nil", "heffatron.app cannot be changed"),
        // Changes to the window only happen when the user runs a command.
        ("heffatron.app.split({ edge = 'right' })", "init.lua:1: heffatron.app.split: only works while a palette command runs"),
    ] {
        let error = load_error(dir, source);
        assert!(error.contains(expected), "{source}: {error}");
    }
}

#[test]
fn errors_while_running_or_listing_commands_name_their_file_and_line() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    fs::create_dir_all(dir.join("commands")).unwrap();
    fs::write(
        dir.join("commands/mine.lua"),
        "heffatron.palette.add({ title = 'Fail', run = function()\n  error('no luck')\nend })",
    )
    .unwrap();
    let session = session(
        dir,
        r#"require("commands.mine")
heffatron.palette.add({ title = "Bad split", run = function() heffatron.app.split({ edge = "middle" }) end })
heffatron.palette.add({ title = "Bad field", run = function() heffatron.app.focus({ pane = "p", colour = 1 }) end })
heffatron.palette.add({ title = "Half done", run = function()
  heffatron.app.focus({ pane = "p" })
  error("stopped")
end })
heffatron.palette.add({ title = "Forever", run = function() while true do end end })
heffatron.palette.add({ title = "Broken list", children = function() return { { title = 5 } } end })
heffatron.palette.add({ title = "Throwing list", children = function() error("cannot list") end })
heffatron.palette.add({ title = "Fine", run = function() heffatron.app.close_tab({ tab = "t" }) end })
"#,
    );
    let top = session.commands(None, None).unwrap();
    let run = |title: &str| {
        let command = top.iter().find(|command| command.title == title).unwrap();
        session.run(command.id, None)
    };
    let list = |title: &str| {
        let command = top.iter().find(|command| command.title == title).unwrap();
        session.commands(Some(command.id), None)
    };
    assert_eq!(run("Fail").unwrap_err(), "commands/mine.lua:2: no luck");
    let error = run("Bad split").unwrap_err();
    assert!(
        error.starts_with("init.lua:2: heffatron.app.split: unknown variant \"middle\""),
        "{error}"
    );
    assert!(run("Bad field")
        .unwrap_err()
        .contains("init.lua:3: heffatron.app.focus: unknown field \"colour\""));
    // A command that fails asks for no changes, not the ones before its error.
    assert_eq!(run("Half done").unwrap_err(), "init.lua:6: stopped");
    assert!(run("Forever").unwrap_err().contains("took too long"));
    // Each command gets a fresh budget.
    assert_eq!(run("Fine").unwrap().actions.len(), 1);
    assert!(list("Broken list")
        .unwrap_err()
        .contains("a palette command needs a title"));
    assert!(list("Throwing list")
        .unwrap_err()
        .starts_with("init.lua:10: cannot list"));
    assert!(run("Broken list").unwrap_err().contains("nothing to run"));
}

#[test]
fn a_reload_replaces_the_commands_and_a_failed_one_keeps_none() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let first = session(
        dir,
        "heffatron.palette.add({ title = 'One', run = function() end })",
    );
    assert_eq!(titles(&first.commands(None, None).unwrap()), ["One"]);
    let second = session(
        dir,
        "heffatron.palette.add({ title = 'Two', run = function() end })",
    );
    assert_eq!(titles(&second.commands(None, None).unwrap()), ["Two"]);
    fs::write(dir.join("init.lua"), "heffatron.palette.add({})").unwrap();
    let (loaded, session) = config::read_session(dir);
    assert!(session.is_none());
    assert!(loaded.error.unwrap().contains("needs a title"));
}

#[test]
fn completion_lists_matching_folders_hides_dotfiles_and_expands_home() {
    let root = tempfile::tempdir().unwrap();
    let base = root.path().join("base");
    let home = root.path().join("home");
    for folder in ["Code", "cobalt", "decoy", ".config", "Music"] {
        fs::create_dir_all(base.join(folder)).unwrap();
    }
    fs::create_dir_all(home.join("projects/app")).unwrap();
    fs::write(base.join("code.txt"), "").unwrap();
    let names = |completion: &paths::Completion| -> Vec<String> {
        completion
            .entries
            .iter()
            .map(|entry| entry.name.clone())
            .collect()
    };

    let all = paths::complete_with("", &base, Some(&home), false);
    assert_eq!(names(&all), ["cobalt", "Code", "decoy", "Music"]);
    assert_eq!(all.prefix, "");
    let canonical = |path: &Path| {
        terminal::plain_path(&fs::canonicalize(path).unwrap())
            .to_string_lossy()
            .into_owned()
    };
    assert_eq!(all.target.unwrap().path, canonical(&base));

    // Names starting with the segment first, then names containing it, ignoring case.
    let co = paths::complete_with("co", &base, Some(&home), false);
    assert_eq!(names(&co), ["cobalt", "Code", "decoy"]);
    assert!(co.target.is_none());
    assert_eq!(
        names(&paths::complete_with(".c", &base, Some(&home), false)),
        [".config"]
    );
    // Files only when asked for.
    let files = paths::complete_with("code", &base, Some(&home), true);
    assert_eq!(names(&files), ["Code", "code.txt"]);
    assert!(!files.entries[1].dir);
    let file = paths::complete_with("code.txt", &base, Some(&home), true)
        .target
        .unwrap();
    assert!(!file.dir);
    assert!(paths::complete_with("code.txt", &base, Some(&home), false)
        .target
        .is_none());

    let tilde = paths::complete_with("~", &base, Some(&home), false);
    assert_eq!(tilde.prefix, "~/");
    assert_eq!(names(&tilde), ["projects"]);
    let nested = paths::complete_with("~/projects/a", &base, Some(&home), false);
    assert_eq!(nested.prefix, "~/projects/");
    assert_eq!(names(&nested), ["app"]);
    let target = paths::complete_with("~/projects/app", &base, Some(&home), false)
        .target
        .unwrap();
    assert_eq!(target.path, canonical(&home.join("projects/app")));

    let absolute = format!("{}/Mu", base.display());
    assert_eq!(
        names(&paths::complete_with(&absolute, &home, Some(&home), false)),
        ["Music"]
    );
    let relative = paths::complete_with("Code/../Mu", &base, Some(&home), false);
    assert_eq!(names(&relative), ["Music"]);
    let missing = paths::complete_with("nowhere/x", &base, Some(&home), false);
    assert!(missing.entries.is_empty() && missing.error.is_some());
}

#[test]
fn switching_theme_and_settings_edits_only_their_lines_in_init_lua() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    config::ensure(dir, "").unwrap();
    fs::write(dir.join("themes/ocean.lua"), "heffatron.scheme = 'dark'").unwrap();
    fs::write(dir.join("themes/not a theme.txt"), "").unwrap();
    let themes = config::themes(dir);
    assert_eq!(themes.names, ["dark", "icecold", "light", "ocean"]);
    assert_eq!(themes.active.as_deref(), Some("dark"));

    let before = fs::read_to_string(dir.join("init.lua")).unwrap();
    config::set_theme(dir, "ocean").unwrap();
    let after = fs::read_to_string(dir.join("init.lua")).unwrap();
    assert_eq!(
        after,
        before.replace(
            "\nrequire(\"themes.dark\")\n",
            "\nrequire(\"themes.ocean\")\n"
        )
    );
    assert_eq!(config::themes(dir).active.as_deref(), Some("ocean"));
    assert!(config::set_theme(dir, "../init").is_err());

    // The commented-out example in the starter config becomes the setting.
    config::set(dir, &Setting::Sidebar("right".into())).unwrap();
    let text = fs::read_to_string(dir.join("init.lua")).unwrap();
    assert!(text.contains("\nheffatron.sidebar = \"right\"\n"));
    assert!(!text.contains("-- heffatron.sidebar = \"right\""));
    assert_eq!(text.lines().count(), before.lines().count());
    // Setting it again replaces that line.
    config::set(dir, &Setting::Sidebar("left".into())).unwrap();
    assert_eq!(config::load(dir).unwrap().sidebar, "left");
    assert_eq!(
        fs::read_to_string(dir.join("init.lua"))
            .unwrap()
            .lines()
            .count(),
        before.lines().count()
    );

    config::set(dir, &Setting::FontScale(Some(1.3000001))).unwrap();
    assert!(fs::read_to_string(dir.join("init.lua"))
        .unwrap()
        .contains("heffatron.font_scale = 1.3\n"));
    assert_eq!(config::load(dir).unwrap().font_scale, 1.3);
    config::set(dir, &Setting::FontScale(None)).unwrap();
    assert!(!fs::read_to_string(dir.join("init.lua"))
        .unwrap()
        .contains("\nheffatron.font_scale = "));
    assert_eq!(config::load(dir).unwrap().font_scale, 1.1);

    // A setting written before the theme would be overridden by it, so it moves after.
    fs::write(
        dir.join("init.lua"),
        "-- mine\r\n  heffatron.scheme = 'dark' -- keep\r\nrequire 'themes.ocean'\r\nheffatron.colors.bg = '#000000'\r\n",
    )
    .unwrap();
    config::set(dir, &Setting::Scheme("light".into())).unwrap();
    assert_eq!(
        fs::read_to_string(dir.join("init.lua")).unwrap(),
        "-- mine\r\nrequire 'themes.ocean'\r\nheffatron.colors.bg = '#000000'\r\nheffatron.scheme = \"light\"\r\n"
    );
    assert_eq!(config::load(dir).unwrap().scheme, "light");
    config::set(dir, &Setting::Scheme("dark".into())).unwrap();
    assert!(fs::read_to_string(dir.join("init.lua"))
        .unwrap()
        .ends_with("heffatron.scheme = \"dark\"\r\n"));
    // An indented line after the theme keeps its indent and comment.
    fs::write(
        dir.join("init.lua"),
        "require('themes.dark')\n  heffatron.sidebar = 'left' -- mine\n",
    )
    .unwrap();
    config::set(dir, &Setting::Sidebar("right".into())).unwrap();
    assert_eq!(
        fs::read_to_string(dir.join("init.lua")).unwrap(),
        "require('themes.dark')\n  heffatron.sidebar = \"right\" -- mine\n"
    );
    // Without a theme line, one goes before the first line of code.
    fs::write(
        dir.join("init.lua"),
        "-- top\nheffatron.colors.bg = '#000000'\n",
    )
    .unwrap();
    config::set_theme(dir, "light").unwrap();
    assert_eq!(
        fs::read_to_string(dir.join("init.lua")).unwrap(),
        "-- top\nrequire(\"themes.light\")\nheffatron.colors.bg = '#000000'\n"
    );

    for (key, value) in [
        ("scheme", json!("blue")),
        ("sidebar", json!(1)),
        ("font_scale", json!(3)),
        ("agent", json!("codex")),
    ] {
        assert!(Setting::parse(key, Some(&value)).is_err(), "{key}");
    }
    assert_eq!(
        Setting::parse("font_scale", Some(&Value::Null)).unwrap(),
        Setting::FontScale(None)
    );
}

#[test]
fn switching_theme_keeps_crlf_line_endings_in_init_lua() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    config::ensure(dir, "").unwrap();
    fs::write(dir.join("themes/ocean.lua"), "heffatron.scheme = 'dark'").unwrap();
    let crlf = "-- mine\r\nrequire(\"themes.dark\") -- theme\r\n-- heffatron.sidebar = \"right\"\r\nheffatron.font_scale = 1.2\r\n";
    fs::write(dir.join("init.lua"), crlf).unwrap();
    assert_eq!(config::themes(dir).active.as_deref(), Some("dark"));

    config::set_theme(dir, "ocean").unwrap();
    assert_eq!(
        fs::read_to_string(dir.join("init.lua")).unwrap(),
        crlf.replace("themes.dark", "themes.ocean")
    );
    assert_eq!(config::themes(dir).active.as_deref(), Some("ocean"));

    config::set(dir, &Setting::Sidebar("right".into())).unwrap();
    config::set(dir, &Setting::FontScale(Some(1.5))).unwrap();
    assert_eq!(
        fs::read_to_string(dir.join("init.lua")).unwrap(),
        "-- mine\r\nrequire(\"themes.ocean\") -- theme\r\nheffatron.sidebar = \"right\"\r\nheffatron.font_scale = 1.5\r\n"
    );
    let loaded = config::load(dir).unwrap();
    assert_eq!(loaded.sidebar, "right");
    assert_eq!(loaded.font_scale, 1.5);
}

#[test]
fn key_binding_functions_and_palette_commands_run_in_order() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    fs::write(
        dir.join("init.lua"),
        r#"
        heffatron.keymap.set("", "<C-s>f", function()
          heffatron.app.command("tab.file")
          heffatron.app.split({ edge = "right" })
          heffatron.app.split({ edge = "bottom" })
          heffatron.app.command("pane.equalize")
        end, { desc = "Open a file, then split twice" })
        heffatron.palette.add({ title = "Picker", run = function() heffatron.app.command("tab.file") end })
        "#,
    )
    .unwrap();
    let (config, session) = config::load_session(dir).unwrap();
    let bindings: Vec<_> = config
        .keymap
        .iter()
        .filter(|b| b.keys == ["<C-s>", "f"])
        .collect();
    // Every mode gets the binding, and all of them run the same function.
    assert_eq!(bindings.len(), config::MODES.len());
    let function = bindings[0].function.unwrap();
    assert!(bindings
        .iter()
        .all(|b| b.function == Some(function) && b.action.is_none()));
    assert_eq!(
        bindings[0].desc.as_deref(),
        Some("Open a file, then split twice")
    );

    let run = session.run_binding(function, None).unwrap();
    let names: Vec<&str> = run.actions.iter().map(AppAction::name).collect();
    assert_eq!(names, ["split", "split"]);
    let steps: Vec<(usize, &str)> = run
        .commands
        .iter()
        .map(|step| (step.after, step.id.as_str()))
        .collect();
    assert_eq!(steps, [(0, "tab.file"), (2, "pane.equalize")]);
    assert!(session
        .run_binding(function + 1, None)
        .unwrap_err()
        .contains("gone"));

    let top = session.commands(None, None).unwrap();
    let picker = session.run(top[0].id, None).unwrap();
    assert!(picker.actions.is_empty());
    assert_eq!(picker.commands[0].id, "tab.file");

    for (source, expected) in [
        (
            "heffatron.keymap.set('', 'x', function() heffatron.app.command(3) end)",
            "takes a palette command ID",
        ),
        (
            "heffatron.keymap.set('', 'x', function() heffatron.app.command('tab file') end)",
            "is not a palette command ID",
        ),
    ] {
        fs::write(dir.join("init.lua"), source).unwrap();
        let (config, session) = config::load_session(dir).unwrap();
        let function = config.keymap.iter().find_map(|b| b.function).unwrap();
        let error = session.run_binding(function, None).unwrap_err();
        assert!(error.contains(expected), "{source}: {error}");
    }
}

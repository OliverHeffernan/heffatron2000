#![cfg(unix)]
use margin_core::terminal::Terminals;
use std::{
    fs,
    time::{Duration, Instant},
};

/// Polls until `check` holds, for up to ten seconds.
fn eventually(mut check: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if check() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

#[test]
fn shell_state_follows_cd_and_reports_running_commands() {
    // A plain shell with an empty home, so the user's profile cannot change the result.
    let home = tempfile::tempdir().unwrap();
    std::env::set_var("HOME", home.path());
    std::env::set_var("SHELL", "/bin/sh");
    let root = tempfile::tempdir().unwrap();
    let nested = root.path().join("nested");
    fs::create_dir(&nested).unwrap();
    let root_path = fs::canonicalize(root.path()).unwrap();
    let nested = fs::canonicalize(&nested).unwrap();
    let terminals = Terminals::new(|_| {});
    let id = terminals.open(&root_path, 80, 24, None, None).unwrap();

    let cwd = |terminals: &Terminals| {
        terminals
            .state(&id)
            .ok()
            .and_then(|state| state.cwd)
            .map(|cwd| fs::canonicalize(cwd).unwrap())
    };
    assert!(eventually(|| cwd(&terminals).as_ref() == Some(&root_path)));
    assert!(!terminals.state(&id).unwrap().busy);
    // An idle terminal is named after its shell.
    let program = |terminals: &Terminals| terminals.state(&id).unwrap().program;
    // /bin/sh is bash or dash on some systems.
    assert!(eventually(|| matches!(
        program(&terminals).as_deref(),
        Some("sh" | "bash" | "dash")
    )));

    // `cd` is a builtin: the folder changes and the shell never looks busy.
    terminals.write(&id, "cd nested\r").unwrap();
    assert!(eventually(|| cwd(&terminals).as_ref() == Some(&nested)));
    assert!(!terminals.state(&id).unwrap().busy);

    // A command in the foreground makes it busy until it ends.
    terminals.write(&id, "sleep 2\r").unwrap();
    assert!(eventually(|| terminals.state(&id).unwrap().busy));
    // A running command names the terminal instead.
    assert!(eventually(
        || program(&terminals).as_deref() == Some("sleep")
    ));
    assert!(eventually(|| !terminals.state(&id).unwrap().busy));

    // An interpreter running an installed command is named after the command, as npm
    // (a node script) is; a script with an extension leaves the interpreter's name.
    let bin = root.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let python = ["python3", "/usr/bin/python3"]
        .into_iter()
        .find(|name| std::process::Command::new(name).arg("-V").output().is_ok());
    if let Some(python) = python {
        let script = "import time\ntime.sleep(3)\n";
        fs::write(bin.join("mytool"), script).unwrap();
        fs::write(bin.join("mytool.py"), script).unwrap();
        terminals
            .write(&id, &format!("{python} ../bin/mytool\r"))
            .unwrap();
        assert!(eventually(
            || program(&terminals).as_deref() == Some("mytool")
        ));
        assert!(eventually(|| !terminals.state(&id).unwrap().busy));
        terminals
            .write(&id, &format!("{python} ../bin/mytool.py\r"))
            .unwrap();
        assert!(eventually(
            || program(&terminals).is_some_and(|name| name.to_lowercase().starts_with("python"))
        ));
    }

    terminals.close(&id).unwrap();
    assert!(terminals.state(&id).is_err());
}

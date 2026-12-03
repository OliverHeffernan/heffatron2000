#![cfg(unix)]
//! Its own test binary because it changes HOME and SHELL for the whole process.
use margin_core::terminal::Terminals;
use std::{sync::mpsc, time::Duration};

#[test]
fn shell_terminals_run_the_login_profile_so_path_matches_a_normal_terminal() {
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    // bash reads ~/.bash_profile only for login shells, as zsh does ~/.zprofile.
    std::fs::write(
        home.path().join(".bash_profile"),
        "export PATH=\"/login-profile-bin:$PATH\"\n",
    )
    .unwrap();
    std::env::set_var("HOME", home.path());
    std::env::set_var("SHELL", "/bin/bash");
    let (tx, rx) = mpsc::channel();
    let terminals = Terminals::new(move |event| {
        let _ = tx.send(event);
    });
    let id = terminals.open(root.path(), 80, 24, None, None).unwrap();
    terminals
        .write(&id, "printf 'P\\101TH=%s\\n' \"$PATH\"; exit\r")
        .unwrap();
    let mut output = String::new();
    loop {
        let event = rx
            .recv_timeout(Duration::from_secs(10))
            .unwrap_or_else(|e| panic!("terminal event timed out: {e}; output: {output:?}"));
        output.push_str(&String::from_utf8_lossy(&event.data));
        if event.exited {
            break;
        }
    }
    assert!(output.contains("PATH=/login-profile-bin:"), "{output}");
    terminals.shutdown();
}

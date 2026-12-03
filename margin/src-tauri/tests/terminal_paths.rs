use margin_core::terminal::plain_path;
use std::path::Path;

#[test]
fn verbatim_windows_paths_become_ordinary_paths_for_shells() {
    for (verbatim, plain) in [
        (
            r"\\?\C:\Users\oli\worktrees\a1",
            r"C:\Users\oli\worktrees\a1",
        ),
        (r"\\?\UNC\server\share\repo", r"\\server\share\repo"),
        // Without a drive letter there is no ordinary form, so the path is kept.
        (r"\\?\Volume{1b3}\repo", r"\\?\Volume{1b3}\repo"),
        ("/Users/oli/worktrees/a1", "/Users/oli/worktrees/a1"),
    ] {
        assert_eq!(plain_path(Path::new(verbatim)), Path::new(plain));
    }
}

/// cmd.exe falls back to C:\Windows when started in a verbatim `\\?\` folder, which is
/// what `fs::canonicalize` returns for thread worktrees.
#[cfg(windows)]
#[test]
fn shell_starts_in_a_canonicalized_worktree() {
    use margin_core::terminal::Terminals;
    use std::{sync::mpsc, time::Duration};

    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    assert!(root.to_str().unwrap().starts_with(r"\\?\"));
    let (tx, rx) = mpsc::channel();
    let terminals = Terminals::new(move |event| {
        let _ = tx.send(event);
    });
    // A wide terminal keeps the long folder name on one line of output.
    let id = terminals.open(&root, 400, 24, None, None).unwrap();
    // ConPTY asks for the cursor position (ESC[6n) and waits for the answer before it shows
    // output; xterm.js answers in the app, so the test answers in its place, then types.
    let mut output = Vec::new();
    let mut typed = false;
    loop {
        let event = rx
            .recv_timeout(Duration::from_secs(20))
            .unwrap_or_else(|_| {
                panic!("timed out: {:?}", String::from_utf8_lossy(&output));
            });
        output.extend_from_slice(&event.data);
        if event.exited {
            break;
        }
        if !typed && String::from_utf8_lossy(&output).contains("\u{1b}[6n") {
            typed = true;
            terminals.write(&id, "\u{1b}[1;1R").unwrap();
            terminals.write(&id, "echo DIR=%CD%\r\nexit 3\r\n").unwrap();
        }
    }
    let output = String::from_utf8_lossy(&output);
    let expected = format!("DIR={}", plain_path(&root).display());
    assert!(output.contains(&expected), "{expected} not in {output}");
    terminals.shutdown();
}

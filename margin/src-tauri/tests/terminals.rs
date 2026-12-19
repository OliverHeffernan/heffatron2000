#![cfg(unix)]
use margin_core::{model::TerminalEvent, terminal::Terminals};
use std::{
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

fn until(
    rx: &Receiver<TerminalEvent>,
    id: &str,
    mut predicate: impl FnMut(&str, &TerminalEvent) -> bool,
) -> (Vec<u8>, TerminalEvent) {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut bytes = vec![];
    loop {
        let event = rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|error| {
                panic!(
                    "terminal event timed out: {error}; output: {:?}",
                    String::from_utf8_lossy(&bytes)
                )
            });
        assert_eq!(event.session_id, id);
        bytes.extend_from_slice(&event.data);
        if predicate(&String::from_utf8_lossy(&bytes), &event) {
            return (bytes, event);
        }
    }
}

#[test]
fn real_interactive_pty_streams_utf8_cwd_resize_input_and_exit() {
    let root = tempfile::tempdir().unwrap();
    let (tx, rx) = mpsc::channel();
    let terminals = Terminals::new(move |event| {
        let _ = tx.send(event);
    });
    assert!(terminals.open(root.path(), 0, 24, None, None).is_err());
    let id = terminals.open(root.path(), 80, 24, None, None).unwrap();
    terminals.resize(&id, 111, 37).unwrap();
    assert!(terminals.resize(&id, 0, 10).is_err());
    // Octal output avoids confusing command echo with proof of UTF-8 delivery.
    terminals.write(&id, "test -t 0 && test -t 1 && printf '\\120\\124\\131-\\303\\251\\342\\234\\223\\363\\260\\200\\201\\356\\202\\260\\360\\237\\232\\200\\n'; printf '\\103\\117\\114\\117\\122:%s/%s\\n' \"$TERM\" \"$COLORTERM\"; printf '\\111\\104:%s\\n' \"$HT2_TERMINAL\"; printf '\\033[38;2;17;93;201m\\033[48;2;203;67;19mRGB\\033[0m\\n'; pwd; stty size; exit 7\r").unwrap();
    let (bytes, event) = until(&rx, &id, |_, event| event.exited);
    let output = String::from_utf8(bytes).expect("raw bytes reconstruct valid UTF-8");
    // Four-byte Nerd Font icons, Powerline glyphs and emoji arrive as raw bytes too.
    assert!(output.contains("PTY-é✓\u{f0001}\u{e0b0}🚀"), "{output}");
    assert!(
        output.contains("COLOR:xterm-256color/truecolor"),
        "{output}"
    );
    assert!(
        output.contains("\u{1b}[38;2;17;93;201m\u{1b}[48;2;203;67;19mRGB\u{1b}[0m"),
        "{output}"
    );
    // ht2 run in the terminal names it with its session ID.
    assert!(output.contains(&format!("ID:{id}")), "{output}");
    assert!(output.contains(root.path().to_str().unwrap()), "{output}");
    assert!(output.contains("37 111"), "{output}");
    assert_eq!(event.exit_code, Some(7));
    assert!(terminals.write(&id, "echo nope\r").is_err());
    terminals.close(&id).unwrap();
    terminals.close(&id).unwrap();
    terminals.shutdown();
}

#[test]
fn pane_close_and_app_shutdown_kill_and_reap_shells_even_with_foreground_jobs() {
    let root = tempfile::tempdir().unwrap();
    let (tx, rx) = mpsc::channel();
    let terminals = Terminals::new(move |event| {
        let _ = tx.send(event);
    });
    for shutdown in [false, true] {
        let id = terminals.open(root.path(), 80, 24, None, None).unwrap();
        terminals
            .write(&id, "printf '\\n\\120\\111\\104:%s\\n' $$; sh -c 'printf \"\\n\\112\\117\\102:%s\\n\" $$; exec sleep 60'\r")
            .unwrap();
        let (bytes, _) = until(&rx, &id, |text, _| {
            text.lines().any(|line| line.trim().starts_with("JOB:"))
        });
        let text = String::from_utf8_lossy(&bytes);
        let pid: i32 = text
            .lines()
            .find_map(|line| line.trim().strip_prefix("PID:"))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        if shutdown {
            terminals.shutdown();
        } else {
            terminals.close(&id).unwrap();
        }
        let (_, event) = until(&rx, &id, |_, event| event.exited);
        assert!(event.exit_code.is_some());
        assert_eq!(
            unsafe { libc::kill(pid, 0) },
            -1,
            "shell remains alive or unreaped"
        );
        assert!(terminals.write(&id, "x").is_err());
        assert!(terminals.resize(&id, 80, 24).is_err());
    }
    assert!(terminals.open(root.path(), 80, 24, None, None).is_err());
    assert!(terminals.write("unknown", "x").is_err());
}

#[test]
fn control_c_interrupts_a_foreground_job_without_killing_the_terminal() {
    let root = tempfile::tempdir().unwrap();
    let (tx, rx) = mpsc::channel();
    let terminals = Terminals::new(move |event| {
        let _ = tx.send(event);
    });
    let id = terminals.open(root.path(), 80, 24, None, None).unwrap();
    terminals
        .write(
            &id,
            "sh -c 'printf \"\\n\\112\\117\\102\\n\"; exec sleep 60'\r",
        )
        .unwrap();
    until(&rx, &id, |text, _| {
        text.lines().any(|line| line.trim() == "JOB")
    });
    terminals
        .write(
            &id,
            "\u{3}printf '\\n\\123\\124\\117\\120\\120\\105\\104\\n'; exit 0\r",
        )
        .unwrap();
    let (bytes, event) = until(&rx, &id, |_, event| event.exited);
    assert!(String::from_utf8_lossy(&bytes).contains("STOPPED"));
    assert_eq!(event.exit_code, Some(0));
    terminals.close(&id).unwrap();
}

#[test]
fn dropping_terminal_manager_hangs_up_background_jobs() {
    let root = tempfile::tempdir().unwrap();
    let (tx, rx) = mpsc::channel();
    let terminals = Terminals::new(move |event| {
        let _ = tx.send(event);
    });
    let id = terminals.open(root.path(), 80, 24, None, None).unwrap();
    terminals
        .write(&id, "sleep 60 & printf '\\n\\102\\107:%s\\n' $!\r")
        .unwrap();
    let (bytes, _) = until(&rx, &id, |text, _| {
        text.lines().any(|line| line.trim().starts_with("BG:"))
    });
    let text = String::from_utf8_lossy(&bytes);
    let pid: u32 = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("BG:"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    drop(terminals);
    until(&rx, &id, |_, event| event.exited);
    // Grandchildren can briefly be zombies owned by init, but must not remain running. The
    // hangup reaches them as the shell exits, so give them a moment to act on it.
    let mut status = String::new();
    for _ in 0..50 {
        let output = std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .unwrap();
        status = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if status.is_empty() || status.starts_with('Z') {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(
        status.is_empty() || status.starts_with('Z'),
        "background job still running: {status}"
    );
}

#[test]
fn editor_rejects_invalid_lines_and_noncontained_or_nonregular_files() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(root.path().join("file"), "hello\n").unwrap();
    std::os::unix::fs::symlink(outside.path(), root.path().join("escape")).unwrap();
    std::fs::create_dir(root.path().join("dir")).unwrap();
    assert!(std::process::Command::new("mkfifo")
        .arg(root.path().join("fifo"))
        .status()
        .unwrap()
        .success());
    let terminals = Terminals::new(|_| {});
    for path in [
        "",
        "missing",
        "dir",
        "fifo",
        "escape",
        outside.path().to_str().unwrap(),
    ] {
        assert!(
            terminals
                .open(root.path(), 80, 24, Some(path), Some(1))
                .is_err(),
            "{path}"
        );
    }
    assert!(terminals
        .open(root.path(), 80, 24, Some("file"), Some(0))
        .unwrap_err()
        .contains("start at 1"));
    assert!(terminals.open(root.path(), 80, 24, None, Some(3)).is_err());
}

#[test]
fn real_neovim_pty_opens_literal_path_at_line_edits_and_saves() {
    // Deliberately require a real installation: a fake process cannot prove the
    // argv contract, cursor position, terminal interaction, or Neovim saving.
    let root = tempfile::tempdir().unwrap();
    let name = "--literal café ' $(touch INJECTED); [x] | file.txt";
    let file = root.path().join(name);
    std::fs::write(&file, "first\nsecond\nthird target\nfourth\n").unwrap();
    for line in [Some(3), None] {
        let (tx, rx) = mpsc::channel();
        let terminals = Terminals::new(move |event| {
            let _ = tx.send(event);
        });
        let id = terminals
            .open(root.path(), 120, 30, Some(name), line)
            .expect("install nvim to run the real editor PTY test");
        until(&rx, &id, |text, _| text.contains("third target"));
        terminals.resize(&id, 100, 32).unwrap();
        // Ask the running editor, not its screen/echo, what buffer and cursor it
        // actually opened. Never interpolate the unusual filename into Ex.
        terminals.write(&id, ":call writefile([json_encode({'path':expand('%:p'),'line':line('.'),'cwd':getcwd(),'tty':has('ttyin'),'pid':getpid()})], 'report.json')\rccedited through PTY\u{1b}:wq\r").unwrap();
        let (_, event) = until(&rx, &id, |_, event| event.exited);
        assert_eq!(event.exit_code, Some(0));
        let report: serde_json::Value =
            serde_json::from_slice(&std::fs::read(root.path().join("report.json")).unwrap())
                .unwrap();
        assert_eq!(
            report["path"],
            std::fs::canonicalize(&file).unwrap().to_str().unwrap()
        );
        assert_eq!(
            report["cwd"],
            std::fs::canonicalize(root.path())
                .unwrap()
                .to_str()
                .unwrap()
        );
        assert_eq!(report["line"], line.unwrap_or(1));
        assert_eq!(report["tty"], 1);
        assert_eq!(
            unsafe { libc::kill(report["pid"].as_i64().unwrap() as i32, 0) },
            -1,
            "Neovim was not reaped"
        );
        let content = std::fs::read_to_string(&file).unwrap();
        assert_eq!(
            content.lines().nth(line.unwrap_or(1) as usize - 1),
            Some("edited through PTY")
        );
        assert!(!root.path().join("INJECTED").exists());
        terminals.close(&id).unwrap();
        // Restore the original text for the no-line case.
        std::fs::write(&file, "first\nsecond\nthird target\nfourth\n").unwrap();
    }
}

#[test]
fn editor_close_and_shutdown_reap_neovim_without_overwriting_unsaved_file() {
    for shutdown in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("file.txt");
        std::fs::write(&file, "first\nsecond target\n").unwrap();
        let (tx, rx) = mpsc::channel();
        let terminals = Terminals::new(move |event| {
            let _ = tx.send(event);
        });
        let id = terminals
            .open(root.path(), 100, 24, Some("file.txt"), Some(2))
            .unwrap();
        until(&rx, &id, |text, _| text.contains("second target"));
        terminals.write(&id, "ccunsaved edit\u{1b}:call writefile([string(getpid())], 'pid') | echo 'EDITOR' . 'READY'\r").unwrap();
        until(&rx, &id, |text, _| text.contains("EDITORREADY"));
        let pid: i32 = std::fs::read_to_string(root.path().join("pid"))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        if shutdown {
            terminals.shutdown();
        } else {
            terminals.close(&id).unwrap();
        }
        until(&rx, &id, |_, event| event.exited);
        // Neovim's TUI starts a separate server process. After the directly
        // owned TUI exits, that server may still be finishing shutdown before
        // the OS reaps it (observed with Neovim 0.12 on macOS).
        let deadline = Instant::now() + Duration::from_secs(2);
        while unsafe { libc::kill(pid, 0) } == 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            unsafe { libc::kill(pid, 0) },
            -1,
            "Neovim remains alive or unreaped"
        );
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "first\nsecond target\n"
        );
        assert!(terminals.write(&id, "x").is_err());
        assert!(terminals.resize(&id, 80, 24).is_err());
        terminals.close(&id).unwrap();
    }
}

#[test]
fn bridge_models_serialize_the_public_contract() {
    let event = TerminalEvent {
        offset: 0,
        session_id: "session".into(),
        data: vec![195, 169],
        exited: false,
        exit_code: None,
    };
    assert_eq!(
        serde_json::to_value(event).unwrap(),
        serde_json::json!({"sessionId":"session", "offset":0, "data":[195,169], "exited":false, "exitCode":null})
    );
    let branch = margin_core::model::Branch {
        name: "origin/main".into(),
        r#ref: "refs/remotes/origin/main".into(),
    };
    assert_eq!(
        serde_json::to_value(branch).unwrap(),
        serde_json::json!({"name":"origin/main", "ref":"refs/remotes/origin/main"})
    );
}

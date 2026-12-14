use margin_core::{
    model::{Evidence, Message, Snapshot, Task},
    service::Service,
    store::Store,
};
use rusqlite::Connection;
use std::path::Path;

/// A saved thread with a diff and a command record.
fn thread(data: &Path) -> Task {
    let service = Service::open(data.to_path_buf(), |_| {}).unwrap();
    let mut task = service.create_task("", "History", None).unwrap();
    task.snapshots.push(Snapshot {
        id: "snapshot".into(),
        created_at: "2026-01-01T00:00:00Z".into(),
        fingerprint: "fingerprint".into(),
        base_commit: "base".into(),
        diff: "+a large diff\n".repeat(1000),
        hunks: vec![],
        files: vec![],
        stale: false,
    });
    task.evidence.push(Evidence {
        id: "command".into(),
        command: "make".into(),
        cwd: "/tmp".into(),
        exit_code: Some(0),
        output: "built\n".into(),
        started_at: "2026-01-01T00:00:00Z".into(),
        finished_at: None,
        snapshot_id: None,
        stale: false,
        fingerprint: String::new(),
    });
    task
}

fn columns(data: &Path, id: &str) -> (String, Option<String>, Option<String>) {
    Connection::open(data.join("margin.sqlite3"))
        .unwrap()
        .query_row(
            "SELECT body, snapshots, evidence FROM tasks WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap()
}

#[test]
fn threads_keep_their_history_apart_from_their_body() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    let mut task = thread(data);
    let store = Store::open(&data.join("margin.sqlite3")).unwrap();
    store.save(&task).unwrap();

    // The body keeps empty lists, which older versions need to read the thread.
    let (body, snapshots, evidence) = columns(data, &task.id);
    let body: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body["snapshots"], serde_json::json!([]));
    assert_eq!(body["evidence"], serde_json::json!([]));
    assert!(snapshots.unwrap().contains("a large diff"));
    assert!(evidence.unwrap().contains("built"));

    // A save that changes only the body leaves the history's columns unwritten.
    let marker = || {
        Connection::open(data.join("margin.sqlite3"))
            .unwrap()
            .execute(
                "UPDATE tasks SET snapshots = '\"marker\"' WHERE id=?1",
                [&task.id],
            )
            .unwrap()
    };
    marker();
    task.messages.push(Message::new("assistant", "Streamed"));
    store.save(&task).unwrap();
    assert_eq!(columns(data, &task.id).1.as_deref(), Some("\"marker\""));
    // Restore the real snapshots by saving a change to them.
    task.snapshots[0].stale = true;
    store.save(&task).unwrap();
    task.evidence[0].output.push_str("more\n");
    store.save(&task).unwrap();
    drop(store);
    let reopened = Store::open_read_only(&data.join("margin.sqlite3")).unwrap();
    for loaded in [
        reopened.task(&task.id).unwrap(),
        reopened
            .state()
            .unwrap()
            .tasks
            .into_iter()
            .find(|t| t.id == task.id)
            .unwrap(),
    ] {
        assert_eq!(loaded.messages.last().unwrap().text, "Streamed");
        assert_eq!(loaded.snapshots, task.snapshots);
        assert_eq!(loaded.evidence, task.evidence);
    }
}

#[test]
fn threads_saved_by_older_versions_load_and_move_their_history_out() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    let task = thread(data);
    let path = data.join("margin.sqlite3");
    // A database as older versions wrote it: the whole thread in its body.
    std::fs::remove_file(&path).unwrap();
    let old = Connection::open(&path).unwrap();
    old.execute_batch("CREATE TABLE tasks (id TEXT PRIMARY KEY, body TEXT NOT NULL); CREATE TABLE settings (id INTEGER PRIMARY KEY CHECK(id=1), body TEXT NOT NULL);").unwrap();
    old.execute(
        "INSERT INTO tasks VALUES (?1, ?2)",
        [&task.id, &serde_json::to_string(&task).unwrap()],
    )
    .unwrap();
    drop(old);

    // The CLI reads it read-only, before the app has added the new columns.
    let loaded = Store::open_read_only(&path).unwrap().state().unwrap().tasks;
    assert_eq!(loaded[0].snapshots, task.snapshots);

    let store = Store::open(&path).unwrap();
    let mut loaded = store.task(&task.id).unwrap();
    assert_eq!(loaded.snapshots, task.snapshots);
    assert_eq!(loaded.evidence, task.evidence);
    // Its first save moves the history out, even though the history is unchanged.
    loaded.title = "Renamed".into();
    store.save(&loaded).unwrap();
    let (_, snapshots, evidence) = columns(data, &task.id);
    assert!(snapshots.unwrap().contains("a large diff"));
    assert!(evidence.unwrap().contains("built"));
    drop(store);
    let reloaded = Store::open(&path).unwrap().task(&task.id).unwrap();
    assert_eq!(reloaded.title, "Renamed");
    assert_eq!(reloaded.snapshots, task.snapshots);
    assert_eq!(reloaded.evidence, task.evidence);
}

#[test]
fn startup_interrupts_active_turns_but_keeps_threads_waiting_on_an_answer() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("state");
    let path = data.join("margin.sqlite3");
    let mut asking = thread(&data);
    let mut running = thread(&data);
    {
        let store = Store::open(&path).unwrap();
        asking.status = "asking".into();
        running.status = "running".into();
        store.save(&asking).unwrap();
        store.save(&running).unwrap();
    }
    let store = Store::open(&path).unwrap();
    let asking = store.task(&asking.id).unwrap();
    assert_eq!(asking.status, "asking");
    assert!(asking.error.is_none());
    assert_eq!(store.task(&running.id).unwrap().status, "interrupted");
}

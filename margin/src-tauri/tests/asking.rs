#![cfg(unix)]
use margin_core::{
    model::{Settings, Task},
    prompts::asks_question,
    service::{Action, Service},
};
use std::{fs, os::unix::fs::PermissionsExt, path::Path, sync::Arc, time::Duration};

#[test]
fn final_messages_ending_in_a_question_ask_the_user() {
    for text in [
        "Which file should I edit?",
        "I found two options.\n\nShould I use the first one?",
        "Done with the parser. Should I also update the docs?",
        "Pick one:\n\n- A\n- B\n\n**Which do you prefer?**",
        "Want me to commit this?",
        "Here is the plan.\n\n```rust\nlet x = 1;\n```\n\nDoes that look right? ",
        "Is it `foo()`?)",
        // An unterminated fence runs to the end, as in Markdown.
        "Which file?\n\n```\nunterminated",
        // Blocks after the question, such as sub-threads, do not hide it.
        "Is this right?\n\n```sub-threads\n[{\"title\":\"x\",\"prompt\":\"Go\"}]\n```",
    ] {
        assert!(asks_question(text), "should ask: {text:?}");
    }
    for text in [
        "",
        "Done. All tests pass.",
        "Did it work? Yes, all tests pass.",
        "Done.\n\n```sub-threads\n[{\"title\":\"x\",\"prompt\":\"Why?\"}]\n```",
        "~~~\nwhat?\n~~~",
        "All done. Let me know if you want anything else?",
        "Fixed it. Anything else?",
        "Fixed. Any questions?",
        "I can also add tests if you want?",
        "Kia ora, Oliver! What are we working on today?",
        "Hi! How can I help?",
    ] {
        assert!(!asks_question(text), "should not ask: {text:?}");
    }
}

async fn wait_for(service: &Arc<Service>, id: &str, predicate: impl Fn(&Task) -> bool) -> Task {
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let task = service.task(id).unwrap();
            if predicate(&task) {
                return task;
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("Task did not reach expected state: {:?}", service.task(id)))
}

fn service(root: &Path, harness: &str, fixture: &str) -> Arc<Service> {
    let peer = root.join(format!("{harness} fixture.py"));
    fs::write(&peer, fixture).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let service = Service::open(root.join("state"), |_| {}).unwrap();
    service
        .save_settings(&Settings {
            harness: harness.into(),
            executables: [(harness.to_string(), peer.to_string_lossy().into())].into(),
            model: None,
        })
        .unwrap();
    service
}

#[tokio::test]
async fn a_turn_ending_on_a_question_waits_for_the_answer_in_a_new_turn() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let service = service(root, "codex", include_str!("fixtures/codex.py"));
    let task = service.create_task("", "Question", None).unwrap();
    service
        .start(&task.id, Action::Code("ASK_QUESTION".into(), vec![]))
        .unwrap();
    let asking = wait_for(&service, &task.id, |task| {
        !["running", "needsApproval"].contains(&task.status.as_str())
    })
    .await;
    assert_eq!(asking.status, "asking", "{:?}", asking.error);
    assert!(asking.error.is_none());

    // Reopening the app keeps the question waiting rather than interrupting it.
    drop(service);
    let service = Service::open(root.join("state"), |_| {}).unwrap();
    assert_eq!(service.task(&task.id).unwrap().status, "asking");

    // Answering it starts a new turn like a message to an idle thread.
    service
        .start(
            &task.id,
            Action::Code("ANSWERED: use notes.txt".into(), vec![]),
        )
        .unwrap();
    assert_eq!(service.task(&task.id).unwrap().status, "running");
    let answered = wait_for(&service, &task.id, |task| task.status != "running").await;
    assert_eq!(answered.status, "idle", "{:?}", answered.error);

    // A finished question does not block archiving.
    service
        .start(&task.id, Action::Code("ASK_QUESTION again".into(), vec![]))
        .unwrap();
    wait_for(&service, &task.id, |task| task.status == "asking").await;
    assert!(service.set_task_archived(&task.id, true).unwrap().archived);
}

#[tokio::test]
async fn claude_code_ask_user_question_is_declined_and_the_thread_waits_on_the_user() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let service = service(root, "claude", include_str!("fixtures/claude.py"));
    let task = service.create_task("", "Ask tool", None).unwrap();
    service
        .start(&task.id, Action::Code("ASK_TOOL".into(), vec![]))
        .unwrap();
    let asking = wait_for(&service, &task.id, |task| {
        !["running", "needsApproval"].contains(&task.status.as_str())
    })
    .await;
    // The final message has no question mark; the tool call alone marks the question.
    assert_eq!(asking.status, "asking", "{:?}", asking.error);
    assert!(asking.approvals.is_empty());
    let log = fs::read_to_string(root.join("claude-protocol.jsonl")).unwrap();
    let decision = log
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .find(|record| record["kind"] == "ask")
        .unwrap();
    assert_eq!(decision["behavior"], "deny");
    assert!(decision["message"]
        .as_str()
        .unwrap()
        .contains("final message"));
}

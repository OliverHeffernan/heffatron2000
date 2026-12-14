#![cfg(unix)]
use margin_core::{model::Settings, service::Service};
use serde_json::{json, Value};
use std::{fs, os::unix::fs::PermissionsExt, sync::Arc};

fn fixture(script: Value) -> (tempfile::TempDir, Arc<Service>) {
    let root = tempfile::tempdir().unwrap();
    let peer = root.path().join("codex models.py");
    fs::write(&peer, include_str!("fixtures/models.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(root.path().join("responses.json"), script.to_string()).unwrap();
    let service = Service::open(root.path().join("state"), |_| {
        panic!("Model discovery must not emit task events")
    })
    .unwrap();
    service
        .save_settings(&Settings {
            harness: "codex".into(),
            executables: [("codex".to_string(), peer.to_string_lossy().into())].into(),
            model: Some("saved-setting-not-a-catalog-default".into()),
        })
        .unwrap();
    (root, service)
}

fn model(slug: &str, hidden: bool, default: bool) -> Value {
    json!({
        "id": format!("internal-{slug}"), "model": slug,
        "displayName": format!("Name {slug}"), "description": format!("Description {slug}"),
        "hidden": hidden, "isDefault": default,
        "defaultReasoningEffort": "medium", "supportedReasoningEfforts": []
    })
}

fn assert_closed_and_unchanged(root: &std::path::Path, service: &Service) -> Vec<Value> {
    let pid: i32 = fs::read_to_string(root.join("pid"))
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(unsafe { libc::kill(pid, 0) }, -1, "Peer must be reaped");
    assert_eq!(
        std::io::Error::last_os_error().raw_os_error(),
        Some(libc::ESRCH)
    );
    let state = service.state().unwrap();
    assert!(state.tasks.is_empty());
    assert_eq!(
        state.settings.model.as_deref(),
        Some("saved-setting-not-a-catalog-default")
    );
    assert_eq!(
        fs::read_dir(root.join("state/worktrees")).unwrap().count(),
        0
    );
    let requests: Vec<Value> = fs::read_to_string(root.join("requests.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    for request in &requests {
        assert_eq!(
            request["cwd"],
            fs::canonicalize(root.join("state"))
                .unwrap()
                .to_str()
                .unwrap()
        );
        assert!(["initialize", "initialized", "model/list"]
            .contains(&request["method"].as_str().unwrap()));
    }
    requests
}

#[tokio::test]
async fn discovers_visible_selectable_slugs_across_pages_and_preserves_cli_default() {
    let mut first = model("first", false, false);
    first["supportedReasoningEfforts"] = json!([
        {"reasoningEffort": "low", "description": "Fast"},
        {"reasoningEffort": "xhigh", "description": "Deep"}
    ]);
    let (root, service) = fixture(json!({"pages": [
        {"result": {"data": [first], "nextCursor": "opaque / page+2"}},
        {"result": {"data": [model("hidden-default", true, true)], "nextCursor": "page-3"}},
        {"result": {"data": [model("provider/default", false, true)], "nextCursor": null}}
    ]}));
    let models = service.list_models("codex").await.unwrap();
    assert_eq!(
        serde_json::to_value(models).unwrap(),
        json!([
            {"id": "first", "name": "Name first", "description": "Description first", "isDefault": false,
             "efforts": ["low", "xhigh"], "defaultEffort": "medium"},
            {"id": "provider/default", "name": "Name provider/default", "description": "Description provider/default", "isDefault": true,
             "efforts": [], "defaultEffort": "medium"}
        ])
    );
    let requests = assert_closed_and_unchanged(root.path(), &service);
    let params: Vec<_> = requests
        .iter()
        .filter(|r| r["method"] == "model/list")
        .map(|r| r["params"].clone())
        .collect();
    assert_eq!(
        params,
        vec![
            json!({"cursor": null, "includeHidden": false}),
            json!({"cursor": "opaque / page+2", "includeHidden": false}),
            json!({"cursor": "page-3", "includeHidden": false}),
        ]
    );
}

#[tokio::test]
async fn empty_catalog_is_not_replaced_with_guessed_models() {
    let (root, service) = fixture(json!({"pages": [{"result": {"data": []}}]}));
    assert!(service.list_models("codex").await.unwrap().is_empty());
    assert_closed_and_unchanged(root.path(), &service);
}

#[tokio::test]
async fn discovery_errors_close_the_peer_and_never_return_a_partial_catalog() {
    for (script, expected) in [
        (
            json!({"initialize": {"error": {"code": -1, "message": "initialization refused"}}, "pages": []}),
            "initialization refused",
        ),
        (
            json!({"pages": [
                {"result": {"data": [model("first", false, false)], "nextCursor": "next"}},
                {"error": {"code": -1, "message": "catalog unavailable"}}
            ]}),
            "catalog unavailable",
        ),
        (
            json!({"pages": [{"result": {"models": []}}]}),
            "Invalid Codex model/list response",
        ),
        (
            json!({"pages": [{"result": {"data": [model("", false, false)]}}]}),
            "empty selectable model slug",
        ),
        (
            json!({"pages": [
                {"result": {"data": [], "nextCursor": "same"}},
                {"result": {"data": [], "nextCursor": "same"}}
            ]}),
            "repeated a pagination cursor",
        ),
        (json!({"pages": ["disconnect"]}), "Codex disconnected"),
    ] {
        let (root, service) = fixture(script);
        let error = service.list_models("codex").await.unwrap_err();
        assert!(error.contains(expected), "Expected {expected}, got {error}");
        assert_closed_and_unchanged(root.path(), &service);
    }
}

#[tokio::test]
async fn missing_configured_cli_is_an_error_not_a_fallback_catalog() {
    let root = tempfile::tempdir().unwrap();
    let service = Service::open(root.path().join("state"), |_| {}).unwrap();
    service
        .save_settings(&Settings {
            harness: "codex".into(),
            executables: [(
                "codex".to_string(),
                root.path().join("missing-codex").to_string_lossy().into(),
            )]
            .into(),
            model: None,
        })
        .unwrap();
    assert!(service
        .list_models("codex")
        .await
        .unwrap_err()
        .contains("was not found"));
    assert!(service.state().unwrap().tasks.is_empty());
}

#[test]
fn codex_versions_from_172_up_are_supported() {
    use margin_core::harness::codex::supported_version;
    for version in [
        "codex-cli 0.172.0",
        "codex-cli 0.174.2",
        "codex-cli 0.175.0",
        "codex-cli 0.176.0",
        "codex-cli 0.1750.0",
        "codex-cli 0.180.0-alpha.1",
        "codex-cli 1.0.0",
    ] {
        assert!(supported_version(version), "{version}");
    }
    for version in [
        "codex-cli 0.171.9",
        "codex-cli 0.99.0",
        "codex-cli 0.17.0",
        "codex 0.175.0",
        "codex-cli",
    ] {
        assert!(!supported_version(version), "{version}");
    }
}

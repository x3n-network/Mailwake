use serde_json::{Value, json};
use std::process::Command;

fn demo(args: &[&str], status: i32) -> Value {
    let temp = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_mailwake"))
        .env("MAILWAKE_HOME", temp.path().join("private"))
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(status), "{out:?}");
    serde_json::from_slice(if status == 0 {
        &out.stdout
    } else {
        &out.stderr
    })
    .unwrap()
}

#[test]
fn baseline_is_not_history() {
    let first = demo(&["changes"], 0);
    assert_eq!(first["items"], json!([]));
    assert_eq!(first["baseline"], true);
    let cursor = first["cursor"].as_str().unwrap();
    let next = demo(&["changes", "--since", cursor], 0);
    assert_eq!(next["cursor"], cursor);
    assert_eq!(next["items"], json!([]));
    assert_eq!(next["baseline"], false);
}
const START: &str = "v1:demo:SU5CT1g:1:0";
#[test]
fn oldest_first_pages_only_contain_ids() {
    let page = demo(&["changes", "--since", START, "--limit", "2"], 0);
    assert_eq!(page["items"], json!([{"id":"demo-1"},{"id":"demo-2"}]));
    assert_eq!(page["has_more"], true);
    let next = demo(
        &[
            "changes",
            "--since",
            page["cursor"].as_str().unwrap(),
            "--limit",
            "2",
        ],
        0,
    );
    assert_eq!(next["items"], json!([{"id":"demo-3"},{"id":"demo-4"}]));
    assert_eq!(next["has_more"], false);
}
#[test]
fn invalid_scope_epoch_position_and_limit() {
    for bad in [
        "v1:other:SU5CT1g:1:0",
        "v1:demo:SU5CT1g:2:0",
        "v1:demo:SU5CT1g:1:5",
        "v1:demo:SU5CT1g:1:00",
        "demo-2",
    ] {
        demo(&["changes", "--since", bad], 1);
    }
    demo(&["changes", "--since", START, "--folder", "Archive"], 1);
    for n in ["0", "51"] {
        demo(&["changes", "--limit", n], 2);
    }
}

#[test]
fn watch_timeout_and_resume() {
    let quiet = demo(&["watch", "--once", "--timeout", "1"], 0);
    assert_eq!(quiet["items"], json!([]));
    assert_eq!(quiet["timed_out"], true);
    assert_eq!(quiet["cursor"], demo(&["changes"], 0)["cursor"]);
    let event = demo(
        &[
            "watch",
            "--once",
            "--timeout",
            "2",
            "--since",
            START,
            "--limit",
            "1",
        ],
        0,
    );
    assert_eq!(event["items"], json!([{"id":"demo-1"}]));
    assert_eq!(event["timed_out"], false);
    assert_eq!(event["has_more"], true);
}
#[test]
fn no_daemon_or_unbounded_watch() {
    demo(&["watch", "--timeout", "1"], 2);
    for t in ["0", "301", "forever"] {
        demo(&["watch", "--once", "--timeout", t], 2);
    }
    demo(&["changes", "--since", &"a".repeat(800)], 2);
}

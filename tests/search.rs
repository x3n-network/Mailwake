use serde_json::Value;
use std::process::Command;
fn demo(args: &[&str]) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_mailwake"))
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}
#[test]
fn combined_filters() {
    let page = demo(&[
        "search",
        "--from",
        "SAM",
        "--subject",
        "launch",
        "--unread",
        "--since",
        "7d",
    ]);
    assert_eq!(page["items"][0]["id"], "demo-2");
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
}
fn reject(args: &[&str]) {
    let out = Command::new(env!("CARGO_BIN_EXE_mailwake"))
        .args(args)
        .output()
        .unwrap();
    assert!(!out.status.success());
}
#[test]
fn attachments() {
    let page = demo(&[
        "search",
        "--has-attachment",
        "--folder",
        "inbox",
        "--since",
        "2026-12-18",
    ]);
    assert_eq!(page["items"][0]["id"], "demo-4");
    assert_eq!(page["partial"], false);
    assert!(page["items"][0].get("body").is_none());
    assert_eq!(
        demo(&["search", "--has-attachment", "--before", "demo-4"])["items"],
        serde_json::json!([])
    );
}
#[test]
fn pages_and_folders() {
    let page = demo(&["search", "schedule", "--limit", "1"]);
    assert_eq!(page["next_before"], "demo-4");
    assert_eq!(
        demo(&["search", "schedule", "--before", "demo-4", "--from", "kai"])["items"][0]["id"],
        "demo-3"
    );
    assert_eq!(
        demo(&["search", "--folder", "Archive", "--from", "kai"])["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    reject(&["search", "--folder", "Archive", "--before", "demo-1"]);
}
#[test]
fn validation() {
    for bad in [
        "0d",
        "2026-02-29",
        "2026-13-01",
        "999999999999999999999d",
        "7days",
    ] {
        reject(&["search", "--since", bad]);
    }
    for bad in [" ", "a\"", "a\\", "a\n", "é", &"a".repeat(201)] {
        reject(&["search", "--subject", bad]);
    }
}

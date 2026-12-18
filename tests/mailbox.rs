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
fn pages() {
    let first = demo(&["inbox", "--limit", "2"]);
    assert_eq!(first["next_before"], "demo-3");
    let second = demo(&["inbox", "--before", "demo-3"]);
    assert_eq!(second["items"][0]["id"], "demo-2");
    assert_eq!(second["has_more"], false);
    assert_eq!(
        demo(&["search", "kai", "--before", "demo-3", "--limit", "1"])["items"][0]["id"],
        "demo-1"
    );
    assert_eq!(
        demo(&["unread", "--before", "demo-2"])["items"],
        serde_json::json!([])
    );
}
fn reject(args: &[&str]) {
    let out = Command::new(env!("CARGO_BIN_EXE_mailwake"))
        .args(args)
        .output()
        .unwrap();
    assert!(!out.status.success());
}
#[test]
fn folders() {
    assert!(
        demo(&["folders"])["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["name"] == "Archive")
    );
    let a = demo(&["browse", "Archive"]);
    let id = a["items"][0]["id"].as_str().unwrap();
    assert_ne!(id, "demo-1");
    assert_eq!(demo(&["read", id])["id"], id);
    assert_eq!(demo(&["thread", id])["items"][0]["id"], id);
    reject(&["inbox", "--before", id]);
    reject(&["browse", "Archive", "--before", "demo-1"]);
    reject(&["browse", "bad\r\n"]);
    reject(&["read", "demo:QXJjaGl2ZQ:2:1"]);
}
#[test]
fn flags() {
    for (cmd, key, val) in [
        ("mark-read", "unread", false),
        ("mark-unread", "unread", true),
        ("flag", "flagged", true),
        ("unflag", "flagged", false),
    ] {
        let r = demo(&[cmd, "demo-2"]);
        assert_eq!(r["simulated"], true);
        assert_eq!(r[key], val);
    }
    assert_eq!(demo(&["read", "demo-2"])["flagged"], false);
    reject(&["flag", "demo-0"]);
}
#[test]
fn moves() {
    for args in [&["archive", "demo-2"][..], &["move", "demo-2", "Archive"]] {
        let r = demo(args);
        assert_eq!(r["destination"], "Archive");
        assert_eq!(r["simulated"], true);
    }
    reject(&["move", "demo-2", "inbox"]);
    reject(&["move", "demo-2", "Missing"]);
    reject(&["trash", "demo-2"]);
    reject(&["move", "demo-2", "Trash"]);
    reject(&["delete", "demo-2"]);
}

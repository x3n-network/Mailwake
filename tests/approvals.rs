use serde_json::Value;
use std::{path::Path, process::Command};
fn cli(home: &Path, args: &[&str], ok: bool) -> Value {
    let r = Command::new(env!("CARGO_BIN_EXE_mailwake"))
        .env("MAILWAKE_HOME", home)
        .args(["--profile", "demo", "--json"])
        .args(args)
        .output()
        .unwrap();
    assert_eq!(r.status.success(), ok, "{r:?}");
    serde_json::from_slice(if ok { &r.stdout } else { &r.stderr }).unwrap()
}
#[test]
fn revise() {
    let dir = tempfile::tempdir().unwrap();
    let h = &dir.path().join("private");
    let f = dir.path().join("one.txt");
    std::fs::write(&f, "one").unwrap();
    let orig = cli(
        h,
        &[
            "reply",
            "demo-2",
            "--body",
            "old",
            "--attach",
            f.to_str().unwrap(),
        ],
        true,
    );
    std::fs::remove_file(f).unwrap();
    let edit = cli(
        h,
        &[
            "edit",
            "1",
            "--revision",
            "1",
            "--body",
            "new",
            "--subject",
            "Plan",
        ],
        true,
    );
    assert_eq!(edit["revision"], 2);
    assert_eq!(edit["body"], "new");
    assert_eq!(edit["subject"], "Plan");
    for k in ["to", "attachments", "parent", "expires_at"] {
        assert_eq!(edit[k], orig[k]);
    }
    for cmd in ["approve", "reject", "edit"] {
        let mut a = vec![cmd, "1", "--revision", "1"];
        if cmd == "approve" {
            a.push("--simulate");
        }
        if cmd == "edit" {
            a.extend(["--body", "stale"]);
        }
        assert_eq!(cli(h, &a, false)["code"], "draft_changed");
    }
    cli(h, &["edit", "1", "--revision", "2", "--body", " "], false);
    let old = cli(h, &["review", "1", "--revision", "1"], true);
    assert_eq!(old["body"], "old");
    assert_eq!(old["status"], "superseded");
    assert_eq!(
        cli(h, &["history", "1"], true)["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(cli(h, &["review", "1"], true), edit);
    cli(h, &["reject", "1", "--revision", "2"], true);
    cli(
        h,
        &["edit", "1", "--revision", "2", "--body", "late"],
        false,
    );
}
#[test]
fn expiry() {
    let dir = tempfile::tempdir().unwrap();
    let h = &dir.path().join("private");
    let d = cli(h, &["reply", "demo-2", "--body", "test"], true);
    assert!(d["expires_at"].is_string());
    let c = rusqlite::Connection::open(h.join("queue.sqlite3")).unwrap();
    c.execute("UPDATE drafts SET expires=CURRENT_TIMESTAMP", [])
        .unwrap();
    cli(h, &["approve", "1", "--simulate"], false);
    cli(
        h,
        &["edit", "1", "--revision", "1", "--subject", "too late"],
        false,
    );
    assert_eq!(cli(h, &["review", "1"], true)["status"], "expired");
    assert_eq!(cli(h, &["approvals"], true)["items"], serde_json::json!([]));
}
#[test]
fn pending_inbox() {
    let dir = tempfile::tempdir().unwrap();
    let h = &dir.path().join("private");
    let d = cli(h, &["reply", "demo-2", "--body", "test"], true);
    let q = cli(h, &["approvals"], true);
    assert_eq!(q["items"][0]["id"], d["id"]);
    assert_eq!(q["items"][0]["revision"], 1);
    assert!(q["items"][0].get("body").is_none());
    cli(h, &["reject", "1"], true);
    assert_eq!(cli(h, &["approvals"], true)["items"], serde_json::json!([]));
}

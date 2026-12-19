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
fn page_limit() {
    let dir = tempfile::tempdir().unwrap();
    let h = &dir.path().join("private");
    for _ in 0..26 {
        cli(h, &["reply", "demo-2", "--body", "test"], true);
    }
    assert_eq!(
        cli(h, &["approvals"], true)["items"]
            .as_array()
            .unwrap()
            .len(),
        25
    );
    let first = cli(h, &["approvals", "--limit", "1"], true);
    assert_eq!(first["items"].as_array().unwrap().len(), 1);
    assert_eq!(first["next_before"], 26);
    let rest = cli(h, &["approvals", "--before", "26", "--limit", "50"], true);
    assert_eq!(rest["items"].as_array().unwrap().len(), 25);
    assert_eq!(rest["items"][0]["id"], 25);
    assert!(rest["next_before"].is_null());
    for invalid in ["0", "51"] {
        cli(h, &["approvals", "--limit", invalid], false);
    }
}
#[test]
fn legacy_label() {
    let dir = tempfile::tempdir().unwrap();
    let h = &dir.path().join("private");
    cli(h, &["reply", "demo-2", "--body", "test"], true);
    let c = rusqlite::Connection::open(h.join("queue.sqlite3")).unwrap();
    c.execute("UPDATE drafts SET expires=NULL", []).unwrap();
    let q = cli(h, &["approvals"], true);
    assert_eq!(q["items"][0]["deadline_label"], "Legacy draft: no deadline");
    assert!(q["items"][0]["expires_at"].is_null());
    assert!(cli(h, &["drafts"], true)[0].get("deadline_label").is_none());
    assert!(
        cli(h, &["review", "1"], true)
            .get("deadline_label")
            .is_none()
    );
}
#[test]
fn expired_refusal() {
    let dir = tempfile::tempdir().unwrap();
    let h = &dir.path().join("private");
    cli(h, &["reply", "demo-2", "--body", "test"], true);
    let c = rusqlite::Connection::open(h.join("queue.sqlite3")).unwrap();
    c.execute("UPDATE drafts SET expires=CURRENT_TIMESTAMP", [])
        .unwrap();
    for args in [
        &["edit", "1", "--revision", "1", "--body", "late"][..],
        &["reject", "1"],
    ] {
        let err = cli(h, args, false);
        assert_eq!(err["code"], "draft_expired");
        assert!(err.get("current_revision").is_none());
    }
    c.execute("UPDATE drafts SET sender='other@example.org'", [])
        .unwrap();
    assert_eq!(cli(h, &["reject", "1"], false)["code"], "draft_not_pending");
}
#[test]
fn impossible_revision() {
    let dir = tempfile::tempdir().unwrap();
    let h = &dir.path().join("private");
    let draft = cli(h, &["reply", "demo-2", "--body", "original"], true);
    for n in ["0", "99"] {
        for args in [
            &["edit", "1", "--revision", n, "--body", "new"][..],
            &["reject", "1", "--revision", n],
        ] {
            assert_eq!(cli(h, args, false)["code"], "invalid_revision");
        }
    }
    assert_eq!(cli(h, &["review", "1"], true), draft);
}
#[test]
fn changed_revision() {
    let dir = tempfile::tempdir().unwrap();
    let h = &dir.path().join("private");
    cli(h, &["reply", "demo-2", "--body", "test"], true);
    let c = rusqlite::Connection::open(h.join("queue.sqlite3")).unwrap();
    cli(h, &["edit", "1", "--revision", "1", "--body", "new"], true);
    for args in [
        &["edit", "1", "--revision", "1", "--body", "stale"][..],
        &["reject", "1", "--revision", "1"],
    ] {
        let err = cli(h, args, false);
        assert_eq!(err["code"], "draft_changed");
        assert_eq!(err["current_revision"], 2);
        assert!(err["error"].as_str().unwrap().contains("review 1"));
    }
    assert_eq!(cli(h, &["review", "1"], true)["body"], "new");
    c.execute("UPDATE drafts SET profile='other'", []).unwrap();
    let err = cli(h, &["reject", "1", "--revision", "1"], false);
    assert_eq!(err["code"], "draft_not_pending");
    assert!(err.get("current_revision").is_none());
}
#[test]
fn history_milliseconds() {
    let dir = tempfile::tempdir().unwrap();
    let h = &dir.path().join("private");
    cli(h, &["reply", "demo-2", "--body", "test"], true);
    let c = rusqlite::Connection::open(h.join("queue.sqlite3")).unwrap();
    cli(h, &["edit", "1", "--revision", "1", "--body", "new"], true);
    let stored: String = c
        .query_row("SELECT superseded FROM draft_history", [], |r| r.get(0))
        .unwrap();
    assert_eq!(stored.len(), 23);
    let at = cli(h, &["history", "1"], true)["items"][1]["superseded_at"].clone();
    assert_eq!(at, format!("{}Z", stored.replace(' ', "T")));
    assert_eq!(
        cli(h, &["review", "1", "--revision", "1"], true)["superseded_at"],
        at
    );
    c.execute(
        "UPDATE draft_history SET superseded='2025-02-03 04:05:06'",
        [],
    )
    .unwrap();
    assert_eq!(
        cli(h, &["history", "1"], true)["items"][1]["superseded_at"],
        "2025-02-03T04:05:06Z"
    );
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

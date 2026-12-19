use serde_json::Value;
use std::process::Command;
fn cli(home: &std::path::Path, args: &[&str]) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_mailwake"))
        .env("MAILWAKE_HOME", home.join("private"))
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}
#[test]
fn reply_all() {
    let dir = tempfile::tempdir().unwrap();
    let h = dir.path();
    let v = cli(h, &["reply-all", "demo-4", "--body", "ok"]);
    assert_eq!(v["to"], "sam@example.org");
    assert_eq!(v["cc"], serde_json::json!(["team@example.org"]));
    assert_eq!(v["parent"], "4@example.org");
    assert_eq!(cli(h, &["drafts"])[0]["cc"], v["cc"]);
}

#[test]
fn forward_text_only() {
    let dir = tempfile::tempdir().unwrap();
    let v = cli(
        dir.path(),
        &[
            "forward",
            "demo-4",
            "--to",
            "a@example.org",
            "--body",
            "FYI",
        ],
    );
    assert_eq!(v["subject"], "Fwd: Re: New schedule");
    assert!(v["body"].as_str().unwrap().contains("sam@example.org"));
    assert!(v.get("attachments").is_none());
    assert!(v["parent"].is_null());
}

#[test]
fn sent_is_opt_in_and_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let h = dir.path();
    cli(h, &["reply-all", "demo-4", "--body", "ok"]);
    let fails = |args: &[&str]| {
        !Command::new(env!("CARGO_BIN_EXE_mailwake"))
            .env("MAILWAKE_HOME", h.join("private"))
            .args(args)
            .output()
            .unwrap()
            .status
            .success()
    };
    assert!(fails(&[
        "approve",
        "1",
        "--simulate",
        "--save-sent",
        "bad\nfolder"
    ]));
    let v = cli(h, &["approve", "1", "--simulate", "--save-sent", "Sent"]);
    assert_eq!(v["status"], "simulated");
    assert_eq!(v["save_sent"], "Sent");
    assert!(fails(&["approve", "1"]));
}

#[test]
fn reply_snapshot_tamper() {
    let dir = tempfile::tempdir().unwrap();
    let h = dir.path();
    let p = h.join("a.txt");
    std::fs::write(&p, "abc").unwrap();
    let v = cli(
        h,
        &[
            "reply",
            "demo-4",
            "--body",
            "ok",
            "--attach",
            p.to_str().unwrap(),
        ],
    );
    assert!(v.get("cc").is_none());
    let db = rusqlite::Connection::open(h.join("private/queue.sqlite3")).unwrap();
    assert_eq!(
        db.execute("UPDATE drafts SET data=replace(data,'YWJj','YWJk')", [])
            .unwrap(),
        1
    );
    let out = Command::new(env!("CARGO_BIN_EXE_mailwake"))
        .env("MAILWAKE_HOME", h.join("private"))
        .args(["approve", "1", "--simulate"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("snapshot mismatch"));
}

#[test]
fn snapshot_review() {
    let dir = tempfile::tempdir().unwrap();
    let h = dir.path();
    let p = h.join("note.bin");
    std::fs::write(&p, b"abc").unwrap();
    let v = cli(
        h,
        &[
            "draft",
            "--to",
            "a@example.org",
            "--subject",
            "s",
            "--body",
            "b",
            "--attach",
            p.to_str().unwrap(),
        ],
    );
    std::fs::remove_file(p).unwrap();
    assert_eq!(cli(h, &["review", "1"]), v);
    assert_eq!(
        v["attachments"][0]["sha256"],
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert!(!v.to_string().contains("YWJj"));
}

use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::Connection;
use serde_json::Value;
use std::{path::Path, process::Command};

fn secret() -> String {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).unwrap();
    STANDARD.encode(bytes)
}
fn cli(home: &Path, key: Option<&str>, args: &[&str], ok: bool) -> Value {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mailwake"));
    cmd.env("MAILWAKE_HOME", home)
        .env_remove("MAILWAKE_VAULT_KEY");
    if let Some(k) = key {
        cmd.env("MAILWAKE_VAULT_KEY", k);
    }
    let out = cmd
        .args(["--profile", "demo", "--json"])
        .args(args)
        .output()
        .unwrap();
    for bytes in [&out.stdout, &out.stderr] {
        if let Some(k) = key {
            assert!(!String::from_utf8_lossy(bytes).contains(k));
        }
    }
    assert_eq!(out.status.success(), ok, "{}", args[0]);
    if ok {
        serde_json::from_slice(&out.stdout).unwrap()
    } else {
        Value::Null
    }
}
const ENABLE: &[&str] = &["vault", "enable"];
const STATUS: &[&str] = &["vault", "status"];
const NEW: &[&str] = &[
    "draft",
    "--to",
    "demo@example.org",
    "--subject",
    "private-subject",
    "--body",
    "private-content",
];
#[test]
fn status_only_reads_metadata() {
    let tmp = tempfile::tempdir().unwrap();
    let h = &tmp.path().join("private");
    let path = h.join("queue.sqlite3");
    assert_eq!(cli(h, None, STATUS, true)["locked"], false);
    assert!(!path.exists());
    cli(h, None, NEW, true);
    let key = secret();
    cli(h, Some(&key), ENABLE, true);
    Connection::open(&path)
        .unwrap()
        .execute_batch(
            "UPDATE queue_vault SET cleanup_pending=1; UPDATE drafts SET expires='2000-01-01';",
        )
        .unwrap();
    let original = std::fs::read(&path).unwrap();
    assert_eq!(
        cli(h, None, STATUS, true),
        serde_json::json!({"enabled":true,"locked":true,"scope":"queue","cleanup_pending":true})
    );
    assert_eq!(cli(h, Some(&key), STATUS, true)["locked"], false);
    assert_eq!(std::fs::read(&path).unwrap(), original);
    cli(h, None, &["review", "1"], false);
}
#[test]
fn empty_queue_still_requires_correct_key() {
    let tmp = tempfile::tempdir().unwrap();
    let h = &tmp.path().join("private");
    assert_eq!(cli(h, None, STATUS, true)["enabled"], false);
    cli(h, None, ENABLE, false);
    let key = secret();
    let other = secret();
    cli(h, Some(&key[..40]), ENABLE, false);
    assert_eq!(cli(h, Some(&key), ENABLE, true)["enabled"], true);
    for bad in [None, Some(other.as_str()), Some(&key[..40])] {
        if bad.is_some() {
            cli(h, bad, STATUS, false);
        }
        for cmd in [ENABLE, NEW, &["drafts"]] {
            cli(h, bad, cmd, false);
        }
    }
    assert_eq!(cli(h, Some(&key), STATUS, true)["enabled"], true);
    assert_eq!(cli(h, Some(&key), NEW, true)["id"], 1);
}
const EDIT: &[&str] = &[
    "edit",
    "1",
    "--revision",
    "1",
    "--subject",
    "second-subject",
    "--body",
    "second-body",
];
const FIRST: &[&str] = &["review", "1", "--revision", "1"];
#[test]
fn compact_legacy_pages() {
    let tmp = tempfile::tempdir().unwrap();
    let h = &tmp.path().join("private");
    let file = tmp.path().join("attachment-canary.txt");
    std::fs::write(&file, [42u8; 512]).unwrap();
    for i in 0..44 {
        cli(
            h,
            None,
            &[
                "reply",
                "demo-4",
                "--body",
                &format!("before-canary{i}"),
                "--attach",
                file.to_str().unwrap(),
            ],
            true,
        );
    }
    let key = secret();
    let enabled = cli(h, Some(&key), ENABLE, true);
    let raw = std::fs::read(h.join("queue.sqlite3")).unwrap();
    for marker in ["before-canary", "attachment-canary"] {
        assert!(!raw.windows(marker.len()).any(|w| w == marker.as_bytes()));
    }
    assert_eq!(enabled["cleanup_pending"], false);
    let db = Connection::open(h.join("queue.sqlite3")).unwrap();
    db.execute("UPDATE queue_vault SET cleanup_pending=1", [])
        .unwrap();
    assert_eq!(cli(h, Some(&key), STATUS, true)["cleanup_pending"], true);
    assert_eq!(cli(h, Some(&key), ENABLE, true)["cleanup_pending"], false);
}
#[test]
fn migrate_all_and_append_history() {
    let tmp = tempfile::tempdir().unwrap();
    let h = &tmp.path().join("private");
    let file = tmp.path().join("private-note.txt");
    std::fs::write(&file, "snapshot-content").unwrap();
    let mut args = NEW.to_vec();
    args.extend(["--attach", file.to_str().unwrap()]);
    let initial = cli(h, None, &args, true);
    std::fs::remove_file(file).unwrap();
    let second = cli(h, None, EDIT, true);
    cli(h, None, NEW, true);
    let path = h.join("queue.sqlite3");
    let c = Connection::open(&path).unwrap();
    c.execute("UPDATE drafts SET profile='another' WHERE id=2", [])
        .unwrap();
    let key = secret();
    let k = Some(key.as_str());
    cli(h, k, ENABLE, true);
    cli(h, k, ENABLE, true);
    assert_eq!(cli(h, k, &["review", "1"], true), second);
    let first = cli(h, k, FIRST, true);
    assert_eq!(first["attachments"], initial["attachments"]);
    assert_eq!(first["body"], initial["body"]);
    cli(
        h,
        k,
        &["edit", "1", "--revision", "2", "--subject", "third-subject"],
        true,
    );
    let items = cli(h, k, &["history", "1"], true);
    for (i, s) in ["third-subject", "second-subject", "private-subject"]
        .iter()
        .enumerate()
    {
        assert_eq!(items["items"][i]["subject"], *s);
    }
    assert_eq!(
        cli(h, k, &["review", "1", "--revision", "2"], true)["body"],
        second["body"]
    );
    cli(h, k, NEW, true);
    assert_eq!(
        c.query_row(
            "SELECT count(*) FROM drafts WHERE typeof(data)='blob'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        3
    );
    let raw = std::fs::read(path).unwrap();
    for text in [
        "private-subject",
        "second-subject",
        "third-subject",
        "private-content",
        "second-body",
        "private-note.txt",
        &STANDARD.encode("snapshot-content"),
        &key,
    ] {
        assert!(!raw.windows(text.len()).any(|w| w == text.as_bytes()));
    }
    for sql in [
        "UPDATE drafts SET data='{}'",
        "INSERT INTO drafts(profile,sender,data) VALUES('x','y','{}')",
        "UPDATE draft_history SET subject='old'",
        "INSERT INTO draft_history(draft_id,revision,subject,body) VALUES(3,1,'old','text')",
    ] {
        assert!(c.execute(sql, []).is_err());
    }
    c.execute("UPDATE draft_history SET subject=body WHERE revision=1", [])
        .unwrap();
    cli(h, k, FIRST, false);
    c.execute("UPDATE drafts SET revision=revision+1 WHERE id=1", [])
        .unwrap();
    cli(h, k, &["review", "1"], false);
}
#[test]
fn history_failure_rolls_back_whole_migration() {
    let tmp = tempfile::tempdir().unwrap();
    let h = &tmp.path().join("private");
    cli(h, None, NEW, true);
    let second = cli(h, None, EDIT, true);
    let c = Connection::open(h.join("queue.sqlite3")).unwrap();
    c.execute_batch(
        "CREATE TRIGGER stop BEFORE UPDATE ON draft_history BEGIN SELECT RAISE(ABORT,'test'); END;",
    )
    .unwrap();
    cli(h, Some(&secret()), ENABLE, false);
    assert_eq!(cli(h, None, STATUS, true)["enabled"], false);
    assert_eq!(cli(h, None, &["review", "1"], true), second);
    assert_eq!(cli(h, None, FIRST, true)["body"], "private-content");
}
#[test]
fn fresh_nonces_and_no_fallback_on_damaged_proof() {
    let tmp = tempfile::tempdir().unwrap();
    let h = &tmp.path().join("private");
    let key = secret();
    let k = Some(key.as_str());
    cli(h, k, ENABLE, true);
    cli(h, k, NEW, true);
    cli(h, k, NEW, true);
    let c = Connection::open(h.join("queue.sqlite3")).unwrap();
    assert_eq!(
        c.query_row(
            "SELECT count(DISTINCT substr(data,-12)) FROM drafts",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        2
    );
    c.execute(
        "UPDATE drafts SET data=(SELECT data FROM drafts WHERE id=2) WHERE id=1",
        [],
    )
    .unwrap();
    cli(h, k, &["review", "1"], false);
    c.execute("DELETE FROM queue_vault", []).unwrap();
    for cmd in [ENABLE, STATUS, NEW] {
        cli(h, k, cmd, false);
    }
}

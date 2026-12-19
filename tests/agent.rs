use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};
fn cli(args: &[&str], input: &[u8], ok: bool) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_mailwake"))
        .env("MAILWAKE_HOME", dir.path().join("private"))
        .arg("--json")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = c.stdin.take().unwrap().write_all(input);
    let r = c.wait_with_output().unwrap();
    assert_eq!(r.status.success(), ok, "{r:?}");
    serde_json::from_slice(if ok { &r.stdout } else { &r.stderr }).unwrap()
}
#[test]
fn multiline() {
    let text = "Hi Sam,\nFriday works.\n";
    let reply = cli(
        &["reply", "demo-4", "--body-file", "-"],
        text.as_bytes(),
        true,
    );
    assert_eq!(reply["body"], text);
    assert_eq!(reply["subject"], "Re: New schedule");
    assert!(reply["created"].as_str().unwrap().ends_with('Z'));
    let f = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(f.path(), text).unwrap();
    assert_eq!(
        cli(
            &[
                "reply-all",
                "demo-4",
                "--body-file",
                f.path().to_str().unwrap()
            ],
            b"",
            true
        )["body"],
        text
    );
    cli(
        &["reply", "demo-4", "--body-file", "-"],
        &vec![b'x'; 65537],
        false,
    );
    cli(
        &["reply", "demo-4", "--body", "x", "--body-file", "-"],
        b"abc",
        false,
    );
}
#[test]
fn placeholder() {
    for text in ["-", "@file.txt"] {
        cli(&["reply", "demo-2", "--body", text], b"", false);
    }
}
#[test]
fn usage() {
    let e = cli(&["reply", "demo-2"], b"", false);
    assert!(e["error"].as_str().unwrap().contains("--body"));
}
#[test]
fn scope() {
    let v = cli(&["search", "checklist"], b"", true);
    assert_eq!(v["query_fields"], json!(["from", "subject"]));
}
#[test]
fn dates() {
    let v = cli(&["inbox"], b"", true);
    assert!(
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v["date"].is_string())
    );
}
#[test]
fn ids() {
    for name in ["read", "attachments", "thread"] {
        assert!(
            cli(&[name, "4@example.org"], b"", false)["error"]
                .as_str()
                .unwrap()
                .contains("Message-ID")
        );
    }
}

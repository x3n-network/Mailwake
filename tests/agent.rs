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
#[test]
fn accepts_mentions() {
    assert_eq!(
        cli(&["reply", "demo-2", "--body", "@sam"], b"", true)["body"],
        "@sam"
    );
}
#[test]
fn budget_accounting() {
    for (budget, count, reason) in [
        ("20", 1, json!("character_budget")),
        ("2000", 3, Value::Null),
    ] {
        let v = cli(&["context", "demo-2", "--max-chars", budget], b"", true);
        assert_eq!(v["returned"], count);
        assert_eq!(v["omitted"], 3 - count);
        assert_eq!(v["truncation_reason"], reason);
        assert_eq!(v["truncated"], count < 3);
    }
}
#[test]
fn schema_argument_help() {
    let v = cli(&["schema"], b"", true);
    let mut commands: Vec<_> = v["commands"].as_array().unwrap().iter().collect();
    while let Some(c) = commands.pop() {
        commands.extend(c["commands"].as_array().unwrap());
        for a in c["arguments"].as_array().unwrap() {
            assert!(
                a["help"].as_str().is_some_and(|s| !s.trim().is_empty()),
                "{}: {a}",
                c["name"]
            );
        }
    }
}
#[test]
fn negative_budget() {
    for cmd in ["read", "context"] {
        let v = cli(&[cmd, "demo-4", "--max-chars", "-5"], b"", false);
        assert_eq!(v["code"], "usage");
        assert!(v["error"].as_str().unwrap().contains("--max-chars"));
    }
}
#[test]
fn uniform_page_limits() {
    for cmd in [
        "inbox",
        "unread",
        "digest",
        "search",
        "changes",
        "watch",
        "approvals",
        "browse",
    ] {
        for n in ["0", "51", "-1"] {
            let mut args = vec![cmd];
            if cmd == "watch" {
                args.push("--once");
            }
            if cmd == "browse" {
                args.push("INBOX");
            }
            args.extend(["--limit", n]);
            let v = cli(&args, b"", false);
            assert_eq!(v["code"], "usage", "{cmd}");
            assert_eq!(
                v["error"], "--limit requires an integer from 1 to 50.",
                "{cmd}"
            );
        }
    }
}
#[test]
fn safe_usage_hints() {
    for option in ["--body", "--body-file"] {
        let err = cli(&["reply", "demo-2", option], b"", false);
        assert!(err["error"].as_str().unwrap().contains(option), "{err}");
    }
    for (cmd, opt) in [
        ("inbox", "--limit"),
        ("watch", "--timeout"),
        ("read", "--max-chars"),
    ] {
        let v = cli(&[cmd, opt, "secret-value"], b"", false);
        assert_eq!(v["code"], "usage");
        assert!(v["error"].as_str().unwrap().contains(opt));
        assert!(!v.to_string().contains("secret"));
    }
}
#[test]
fn pagination_hint_before() {
    for value in ["abc", "-123"] {
        let err = cli(&["history", "1", "--before", value], b"", false);
        assert_eq!(err["code"], "usage", "{err}");
        let hint = err["error"].as_str().unwrap();
        assert!(
            hint.contains("--before") && hint.contains("next_before"),
            "{err}"
        );
        assert!(!err.to_string().contains(value));
    }
}
#[test]
fn pagination_hint_limit() {
    let err = cli(&["inbox", "--limit", "-123"], b"", false);
    assert_eq!(err["error"], "--limit requires an integer from 1 to 50.");
}
#[test]
fn pagination_hint_unknown_tokens_stay_private() {
    for args in [&["secret-command"][..], &["inbox", "--secret-option"]] {
        let err = cli(args, b"", false);
        assert_eq!(err["code"], "usage");
        assert!(!err.to_string().contains("secret"));
    }
}
#[test]
fn invalid_reply_uid_guidance() {
    let err = cli(&["reply", "nonexistent", "--body", "hello"], b"", false);
    let hint = err["error"].as_str().unwrap();
    assert!(
        hint.contains("MailWake ID") && hint.contains("inbox"),
        "{err}"
    );
    assert!(!err.to_string().contains("nonexistent"));
}
#[test]
fn registration_help() {
    let out = Command::new(env!("CARGO_BIN_EXE_mailwake"))
        .args(["integrate", "--help"])
        .output()
        .unwrap();
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("INTEGRATIONS.md")
    );
}

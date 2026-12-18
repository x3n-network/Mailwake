use serde_json::Value;
#[test]
fn compact_keeps_order_and_untrusted_headers() {
    let raw = cli(&["thread", "demo-2"]);
    let compact = cli(&["thread", "demo-2", "--compact"]);
    assert_eq!(
        raw["items"].as_array().unwrap().len(),
        compact["items"].as_array().unwrap().len()
    );
    for (i, item) in compact["items"].as_array().unwrap().iter().enumerate() {
        assert!(raw["items"][i].get("references").is_some());
        assert!(item.get("references").is_none());
        assert!(item.get("body").is_none());
        assert_eq!(item["untrusted"], true);
        assert_eq!(item["id"], raw["items"][i]["id"]);
    }
}
#[test]
fn local_links() {
    let r = view(
        "<https://example.org/a> https://example.org/a. ftp://example.org javascript:alert(0) http://test.invalid/x, https://user@example.org",
        serde_json::json!({"links":true}),
    );
    assert_eq!(
        r["links"],
        serde_json::json!([{"url":"https://example.org/a","untrusted":true},{"url":"http://test.invalid/x","untrusted":true}])
    );
    assert_eq!(
        cli(&[
            "read",
            "demo-4",
            "--clean",
            "--latest-only",
            "--strip-signature",
            "--links"
        ])["links"],
        serde_json::json!([])
    );
}
#[path = "../src/inbox/clean.rs"]
mod clean;
fn view(text: &str, options: Value) -> Value {
    let v: clean::ReadView = serde_json::from_value(options).unwrap();
    let mut result = serde_json::json!({"untrusted":true});
    v.apply(&mut result, text, false);
    result
}
#[test]
fn reply_and_signature_are_separate_choices() {
    let text = "Hi 🐦  \r\n\r\n\r\nThanks\r\n-- \r\nKai\r\nOn Monday Sam wrote:\r\n> old";
    assert_eq!(
        view(text, serde_json::json!({"clean":true}))["body"],
        "Hi 🐦\n\nThanks\n-- \nKai\nOn Monday Sam wrote:\n> old"
    );
    assert_eq!(
        view(
            text,
            serde_json::json!({"latest_only":true,"strip_signature":true,"clean":true})
        )["body"],
        "Hi 🐦\n\nThanks"
    );
    assert_eq!(
        view(text, serde_json::json!({"latest_only":true}))["body"],
        "Hi 🐦  \r\n\r\n\r\nThanks\r\n-- \r\nKai"
    );
    for s in [
        "On Monday Sam wrote:\nprose",
        "> old\nanswer",
        "hello\n> quote\ninline answer",
        "-- \nsigned only",
        "hello\n--\nkeep",
    ] {
        assert_eq!(
            view(
                s,
                serde_json::json!({"latest_only":true,"strip_signature":true})
            )["body"],
            s
        );
    }
    assert_eq!(
        view("🐦é!", serde_json::json!({"max_chars":2}))["body"],
        "🐦é"
    );
}
use std::process::Command;

fn cli(args: &[&str]) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_mailwake"))
        .arg("--json")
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
fn bounded_read_preserves_default() {
    let raw = cli(&["read", "demo-2"]);
    assert_eq!(raw["body"], "Can we move the launch to Friday?");
    assert!(raw.get("links").is_none());
    let short = cli(&["read", "demo-2", "--max-chars", "3"]);
    assert_eq!(short["body"], "Can");
    assert_eq!(short["truncated"], true);
    assert_eq!(short["untrusted"], true);
}

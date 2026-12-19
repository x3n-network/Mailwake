use serde_json::Value;
#[test]
fn context_places_seed_first_and_bounds_total_body_chars() {
    let result = call(&["context", "demo-4", "--max-chars", "7"]);
    assert_eq!(result["items"][0]["id"], "demo-4");
    assert_eq!(result["items"][0]["body"], "Here is");
    assert_eq!(result["truncated"], true);
    assert_eq!(result["items"].as_array().unwrap().len(), 1);
    let result = call(&["context", "demo-4"]);
    assert_eq!(result["items"].as_array().unwrap().len(), 3);
    assert_eq!(result["items"][1]["id"], "demo-3");
    assert_eq!(result["untrusted"], true);
    assert!(!result.to_string().contains("message_id"));
}
#[test]
fn context_lists_only_unreturned_matches_in_traversal_order() {
    let full = call(&["context", "demo-3", "--max-chars", "65536"]);
    let seed_len = full["items"][0]["body"].as_str().unwrap().chars().count();
    for (budget, expected) in [
        (1, serde_json::json!(["demo-4", "demo-2"])),
        (seed_len, serde_json::json!(["demo-4", "demo-2"])),
        (seed_len + 1, serde_json::json!(["demo-2"])),
        (65536, serde_json::json!([])),
    ] {
        let result = call(&["context", "demo-3", "--max-chars", &budget.to_string()]);
        assert_eq!(result["header_window"], 50);
        assert_eq!(result["omitted_ids"], expected);
        let omitted = expected.as_array().unwrap().len();
        assert_eq!(result["omitted"], omitted);
        assert_eq!(result["returned"], 3 - omitted);
        assert_eq!(result["matched"], 3);
    }
}
use std::process::Command;
fn call(args: &[&str]) -> Value {
    let r = Command::new(env!("CARGO_BIN_EXE_mailwake"))
        .arg("--json")
        .args(args)
        .output()
        .unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    serde_json::from_slice(&r.stdout).unwrap()
}
#[test]
fn digest_pages_with_no_body_or_message_ids() {
    let first = call(&["digest", "--limit", "1"]);
    assert_eq!(first["items"][0]["id"], "demo-4");
    assert_eq!(first["untrusted"], true);
    assert_eq!(first["has_more"], true);
    assert_eq!(first["unread_in_page"], 0);
    assert!(!first.to_string().contains("message_id"));
    assert!(first["items"][0].get("body").is_none());
    let second = call(&["digest", "--before", first["next_before"].as_str().unwrap()]);
    assert_eq!(second["items"][0]["id"], "demo-3");
    assert_eq!(second["items"].as_array().unwrap().len(), 3);
}

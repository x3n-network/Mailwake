use serde_json::{Value, json};
use std::process::Command;

#[test]
fn setup_and_import_accept_presets_but_require_named_profiles() {
    for args in [
        vec!["setup", "--preset", "assistant"],
        vec![
            "import",
            "--trusted",
            "--mobileconfig",
            "unused",
            "--preset",
            "operator",
        ],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_mailwake"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&out.stderr).contains("profile"));
    }
}
#[test]
fn rejects_invalid_policy_arguments() {
    for args in [
        vec!["policy"],
        vec!["policy", "--preset", "other"],
        vec!["policy", "--preset", "operator", "--file", "unused"],
        vec!["import", "--preset", "readonly", "--mobileconfig", "unused"],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_mailwake"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2));
    }
}
#[test]
fn demo_previews_desired_rights_without_storage() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("unused");
    for (preset, draft, organize, extract) in [
        ("readonly", false, false, false),
        ("assistant", true, false, true),
        ("organizer", false, true, false),
        ("operator", true, true, true),
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_mailwake"))
            .env("MAILWAKE_HOME", &home)
            .args(["policy", "--preset", preset, "--json"])
            .output()
            .unwrap();
        assert!(result.status.success(), "{:?}", result);
        let v: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(v["preview"], true);
        assert_eq!(v["preset"], preset);
        assert_eq!(
            v["desired"],
            json!({"read":true,"draft":draft,"mark":organize,"move":organize,"extract":extract,"send":false})
        );
        assert!(!home.exists());
    }
}

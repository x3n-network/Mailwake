use serde_json::{Value, json};
use std::process::Command;

#[test]
fn offline_setup_reads_demo_without_storage() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("unused");
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_mailwake"))
            .env("MAILWAKE_HOME", &home)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(out.stderr.is_empty());
        String::from_utf8(out.stdout).unwrap()
    };
    let guide = run(&["--profile", "demo", "setup"]);
    assert!(guide.contains("Offline demo") && guide.contains("demo-4"));
    let raw = run(&["--profile", "demo", "setup", "--json"]);
    let report: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(report["profile"], "demo");
    assert_eq!(report["offline"], true);
    let read: Value =
        serde_json::from_str(&run(&["--profile", "demo", "read", "demo-4", "--json"])).unwrap();
    assert_eq!(report["first_read"]["id"], read["id"]);
    assert_eq!(report["first_read"]["attachments"], read["attachments"]);
    assert_eq!(report["first_read"]["untrusted"], true);
    assert!(!raw.contains(read["body"].as_str().unwrap()));
    for step in [
        "inbox",
        "read demo-4",
        "attachments demo-4",
        "integrate --help",
    ] {
        let cmd = format!("mailwake --profile demo {step}");
        assert!(guide.contains(&cmd));
        assert!(
            report["next_steps"]
                .as_array()
                .unwrap()
                .contains(&json!(cmd))
        );
    }
    assert!(!home.exists());
}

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

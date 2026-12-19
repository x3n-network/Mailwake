use std::process::Command;
#[test]
fn json_errors_are_actionable_and_do_not_repeat_input() {
    for (args, code) in [
        (vec!["--json", "not-a-command-secret"], "usage"),
        (
            vec![
                "--profile",
                "invalid/secret",
                "doctor",
                "--offline",
                "--json",
            ],
            "invalid_profile",
        ),
        (vec!["review", "9000", "--json"], "draft_not_found"),
        (
            vec!["read", "not-an-id-secret", "--json"],
            "operation_failed",
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let r = Command::new(env!("CARGO_BIN_EXE_mailwake"))
            .args(args)
            .env("MAILWAKE_HOME", dir.path().join("private"))
            .output()
            .unwrap();
        assert!(!r.status.success() && r.stdout.is_empty());
        let v: serde_json::Value = serde_json::from_slice(&r.stderr).unwrap();
        assert_eq!(v["code"], code);
        assert_eq!(v["retryable"], false);
        assert!(!v.to_string().contains("secret"));
    }
}

fn rejects(args: &[&str], reason: &str) {
    let home = tempfile::tempdir().unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_mailwake"))
        .env("MAILWAKE_HOME", home.path())
        .args(args)
        .output()
        .unwrap();
    assert!(!out.status.success());
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(error.contains(reason), "{error}");
}

#[test]
fn demo_move_to_mixed_case_trash_requires_confirmation() {
    rejects(
        &["move", "demo-2", "tRaSh"],
        "interactive terminal required",
    );
}

#[test]
fn save_sent_checks_mailbox_before_draft_lookup() {
    for folder in ["Sent\"Mail", "Sent\\Mail"] {
        rejects(
            &["approve", "1", "--simulate", "--save-sent", folder],
            "invalid Sent folder",
        );
    }
}

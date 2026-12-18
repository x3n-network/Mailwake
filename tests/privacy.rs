use std::process::Command;
#[test]
fn rejects_invalid_mobileconfig_without_echoing_data() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("test.mobileconfig");
    std::fs::write(&p, b"not-a-profile-secret").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_mailwake"))
        .args(["check", "--mobileconfig"])
        .arg(p)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&out.stderr).unwrap()["error"],
        "invalid mail profile"
    );
}
#[test]
fn private_check_reports_no_mail_fields() {
    let dir = tempfile::tempdir().unwrap();
    let r = Command::new(env!("CARGO_BIN_EXE_mailwake"))
        .env("MAILWAKE_HOME", dir.path())
        .args(["--json", "check"])
        .output()
        .unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    assert!(r.stderr.is_empty());
    let v: serde_json::Value = serde_json::from_slice(&r.stdout).unwrap();
    assert_eq!(
        v,
        serde_json::json!({"mode":"demo","inbox_nonempty":true,"read_only":true})
    );
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
}

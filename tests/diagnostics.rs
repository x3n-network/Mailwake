use std::process::Command;
#[test]
fn doctor_offline_has_explicit_coverage() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("unused");
    let r = Command::new(env!("CARGO_BIN_EXE_mailwake"))
        .args(["doctor", "--offline", "--json"])
        .env("MAILWAKE_HOME", &home)
        .output()
        .unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    let v: serde_json::Value = serde_json::from_slice(&r.stdout).unwrap();
    assert_eq!(v["offline"], true);
    assert_eq!(v["checks"]["imap"], "not_tested");
    assert_eq!(v["checks"]["smtp"], "not_tested");
    assert_eq!(v["checks"]["policy"], "ok");
    assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
    assert!(!home.exists());
    assert!(!v.to_string().contains("@"));
}

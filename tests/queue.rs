#![cfg(unix)]
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
    process::Command,
};
fn list(home: &Path) -> bool {
    Command::new(env!("CARGO_BIN_EXE_mailwake"))
        .env("MAILWAKE_HOME", home)
        .arg("drafts")
        .output()
        .unwrap()
        .status
        .success()
}
#[test]
fn queue_is_private() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("private");
    assert!(list(&home));
    assert_eq!(
        fs::metadata(home.join("queue.sqlite3"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    fs::set_permissions(&home, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!list(&home));
}
#[test]
fn queue_refuses_symlink() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("private");
    fs::create_dir(&home).unwrap();
    fs::set_permissions(&home, fs::Permissions::from_mode(0o700)).unwrap();
    let dest = tmp.path().join("unused");
    symlink(&dest, home.join("queue.sqlite3")).unwrap();
    assert!(!list(&home));
    assert!(!dest.exists());
}

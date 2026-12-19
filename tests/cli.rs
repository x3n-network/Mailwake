use std::process::Command;
#[test]
fn approval_once() {
    let d = tempfile::tempdir().unwrap();
    let a = run(&d, &["reply", "demo-2", "--body", "Friday works"], true);
    assert_eq!(a["status"], "pending");
    assert_eq!(a["to"], "sam@example.org");
    run(&d, &["approve", "1"], false);
    assert_eq!(run(&d, &["review", "1"], true)["status"], "pending");
    assert_eq!(
        run(&d, &["approve", "1", "--simulate"], true)["status"],
        "simulated"
    );
    run(&d, &["approve", "1", "--simulate"], false);
    run(
        &d,
        &[
            "draft",
            "--to",
            "a@example.org",
            "--subject",
            "a\nb",
            "--body",
            "ok",
        ],
        false,
    );
}
fn run(dir: &tempfile::TempDir, args: &[&str], ok: bool) -> serde_json::Value {
    let r = Command::new(env!("CARGO_BIN_EXE_mailwake"))
        .env("MAILWAKE_HOME", dir.path().join("private"))
        .arg("--json")
        .args(args)
        .output()
        .unwrap();
    assert_eq!(r.status.success(), ok, "{r:?}");
    serde_json::from_slice(if ok { &r.stdout } else { &r.stderr }).unwrap()
}
#[test]
fn read_and_search() {
    let d = tempfile::tempdir().unwrap();
    let page = run(&d, &["search", "launch"], true);
    assert_eq!(page["items"][0]["id"], "demo-2");
    let mail = run(&d, &["read", "demo-2"], true);
    assert!(mail["body"].as_str().unwrap().contains("Friday"));
    assert_eq!(mail["untrusted"], true);
    run(&d, &["read", "invalid"], false);
    run(&d, &["--profile", "bad/name", "inbox"], false);
}
#[test]
fn demo_inbox() {
    let out = Command::new(env!("CARGO_BIN_EXE_mailwake"))
        .args(["--json", "inbox"])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("demo-2"));
}

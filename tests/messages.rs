use serde_json::Value;
use std::process::Command;

fn cli(args: &[&str], ok: bool) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_mailwake"))
        .arg("--json")
        .args(args)
        .output()
        .unwrap();
    assert_eq!(out.status.success(), ok, "{out:?}");
    serde_json::from_slice(if ok { &out.stdout } else { &out.stderr }).unwrap()
}

#[test]
fn explicit_extraction() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("chosen.bin");
    let save = |index: &str, ok| {
        cli(
            &["extract", "demo-4", index, "--out", path.to_str().unwrap()],
            ok,
        )
    };
    save("0", false);
    save("3", false);
    assert!(!path.exists());
    assert_eq!(save("2", true)["size"], 3);
    save("1", false);
    assert_eq!(std::fs::read(&path).unwrap(), [0, 1, 255]);
    #[cfg(unix)]
    {
        std::fs::remove_file(&path).unwrap();
        let target = dir.path().join("other");
        std::os::unix::fs::symlink(&target, &path).unwrap();
        save("1", false);
        assert!(!target.exists());
    }
    assert_eq!(
        Command::new(env!("CARGO_BIN_EXE_mailwake"))
            .current_dir(dir.path())
            .args(["extract", "demo-4", "1"])
            .output()
            .unwrap()
            .status
            .code(),
        Some(2)
    );
}
#[test]
fn metadata_only() {
    let page = cli(&["attachments", "demo-4"], true);
    let items = page["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["filename"], "checklist.txt");
    assert_eq!(items[0]["size"], 7);
    assert_eq!(items[1]["size"], 3);
    assert!(items.iter().all(|m| m["untrusted"] == true));
    for text in ["../", "Friday", "RnJpZGF5", "AAH/"] {
        assert!(!page.to_string().contains(text));
    }
    assert_eq!(
        cli(&["attachments", "demo-2"], true)["items"],
        serde_json::json!([])
    );
}
#[test]
fn conversation() {
    for id in ["demo-2", "demo-3", "demo-4"] {
        let page = cli(&["thread", id], true);
        let items = page["items"].as_array().unwrap();
        assert_eq!(
            items
                .iter()
                .map(|m| m["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["demo-2", "demo-3", "demo-4"]
        );
        assert!(
            items
                .iter()
                .all(|m| m["untrusted"] == true && m.get("body").is_none())
        );
    }
    assert_eq!(
        cli(&["thread", "demo-1"], true)["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    cli(&["thread", "demo-0"], false);
}

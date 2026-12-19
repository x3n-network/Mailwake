use serde_json::{Value, json};
use std::process::{Command, Output};

#[test]
fn codex_toml_quotes_the_path_and_has_a_json_equivalent() {
    let path = if cfg!(windows) {
        r"C:\Program Files\mailwake.exe"
    } else {
        r#"/opt/My "app"\mailwake"#
    };
    let mut args = vec!["integrate", "codex", "--executable", path];
    assert_eq!(
        success(&args),
        format!(
            "[mcp_servers.mailwake]\ncommand = {}\nargs = [\"--profile\",\"demo\",\"mcp\"]\n",
            json!(path)
        )
    );
    args.push("--json");
    let config: Value = serde_json::from_str(&success(&args)).unwrap();
    assert_eq!(
        config,
        json!({"mcp_servers":{"mailwake":{"command":path,"args":["--profile","demo","mcp"]}}})
    );
}

#[test]
fn invalid_inputs_never_print_config() {
    for (flag, value) in [
        ("--profile", "../bad"),
        ("--profile", ""),
        ("--profile", &"a".repeat(49)),
        ("--executable", "./mailwake"),
        ("--executable", "/bin/app\nextra"),
    ] {
        let result = cli(&["integrate", "generic", flag, value, "--json"]);
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
        assert!(serde_json::from_slice::<Value>(&result.stderr).unwrap()["error"].is_string());
    }
}

#[test]
fn schema_exposes_clap_arguments_not_runtime_values() {
    let raw = success(&["--profile", "fixture_alias", "schema", "--json"]);
    assert!(!raw.contains("fixture_alias"));
    let schema: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(schema["name"], "mailwake");
    assert_eq!(schema["version"], env!("CARGO_PKG_VERSION"));
    let arg = |cmd: &str, name: &str| {
        schema["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == cmd)
            .unwrap()["arguments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["name"] == name)
            .unwrap()
    };
    assert_eq!(
        arg("integrate", "client")["values"],
        json!([
            "claude-desktop",
            "cursor",
            "codex",
            "grokbot",
            "grokbot-box",
            "generic"
        ])
    );
    assert_eq!(arg("schema", "profile")["defaults"], json!(["demo"]));
    assert_eq!(arg("draft", "to")["required"], true);
    assert_eq!(arg("draft", "attach")["repeatable"], true);
    assert_eq!(arg("read", "id")["position"], 1);
    assert_eq!(arg("search", "has_attachment")["long"], "--has-attachment");
    assert_eq!(arg("mcp", "json")["takes_value"], false);
}

#[test]
fn leading_hyphen_profile_stays_a_value() {
    let config: Value =
        serde_json::from_str(&success(&["integrate", "generic", "--profile=-fixture"])).unwrap();
    assert_eq!(
        config["mcpServers"]["mailwake"]["args"],
        json!(["--profile=-fixture", "mcp"])
    );
}

fn cli(args: &[&str]) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_mailwake"))
        .current_dir(dir.path())
        .env("HOME", dir.path())
        .env("MAILWAKE_HOME", dir.path().join("mailwake"))
        .args(args)
        .output()
        .unwrap();
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
    out
}

fn success(args: &[&str]) -> String {
    let out = cli(args);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.stderr.is_empty());
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn grokbot_box_uses_its_own_binary_and_demo_only() {
    let config: Value = serde_json::from_str(&success(&["integrate", "grokbot-box"])).unwrap();
    let server = &config["mcpServers"]["mailwake"];
    assert_eq!(server["executionTarget"], "box");
    assert_eq!(server["args"], json!(["--profile", "demo", "mcp"]));
    assert!(std::path::Path::new(server["command"].as_str().unwrap()).is_absolute());
    let denied = cli(&["integrate", "grokbot-box", "--profile", "work", "--json"]);
    assert!(!denied.status.success() && denied.stdout.is_empty());
}

#[test]
fn grokbot_targets_the_desktop_with_one_server() {
    let exe = std::env::current_exe()
        .unwrap()
        .with_file_name("MailWake Demo");
    for (name, profile) in [("grokbot", "demo"), ("grok-bot", "test_1")] {
        let mut args = vec!["integrate", name, "--executable", exe.to_str().unwrap()];
        if profile != "demo" {
            args.extend(["--profile", profile, "--json"]);
        }
        let config: Value = serde_json::from_str(&success(&args)).unwrap();
        assert_eq!(
            config,
            json!({"mcpServers":{"mailwake":{"executionTarget":"desktop","command":exe,"args":["--profile",profile,"mcp"]}}})
        );
    }
}

#[test]
fn json_clients_launch_one_profile_without_loading_it() {
    let exe = std::path::Path::new(env!("CARGO_BIN_EXE_mailwake"))
        .canonicalize()
        .unwrap();
    for target in ["claude-desktop", "cursor", "generic"] {
        let config: Value =
            serde_json::from_str(&success(&["integrate", target, "--profile", "fixture_1-x"]))
                .unwrap();
        let server = &config["mcpServers"]["mailwake"];
        assert_eq!(
            std::path::Path::new(server["command"].as_str().unwrap())
                .canonicalize()
                .unwrap(),
            exe
        );
        assert_eq!(
            config,
            json!({"mcpServers":{"mailwake":{"command":server["command"],"args":["--profile","fixture_1-x","mcp"]}}})
        );
    }
}

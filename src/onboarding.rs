use anyhow::{Context, Result, ensure};
use clap::{ArgAction, CommandFactory, Subcommand, ValueEnum};
use serde_json::{Value, json};
use std::path::PathBuf;

#[derive(Subcommand)]
pub enum Command {
    /// Describe CLI commands and arguments as JSON
    Schema,
    /// Print MCP configuration without loading accounts or editing files
    #[command(
        after_help = "Grok Bot: generate grokbot-box on the bot computer (demo only), or grokbot on your desktop. Review shared bot access before adding the JSON in the MCP server editor. See INTEGRATIONS.md. No registration is needed for direct stdio tests."
    )]
    Integrate {
        /// MCP client to generate configuration for
        #[arg(value_enum)]
        client: Client,
        /// Absolute path to MailWake (defaults to the running executable)
        #[arg(long)]
        executable: Option<PathBuf>,
        /// Registered agent name only; inject MAILWAKE_AGENT_TOKEN privately at launch
        #[arg(long)]
        agent: Option<String>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Client {
    ClaudeDesktop,
    Cursor,
    Codex,
    /// Grok Bot desktop app, using the local computer rather than a remote box
    #[value(name = "grokbot", alias = "grok-bot")]
    GrokBot,
    /// Run the demo on Grok Bot's own computer
    #[value(name = "grokbot-box")]
    GrokBotBox,
    #[value(alias = "json")]
    Generic,
}

pub(super) fn demo_setup(compact: bool) -> Result<Value> {
    use super::{Account, Action};
    let demo = Account::load("demo".into())?;
    let page = demo.run(Action::Inbox {
        limit: 1,
        before: None,
    })?;
    let id = page["items"][0]["id"]
        .as_str()
        .context("demo inbox is empty")?;
    let message = demo.run(Action::Read {
        id: id.into(),
        full: false,
        view: Default::default(),
    })?;
    ensure!(
        message["id"] == id && message["body"].as_str().is_some_and(|s| !s.is_empty()),
        "demo read failed"
    );
    let attachments = message["attachments"]
        .as_u64()
        .context("missing demo attachment count")?;
    let steps = [
        "mailwake --profile demo inbox".to_string(),
        format!("mailwake --profile demo read {id}"),
        format!("mailwake --profile demo attachments {id}"),
        "mailwake --profile demo integrate --help".to_string(),
    ];
    if compact {
        return Ok(json!({"profile":"demo", "offline":true,
            "first_read":{"id":id,"attachments":attachments,"untrusted":true},
            "next_steps":steps}));
    }
    println!("Offline demo: read {id} from the synthetic inbox ({attachments} attachments).");
    println!("No account connected, agent enrolled or settings changed.\n");
    println!("Explore the inbox and inspect attachment details without saving files:");
    for step in &steps[..3] {
        println!("  {step}");
    }
    println!("\nPreview integration options:\n  {}", steps[3]);
    println!(
        "Start with a readonly agent for triage. An assistant can also queue drafts for human approval."
    );
    Ok(Value::Null)
}

fn describe(command: &clap::Command) -> Value {
    let arguments = command.get_arguments().filter(|arg| !arg.is_hide_set()).map(|arg| {
        json!({
            "name": arg.get_id().as_str(),
            "long": arg.get_long().map(|s| format!("--{s}")),
            "short": arg.get_short().map(|s| format!("-{s}")),
            "position": arg.get_index(),
            "help": arg.get_help().map(ToString::to_string),
            "required": arg.is_required_set(),
            "global": arg.is_global_set(),
            "takes_value": arg.get_action().takes_values(),
            "repeatable": matches!(arg.get_action(), ArgAction::Append | ArgAction::Count),
            "defaults": arg.get_default_values().iter().map(|v| v.to_string_lossy()).collect::<Vec<_>>(),
            "values": arg.get_possible_values().iter().filter(|v| !v.is_hide_set()).map(|v| v.get_name()).collect::<Vec<_>>(),
        })
    }).collect::<Vec<_>>();
    json!({
        "name": command.get_name(),
        "version": command.get_version(),
        "about": command.get_about().map(ToString::to_string),
        "arguments": arguments,
        "commands": command.get_subcommands().filter(|c| !c.is_hide_set()).map(describe).collect::<Vec<_>>(),
    })
}

impl Command {
    pub fn run(&self, profile: &str, as_json: bool) -> Result<Value> {
        match self {
            Self::Schema => {
                let mut root = crate::Cli::command();
                root.build();
                Ok(describe(&root))
            }
            Self::Integrate {
                client,
                executable,
                agent,
            } => {
                let path = match executable {
                    Some(path) => path.clone(),
                    None => std::env::current_exe()?,
                };
                ensure!(path.is_absolute(), "expected an absolute executable path");
                let command = path.to_str().context("expected a UTF-8 executable path")?;
                ensure!(
                    !command.contains(char::is_control),
                    "invalid executable path"
                );
                let mut args = if profile.starts_with('-') {
                    json!([format!("--profile={profile}"), "mcp"])
                } else {
                    json!(["--profile", profile, "mcp"])
                };
                if let Some(name) = agent {
                    ensure!(super::agents::valid_name(name), "invalid agent name");
                    args.as_array_mut()
                        .expect("argument array")
                        .extend([json!("--agent"), json!(name)]);
                }
                match client {
                    Client::Codex if !as_json => {
                        // For control-free strings, JSON quoting also produces TOML basic strings.
                        println!(
                            "[mcp_servers.mailwake]\ncommand = {}\nargs = {}",
                            json!(command),
                            args
                        );
                        Ok(Value::Null)
                    }
                    Client::Codex => {
                        Ok(json!({"mcp_servers":{"mailwake":{"command":command,"args":args}}}))
                    }
                    Client::GrokBot | Client::GrokBotBox => {
                        let target = if matches!(client, Client::GrokBotBox) {
                            ensure!(profile == "demo", "grokbot-box requires the demo profile");
                            "box"
                        } else {
                            "desktop"
                        };
                        Ok(json!({"mcpServers":{"mailwake":{
                            "executionTarget":target, "command":command, "args":args
                        }}}))
                    }
                    Client::ClaudeDesktop | Client::Cursor | Client::Generic => {
                        Ok(json!({"mcpServers":{"mailwake":{"command":command,"args":args}}}))
                    }
                }
            }
        }
    }
}

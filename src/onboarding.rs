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
            Self::Integrate { client, executable } => {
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
                let args = if profile.starts_with('-') {
                    json!([format!("--profile={profile}"), "mcp"])
                } else {
                    json!(["--profile", profile, "mcp"])
                };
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

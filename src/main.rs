use anyhow::{Context, Result, anyhow, ensure};
use clap::{Parser, Subcommand};
use serde_json::{Value, json};
use std::io::{self, IsTerminal};
mod accounts;
mod agents;
mod briefing;
mod drafts;
mod inbox;
mod mcp;
mod mobile;
mod oauth;
mod onboarding;
mod policy;
#[derive(Parser)]
#[command(version, about = "MailWake | Local mail for agents and terminals")]
struct Cli {
    /// Print compact JSON and machine-readable usage errors
    #[arg(long, global = true)]
    json: bool,
    /// Local account alias; demo uses synthetic mail
    #[arg(long, global = true, default_value = "demo")]
    profile: String,
    #[command(subcommand)]
    command: Action,
}
fn literal_body(text: String, hint: &str) -> Result<String> {
    let s = text.trim();
    ensure!(
        s != "-"
            && !(s.starts_with('@')
                && !s.contains(char::is_whitespace)
                && s.contains(['.', '/', '\\'])),
        "expected message text; {hint}"
    );
    Ok(text)
}
#[derive(clap::Args)]
struct BodyInput {
    /// Literal message text
    #[arg(long, conflicts_with = "body_file")]
    body: Option<String>,
    /// Read UTF-8 text from a file or - for stdin (65536 bytes maximum)
    #[arg(long)]
    body_file: Option<std::path::PathBuf>,
}
impl BodyInput {
    fn read(self, optional: bool) -> Result<String> {
        use std::io::Read;
        if let Some(path) = self.body_file {
            let reader: Box<dyn Read> = if path.as_os_str() == "-" {
                Box::new(io::stdin())
            } else {
                ensure!(path.is_file(), "expected regular body file");
                Box::new(std::fs::File::open(path).context("cannot open body file")?)
            };
            let mut bytes = Vec::new();
            reader
                .take(65537)
                .read_to_end(&mut bytes)
                .context("cannot read body file")?;
            ensure!(bytes.len() <= 65536, "body exceeds 65536 bytes");
            return String::from_utf8(bytes).context("body must be UTF-8");
        }
        match self.body {
            Some(text) => literal_body(text, "use --body-file PATH or --body-file - for stdin"),
            None if optional => Ok(String::new()),
            None => anyhow::bail!("provide --body TEXT or --body-file PATH"),
        }
    }
}
#[derive(Subcommand)]
enum Action {
    #[command(flatten)]
    Onboarding(onboarding::Command),
    /// Try the offline demo, or connect a named profile using a terminal and OS keyring
    Setup {
        /// Choose a permission preset
        #[arg(long, value_enum)]
        preset: Option<policy::Preset>,
    },
    /// Save a trusted provider plist to the OS keyring without contacting servers
    Import {
        /// Choose a permission preset
        #[arg(long, value_enum)]
        preset: Option<policy::Preset>,
        /// Path to the trusted provider configuration
        #[arg(long)]
        mobileconfig: std::path::PathBuf,
        /// Confirm you trust this provider configuration
        #[arg(long, required = true)]
        trusted: bool,
        /// Allow local pending drafts
        #[arg(long)]
        drafts: bool,
        /// Enable SMTP TLS 465 and local drafts
        #[arg(long)]
        smtp: bool,
    },
    /// List locally registered aliases
    Accounts,
    /// Retire --profile and delete its keyring entry (keeps local drafts)
    Remove {
        /// Confirm removal of this local profile
        #[arg(long, required = true)]
        confirm: bool,
    },
    /// Register a new profile via browser PKCE (see OAUTH.md)
    Oauth {
        /// Mail provider to authorize in the browser
        #[arg(value_enum)]
        provider: oauth::Provider,
        /// Enable SMTP and local drafts
        #[arg(long)]
        smtp: bool,
    },
    /// Inspect effective permissions and check IMAP access without fetching mail
    Doctor {
        /// Only inspect local configuration
        #[arg(long)]
        offline: bool,
    },
    /// Show profile permissions without connecting
    Capabilities,
    /// Apply a JSON file or preset; demo previews presets without saving
    Policy {
        /// Read a policy from this JSON file
        #[arg(long, required_unless_present = "preset", conflicts_with = "preset")]
        file: Option<std::path::PathBuf>,
        /// Choose a permission preset
        #[arg(long, value_enum)]
        preset: Option<policy::Preset>,
    },
    /// Check read-only access without fetching messages or printing account details
    Check {
        /// One-off IMAP check using a trusted provider profile; never install or save it
        #[arg(long)]
        mobileconfig: Option<std::path::PathBuf>,
    },
    #[command(flatten)]
    Mark(inbox::Mark),
    #[command(flatten)]
    Relocate(inbox::Relocate),
    /// List mailbox folders
    Folders,
    /// New message IDs since a cursor, or establish a baseline
    Changes(inbox::Changes),
    /// Wait for one page of new IDs or a timeout, then exit
    Watch(inbox::Watch),
    /// Page through headers in a folder
    Browse {
        /// Folder name as shown by folders
        folder: String,
        /// Maximum results per page (1 to 50)
        #[arg(long, default_value_t = 10, allow_negative_numbers = true, value_parser = page_limit)]
        limit: usize,
        /// Continue with next_before from the previous page
        #[arg(long)]
        before: Option<String>,
    },
    /// Compact header page with unread and flagged counts for this page only
    Digest {
        /// Mailbox folder name
        #[arg(long, default_value = "INBOX")]
        folder: String,
        /// Maximum results per page (1 to 50)
        #[arg(long, default_value_t = 10, allow_negative_numbers = true, value_parser = page_limit)]
        limit: usize,
        /// Continue with next_before from the previous page
        #[arg(long)]
        before: Option<String>,
    },
    /// List newest messages without marking them read
    Inbox {
        /// Maximum results per page (1 to 50)
        #[arg(long, default_value_t = 10, allow_negative_numbers = true, value_parser = page_limit)]
        limit: usize,
        /// Continue with next_before from the previous page
        #[arg(long)]
        before: Option<String>,
    },
    /// List unread inbox messages
    Unread {
        /// Maximum results per page (1 to 50)
        #[arg(long, default_value_t = 10, allow_negative_numbers = true, value_parser = page_limit)]
        limit: usize,
        /// Continue with next_before from the previous page
        #[arg(long)]
        before: Option<String>,
    },
    /// Search sender or subject with optional filters
    Search {
        #[command(flatten)]
        input: inbox::Search,
    },
    /// Read a message by MailWake ID without marking it seen
    Read {
        /// MailWake message ID from inbox, browse or search
        id: String,
        /// Remove the default preview limit; the message size cap still applies
        #[arg(long)]
        full: bool,
        #[command(flatten)]
        view: inbox::ReadView,
    },
    /// Selected message first, then recent related messages; shared body budget
    Context {
        /// MailWake message ID to show first
        id: String,
        /// Shared character budget for message bodies (1 to 65536)
        #[arg(long,allow_negative_numbers=true,default_value_t=4000,value_parser=clap::value_parser!(u32).range(1..=65536))]
        max_chars: u32,
    },
    /// Related same-folder headers in arrival order
    Thread {
        /// MailWake message ID in the conversation
        id: String,
        /// Omit threading identifiers after matching.
        #[arg(long)]
        compact: bool,
    },
    /// List incoming attachment metadata only
    Attachments {
        /// MailWake message ID from inbox, browse or search
        id: String,
    },
    /// Save one incoming attachment to a new file (one-based index)
    Extract {
        /// MailWake message ID containing the attachment
        id: String,
        /// Attachment number from attachments (starts at 1)
        index: usize,
        /// Create a new file at this destination
        #[arg(long, alias = "output")]
        out: std::path::PathBuf,
    },
    #[command(skip)]
    Draft {
        to: String,
        subject: String,
        body: String,
    },
    /// Save a local draft, never send
    #[command(name = "draft")]
    Compose {
        /// Recipient email address
        #[arg(long)]
        to: String,
        /// Message subject
        #[arg(long)]
        subject: String,
        #[command(flatten)]
        body: BodyInput,
        /// Attach a local file snapshot; repeat for multiple files
        #[arg(long)]
        attach: Vec<std::path::PathBuf>,
    },
    #[command(skip)]
    Reply { id: String, body: String },
    /// Prepare a local reply to From
    #[command(name = "reply")]
    ComposeReply {
        /// Attach a local file snapshot; repeat for multiple files
        #[arg(long)]
        attach: Vec<std::path::PathBuf>,
        /// MailWake message ID to reply to
        id: String,
        #[command(flatten)]
        body: BodyInput,
    },
    /// Prepare a pending reply to all recipients
    ReplyAll {
        /// MailWake message ID to reply to
        id: String,
        #[command(flatten)]
        body: BodyInput,
        /// Attach a local file snapshot; repeat for multiple files
        #[arg(long)]
        attach: Vec<std::path::PathBuf>,
    },
    /// Forward text only, without original attachments
    Forward {
        /// MailWake message ID to forward
        id: String,
        /// Recipient email address
        #[arg(long)]
        to: String,
        #[command(flatten)]
        body: BodyInput,
        /// Attach a local file snapshot; repeat for multiple files
        #[arg(long)]
        attach: Vec<std::path::PathBuf>,
    },
    /// List the latest 25 local drafts
    Drafts,
    #[command(skip)]
    McpDrafts { limit: u8, before: Option<i64> },
    /// Show pending drafts awaiting human review, newest first
    Approvals {
        /// Pending drafts per page (1–50)
        #[arg(long, default_value_t = 25, allow_negative_numbers = true, value_parser = clap::value_parser!(u8).range(1..=50))]
        limit: u8,
        /// Continue below this draft ID
        #[arg(long, allow_negative_numbers = true, value_parser = clap::value_parser!(i64).range(1..))]
        before: Option<i64>,
    },
    /// Inspect a saved draft including its body
    Review {
        /// Local draft ID
        id: i64,
        /// Inspect an earlier revision instead of the current one
        #[arg(long)]
        revision: Option<i64>,
    },
    /// List subject and status for each revision, newest first
    History {
        /// Local draft ID
        id: i64,
        /// Continue below this revision number
        #[arg(long, allow_negative_numbers = true, value_parser = clap::value_parser!(i64).range(1..))]
        before: Option<i64>,
    },
    /// Change a pending draft's subject or body without renewing its deadline
    Edit {
        /// Local draft ID
        id: i64,
        /// Current revision from review
        #[arg(long)]
        revision: i64,
        /// Replacement subject
        #[arg(long)]
        subject: Option<String>,
        #[command(flatten)]
        body: BodyInput,
    },
    /// Reject a pending draft permanently
    Reject {
        /// Local draft ID
        id: i64,
        /// Require the revision shown in review
        #[arg(long)]
        revision: Option<i64>,
    },
    /// Confirm and submit a pending draft (offline simulation on demo)
    Approve {
        /// Local draft ID
        id: i64,
        /// Require the revision shown in review
        #[arg(long)]
        revision: Option<i64>,
        /// Required on demo, forbidden on real profiles
        #[arg(long)]
        simulate: bool,
        /// Append once only if your provider does not already save a copy
        #[arg(long, value_name = "FOLDER")]
        save_sent: Option<String>,
    },
    /// Serve a single profile via MCP on stdin/stdout
    Mcp {
        /// Registered agent name; supply its token through MAILWAKE_AGENT_TOKEN
        #[arg(long)]
        agent: Option<String>,
    },
    /// Manage named MCP clients for this profile (trusted operator only)
    #[command(subcommand)]
    Agent(agents::Command),
    /// Manage draft content encryption across all profiles in this home
    #[command(subcommand)]
    Vault(VaultCommand),
}
#[derive(Subcommand)]
enum VaultCommand {
    /// Show whether the local queue uses content encryption
    Status,
    /// Encrypt existing and future draft content using MAILWAKE_VAULT_KEY
    Enable,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Account {
    // Runtime MCP identity must never be loaded from or persisted in a profile.
    #[serde(skip)]
    agent: Option<String>,
    name: String,
    email: String,
    imap: String,
    smtp: Option<String>,
    password: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    oauth: Option<oauth::Grant>,
    write: bool,
}
fn entry(name: &str) -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("network.x3n.mailwake.v1", name)?)
}
fn ask(label: &str) -> Result<String> {
    ensure!(
        io::stdin().is_terminal() && io::stderr().is_terminal(),
        "interactive terminal required"
    );
    eprint!("{label}: ");
    let mut s = String::new();
    io::stdin().read_line(&mut s)?;
    Ok(s.trim().to_owned())
}
fn setup(name: String, preset: Option<policy::Preset>) -> Result<Value> {
    ensure!(name != "demo", "choose --profile NAME (demo is reserved)");
    let key = entry(&name)?;
    ensure!(
        matches!(key.get_password(), Err(keyring::Error::NoEntry)),
        "profile already exists or keyring unavailable"
    );
    let email = ask("Email address")?;
    email.parse::<lettre::Address>()?;
    let imap = ask("IMAP hostname (TLS 993)")?;
    let write = ask("Allow local drafts? [y/N]")? == "y";
    let smtp = if write {
        Some(ask("SMTP hostname (TLS 465); blank disables sending")?).filter(|x| !x.is_empty())
    } else {
        None
    };
    let password = rpassword::prompt_password("App password: ")?;
    let a = Account {
        name,
        email,
        imap,
        smtp,
        password,
        agent: None,
        oauth: None,
        write,
    };
    a.connect()?;
    accounts::register_with_preset(&a, preset)?;
    Ok(json!({"profile":a.name,"imap":"connected","drafts":write}))
}
impl Account {
    fn demo(&self) -> bool {
        self.name == "demo"
    }
    fn load(name: String) -> Result<Self> {
        if name == "demo" {
            return Ok(Self {
                name,
                email: "me@example.org".into(),
                imap: String::new(),
                smtp: None,
                password: String::new(),
                agent: None,
                oauth: None,
                write: true,
            });
        }
        let data = entry(&name)?
            .get_password()
            .map_err(|_| anyhow!("profile unavailable; use --profile NAME setup"))?;
        let a: Self =
            serde_json::from_str(&data).map_err(|_| anyhow!("invalid keyring profile"))?;
        ensure!(a.name == name, "profile mismatch");
        a.validate_oauth()?;
        Ok(a)
    }
    fn run(&self, cmd: Action) -> Result<Value> {
        use Action::*;
        let op = match &cmd {
            Mark(_) => "mark",
            Relocate(_) => "move",
            Extract { .. } => "extract",
            Approve { .. } => "send",
            Draft { .. } | Compose { .. } => "draft",
            Reply { .. } | ComposeReply { .. } | ReplyAll { .. } | Forward { .. } => {
                self.permit("read")?;
                "draft"
            }
            Digest { .. }
            | Inbox { .. }
            | Unread { .. }
            | Search { .. }
            | Browse { .. }
            | Read { .. }
            | Context { .. }
            | Thread { .. }
            | Attachments { .. }
            | Changes(_)
            | Watch(_)
            | Folders
            | Drafts
            | McpDrafts { .. }
            | Approvals { .. }
            | History { .. }
            | Review { .. } => "read",
            Edit { .. } => {
                self.permit("read")?;
                "draft"
            }
            Reject { .. } | Vault(VaultCommand::Enable) => "draft",
            Vault(VaultCommand::Status) => "read",
            Onboarding(_)
            | Mcp { .. }
            | Agent(_)
            | Check { .. }
            | Doctor { .. }
            | Policy { .. }
            | Capabilities
            | Accounts
            | Import { .. }
            | Remove { .. }
            | Setup { .. }
            | Oauth { .. } => return self.dispatch(cmd),
        };
        if let Err(e) = self.permit(op) {
            let _ = self.audit(op, "denied");
            return Err(e);
        }
        self.audit(op, "attempt")?;
        let result = self.dispatch(cmd);
        let _ = self.audit(op, if result.is_ok() { "ok" } else { "error" });
        result
    }
    fn dispatch(&self, cmd: Action) -> Result<Value> {
        match cmd {
            Action::Mcp { agent } => {
                let mut server = self.clone();
                server.agent = agent;
                mcp::serve(server)
            }
            Action::Agent(command) => agents::manage(self, command),
            Action::Vault(command) => self.vault(matches!(command, VaultCommand::Enable)),
            Action::Draft { to, subject, body } => self.save(
                to,
                subject,
                literal_body(
                    body,
                    "pass the message directly in body, not a file reference",
                )?,
                None,
            ),
            Action::Compose {
                to,
                subject,
                body,
                attach,
            } => self.compose(to, subject, body.read(false)?, None, attach),
            Action::Reply { id, body } => self.reply(
                &id,
                literal_body(
                    body,
                    "pass the message directly in body, not a file reference",
                )?,
                vec![],
            ),
            Action::ComposeReply { id, body, attach } => self.reply(&id, body.read(false)?, attach),
            Action::ReplyAll { id, body, attach } => self.reply_all(&id, body.read(false)?, attach),
            Action::Forward {
                id,
                to,
                body,
                attach,
            } => self.forward(&id, to, body.read(true)?, attach),
            Action::Drafts => self.drafts(None),
            Action::McpDrafts { limit, before } => self.mcp_drafts(limit, before),
            Action::Approvals { before, limit } => self.approvals(before, limit),
            Action::Review { id, revision } => self.review(id, revision),
            Action::History { id, before } => self.history(id, before),
            Action::Edit {
                id,
                revision,
                subject,
                body,
            } => self.edit(id, revision, subject, body),

            Action::Mark(cmd) => self.mark(cmd),
            Action::Relocate(cmd) => self.relocate(cmd),
            Action::Folders => self.folders(),
            Action::Changes(input) => self.changes(input),
            Action::Watch(input) => self.watch(input),
            Action::Browse {
                folder,
                limit,
                before,
            } => self.list(&folder, false, limit, before),
            Action::Digest {
                folder,
                limit,
                before,
            } => {
                let mut page = self.list(&folder, false, limit, before)?;
                let items = page["items"].as_array_mut().context("missing headers")?;
                let unread = items.iter().filter(|m| m["unread"] == true).count();
                let flagged = items.iter().filter(|m| m["flagged"] == true).count();
                for item in items {
                    item.as_object_mut()
                        .context("invalid header")?
                        .retain(|k, _| {
                            matches!(
                                k.as_str(),
                                "id" | "from"
                                    | "subject"
                                    | "date"
                                    | "unread"
                                    | "flagged"
                                    | "untrusted"
                            )
                        });
                }
                page["unread_in_page"] = json!(unread);
                page["flagged_in_page"] = json!(flagged);
                page["untrusted"] = json!(true);
                Ok(page)
            }
            Action::Inbox { limit, before } => self.list("INBOX", false, limit, before),
            Action::Unread { limit, before } => self.list("INBOX", true, limit, before),
            Action::Search { input } => {
                let mut page = self.search(input)?;
                page["query_fields"] = json!(["from", "subject"]);
                Ok(page)
            }
            Action::Approve {
                id,
                revision,
                save_sent,
                simulate,
            } => {
                ensure!(
                    simulate == self.demo(),
                    "demo approval requires --simulate; live profiles forbid --simulate"
                );
                self.decide(id, true, save_sent.as_deref(), revision)
            }
            Action::Reject { id, revision } => self.decide(id, false, None, revision),

            Action::Read { id, full, view } => self.read_view(&id, full, &view),
            Action::Check { .. } => {
                if self.demo() {
                    return Ok(json!({"mode":"demo","inbox_nonempty":true,"read_only":true}));
                }
                ensure!(
                    !self.write && self.smtp.is_none(),
                    "check requires a read-only profile"
                );
                let (mut session, _) = self.connect().context("read-only check failed")?;
                let mailbox = session.examine("INBOX").context("cannot examine inbox")?;
                Ok(json!({"mode":"imap","inbox_nonempty":mailbox.exists>0,"read_only":true}))
            }
            Action::Context { id, max_chars } => self.conversation(&id, max_chars as usize),
            Action::Thread { id, compact } => self.thread(&id, compact),
            Action::Attachments { id } => self.attachments(&id),
            Action::Extract { id, index, out } => self.extract(&id, index, &out),
            Action::Capabilities => self.capabilities(),
            Action::Policy {
                file: Some(file), ..
            } => self.set_policy(&file),
            Action::Policy {
                preset: Some(preset),
                ..
            } => self.set_preset(preset),
            Action::Policy { .. } => anyhow::bail!("expected a policy"),
            Action::Doctor { offline } => {
                let caps = self.capabilities().context("cannot inspect local policy")?;
                let offline = offline || self.demo();
                if !offline {
                    self.permit("read")?;
                    self.connect().context("IMAP login check failed")?;
                }
                Ok(
                    json!({"profile":self.name,"offline":offline,"drafts":self.write,
                        "smtp_configured":self.smtp.is_some(),"version":env!("CARGO_PKG_VERSION"),
                        "checks":{"imap":if offline {"not_tested"} else {"connected"},
                        "smtp":"not_tested","policy":"ok"},
                        "effective":{"read":caps["read"],"draft":caps["draft"],"interactive_send":caps["interactive_send"]}
                    }),
                )
            }
            Action::Onboarding(_)
            | Action::Accounts
            | Action::Import { .. }
            | Action::Remove { .. }
            | Action::Setup { .. }
            | Action::Oauth { .. } => unreachable!(),
        }
    }
}
fn execute(cli: Cli) -> Result<Value> {
    ensure!(
        !cli.profile.is_empty()
            && cli.profile.len() <= 48
            && cli
                .profile
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)),
        "invalid profile"
    );
    if matches!(cli.command, Action::Approve { simulate: true, .. }) {
        ensure!(cli.profile == "demo", "--simulate requires demo");
    }
    match &cli.command {
        Action::Onboarding(cmd) => return cmd.run(&cli.profile, cli.json),
        Action::Accounts => return accounts::profiles(),
        Action::Remove { .. } => return accounts::remove(cli.profile),
        Action::Import {
            mobileconfig,
            drafts,
            smtp,
            preset,
            ..
        } => return accounts::import(cli.profile, mobileconfig, *drafts, *smtp, *preset),
        _ => (),
    }
    if let Action::Setup { preset } = cli.command {
        if cli.profile == "demo" && preset.is_none() {
            return onboarding::demo_setup(cli.json);
        }
        return setup(cli.profile, preset);
    }
    if let Action::Check {
        mobileconfig: Some(path),
    } = &cli.command
    {
        ensure!(
            cli.profile == "demo",
            "do not combine --mobileconfig with a named profile"
        );
        return mobile::load(path)?.run(cli.command);
    }
    if let Action::Oauth { provider, smtp } = cli.command {
        return oauth::setup(cli.profile, provider, smtp);
    }
    let account = Account::load(cli.profile)?;
    account.run(cli.command)
}
fn page_limit(raw: &str) -> Result<usize, &'static str> {
    raw.parse()
        .ok()
        .filter(|n| (1..=50).contains(n))
        .ok_or("limit must be 1..50")
}

fn error_code(message: &str) -> &'static str {
    // Only map fixed top-level errors. A nested timeout must never obscure
    // whether a message was already submitted to SMTP.
    match message {
        "invalid profile" => "invalid_profile",
        "profile unavailable; use --profile NAME setup" => "profile_unavailable",
        "invalid keyring profile" | "profile mismatch" => "profile_invalid_data",
        "cannot inspect local policy" => "policy_unavailable",
        "operation denied by profile policy" => "policy_denied",
        "recipient denied" => "recipient_denied",
        "IMAP login check failed" | "read-only check failed" => "imap_check_failed",
        "draft not found" => "draft_not_found",

        drafts::INVALID_REVISION => "invalid_revision",
        "revision not found" => "revision_not_found",
        "draft expired" => "draft_expired",
        "no pending draft" => "draft_not_pending",
        "SMTP outcome uncertain; verify before retrying" => "submission_uncertain",
        "SMTP accepted; local status update failed, do not retry"
        | "SMTP accepted; local draft changed, do not retry" => "accepted_status_error",
        "SMTP accepted; Sent copy failed or uncertain, do not resend or blindly append again" => {
            "accepted_copy_error"
        }
        _ => "operation_failed",
    }
}
fn usage_error(err: &clap::Error) -> &'static str {
    use clap::error::ErrorKind::*;
    // Never echo arbitrary argument values or paths in machine output.
    use clap::error::{ContextKind, ContextValue};
    if matches!(
        err.kind(),
        InvalidValue | ValueValidation | MissingRequiredArgument
    ) {
        let arg = match err.get(ContextKind::InvalidArg) {
            Some(ContextValue::String(s)) => Some(s.as_str()),
            Some(ContextValue::Strings(v)) => v.first().map(String::as_str),
            _ => None,
        };
        // Only return fixed hints, even when the parser quotes sensitive input.
        match arg.and_then(|a| a.split_whitespace().next()) {
            Some("--limit") => return "--limit requires an integer from 1 to 50.",
            Some("--before") => {
                return "Use --before with the next_before value from the previous page (a positive integer for approvals or history).";
            }
            Some("--timeout") => return "--timeout requires an integer from 1 to 300 seconds.",
            Some("--max-chars") => {
                return "--max-chars requires a positive integer; context allows up to 65536.";
            }
            Some("--body") => return "Provide --body TEXT.",
            Some("--body-file") => return "Provide --body-file PATH or --body-file - for stdin.",
            Some("--to") => return "Provide --to ADDRESS.",
            Some("--subject") => return "Provide --subject TEXT.",
            Some("--preset") => {
                return "Choose --preset readonly, assistant, organizer or operator.";
            }
            Some("<ID>") => return "Provide a valid ID from the appropriate message or draft list.",
            _ => (),
        }
    }
    match err.kind() {
        UnknownArgument => "Unknown argument. Check mailwake <command> --help.",
        InvalidSubcommand => "Unknown command. See mailwake --help.",
        MissingRequiredArgument => "Required argument missing. Check mailwake <command> --help.",
        ArgumentConflict => "Conflicting arguments. Check mailwake <command> --help.",
        InvalidValue | ValueValidation => {
            "Invalid argument value. Check mailwake <command> --help."
        }
        _ => "Incorrect arguments. See mailwake --help.",
    }
}
fn main() {
    let cli = Cli::try_parse().unwrap_or_else(|err| {
        if err.use_stderr() && std::env::args_os().any(|arg| arg == "--json") {
            eprintln!(
                "{}",
                json!({"code":"usage","error":usage_error(&err),"retryable":false})
            );
            std::process::exit(2);
        }
        err.exit()
    });
    let compact = cli.json;
    match execute(cli) {
        Ok(Value::Null) => (),
        Ok(v) if compact => println!("{v}"),
        Ok(v) => println!("{v:#}"),
        Err(e) => {
            let message = e.to_string();
            let error = if let Some(changed) = e.downcast_ref::<drafts::DraftChanged>() {
                json!({"error":message,"code":"draft_changed","current_revision":changed.current_revision,"retryable":false})
            } else {
                let hint = match message.as_str() {
                    "invalid UID" => {
                        "Use a MailWake ID from inbox or search, not the Message-ID. For --before, use next_before from the previous page."
                    }
                    _ => &message,
                };
                json!({"error":hint,"code":error_code(&message),"retryable":false})
            };
            eprintln!("{error}");
            std::process::exit(1)
        }
    }
}

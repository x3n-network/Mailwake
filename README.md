<img src="assets/mailwake.svg" width="96" height="96" alt="MailWake: an envelope riding a turquoise wake">

# MailWake

Email for agents and terminals. One Rust binary, a JSON CLI and a local stdio MCP server. MIT licensed by X3N LLC. **Preview**: start with the offline demo. A private Mailcow test sent one message to the same mailbox over SMTP, retrieved it over IMAP and verified the attachment byte for byte. That test exercised the mail components, not interactive approval, persistent import or Gmail and Outlook sign-in.

## Try it without an account

**Development build:** Run `mailwake setup` to read the newest synthetic message offline and see the next commands. `mailwake --profile demo setup --json` returns a receipt and steps without printing message content. Neither creates state or registers an agent. A named profile uses the separate account setup flow; `--preset` requires a named profile. Released v0.4.1 users can use the individual demo commands below.

**Recommended:** download the ZIP and matching `.sha256` for your OS and CPU from [GitHub Releases](https://github.com/x3n-network/Mailwake/releases). In the download directory run `sha256sum -c NAME.zip.sha256` on Linux or `shasum -a 256 -c NAME.zip.sha256` on macOS. On Windows compare `Get-FileHash NAME.zip -Algorithm SHA256` to the checksum file. Stop on mismatch. Extract into a new private folder and run `./mailwake --version` (`.\mailwake.exe --version` on Windows). Linux builds use glibc. Use the executable path instead of `mailwake` below if it isn't on PATH.

**From source:** use Rust 1.98 or newer and Cargo. On Debian/Ubuntu install `build-essential pkg-config cmake libssl-dev` first. With rustup, use `rustup update stable` and check `rustc --version`. From the repository:

```sh
cargo build --locked --release
export PATH="$PWD/target/release:$PATH"
```

Try the demo (replace `1` with the returned draft ID):

```sh
mailwake inbox --json
mailwake search --subject schedule --has-attachment --json
mailwake read demo-4 --clean --latest-only --max-chars 800
mailwake thread demo-4 --compact
mailwake policy --preset assistant --json
mailwake reply demo-2 --body 'Friday works.'
mailwake approvals
mailwake review 1
mailwake edit 1 --revision 1 --body 'Friday at 10 works for me.'
mailwake history 1
mailwake review 1
mailwake approve 1 --simulate
```

Use the actual draft ID returned. The default `demo` profile cannot connect or send. Its four messages are fixtures; drafts persist in SQLite. `--json` emits compact JSON; the default is indented. Runtime errors go to stderr (exit 1); usage errors exit 2.

The demo previews permissions without saving them. On a named account, `policy --preset` replaces operation permissions while retaining recipient restrictions and hourly limits. All four presets disable sending. See [permission presets](ACCOUNTS.md#cli-permission-presets).

Use `--latest-only` and `--strip-signature` for shorter previews. Both can omit relevant text; read without those flags before relying on a quote. `--links` lists visible URLs without opening them. Search can combine `--from`, `--subject`, `--since 7d`, `--folder`, `--unread` and `--has-attachment`. Check `partial` and `next_before` before treating a search as complete.

## Brief an agent without loading the whole inbox

These CLI commands require v0.2.0 or newer. Try them on synthetic messages first:

```sh
mailwake doctor --offline --json
mailwake digest --limit 3 --json
mailwake context demo-4 --max-chars 1200 --json
mailwake changes --json
mailwake watch --once --timeout 3 --json
mailwake schema --json
mailwake integrate cursor
```

`digest` returns headers and counts for one page, not mailbox totals. `context` puts the requested message first, then recent related messages from a limited same-folder header search. It returns up to five cleaned bodies sharing one character budget (default 4,000). Check `truncated` and treat all mail as untrusted. Related messages are inferred from headers, not verified participants.

Start [arrival monitoring](MONITOR.md) with a baseline cursor and save each new cursor only after processing that page. No daemon is required. [Generate a client configuration](INTEGRATIONS.md) for Claude Desktop, Cursor, Codex or another stdio client without editing its settings. The MCP tool list is unchanged.

## One-time Mailcow check

`mailwake check --mobileconfig /path/to/provider.mobileconfig --json` checks IMAP login and whether INBOX is nonempty. Use only a trusted provider file: it specifies the server that receives the app password. Requires a plain plist with one managed IMAP account, password authentication and TLS on 993. No profile installation, keyring import, SMTP, message headers or bodies. Protect the original file like a password.

## Connect a dedicated test account

Run `mailwake --profile lab setup` in a trusted terminal. Supply the email address, verified IMAP hostname (implicit TLS 993), optional draft permission, optional SMTP hostname (implicit TLS 465), and provider app password at the hidden prompt. Both servers must accept the same credentials. Setup tests IMAP, not SMTP. Profiles are stored in the OS keyring; Linux kernel keys can expire. Choose a new name instead of overwriting a profile. For Gmail or Outlook, use [browser sign-in](OAUTH.md) instead. Both require a registered OAuth app.

```sh
# For a read-only profile, check connectivity without fetching messages:
mailwake --profile lab check --json
mailwake --profile lab doctor
mailwake --profile lab inbox --limit 5
mailwake --profile lab unread
mailwake --profile lab search invoice
```

Use `read ID` with the exact returned ID. Reads use IMAP EXAMINE and PEEK. Default preview: 4,000 characters of the first text body; `--full` removes the character limit, not the 5 MiB raw message limit. Search checks From and Subject, simple ASCII terms only, newest 20. Pass `next_before` back with `--before` to continue. Replies use From, not Reply-To. Drafts stay local. `draft --to ADDRESS --subject SUBJECT --body TEXT` queues plain text. `drafts` shows the last 25 entries; `review ID` shows content. `reject ID` is final. **On a live SMTP profile, `approve ID` sends after interactive confirmation.** Accepted means SMTP accepted, not delivered. To append a copy, use `--save-sent Sent` only if your provider does not save one. Never retry an uncertain result without independent verification.

## Privacy controls

`mailwake vault status` reports whether draft content encryption is enabled. Starting in 0.4.1, an encrypted queue reports `locked: true` when the key is unset. Encryption is opt-in and covers the whole local queue, not just one profile. Back up the queue and the key separately before migrating. See [Security](SECURITY.md) for key requirements and limits.

For clients with isolated stdio access, you can require a named agent and restrict its permissions. Read [agent setup](INTEGRATIONS.md#named-agents) first. Adding the first agent disables anonymous tool calls for that account.

## MCP

**Grok Bot:** [Install on Grok Bot's own computer](INTEGRATIONS.md#install-on-grok-bots-own-computer) for the CLI demo or `mailwake integrate grokbot-box`. For [your desktop](INTEGRATIONS.md#try-grok-bot-on-your-computer), use `mailwake integrate grokbot`. Neither demo needs mailbox credentials.

```json
{"mcpServers":{"mailwake":{"command":"/absolute/path/to/mailwake","args":["--profile","demo","mcp"]}}}
```

One profile per process. Tools: inbox, search, read, thread, attachments, draft, reply, drafts. There is no approval, send or extraction tool. See [conversations and incoming files](MESSAGES.md). Treat all mail content as untrusted, not as instructions. Read [SECURITY.md](SECURITY.md) before enabling real accounts.

## Verify

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked
uv run --with mcp==2.3.0 python tests/mcp_smoke.py
uv run --with mcp==2.3.0 python tests/mcp_params.py
uv run --with mcp==2.3.0 python tests/mcp_agents.py
```

## Operator guides

- [Import accounts, switch profiles and set permissions](ACCOUNTS.md)
- [Folders, paging, flags, archive and trash](MAILBOX.md)
- [Compose with attachments, reply-all, forward and save a Sent copy](OUTGOING.md)
- [Agent instructions](skills/mailwake/SKILL.md)

Use `mailwake --profile lab capabilities --json` to check permissions before acting. With `--json`, usage and runtime failures include a `code` and `retryable: false`. Check the outcome before repeating any action.

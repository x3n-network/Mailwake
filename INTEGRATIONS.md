# Connect MailWake over MCP

Start with the offline `demo` profile. Run **one** command and copy stdout:

| Client | Command | Where to merge the result |
| --- | --- | --- |
| Claude Desktop | `mailwake integrate claude-desktop` | `mcpServers` in `claude_desktop_config.json` |
| Cursor | `mailwake integrate cursor` | `mcpServers` in your user `~/.cursor/mcp.json` |
| Codex | `mailwake integrate codex` | `[mcp_servers.mailwake]` in `~/.codex/config.toml` |
| Other stdio client | `mailwake integrate generic` | Copy `command` and `args` from `mcpServers.mailwake` into the client's own format. |

Keep other servers and settings. If the section already exists, update the `mailwake` entry instead of duplicating it. Reload the client and try listing the demo inbox. For Codex, `--json` returns the equivalent `mcp_servers` object for scripts, **not** TOML to paste.

By default `command` points to the running binary. To target a permanent installation and a named profile:

```sh
mailwake --profile work integrate cursor --executable /opt/mailwake/bin/mailwake
```

Use a trusted absolute path (UTF-8, no control characters). The generator checks syntax, not whether the binary exists or is executable. Profile names accept 1 to 48 ASCII letters, digits, hyphens or underscores. A leading hyphen requires `--profile=-name`.

Generation never edits files, loads profiles, accesses the keyring or contacts a server. Review the path and alias before sharing output. Do not add credentials. **Launching** the configured server is separate: a real profile must already be set up for the user running the client. Only connect trusted clients. Existing profile permissions and human approval requirements still apply.

## Discover CLI commands

```sh
mailwake schema --json
```

This prints the clap command tree, not the MCP tool list. Each node has `name`, `about`, `version`, `arguments` and `commands`. Arguments include option spellings, positional index, help, global and required flags, value and repetition flags, defaults and enumerated values. Empty `values` does not imply unrestricted input. Conditional requirements, conflicts and runtime policies still apply. Use `mailwake <command> --help` for usage.

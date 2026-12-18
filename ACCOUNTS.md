# Accounts and local policy

The default `demo` profile simulates actions offline. Select a real profile explicitly on each command. Choose a fresh alias of 1 to 48 ASCII letters, digits, underscores or hyphens. Use a non-identifying alias. Registration, removal and policy changes are CLI operator actions, not MCP tools.

```sh
mailwake --profile work import --trusted --mobileconfig "$PROFILE_PATH"
mailwake accounts --json
mailwake --profile work capabilities --json
mailwake --profile work check
mailwake --profile work inbox
```

`--trusted` means **you verified the source and server names**. MailWake does not authenticate the plist or install system settings. Import accepts one managed IMAP password payload (implicit TLS 993) from a regular plist up to 1 MiB. It stores the account in the OS keyring without contacting the servers. Protect the original file: it may contain plaintext passwords. `check --mobileconfig "$PROFILE_PATH"` without a named profile remains a separate one-off network check, not an import.

Import is read-only by default. At import time add `--drafts` for local drafts or `--smtp` for drafts plus interactive sending. Both require an email login matching EmailAddress if present. SMTP requires an explicit TLS 465 password server, the same username and either a matching outgoing password or the same-password flag. No STARTTLS fallback. Outgoing settings are ignored unless requested. Use `doctor` instead of `check` for writable accounts. Capabilities describe local permissions, not connectivity, provider support or remaining quota.

## CLI permission presets

Preview desired rights offline, without opening the keyring, local registry or a mailbox:

```sh
mailwake --profile demo policy --preset operator --json
```

`desired` shows the requested operations, not demo's simulated capabilities. Nothing changes. With a **named profile**, `policy --preset` saves the change and reports effective capabilities instead.

| Preset | Requested operations |
| --- | --- |
| `readonly` | read |
| `assistant` | read, local drafts, attachment extraction |
| `organizer` | read, mark, move |
| `operator` | read, local drafts, attachment extraction, mark, move |

```sh
mailwake --profile work setup --preset assistant
mailwake --profile archive import --mobileconfig provider.mobileconfig --trusted --drafts --preset organizer
mailwake --profile work policy --preset readonly
mailwake --profile work capabilities
```

Presets replace operation flags, not account settings. They never grant write access or configure SMTP. Drafts, mark and move require a writable account (answer yes to setup's draft prompt or explicitly request `--drafts` or `--smtp` at import). Setup and import report account settings; check `capabilities` for effective rights. **Every preset disables sending**, even on an SMTP account. Existing recipient lists, hourly limits and reservations survive preset changes. To allow sending use a deliberate full file replacement including your restrictions. Choose exactly one of `--preset` and `--file` on `policy`. Without a preset, setup and import retain their original defaults.

## Replace policy

```sh
mailwake --profile work policy --file policy.json
```

Use a private regular JSON file up to 64 KiB. Example:

```json
{
  "read": true, "draft": true, "extract": false,
  "mark": false, "move": false, "send": true,
  "recipients": ["team@example.org"], "hourly_limit": 3
}
```

This **replaces** the policy. Omitted fields revert to defaults: read and extraction enabled, drafts on writable profiles, mark and move off, send on writable SMTP profiles only, ten attempts per rolling hour, unrestricted recipients. Unknown keys are rejected. Extraction requires read; mark and move require a writable profile and explicit permission. Policy cannot provision SMTP or upgrade a read-only profile. Demo policy is fixed.

Every envelope recipient must match an exact, case-sensitive bare address if `recipients` is present. An empty list or zero limit disables sending. The approval gate must reserve one slot per human-approved message before SMTP. SQLite serializes reservations per local database, counting by alias, including failed or uncertain attempts. No automatic retry. Audit records contain only time, operation and status, never addresses, aliases or message content.

## Local state and removal

`accounts` lists aliases registered locally through setup, OAuth, import or a policy update. It does not enumerate the keyring. Missing, unreadable or malformed policy state blocks permission checks and preset updates. Check the data directory and restore lost state before continuing. For a legacy keyring-only account with no prior local policy, initialize it explicitly with `policy --file` using a reviewed, restrictive policy. Stop running clients before `mailwake --profile work remove --confirm`. Removal deletes the keyring item and retires the alias to prevent draft reuse. It does not erase drafts, audit history or source files, revoke provider grants, or cancel in-flight work. Use a new alias for a replacement. Keyring and SQLite changes cannot commit atomically together; check both after an interruption.

Keep the local data directory private and consistent across clients. `accounts/local.sqlite3` under the MailWake local data directory (`MAILWAKE_HOME` if set) holds aliases, policies including allowlisted addresses, reservations and audit data, not passwords. This is local operator policy, not a sandbox: changing homes, deleting state or using another alias can bypass local limits. Protect the directory and policy file from agents with shell access.

# Preview boundaries

Use demo or a disposable test mailbox only. One Mailcow round trip is not a security audit or a provider compatibility guarantee. Do not post mail, account details, logs or secrets in public issues.

The trusted operator controls the executable, OS account, keyring, environment and local data. Only give an agent the fixed MCP endpoint. An agent with shell, terminal automation, keyring or filesystem access as the operator is **not** isolated by the approval prompt. Use a separate OS identity for untrusted workloads. Read-only is application policy, not a provider credential scope.

The profile (including server names) is stored in the platform keyring. Only configure verified provider endpoints. Draft content is unencrypted by default. `vault enable` protects draft payloads and historical subjects and bodies, not metadata. Queue records persist in the local application data directory under `mailwake/queue.sqlite3`, or in `MAILWAKE_HOME` if set. Keep it private; never point it at a shared directory. On Unix, the draft directory must be owner-only (0700). MailWake restricts the queue file to owner access (0600) and refuses symlinks. On Windows, use a folder private to your user. CLI arguments can be recorded in history and process listings. Agent clients may retain mail content. MailWake does not make untrusted content safe to follow.

## Draft vault

Enabling the vault migrates **every profile in the same MailWake home**, including demo. For a trial use a new, disposable `MAILWAKE_HOME` in every process. Selecting `--profile demo` alone does not isolate an existing queue.

1. Stop all clients, including older MCP servers. Back up the whole MailWake home privately. Treat that backup as plaintext.
2. Generate 32 random bytes with a trusted secret manager and store them as standard padded Base64. Keep a separate recovery copy. Inject the string as `MAILWAKE_VAULT_KEY` only into trusted MailWake processes. Never use a password, pass the key as an argument, or put it in chat, a connector file or shell history.
3. Run `mailwake vault status`, then `mailwake vault enable`. Check status again and review existing drafts and history. Keep the same key available for subsequent queue operations. Losing it means losing access to encrypted content. MailWake has no recovery service.

In 0.4.1, `vault status --json` reads queue metadata without creating or updating the queue. With encryption enabled and `MAILWAKE_VAULT_KEY` unset it reports `enabled: true`, `locked: true` and the recorded `cleanup_pending` flag. This does not authenticate the queue or verify its contents. With a supplied key, status verifies the vault proof; an invalid key still fails. `locked: false` means encryption is disabled or the key was verified for this process. Enabling encryption, retrying cleanup and accessing encrypted drafts still require the correct key.

Allow free space for a second copy of the queue. Migration first commits encrypted records, then rebuilds SQLite to remove unused page contents. If interrupted, check `vault status` with the same key. If `cleanup_pending` is true, stop clients and run `vault enable` again with that key. Do not discard the key after a cleanup error. This preview has no disable or rotation command.

Encryption covers the saved message, including recipients and outgoing attachment snapshots, and prior subjects and bodies. It is not whole-database encryption. Profile, sender, draft ID, owner, state, revision and timestamps remain visible. It does not protect data in memory, inherited environments, command output, provider mail, exported files, old backups or filesystem snapshots. Do not rely on migration to securely erase prior copies. Keep disk encryption enabled. Do not run earlier binaries against this home.

## Delivery

Approval reserves the exact pending record before SMTP. Interruption can leave it uncertain. Check provider records before considering a new message. SMTP acceptance is not proof of delivery.

The local policy and activity database (`accounts/local.sqlite3`) is also unencrypted. Both databases use a two-second SQLite busy timeout and reject symlink files. On Unix, both reject hardlinked files and restrict file permissions to 0600. These checks do not isolate processes running as your user.

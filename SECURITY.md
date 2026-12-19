# Preview boundaries

Use demo or a disposable test mailbox only. One Mailcow round trip is not a security audit or a provider compatibility guarantee. Do not post mail, account details, logs or secrets in public issues.

The trusted operator controls the executable, OS account, keyring, environment and local data. Only give an agent the fixed MCP endpoint. An agent with shell, terminal automation, keyring or filesystem access as the operator is **not** isolated by the approval prompt. Use a separate OS identity for untrusted workloads. Read-only is application policy, not a provider credential scope.

The profile (including server names) is stored in the platform keyring. Only configure verified provider endpoints. Draft text and status history persist unencrypted in the local application data directory under `mailwake/queue.sqlite3`, or in `MAILWAKE_HOME` if set. Keep it private; never point it at a shared directory. On Unix, the draft directory must be owner-only (0700). MailWake restricts the queue file to owner access (0600) and refuses symlinks. On Windows, use a folder private to your user. CLI arguments can be recorded in history and process listings. Agent clients may retain mail content. MailWake does not make untrusted content safe to follow.

Approval reserves the exact pending record before SMTP. Interruption can leave it uncertain. Check provider records before considering a new message. SMTP acceptance is not proof of delivery.

The local policy and activity database (`local.sqlite3`) is also unencrypted. Both databases use a two-second SQLite busy timeout and reject symlink files. On Unix, both reject hardlinked files and restrict file permissions to 0600. These checks do not isolate processes running as your user.

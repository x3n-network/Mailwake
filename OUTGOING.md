# Outgoing mail from the CLI

These examples use the default offline demo. Replace `1` with the local draft ID returned by the command. For real mail use the same `--profile NAME` throughout. MCP keeps its single-recipient draft and reply tools; it cannot attach files, reply-all, forward, approve or append.

```sh
mailwake draft --to alex@example.org --subject Notes --body 'For review' --attach notes.txt
mailwake reply demo-2 --body 'Friday works.'
mailwake reply-all demo-4 --body 'Thanks, everyone.' --attach notes.txt
mailwake forward demo-4 --to alex@example.org --body 'FYI'
mailwake drafts
mailwake review 1
mailwake approve 1 --simulate
```

Demo approval requires `--simulate`. Never use that flag on a real account; it fails rather than sending. For multiline text use `--body-file notes.txt` or pipe UTF-8 to `--body-file -` (65,536 bytes maximum). Only use trusted local input. Do not combine with `--body`. A plain mention like `@sam` is valid. Literal `-` and single `@` tokens containing a dot or path separator (such as `@file.txt`) are rejected as ambiguous body arguments. MCP takes message text only and never reads a file.

All four compose commands create local pending drafts. Repeat `--attach PATH` for up to 10 regular files, 5 MiB combined. Use simple ASCII basenames (letters, digits, spaces, dots, underscores, parentheses and hyphens; 150 bytes maximum). Symlink files are rejected. MailWake snapshots bytes in the local SQLite queue, not paths. Snapshots persist after a decision. They are unencrypted by default; see [vault setup](SECURITY.md) for opt-in encryption. Protect its directory. Review shows filename, size and SHA-256, not file contents. Compare against a trusted file before approving. Changing or removing the original has no effect. To change recipients, the parent or attachments, reject the draft and create another.

## Human approval inbox

Run `mailwake approvals` for the newest 25 pending drafts by default. Use `--limit N` (1–50) to change the page size. Pass `--before` the `next_before` ID for older ones. `drafts` still includes completed decisions. These examples assume draft 12 at revision 1:

```sh
mailwake review 12
mailwake edit 12 --revision 1 --body 'Friday works. Can we start at 10?'
mailwake history 12
mailwake review 12 --revision 1
mailwake review 12
mailwake reject 12 --revision 2
```

`edit` accepts `--subject`, `--body` or `--body-file` and requires the current revision. It preserves recipients, parent and stored attachment bytes. `history` lists up to 25 revisions; use `--before` with its next cursor. New `superseded_at` timestamps include milliseconds in UTC. Older entries retain second precision. Use revision numbers for ordering, since timestamps can tie. Prior subjects and bodies remain in SQLite, unencrypted unless you enable the draft vault. Expiration and rejection prevent sending; neither erases data.

New drafts expire seven days after creation in UTC. Editing does not extend the deadline. MailWake records expiration on queue access and checks the deadline again when claiming a decision. A submission already claimed can finish after the deadline. Pre-upgrade drafts start at revision 1 with `expires_at: null` and no automatic deadline. Only `approvals` labels these rows with `deadline_label: "Legacy draft: no deadline"`. An edit or decision on an expired draft returns `draft_expired`. Use only the new binary with the upgraded queue; older clients do not enforce expiration.

Pass `--revision N` to `approve` or `reject` to require a particular version. Without it the command selects the current version. Live approval still requires terminal confirmation. A zero or future expected revision returns `invalid_revision`; review the draft rather than guessing a number. On `draft_changed`, read the numeric `current_revision` and run `mailwake review ID` with the same profile before retrying. MCP cannot list the approval inbox, inspect earlier versions, edit or decide.

`reply` targets From. `reply-all` starts with Reply-To if present, otherwise From, then original To and Cc. It removes the profile address and duplicates case-insensitively, not aliases. The first remaining address becomes To and the rest visible Cc (50 total maximum). It never adds Bcc. Check for unexpected addresses, lists and aliases. `forward` includes the source text and selected header details, not original attachments or HTML formatting. Attach any desired files explicitly. The completed body must fit 65,536 bytes.

## Approval and Sent copies

Real approval shows the message, attachment digests, exact SMTP envelope recipients, optional folder and serialized MIME digest. Treat incoming text and addresses as untrusted. Confirm at a terminal by typing all envelope addresses in order, comma-separated without spaces. The pending row must still match the reviewed data. Demo approval only simulates.

There is **no automatic Sent append**. If your provider does not already save outgoing mail, use this instead of ordinary approval:

```sh
mailwake approve 1 --save-sent Sent
```

Use an existing ASCII IMAP folder name. Specifying a folder when the provider already saves mail can produce duplicates. After SMTP acceptance and a durable `accepted` update, MailWake attempts one IMAP APPEND of the same MIME bytes marked Seen. `accepted` means SMTP accepted the submission, not delivery or successful filing. If filing fails or its outcome is unknown, inspect the mailbox before any manual repair. Do not resend. A crash or ambiguous SMTP result may leave `uncertain`; verify with the provider. Neither state permits another approval.

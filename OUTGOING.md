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

In 0.2.1, demo approval requires `--simulate`. Never use that flag on a real account; it fails rather than sending. For multiline text use `--body-file notes.txt` or pipe UTF-8 to `--body-file -` (65,536 bytes maximum). Only use trusted local input. Do not combine with `--body`. A plain mention like `@sam` is valid. Literal `-` and single `@` tokens containing a dot or path separator (such as `@file.txt`) are rejected as ambiguous body arguments. MCP takes message text only and never reads a file.

All four compose commands create local pending drafts. Repeat `--attach PATH` for up to 10 regular files, 5 MiB combined. Use simple ASCII basenames (letters, digits, spaces, dots, underscores, parentheses and hyphens; 150 bytes maximum). Symlink files are rejected. MailWake snapshots bytes in the local SQLite queue, not paths. The queue is not encrypted and retains snapshots even after a decision. Protect its directory. Review shows filename, size and SHA-256, not file contents. Compare against a trusted file before approving. Changing or removing the original has no effect. To change anything, reject the draft (`mailwake reject 1`) and create another.

`reply` targets From. `reply-all` starts with Reply-To if present, otherwise From, then original To and Cc. It removes the profile address and duplicates case-insensitively, not aliases. The first remaining address becomes To and the rest visible Cc (50 total maximum). It never adds Bcc. Check for unexpected addresses, lists and aliases. `forward` includes the source text and selected header details, not original attachments or HTML formatting. Attach any desired files explicitly. The completed body must fit 65,536 bytes.

## Approval and Sent copies

Real approval shows the message, attachment digests, exact SMTP envelope recipients, optional folder and serialized MIME digest. Treat incoming text and addresses as untrusted. Confirm at a terminal by typing all envelope addresses in order, comma-separated without spaces. The pending row must still match the reviewed data. Demo approval only simulates.

There is **no automatic Sent append**. If your provider does not already save outgoing mail, use this instead of ordinary approval:

```sh
mailwake approve 1 --save-sent Sent
```

Use an existing ASCII IMAP folder name. Specifying a folder when the provider already saves mail can produce duplicates. After SMTP acceptance and a durable `accepted` update, MailWake attempts one IMAP APPEND of the same MIME bytes marked Seen. `accepted` means SMTP accepted the submission, not delivery or successful filing. If filing fails or its outcome is unknown, inspect the mailbox before any manual repair. Do not resend. A crash or ambiguous SMTP result may leave `uncertain`; verify with the provider. Neither state permits another approval.

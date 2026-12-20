# Changelog

## 0.5.0 preview

- Generate named-agent launch arguments with `integrate CLIENT --agent NAME`. Inject secrets separately at launch.
- Filter tool discovery by current agent access. Distinguish readonly permission denials from authentication failures.
- Page operator-only audit events by ID, filter by agent and outcome, and record new UTC timestamps with milliseconds.

- `mailwake setup` now verifies a first offline demo read and suggests next steps. Use `--json` for a machine-readable receipt. Named account setup is unchanged.

- Page through MCP draft summaries with `limit` and `before`. Named assistants can page only through their own drafts. The legacy text array and the CLI `drafts` command are unchanged.

## 0.4.1 preview

- Inspect vault lock and cleanup state without a key or queue updates. A supplied key must still verify for an encrypted queue.
- Return `-32602` for malformed MCP tool arguments and accept an empty search query alongside active filters.
- Report invalid page limits and negative character budgets as usage errors. Distinguish zero and future expected revisions (`invalid_revision`) from stale revisions (`draft_changed`).
- Clarify named-agent launch, audit limits and local storage paths. No new MCP tools or permissions.

## 0.4.0 preview

- Opt in to authenticated encryption for draft content, attachment snapshots and revision text. Queue metadata and audit records remain readable.
- Register named MCP agents with readonly or assistant permissions, revoke access and inspect recent activity. Named assistants list only their own draft summaries. The eight MCP tools still cannot approve or send.
- CLI diagnostics explain invalid pagination values and point invalid UID errors to MailWake message IDs.
- The first agent registration disables anonymous tool use for that account. Stop older clients before upgrading; older versions do not enforce agent permissions.

## 0.3.1 preview

- MCP schemas describe draft CC and attachment metadata, reply headers and attachment search results. Both thread formats have self-contained schemas.
- Invalid MCP arguments get concise guidance without quoting private input.
- `approvals --limit` accepts 1 to 50 entries and defaults to 25. The inbox identifies older drafts without deadlines.
- Expired drafts report `draft_expired`. Revision conflicts include the current revision. New history entries use millisecond precision.
- Native ZIPs include `CHANGELOG.md`.

## 0.3.0 preview

- `approvals` lists pending drafts. Use `edit` to revise the subject or body and `history` to find earlier versions for `review`.
- New drafts expire after seven days. Existing drafts keep their original status and have no deadline. A stale revision cannot be submitted after an intervening edit.
- The new commands are CLI-only. MCP still has eight tools.
- Bounded conversations list omitted message IDs. The MCP schema declares `header_window` and `omitted_ids`. CLI help now describes positional arguments.

## 0.2.2 preview

- Publish output schemas for all eight MCP tools. Keep draft review and approval in the CLI.
- Show how many messages a conversation preview omitted and why it was truncated.
- Accept plain mentions such as `@sam` and give MCP clients text-only input guidance.
- Add CLI option descriptions, specific hints for invalid arguments and Grok Bot registration guidance in `integrate --help`.

## 0.2.1 preview

- Require `approve ID --simulate` on demo. Live profiles reject this flag.
- Reject unexpected arguments across all eight MCP tools. Report the MailWake version, tool hints, limit bounds and structured results. Pass `max_chars` to `thread` for bounded context.
- Accept CLI `--body-file PATH` and `--body-file -`. Avoid duplicate reply prefixes, mark draft times UTC and date every demo message.
- Clarify search scope, message IDs, command help, JSON usage errors and Linux build prerequisites.

## 0.2.0 preview

- Generate MCP configurations for Grok Bot on your desktop or its own computer (demo only), Claude Desktop, Cursor, Codex and other stdio clients. The eight MCP tools still exclude approval and sending.
- Check new arrivals with `changes` or `watch --once`. Use `digest` for headers and `context` for a bounded conversation.
- Inspect the CLI with `schema --json`, run `doctor --offline`, and distinguish more errors by code.
- Limit IMAP and SMTP setup waits and socket I/O, protect both local databases and handle concurrent initialization. Drafts remain unencrypted.

## 0.1.0 preview

- One binary with a JSON CLI, local stdio MCP server and offline demo.
- Named IMAP accounts, keyring storage, Mailcow profile checks and optional Google or Microsoft sign-in.
- Reference-based threads, incoming file metadata and explicit CLI extraction.
- Local draft queue with operator review. Unknown SMTP results stay uncertain instead of triggering automatic resubmission.

This is a preview. See the README for provider coverage and limitations.

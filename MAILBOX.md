# Mailbox CLI

Without `--profile NAME` the CLI uses synthetic demo mail. Try:

```sh
mailwake folders
mailwake browse Archive --limit 5
mailwake inbox --limit 2
mailwake inbox --limit 2 --before demo-3
mailwake search kai --limit 1
mailwake unread --limit 10
mailwake read demo-2
```

`browse`, `inbox`, `unread` and `search` return newest UIDs first. Limits are 1 to 50, default 10 (search 20). When `has_more` is true pass `next_before` as `--before` with the same folder and filters. The boundary is exclusive, not a snapshot. Except for attachment checks, the client searches matching UIDs and fetches only page headers. MCP `inbox` accepts optional `unread: true`; `inbox` and `search` accept optional `limit` and `before`. No mailbox mutations are exposed via MCP.

Copy folder names exactly from `folders`. Treat names and mail as untrusted data. `supported` checks syntax only, not selectability or access. Names must be nonblank printable ASCII server names up to 512 bytes without quotes or backslashes. INBOX is case insensitive. Other folders use exact spelling. Keep IDs opaque: INBOX retains `profile-UIDVALIDITY-UID` and `demo-N`; elsewhere IDs include profile, URL-safe base64 folder, UIDVALIDITY and UID separated by colons. Encoding is not encryption. Use IDs with the same profile. Refresh after folder changes or moves. Reads use PEEK; threads search the same folder.

## Advanced search

```sh
mailwake search --from sam --subject launch --since 7d --unread
mailwake search schedule --since 2026-12-18 --has-attachment --json
mailwake search --folder Archive --limit 5
```

The optional query matches sender OR subject. All other filters combine with AND. Without filters, search lists the folder (default INBOX). Use nonblank printable ASCII substrings up to 200 bytes without double quotes or backslashes. `--since` includes the specified IMAP internal date or later, not the sender's Date header. Use `YYYY-MM-DD` or `1d` through `36500d` counting back from today's UTC date. Demo arrivals are December 15 through 18, 2026 in UID order, with December 18 as today.

MCP `search` accepts the same optional inputs: `query`, `from`, `subject`, `since`, `folder`, `unread`, `has_attachment`, `limit`, `before`. Example: `{"from":"sam","since":"7d","has_attachment":true}`.

`--has-attachment` checks MIME attachments with read-only EXAMINE and BODY.PEEK, without marking mail read or returning bodies. Each call checks up to 10 candidates, stopping at the result limit. It requests at most 5 MiB plus one overflow byte per candidate. `scanned` counts candidates; `skipped` counts oversized or unparseable messages. `partial` means candidates remain or checks were skipped. If `has_more`, continue from `next_before` (last scanned, even on an empty page). More candidates do not guarantee more matches. Skipped messages are not retried by pagination.

## Operator actions

```sh
mailwake mark-read demo-2
mailwake mark-unread demo-2
mailwake flag demo-2
mailwake unflag demo-2
mailwake archive demo-2
mailwake move demo-2 Archive
mailwake trash demo-2
```

Demo simulates without persisting. Trash requires typing `TRASH` in a terminal even on demo. All real changes require interactive confirmation on stdin and stderr. Check the displayed ID and destination first. Archive and trash default to `Archive` and `Trash`; override with `--folder NAME` for an existing provider folder. No automatic special-folder detection. Trash is a move, not permanent deletion; provider retention policies still apply.

Flag changes modify only Seen or Flagged and fetch flags again. Moves require server UID MOVE, not copy/delete or global expunge. The client checks source absence and looks for a unique matching header among newly assigned destination UIDs, returning `destination_id` on success. This is a consistency check, not a guaranteed mapping. Ambiguous matches, changed headers, changed UIDVALIDITY or a UID window over 50 may leave a completed move unverified. Inspect both folders before any retry. No automatic retries.

# New arrivals

```sh
mailwake --profile work changes --folder INBOX --json
mailwake --profile work changes --since "$cursor" --limit 10 --json
mailwake --profile work watch --once --since "$cursor" --timeout 30 --json
```

Start with `changes` without `--since`. It returns `baseline: true`, empty `items` and a `cursor` at UIDNEXT minus one, not old mail. Set `cursor` to the returned string. Use the same profile and folder (default INBOX) each time. Without a cursor, `watch` establishes the same baseline on its first poll before waiting.

Each `items` entry contains only `id`, oldest UID first. Process the entire page before saving its cursor. Pass that cursor to `changes --since` while `has_more` is true, even for an empty page: one search spans at most 4096 UID positions, including gaps. `--limit` is 1 to 50 IDs (default 10). A truncated page advances only to the last returned UID. Retry from the prior cursor on failure; deduplicate by ID if necessary. MailWake does not store the checkpoint.

`watch` requires `--once`. It polls immediately, waits two seconds between polls and exits after one nonempty page or `--timeout` seconds (1 to 300, default 30). A quiet timeout returns success with `timed_out: true` and the last completed cursor. Short waits may allow only the initial poll. A stalled poll at the deadline is an error, not proof of an empty mailbox. No daemon or MCP tool is installed.

Treat cursors as private, opaque positions, not credentials. They encode profile, folder, UIDVALIDITY and UID. Invalid, mismatched, stale or future positions fail. If UIDVALIDITY changes, reconcile the folder separately before taking a new baseline. Each poll rechecks read policy and uses read-only EXAMINE and, when needed, UID SEARCH. No headers, bodies or flags are fetched. A copy or move into the folder can count as new; flag changes, deletions and messages already expunged before polling are not reported.

## Offline demo

```sh
mailwake changes --json
mailwake watch --once --timeout 1 --json
mailwake changes --since v1:demo:SU5CT1g:1:0 --limit 2 --json
```

Demo mail is static. The first command baselines the four existing messages, the second times out quietly, and the last replays from a synthetic starting cursor, returning `demo-1` and `demo-2`. Resume with the returned cursor for the next two IDs.

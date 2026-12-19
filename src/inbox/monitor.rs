use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};

#[derive(clap::Args)]
pub struct Changes {
    /// Mailbox folder name
    #[arg(long, default_value = "INBOX")]
    folder: String,
    /// Cursor from the previous page. Omit to start at the current UIDNEXT.
    #[arg(long, value_name = "CURSOR", value_parser=bounded_cursor)]
    since: Option<String>,
    /// Maximum results per page (1 to 50)
    #[arg(long, allow_negative_numbers=true, default_value_t=10, value_parser=clap::value_parser!(u8).range(1..=50))]
    limit: u8,
}

fn bounded_cursor(raw: &str) -> std::result::Result<String, &'static str> {
    if raw.is_empty() || raw.len() > 768 || !raw.is_ascii() {
        return Err("invalid cursor");
    }
    Ok(raw.to_owned())
}

#[derive(clap::Args)]
pub struct Watch {
    /// Required: no continuous mode.
    #[arg(long, required = true)]
    once: bool,
    /// Maximum seconds to wait.
    #[arg(long, default_value_t=30, value_parser=clap::value_parser!(u64).range(1..=300))]
    timeout: u64,
    #[command(flatten)]
    input: Changes,
}

#[derive(serde::Serialize)]
struct Page {
    cursor: String,
    items: Vec<Value>,
    has_more: bool,
    baseline: bool,
}

impl Account {
    pub fn changes(&self, input: Changes) -> Result<Value> {
        let folder = checked(&input.folder)?;
        let page = self.poll_changes(folder, input.since.as_deref(), input.limit)?;
        self.report(folder, page)
    }

    pub fn watch(&self, watch: Watch) -> Result<Value> {
        use std::time::{Duration, Instant};
        let deadline = Instant::now() + Duration::from_secs(watch.timeout);
        let Changes {
            folder,
            mut since,
            limit,
        } = watch.input;
        let folder = checked(&folder)?;
        loop {
            // IMAP calls are blocking. Bound this CLI invocation even if a server stalls.
            // Only one poll can be in flight; on failure the CLI exits without a cursor.
            let (tx, rx) = std::sync::mpsc::channel();
            let account = self.clone();
            let name = folder.to_owned();
            std::thread::spawn(move || {
                let _ = tx.send(account.poll_changes(&name, since.as_deref(), limit));
            });
            let page = rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .context("watch poll did not complete; keep prior cursor")??;
            if !page.items.is_empty() {
                let mut result = self.report(folder, page)?;
                result["timed_out"] = json!(false);
                return Ok(result);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            std::thread::sleep(remaining.min(Duration::from_secs(2)));
            if Instant::now() >= deadline {
                let mut result = self.report(folder, page)?;
                result["timed_out"] = json!(true);
                return Ok(result);
            }
            since = Some(page.cursor);
        }
    }

    fn report(&self, folder: &str, page: Page) -> Result<Value> {
        let mut result = serde_json::to_value(page)?;
        result["profile"] = json!(self.name);
        result["folder"] = json!(folder);
        result["simulation"] = json!(self.demo());
        result["read_only"] = json!(true);
        Ok(result)
    }

    fn poll_changes(&self, folder: &str, since: Option<&str>, limit: u8) -> Result<Page> {
        self.permit("read")?;
        if self.demo() {
            return self.page(
                folder,
                since,
                limit,
                1,
                demo_len(folder)? as u32,
                |lo, hi| Ok((lo..=hi).collect()),
            );
        }
        let mut s = self.login(self.access()?)?;
        let mailbox = s.examine(folder).context("cannot open folder")?;
        let epoch = mailbox
            .uid_validity
            .filter(|v| *v > 0)
            .context("missing UIDVALIDITY")?;
        let high = mailbox
            .uid_next
            .and_then(|n| n.checked_sub(1))
            .context("missing UIDNEXT")?;
        self.page(folder, since, limit, epoch, high, |lo, hi| {
            let ids = s
                .uid_search(format!("UID {lo}:{hi}"))
                .context("arrival search failed")?;
            Ok(ids.into_iter().collect())
        })
    }

    fn page(
        &self,
        folder: &str,
        since: Option<&str>,
        limit: u8,
        epoch: u32,
        high: u32,
        search: impl FnOnce(u32, u32) -> Result<Vec<u32>>,
    ) -> Result<Page> {
        let prefix = format!("v1:{}:{}:{epoch}:", self.name, B64.encode(folder));
        let after = match since {
            None => high,
            Some(cursor) => {
                let uid = cursor
                    .strip_prefix(&prefix)
                    .and_then(|n| n.parse::<u32>().ok())
                    .context("invalid or stale cursor")?;
                ensure!(
                    uid <= high && cursor == format!("{prefix}{uid}"),
                    "invalid cursor position"
                );
                uid
            }
        };
        // Cap the search itself, even across a very sparse UID space.
        let mut through = high.min(after.saturating_add(4096));
        let mut ids = if after < through {
            search(after + 1, through)?
        } else {
            vec![]
        };
        ensure!(
            ids.iter().all(|&id| after < id && id <= through),
            "unexpected UID"
        );
        ids.sort_unstable();
        ids.dedup();
        if ids.len() > usize::from(limit) {
            ids.truncate(usize::from(limit));
            through = ids[ids.len() - 1];
        }
        let items = ids
            .into_iter()
            .map(|uid| json!({"id":self.scoped(folder,epoch,uid)}))
            .collect();
        Ok(Page {
            cursor: format!("{prefix}{through}"),
            items,
            has_more: through < high,
            baseline: since.is_none(),
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_windows_and_unordered_uids() -> Result<()> {
        let a = Account::load("demo".into())?;
        let baseline = a.page("INBOX", None, 2, 7, 0, |_, _| panic!("baseline searched"))?;
        let gap = a.page("INBOX", Some(&baseline.cursor), 2, 7, 5000, |lo, hi| {
            assert_eq!((lo, hi), (1, 4096));
            Ok(vec![])
        })?;
        assert!(gap.has_more && gap.items.is_empty());
        let page = a.page("INBOX", Some(&gap.cursor), 2, 7, 5000, |lo, hi| {
            assert_eq!((lo, hi), (4097, 5000));
            Ok(vec![4900, 4800, 4100, 4100])
        })?;
        assert_eq!(
            page.items,
            vec![json!({"id":"demo-4100"}), json!({"id":"demo-4800"})]
        );
        assert!(page.has_more);
        let last = a.page("INBOX", Some(&page.cursor), 2, 7, 5001, |lo, hi| {
            assert_eq!((lo, hi), (4801, 5001));
            Ok(vec![5001, 4900])
        })?;
        assert_eq!(
            last.items,
            vec![json!({"id":"demo-4900"}), json!({"id":"demo-5001"})]
        );
        assert!(!last.has_more);
        Ok(())
    }
}

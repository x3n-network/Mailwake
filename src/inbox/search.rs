use super::*;
use mail_parser::DateTime;
use rmcp::schemars;

#[derive(clap::Args, serde::Deserialize, schemars::JsonSchema, Default)]
#[serde(deny_unknown_fields)]
#[group(skip)]
pub struct Search {
    /// Sender or subject substring
    query: Option<String>,
    /// Filter by sender substring
    #[arg(long)]
    from: Option<String>,
    /// Filter by subject substring
    #[arg(long)]
    subject: Option<String>,
    /// Inclusive received date (YYYY-MM-DD or e.g. 7d)
    #[arg(long)]
    since: Option<String>,
    /// Only include unread messages
    #[arg(long)]
    #[serde(default)]
    unread: bool,
    /// Only include messages with attachments
    #[arg(long)]
    #[serde(default)]
    has_attachment: bool,
    /// Mailbox folder name
    #[arg(long)]
    folder: Option<String>,
    /// Maximum results per page (1 to 50)
    #[arg(long, allow_negative_numbers = true, value_parser = crate::page_limit)]
    #[schemars(range(min = 1, max = 50))]
    limit: Option<usize>,
    /// Continue with next_before from the previous page
    #[arg(long)]
    before: Option<String>,
}

#[derive(Default)]
pub(super) struct Criteria {
    query: Option<String>,
    from: Option<String>,
    subject: Option<String>,
    since: Option<DateTime>,
    pub(super) unread: bool,
}
const DAY: i64 = 86400;
const SCAN_LIMIT: usize = 10;
// None means unknown, Some(None) means a verified non-match.
fn inspect(raw: &[u8], id: &str, unread: bool, flagged: bool) -> Result<Option<Option<Value>>> {
    if raw.len() > 5 * 1024 * 1024 {
        return Ok(None);
    }
    let Some(message) = MessageParser::default().parse(raw) else {
        return Ok(None);
    };
    if message.attachments().next().is_none() {
        return Ok(Some(None));
    }
    Ok(Some(Some(parse(raw, id, unread, flagged, None)?)))
}
fn scan(
    count: usize,
    limit: usize,
    mut check: impl FnMut(usize) -> Result<(String, Option<Option<Value>>)>,
) -> Result<Value> {
    let mut items = vec![];
    let mut scanned = 0;
    let mut skipped = 0;
    let mut last = String::new();
    while scanned < count.min(SCAN_LIMIT) && items.len() < limit {
        let (id, result) = check(scanned)?;
        match result {
            None => skipped += 1,
            Some(Some(item)) => items.push(item),
            Some(None) => (),
        }
        last = id;
        scanned += 1;
    }
    let more = scanned < count;
    let mut page = json!({"items":items,"scanned":scanned,"skipped":skipped,"partial":more||skipped>0,"has_more":more});
    if more {
        page["next_before"] = json!(last);
    }
    Ok(page)
}
#[test]
fn scan_advances_without_hits() {
    let page = scan(SCAN_LIMIT + 1, 20, |i| Ok((i.to_string(), Some(None)))).unwrap();
    assert_eq!(page["partial"], true);
    assert_eq!(page["next_before"], (SCAN_LIMIT - 1).to_string());
    let skipped = scan(1, 1, |_| Ok((String::new(), None))).unwrap();
    assert_eq!(skipped["partial"], true);
    assert_eq!(skipped["has_more"], false);
}

fn date(input: &str, today: i64) -> Result<DateTime> {
    const ERROR: &str = "since must be YYYY-MM-DD or 1d..36500d";
    if let Some(n) = input.strip_suffix('d') {
        ensure!(n.bytes().all(|b| b.is_ascii_digit()), ERROR);
        let days = n.parse::<i64>().context(ERROR)?;
        ensure!((1..=36500).contains(&days), ERROR);
        return Ok(DateTime::from_timestamp(today - days * DAY));
    }
    ensure!(
        input.len() == 10
            && input.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }),
        ERROR
    );
    let d = DateTime::parse_rfc3339(&format!("{input}T00:00:00Z")).context(ERROR)?;
    ensure!(
        d.year > 0
            && (1..=12).contains(&d.month)
            && (1..=31).contains(&d.day)
            && DateTime::from_timestamp(d.to_timestamp())
                .to_rfc3339()
                .starts_with(input),
        ERROR
    );
    Ok(d)
}
impl Account {
    pub fn search(&self, input: Search) -> Result<Value> {
        let Search {
            query,
            from,
            subject,
            since,
            unread,
            has_attachment,
            folder,
            limit,
            before,
        } = input;
        let filtered =
            has_attachment || unread || from.is_some() || subject.is_some() || since.is_some();
        let query = query.filter(|q| !filtered || !q.is_empty());
        for term in [&query, &from, &subject].into_iter().flatten() {
            ensure!(
                !term.trim().is_empty()
                    && term.len() <= 200
                    && term.is_ascii()
                    && !term.contains(['"', '\\'])
                    && !term.contains(char::is_control),
                "use simple ASCII search terms"
            );
        }
        let today = if self.demo() {
            DateTime::parse_rfc3339("2026-12-18T00:00:00Z")
                .unwrap()
                .to_timestamp()
        } else {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs() as i64
                / DAY
                * DAY
        };
        let since = since.as_deref().map(|v| date(v, today)).transpose()?;
        let criteria = Criteria {
            query,
            from,
            subject,
            since,
            unread,
        };
        let folder = checked(folder.as_deref().unwrap_or("INBOX"))?;
        let limit = limit.unwrap_or(20);
        if !has_attachment {
            return self.headers(folder, criteria, limit, None, before.as_deref());
        }
        ensure!((1..=50).contains(&limit), "limit must be 1..50");
        let mut page = if self.demo() {
            let candidates = self.headers(folder, criteria, 50, None, before.as_deref())?;
            let items = candidates["items"].as_array().context("missing items")?;
            scan(items.len(), limit, |n| {
                let id = items[n]["id"].as_str().context("missing ID")?;
                let raw = DEMO[self.uid(id, folder, 1)? as usize - 1].as_bytes();
                Ok((
                    id.to_owned(),
                    inspect(raw, id, items[n]["unread"] == true, false)?,
                ))
            })?
        } else {
            let (mut session, epoch) = self.open(folder, self.access()?)?;
            let ids = self.candidates(&mut session, folder, epoch, &criteria, before.as_deref())?;
            scan(ids.len(), limit, |n| {
                let uid = ids[n];
                let id = self.scoped(folder, epoch, uid);
                let rows = session
                    .uid_fetch(uid.to_string(), "(UID FLAGS BODY.PEEK[]<0.5242881>)")
                    .context("attachment search fetch failed")?;
                let row = rows
                    .iter()
                    .find(|r| r.uid == Some(uid))
                    .context("inbox changed; refresh")?;
                let result = inspect(
                    row.body().context("missing body")?,
                    &id,
                    !row.flags().contains(&imap::types::Flag::Seen),
                    row.flags().contains(&imap::types::Flag::Flagged),
                )?;
                Ok((id, result))
            })?
        };
        page["profile"] = json!(self.name);
        page["folder"] = json!(folder);
        Ok(page)
    }
    pub(super) fn candidates(
        &self,
        s: &mut imap::Session<imap::Connection>,
        folder: &str,
        epoch: u32,
        criteria: &Criteria,
        before: Option<&str>,
    ) -> Result<Vec<u32>> {
        let query = criteria.imap();
        let mut ids: Vec<_> = s
            .uid_search(query)
            .context("search failed")?
            .into_iter()
            .collect();
        if let Some(id) = before {
            let cut = self.uid(id, folder, epoch)?;
            ids.retain(|n| *n < cut);
        }
        ids.sort_unstable_by(|a, b| b.cmp(a));
        Ok(ids)
    }
}
impl Criteria {
    pub(super) fn listing(unread: bool) -> Self {
        Self {
            unread,
            ..Default::default()
        }
    }
    pub(super) fn imap(&self) -> String {
        let mut keys = vec![];
        if let Some(q) = &self.query {
            keys.push(format!("OR FROM \"{q}\" SUBJECT \"{q}\""));
        }
        if let Some(q) = &self.from {
            keys.push(format!("FROM \"{q}\""));
        }
        if let Some(q) = &self.subject {
            keys.push(format!("SUBJECT \"{q}\""));
        }
        if self.unread {
            keys.push("UNSEEN".into());
        }
        if let Some(d) = &self.since {
            let month = [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ][d.month as usize - 1];
            keys.push(format!("SINCE {:02}-{month}-{:04}", d.day, d.year));
        }
        if keys.is_empty() {
            "ALL".into()
        } else {
            keys.join(" ")
        }
    }
    pub(super) fn matches(&self, item: &Value, i: usize) -> bool {
        let has = |key: &str, q: &str| {
            item[key]
                .as_str()
                .unwrap_or_default()
                .to_ascii_lowercase()
                .contains(&q.to_ascii_lowercase())
        };
        self.query
            .as_ref()
            .is_none_or(|q| has("from", q) || has("subject", q))
            && self.from.as_ref().is_none_or(|q| has("from", q))
            && self.subject.as_ref().is_none_or(|q| has("subject", q))
            && self.since.as_ref().is_none_or(|d| {
                d.to_timestamp()
                    <= DateTime::parse_rfc3339("2026-12-18T00:00:00Z")
                        .unwrap()
                        .to_timestamp()
                        - (3 - i as i64) * DAY
            })
    }
}

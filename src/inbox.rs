mod actions;
mod clean;
pub(crate) mod transport;
pub use actions::{Mark, Relocate};
pub use clean::ReadView;
mod folders;
mod monitor;
pub use monitor::{Changes, Watch};
mod search;
use super::*;
pub(crate) use folders::checked;
use folders::demo_len;
use mail_parser::MessageParser;
use search::Criteria;
pub use search::Search;
const DEMO: [&str; 4] = [
    "From: Kai <kai@example.org>\r\nSubject: Welcome aboard\r\nDate: 15 Dec 2026 12:00:00 +0000\r\nMessage-ID: <1@example.org>\r\n\r\nThe demo is offline. Try mailwake read demo-2.",
    "From: Sam <sam@example.org>\r\nSubject: Friday launch\r\nDate: 16 Dec 2026 12:00:00 +0000\r\nMessage-ID: <2@example.org>\r\n\r\nCan we move the launch to Friday?",
    "From: Kai <kai@example.org>\r\nSubject: New schedule\r\nDate: 17 Dec 2026 12:00:00 +0000\r\nMessage-ID: <3@example.org>\r\nIn-Reply-To: <2@example.org>\r\n\r\nPlease send the checklist.",
    include_str!("../fixtures/checklist.eml"),
];
fn parse(
    raw: &[u8],
    id: &str,
    unread: bool,
    flagged: bool,
    body: Option<(bool, &ReadView)>,
) -> Result<Value> {
    let m = MessageParser::default()
        .parse(raw)
        .context("invalid message")?;
    let sender = m.from().and_then(|a| a.first()).and_then(|a| a.address());
    let mut out = json!({"id":id,"from":sender,"subject":m.subject().unwrap_or_default(),"date":m.date().map(|x|x.to_rfc3339()),"unread":unread,"flagged":flagged,"untrusted":true});
    out["message_id"] = json!(m.message_id());
    out["references"] = json!(
        m.references()
            .into_iter()
            .flat_map(|ids| ids.iter())
            .collect::<Vec<_>>()
    );
    out["in_reply_to"] = json!(
        m.in_reply_to()
            .into_iter()
            .flat_map(|ids| ids.iter())
            .collect::<Vec<_>>()
    );
    if let Some((full, view)) = body {
        let text = m.body_text(0).unwrap_or_default();
        view.apply(&mut out, text.trim(), full);

        out["attachments"] = json!(m.attachments().count());
    }
    Ok(out)
}
impl Account {
    pub fn connect(&self) -> Result<(imap::Session<imap::Connection>, u32)> {
        self.connect_with(self.access()?)
    }
    pub(crate) fn connect_with(
        &self,
        token: Option<String>,
    ) -> Result<(imap::Session<imap::Connection>, u32)> {
        self.open("INBOX", token)
    }
    fn login(&self, token: Option<String>) -> Result<imap::Session<imap::Connection>> {
        let c = transport::imap(&self.imap).context("IMAP TLS connection failed")?;
        let s = if let Some(token) = token {
            c.authenticate("XOAUTH2", &oauth::Xoauth(&self.email, &token))
        } else {
            c.login(&self.email, &self.password)
        }
        .map_err(|_| anyhow!("IMAP login failed"))?;
        Ok(s)
    }
    pub(crate) fn open(
        &self,
        folder: &str,
        token: Option<String>,
    ) -> Result<(imap::Session<imap::Connection>, u32)> {
        let mut s = self.login(token)?;
        let epoch = s
            .examine(folder)
            .context("cannot open folder")?
            .uid_validity
            .context("missing UIDVALIDITY")?;
        Ok((s, epoch))
    }
    pub fn list(
        &self,
        folder: &str,
        unread: bool,
        limit: usize,
        before: Option<String>,
    ) -> Result<Value> {
        self.headers(
            checked(folder)?,
            Criteria::listing(unread),
            limit,
            None,
            before.as_deref(),
        )
    }
    pub fn thread(&self, id: &str, compact: bool) -> Result<Value> {
        let mut page = self.headers(
            &self.folder_for(id)?,
            Criteria::default(),
            50,
            Some(id),
            None,
        )?;
        let items = page["items"].as_array_mut().context("missing items")?;
        let seed = items
            .iter()
            .position(|m| m["id"] == id)
            .context("message not found")?;
        let mut selected = vec![false; items.len()];
        selected[seed] = true;
        let mut known = std::collections::HashSet::new();
        loop {
            let before = known.len();
            for (item, include) in items.iter().zip(&mut selected) {
                let mut keys = std::iter::once(&item["message_id"])
                    .chain(item["references"].as_array().into_iter().flatten())
                    .chain(item["in_reply_to"].as_array().into_iter().flatten())
                    .filter_map(Value::as_str)
                    .filter(|k| !k.is_empty());
                if *include || keys.clone().any(|k| known.contains(k)) {
                    *include = true;
                    known.extend(keys.by_ref());
                }
            }
            if known.len() == before {
                break;
            }
        }
        let mut keep = selected.into_iter();
        items.retain(|_| keep.next().unwrap_or(false));
        items.reverse();
        if compact {
            for item in items.iter_mut().filter_map(Value::as_object_mut) {
                item.remove("message_id");
                item.remove("references");
                item.remove("in_reply_to");
            }
        }
        page["id"] = json!(id);
        page["untrusted"] = json!(true);
        Ok(page)
    }
    fn headers(
        &self,
        folder: &str,
        criteria: Criteria,
        limit: usize,
        anchor: Option<&str>,
        before: Option<&str>,
    ) -> Result<Value> {
        ensure!((1..=50).contains(&limit), "limit must be 1..50");
        let mut items = vec![];
        let more;
        if self.demo() {
            let len = demo_len(folder)?;
            let end = before
                .map(|id| self.uid(id, folder, 1).map(|u| u as usize - 1))
                .transpose()?
                .unwrap_or(len)
                .min(len);
            for (i, msg) in DEMO[..end].iter().enumerate().rev() {
                if criteria.unread && i != 1 {
                    continue;
                }
                let item = parse(
                    msg.as_bytes(),
                    &self.scoped(folder, 1, i as u32 + 1),
                    i == 1,
                    false,
                    None,
                )?;
                if criteria.matches(&item, i) {
                    items.push(item)
                }
            }
            more = items.len() > limit;
            items.truncate(limit)
        } else {
            let (mut s, epoch) = self.open(folder, self.access()?)?;
            let mut ids = self.candidates(&mut s, folder, epoch, &criteria, before)?;
            more = ids.len() > limit;
            ids.truncate(limit);
            if let Some(id) = anchor {
                let uid = self.uid(id, folder, epoch)?;
                if !ids.contains(&uid) {
                    ids.push(uid);
                }
            }
            if !ids.is_empty() {
                let set = ids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
                let rows = s
                    .uid_fetch(set, "(UID FLAGS BODY.PEEK[HEADER])")
                    .context("header fetch failed")?;
                for uid in ids {
                    let row = rows
                        .iter()
                        .find(|r| r.uid == Some(uid))
                        .context("inbox changed; refresh")?;
                    items.push(parse(
                        row.header().context("missing header")?,
                        &self.scoped(folder, epoch, uid),
                        !row.flags().contains(&imap::types::Flag::Seen),
                        row.flags().contains(&imap::types::Flag::Flagged),
                        None,
                    )?);
                }
            }
        }
        let mut out = json!({"profile":self.name,"folder":folder,"items":items,"has_more":more});
        if more && anchor.is_none() {
            out["next_before"] = out["items"][limit - 1]["id"].clone();
        }
        Ok(out)
    }
    pub fn extract(&self, id: &str, index: usize, out: &std::path::Path) -> Result<Value> {
        use std::io::Write;
        ensure!(index > 0, "attachment indices start at 1");
        let (raw, _, _) = self.fetch(id)?;
        let mail = MessageParser::default()
            .parse(&raw)
            .context("invalid message")?;
        let part = mail
            .attachments()
            .nth(index - 1)
            .context("attachment not found")?;
        let (bytes, problems) = part.decoded_checked();
        ensure!(problems.is_empty(), "invalid attachment transfer encoding");
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(out)
            .context("cannot create output file; choose a new path")?;
        file.write_all(&bytes)
            .context("write failed; output may be incomplete")?;
        Ok(
            json!({"profile":self.name,"id":id,"index":index,"size":bytes.len(),"path":out.to_string_lossy(),"untrusted":true}),
        )
    }
    pub fn attachments(&self, id: &str) -> Result<Value> {
        let (raw, _, _) = self.fetch(id)?;
        let mail = MessageParser::default()
            .parse(&raw)
            .context("invalid message")?;
        let items: Vec<_> = mail.attachments().enumerate().map(|(i,part)| {
            let index=i+1;
            let name:String=part.attachment_name().unwrap_or_default().rsplit(['/', '\\']).next().unwrap_or_default()
                .chars().take(120).map(|c| if c.is_ascii_alphanumeric() || "._-".contains(c) {c} else {'_'}).collect();
            let filename=name.trim_matches(['.', '-']);
            let filename=if filename.is_empty(){format!("attachment-{index}")}else{filename.to_owned()};
            let mime=part.content_type().and_then(|ct|ct.subtype().map(|sub|format!("{}/{sub}",ct.ctype()))).unwrap_or_else(||"application/octet-stream".into());
            json!({"index":index,"filename":filename,"content_type":mime,"size":part.decoded_len(),"untrusted":true})
        }).collect();
        Ok(json!({"profile":self.name,"id":id,"items":items,"untrusted":true}))
    }
    pub fn read(&self, id: &str, full: bool) -> Result<Value> {
        self.read_view(id, full, &ReadView::default())
    }
    pub fn read_view(&self, id: &str, full: bool, view: &ReadView) -> Result<Value> {
        let (raw, unread, flagged) = self.fetch(id)?;
        parse(&raw, id, unread, flagged, Some((full, view)))
    }
    fn fetch(&self, id: &str) -> Result<(Vec<u8>, bool, bool)> {
        let name = self.folder_for(id)?;
        let folder = name.as_str();
        if self.demo() {
            let i = self.uid(id, folder, 1)? as usize - 1;
            ensure!(i < demo_len(folder)?, "message not found");
            return Ok((DEMO[i].as_bytes().to_vec(), i == 1, false));
        }
        let (mut s, epoch) = self.open(folder, self.access()?)?;
        let uid = self.uid(id, folder, epoch)?;
        let rows = s
            .uid_fetch(uid.to_string(), "(UID FLAGS BODY.PEEK[]<0.5242881>)")
            .context("fetch failed")?;
        let row = rows
            .iter()
            .find(|r| r.uid == Some(uid))
            .context("message not found")?;
        let raw = row.body().context("missing body")?;
        ensure!(raw.len() <= 5242880, "message exceeds 5 MiB");
        Ok((
            raw.to_vec(),
            !row.flags().contains(&imap::types::Flag::Seen),
            row.flags().contains(&imap::types::Flag::Flagged),
        ))
    }
}

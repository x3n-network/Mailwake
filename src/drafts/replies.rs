fn reply_subject(s: &str) -> String {
    if s.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("re:")) {
        s.to_owned()
    } else {
        format!("Re: {s}")
    }
}
use super::*;
use std::path::PathBuf;
#[test]
fn reply_all_scoped_id() -> Result<()> {
    let mut account = Account::load("demo".into())?;
    account.name = "work".into();
    let id = "work:QXJjaGl2ZQ:42:17";
    let open = |folder: &str| Ok((folder.to_owned(), 42));
    assert_eq!(account.reply_target(id, open)?, ("Archive".into(), 17));
    assert_eq!(
        account.reply_target("work-42-17", open)?,
        ("INBOX".into(), 17)
    );
    assert!(account.reply_target(id, |_| Ok(((), 43))).is_err());
    assert!(
        account
            .reply_target("other:QXJjaGl2ZQ:42:17", open)
            .is_err()
    );
    Ok(())
}

impl Account {
    pub fn reply(&self, id: &str, body: String, attach: Vec<PathBuf>) -> Result<Value> {
        let m = self.read(id, false)?;
        self.compose(
            m["from"].as_str().context("no sender")?.into(),
            reply_subject(m["subject"].as_str().unwrap_or_default()),
            body,
            m["message_id"].as_str().map(String::from),
            attach,
        )
    }

    pub fn forward(
        &self,
        id: &str,
        to: String,
        body: String,
        attach: Vec<PathBuf>,
    ) -> Result<Value> {
        let m = self.read(id, true)?;
        let subject = m["subject"].as_str().unwrap_or_default();
        let body = format!(
            "{body}\n\n-------- Forwarded message (text only) --------\nFrom: {}\nDate: {}\nSubject: {subject}\n\n{}",
            m["from"].as_str().unwrap_or_default(),
            m["date"].as_str().unwrap_or_default(),
            m["body"].as_str().unwrap_or_default()
        );
        self.compose(to, format!("Fwd: {subject}"), body, None, attach)
    }

    fn reply_target<S>(
        &self,
        id: &str,
        open: impl FnOnce(&str) -> Result<(S, u32)>,
    ) -> Result<(S, u32)> {
        let folder = self.folder_for(id)?;
        let (s, epoch) = open(&folder)?;
        let uid = self.uid(id, &folder, epoch)?;
        Ok((s, uid))
    }

    fn reply_headers(&self, id: &str) -> Result<Vec<u8>> {
        if self.demo() {
            if id == "demo-4" {
                return Ok(include_bytes!("../../fixtures/checklist.eml").to_vec());
            }
            let m = self.read(id, false)?;
            return Ok(format!(
                "From: {}\r\nSubject: {}\r\nMessage-ID: <{}>\r\n\r\n",
                m["from"].as_str().unwrap_or_default(),
                m["subject"].as_str().unwrap_or_default(),
                m["message_id"].as_str().unwrap_or_default()
            )
            .into_bytes());
        }
        let (mut s, uid) = self.reply_target(id, |folder| self.open(folder, self.access()?))?;
        let rows = s.uid_fetch(uid.to_string(), "(UID BODY.PEEK[HEADER]<0.65537>)")?;
        let raw = rows
            .iter()
            .find(|r| r.uid == Some(uid))
            .and_then(|r| r.header())
            .context("missing headers")?;
        ensure!(raw.len() <= 65536, "headers too large");
        Ok(raw.to_vec())
    }
    pub fn reply_all(&self, id: &str, body: String, attach: Vec<PathBuf>) -> Result<Value> {
        let raw = self.reply_headers(id)?;
        let m = mail_parser::MessageParser::default()
            .parse(&raw)
            .context("invalid headers")?;
        let mut targets: Vec<String> = vec![];
        for list in [m.reply_to().or_else(|| m.from()), m.to(), m.cc()]
            .into_iter()
            .flatten()
        {
            for a in list.mailboxes() {
                let addr = a.address().context("invalid recipient")?;
                if !addr.eq_ignore_ascii_case(&self.email)
                    && !targets.iter().any(|s| s.eq_ignore_ascii_case(addr))
                {
                    targets.push(addr.to_owned());
                    ensure!(targets.len() <= 50, "too many recipients");
                }
            }
        }
        ensure!(!targets.is_empty(), "no other recipients");
        let subject = m.subject().unwrap_or_default();
        let subject = if subject.to_ascii_lowercase().starts_with("re:") {
            subject.to_owned()
        } else {
            reply_subject(subject)
        };
        self.store(Draft {
            to: targets.remove(0),
            cc: targets,
            subject,
            body,
            parent: m.message_id().map(String::from),
            attachments: Snapshot::capture(attach)?,
        })
    }
}

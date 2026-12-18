use super::*;
mod replies;
mod snapshot;
#[cfg(test)]
mod tests;
use lettre::{Message, SmtpTransport, Transport, transport::smtp::authentication::Credentials};
use rusqlite::{Connection, params};
use snapshot::Snapshot;
#[derive(serde::Serialize, serde::Deserialize)]
struct Draft {
    to: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    cc: Vec<String>,
    subject: String,
    body: String,
    parent: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    attachments: Vec<Snapshot>,
}
impl Draft {
    fn message(&self, a: &Account) -> Result<Message> {
        ensure!(
            !self.subject.contains(char::is_control)
                && self.subject.len() <= 500
                && !self.body.trim().is_empty()
                && self.body.len() <= 65536,
            "invalid subject or body"
        );
        let mut b = Message::builder()
            .from(a.email.parse()?)
            .to(lettre::message::Mailbox::new(None, self.to.parse()?))
            .subject(&self.subject);
        ensure!(self.cc.len() < 50, "too many recipients");
        for addr in &self.cc {
            b = b.cc(lettre::message::Mailbox::new(None, addr.parse()?));
        }
        if let Some(id) = &self.parent {
            ensure!(
                !id.contains(char::is_whitespace)
                    && !id.contains(['<', '>'])
                    && !id.contains(char::is_control),
                "invalid parent id"
            );
            b = b.in_reply_to(format!("<{id}>"));
        }
        if self.attachments.is_empty() {
            Ok(b.body(self.body.clone())?)
        } else {
            Ok(b.multipart(Snapshot::build(&self.body, &self.attachments)?)?)
        }
    }
}
impl Account {
    fn db(&self) -> Result<Connection> {
        ensure!(self.write, "profile is read-only");
        let dir = std::env::var_os("MAILWAKE_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| dirs::data_local_dir().map(|p| p.join("mailwake")))
            .context("no data directory")?;
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&dir)?;
        let meta = dir.symlink_metadata()?;
        ensure!(meta.is_dir(), "expected a private draft directory");
        let path = dir.canonicalize()?.join("queue.sqlite3");
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
            ensure!(
                meta.permissions().mode() & 0o077 == 0,
                "draft directory must be private (0700)"
            );
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)
            {
                Ok(_) => (),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let file = path.symlink_metadata()?;
                    ensure!(
                        file.is_file() && file.nlink() == 1,
                        "expected private draft file"
                    );
                    if file.permissions().mode() & 0o077 != 0 {
                        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
                    }
                }
                Err(e) => return Err(e.into()),
            }
        }
        let c = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::default() | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        c.execute_batch("CREATE TABLE IF NOT EXISTS drafts(id INTEGER PRIMARY KEY AUTOINCREMENT, profile TEXT NOT NULL, sender TEXT NOT NULL, data TEXT NOT NULL,status TEXT DEFAULT 'pending',created TEXT DEFAULT CURRENT_TIMESTAMP)")?;
        Ok(c)
    }
    pub fn save(
        &self,
        to: String,
        subject: String,
        body: String,
        parent: Option<String>,
    ) -> Result<Value> {
        self.compose(to, subject, body, parent, vec![])
    }
    pub fn compose(
        &self,
        to: String,
        subject: String,
        body: String,
        parent: Option<String>,
        attach: Vec<std::path::PathBuf>,
    ) -> Result<Value> {
        self.store(Draft {
            cc: vec![],
            attachments: Snapshot::capture(attach)?,
            to,
            subject,
            body,
            parent,
        })
    }
    fn store(&self, d: Draft) -> Result<Value> {
        let c = self.db()?;
        d.message(self)?;
        c.execute(
            "INSERT INTO drafts(profile,sender,data) VALUES(?,?,?)",
            params![self.name, self.email, serde_json::to_string(&d)?],
        )?;
        self.drafts(Some(c.last_insert_rowid()))
    }
    pub fn drafts(&self, id: Option<i64>) -> Result<Value> {
        let c = self.db()?;
        let mut stmt=c.prepare("SELECT id,data,status,created FROM drafts WHERE profile=?1 AND sender=?2 AND (?3 IS NULL OR id=?3) ORDER BY id DESC LIMIT 25")?;
        let mut rows = stmt.query(params![self.name, self.email, id])?;
        let mut items = vec![];
        while let Some(r) = rows.next()? {
            let d: Draft = serde_json::from_str(&r.get::<_, String>(1)?)?;
            let mut v = json!({"id":r.get::<_,i64>(0)?,"status":r.get::<_,String>(2)?,"created":r.get::<_,String>(3)?,"from":self.email,"to":d.to,"subject":d.subject,"untrusted":true});
            if !d.cc.is_empty() {
                v["cc"] = json!(d.cc);
            }
            if !d.attachments.is_empty() {
                v["attachments"] = json!(
                    d.attachments
                        .iter()
                        .map(Snapshot::summary)
                        .collect::<Vec<_>>()
                );
            }
            if id.is_some() {
                v["body"] = json!(d.body);
                v["parent"] = json!(d.parent);
            }
            items.push(v)
        }
        if id.is_some() {
            items.pop().context("draft not found")
        } else {
            Ok(json!(items))
        }
    }
    pub fn decide(&self, id: i64, approve: bool, save_sent: Option<&str>) -> Result<Value> {
        if let Some(folder) = save_sent {
            ensure!(
                approve
                    && folder.len() <= 255
                    && folder.trim() == folder
                    && crate::inbox::checked(folder).is_ok(),
                "invalid Sent folder"
            );
        }
        let c = self.db()?;
        let data:String=c.query_row("SELECT data FROM drafts WHERE profile=? AND sender=? AND id=? AND status='pending'",params![self.name,self.email,id],|r|r.get(0)).context("no pending draft")?;
        let draft: Draft = serde_json::from_str(&data)?;
        let msg = draft.message(self)?;
        let wire = msg.formatted();
        let transport = if approve && !self.demo() {
            let host = self.smtp.as_ref().context("sending disabled")?;

            let recipients: Vec<String> = msg
                .envelope()
                .to()
                .iter()
                .map(ToString::to_string)
                .collect();
            eprintln!("Cc {:?}", draft.cc);
            for file in &draft.attachments {
                eprintln!("Attachment {}", file.summary());
            }
            eprintln!(
                "From {:?} via {:?}\nTo {:?}\nSubject {:?}\nBody {:?}\nIn reply to {:?}",
                self.email, host, draft.to, draft.subject, draft.body, draft.parent
            );
            eprintln!(
                "Envelope recipients {:?}\nSave Sent (may duplicate provider copy): {:?}\nMIME SHA-256 {}",
                recipients,
                save_sent,
                snapshot::digest(&wire)
            );
            ensure!(
                ask("Type all recipients in order, comma separated, no spaces")?
                    == recipients.join(","),
                "cancelled"
            );
            self.reserve_send(&recipients)?;
            let t = if let Some(token) = self.access()? {
                SmtpTransport::starttls_relay(host)?
                    .port(587)
                    .authentication(vec![
                        lettre::transport::smtp::authentication::Mechanism::Xoauth2,
                    ])
                    .credentials(Credentials::new(self.email.clone(), token))
            } else {
                SmtpTransport::relay(host)?
                    .credentials(Credentials::new(self.email.clone(), self.password.clone()))
            };
            Some(t.build())
        } else {
            None
        };
        // Reserve durably before SMTP. A crash or ambiguous result must not permit blind retry.
        let mut status = if !approve {
            "rejected"
        } else if self.demo() {
            "simulated"
        } else {
            "uncertain"
        };
        ensure!(c.execute("UPDATE drafts SET status=? WHERE id=? AND profile=? AND sender=? AND data=? AND status='pending'",params![status,id,self.name,self.email,data])?==1,"draft changed or already handled");
        if let Some(t) = transport {
            t.send_raw(msg.envelope(), &wire)
                .context("SMTP outcome uncertain; verify before retrying")?;
            status = "accepted";
            ensure!(c.execute(
                "UPDATE drafts SET status='accepted' WHERE id=? AND profile=? AND sender=? AND data=? AND status='uncertain'",
                params![id,self.name,self.email,data],
            )
            .context("SMTP accepted; local status update failed, do not retry")?==1,"SMTP accepted; local draft changed, do not retry");
            if let Some(folder) = save_sent {
                self.append_sent(folder,&wire).context("SMTP accepted; Sent copy failed or uncertain, do not resend or blindly append again")?;
            }
        }
        let mut v = json!({"id":id,"status":status});
        if let Some(folder) = save_sent {
            v["save_sent"] = json!(folder);
        }
        Ok(v)
    }
    fn append_sent(&self, folder: &str, wire: &[u8]) -> Result<()> {
        let (mut session, _) = self.connect()?;
        session
            .append(folder, wire)
            .flag(imap::types::Flag::Seen)
            .finish()?;
        Ok(())
    }
}

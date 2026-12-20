use super::*;
mod replies;
mod revisions;
mod snapshot;
mod vault;
use rusqlite::types::Value as Cell;
use vault::Vault;
#[cfg(test)]
mod tests;
use crate::inbox::transport;
use lettre::Message;
use rusqlite::{Connection, params};
use snapshot::Snapshot;

pub(crate) const INVALID_REVISION: &str =
    "revision must be between 1 and the current draft revision; review the draft before retrying";

fn check_revision(id: i64, expected: i64, current_revision: i64) -> Result<()> {
    ensure!((1..=current_revision).contains(&expected), INVALID_REVISION);
    ensure!(
        expected == current_revision,
        DraftChanged {
            id,
            current_revision
        }
    );
    Ok(())
}

#[derive(Debug)]
pub(crate) struct DraftChanged {
    id: i64,
    pub current_revision: i64,
}
impl std::fmt::Display for DraftChanged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "draft changed; current revision is {}. Run mailwake review {} with the same profile before retrying.",
            self.current_revision, self.id
        )
    }
}
impl std::error::Error for DraftChanged {}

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
enum QueueView {
    Draft(i64),
    Recent,
    Approvals { limit: u8, before: Option<i64> },
    Mcp { limit: u8, before: Option<i64> },
}

impl Account {
    fn db(&self, enable: bool) -> Result<(Connection, Vault)> {
        ensure!(self.write, "profile is read-only");
        let dir = accounts::private_dir("")?;
        let c = accounts::private_connection(&dir.join("queue.sqlite3"))?;
        c.pragma_update(None, "secure_delete", true)?;
        c.execute_batch("CREATE TABLE IF NOT EXISTS drafts(id INTEGER PRIMARY KEY AUTOINCREMENT, profile TEXT NOT NULL, sender TEXT NOT NULL, data TEXT NOT NULL,status TEXT DEFAULT 'pending',created TEXT DEFAULT CURRENT_TIMESTAMP)")?;
        c.execute_batch("BEGIN IMMEDIATE")?;
        if !c.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('drafts') WHERE name='revision')",
            [],
            |r| r.get::<_, bool>(0),
        )? {
            c.execute_batch(
                "ALTER TABLE drafts ADD COLUMN revision INTEGER NOT NULL DEFAULT 1;
            ALTER TABLE drafts ADD COLUMN expires TEXT;",
            )?;
        }
        if !c.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('drafts') WHERE name='agent_owner')",
            [],
            |row| row.get::<_, bool>(0),
        )? {
            c.execute_batch("ALTER TABLE drafts ADD COLUMN agent_owner TEXT")?;
        }
        c.execute_batch("CREATE INDEX IF NOT EXISTS pending_queue ON drafts(profile,sender,status,id);
        CREATE TABLE IF NOT EXISTS draft_history(draft_id INTEGER NOT NULL, revision INTEGER NOT NULL, subject TEXT NOT NULL, body TEXT NOT NULL, superseded TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, PRIMARY KEY(draft_id,revision));")?;
        let vault = Vault::load(&c, enable)?;
        c.execute("UPDATE drafts SET status='expired' WHERE profile=? AND sender=? AND status='pending' AND expires<=CURRENT_TIMESTAMP",params![self.name,self.email])?;
        c.execute_batch("COMMIT")?;
        Ok((c, vault))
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
        let (mut db, vault) = self.db(false)?;
        let c = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        // Allocate under the writer lock so the ID is authenticated before INSERT.
        let id:i64=c.query_row("SELECT max(coalesce((SELECT seq FROM sqlite_sequence WHERE name='drafts'),0),coalesce(max(id),0))+1 FROM drafts",[],|r|r.get(0))?;
        d.message(self)?;
        c.execute(
            "INSERT INTO drafts(id,profile,sender,agent_owner,data,expires) VALUES(?,?,?,?,?,datetime('now','+7 days'))",
            params![id,self.name, self.email, self.agent, vault.row(self,id,1).encrypt("data",serde_json::to_string(&d)?)?],
        )?;
        let receipt = self.queue(&c, &vault, QueueView::Draft(id))?;
        c.commit()?;
        Ok(receipt)
    }
    pub fn drafts(&self, id: Option<i64>) -> Result<Value> {
        let (c, vault) = self.db(false)?;
        self.queue(&c, &vault, id.map_or(QueueView::Recent, QueueView::Draft))
    }
    pub fn approvals(&self, before: Option<i64>, limit: u8) -> Result<Value> {
        let (c, vault) = self.db(false)?;
        self.queue(&c, &vault, QueueView::Approvals { limit, before })
    }
    pub(crate) fn mcp_drafts(&self, limit: u8, before: Option<i64>) -> Result<Value> {
        ensure!((1..=50).contains(&limit), "limit must be 1..50");
        ensure!(
            before.is_none_or(|id| id > 0),
            "before must be a positive draft ID from next_before"
        );
        let (c, vault) = self.db(false)?;
        self.queue(&c, &vault, QueueView::Mcp { limit, before })
    }
    fn queue(&self, c: &Connection, vault: &Vault, view: QueueView) -> Result<Value> {
        let (id, limit, before) = match view {
            QueueView::Draft(id) => (Some(id), 1, None),
            QueueView::Recent => (None, 25, None),
            QueueView::Approvals { limit, before } | QueueView::Mcp { limit, before } => {
                (None, usize::from(limit), before)
            }
        };
        let pending = matches!(view, QueueView::Approvals { .. });
        let paginated = pending || matches!(view, QueueView::Mcp { .. });
        let mut stmt=c.prepare("SELECT id,data,status,strftime('%Y-%m-%dT%H:%M:%SZ',created),revision,strftime('%Y-%m-%dT%H:%M:%SZ',expires) FROM drafts WHERE profile=?1 AND sender=?2 AND (?3 IS NULL OR id=?3) AND (NOT ?4 OR status='pending') AND (?5 IS NULL OR id < ?5) AND (?7 IS NULL OR agent_owner=?7) ORDER BY id DESC LIMIT ?6")?;
        let mut rows = stmt.query(params![
            self.name,
            self.email,
            id,
            pending,
            before,
            limit + usize::from(paginated),
            self.agent
        ])?;
        let mut items = vec![];
        while let Some(r) = rows.next()? {
            let d = vault.row(self, r.get(0)?, r.get(4)?).draft(r.get(1)?)?;
            let mut v = json!({"id":r.get::<_,i64>(0)?,"status":r.get::<_,String>(2)?,"created":r.get::<_,String>(3)?,"from":self.email,"to":d.to,"subject":d.subject,"untrusted":true});
            v["revision"] = json!(r.get::<_, i64>(4)?);
            v["expires_at"] = json!(r.get::<_, Option<String>>(5)?);
            if pending && v["expires_at"].is_null() {
                v["deadline_label"] = json!("Legacy draft: no deadline");
            }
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
        if paginated {
            let more = items.len() > limit;
            items.truncate(limit);
            let next = more.then(|| items[limit - 1]["id"].clone());
            let mut page = json!({"items":items,"has_more":more,"next_before":next});
            if pending {
                page["profile"] = json!(self.name);
                page["untrusted"] = json!(true);
            }
            Ok(page)
        } else if id.is_some() {
            items.pop().context("draft not found")
        } else {
            Ok(json!(items))
        }
    }
    fn pending_draft(&self, c: &Connection, id: i64) -> Result<(Cell, i64, Option<String>)> {
        let (data, revision, expires, expired) = c.query_row(
            "SELECT data, revision, expires, status='expired' OR coalesce(expires<=CURRENT_TIMESTAMP,0)
             FROM drafts WHERE id=? AND profile=? AND sender=? AND status IN ('pending','expired')",
            params![id,self.name,self.email],
            |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get::<_,bool>(3)?)),
        ).context("no pending draft")?;
        ensure!(!expired, "draft expired");
        Ok((data, revision, expires))
    }
    pub fn decide(
        &self,
        id: i64,
        approve: bool,
        save_sent: Option<&str>,
        expected: Option<i64>,
    ) -> Result<Value> {
        if let Some(folder) = save_sent {
            ensure!(
                approve
                    && folder.len() <= 255
                    && folder.trim() == folder
                    && crate::inbox::checked(folder).is_ok(),
                "invalid Sent folder"
            );
        }
        let (c, vault) = self.db(false)?;
        let (data, revision, expires) = self.pending_draft(&c, id)?;
        if let Some(n) = expected {
            check_revision(id, n, revision)?;
        }
        let draft = vault.row(self, id, revision).draft(data.clone())?;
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
            eprintln!("Draft {id}, revision {revision}, expires (UTC) {expires:?}");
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
            Some((host, self.access()?))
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
        if c.execute("UPDATE drafts SET status=? WHERE id=? AND profile=? AND sender=? AND data=? AND revision=? AND status='pending' AND (expires IS NULL OR expires>CURRENT_TIMESTAMP)",params![status,id,self.name,self.email,data,revision])? == 0 {
            let (_,current_revision,_) = self.pending_draft(&c,id)?;
            return Err(DraftChanged {id,current_revision}.into());
        }
        if let Some((host, token)) = transport {
            transport::submit(
                host,
                &self.email,
                &self.password,
                token,
                msg.envelope(),
                &wire,
            )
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
        let mut v = json!({"id":id,"status":status,"revision":revision});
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

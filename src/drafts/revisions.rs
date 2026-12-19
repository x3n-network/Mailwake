use super::*;
use rusqlite::TransactionBehavior;

// Only subject and body can change. Keep a single copy of the immutable
// envelope, reply parent and attachment snapshots on the current draft.
impl Account {
    pub fn edit(
        &self,
        id: i64,
        revision: i64,
        subject: Option<String>,
        body: BodyInput,
    ) -> Result<Value> {
        let body = if body.body.is_some() || body.body_file.is_some() {
            Some(body.read(false)?)
        } else {
            None
        };
        let (mut db, vault) = self.db(false)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (data, current, _) = self.pending_draft(&tx, id)?;
        ensure!(
            revision == current,
            DraftChanged {
                id,
                current_revision: current
            }
        );
        let row = vault.row(self, id, current);
        let mut d = row.draft(data)?;
        ensure!(
            subject.as_ref().is_some_and(|s| s != &d.subject)
                || body.as_ref().is_some_and(|b| b != &d.body),
            "provide a changed subject or body"
        );
        tx.execute(
            "INSERT INTO draft_history(draft_id,revision,subject,body,superseded) VALUES(?,?,?,?,strftime('%Y-%m-%d %H:%M:%f','now'))",
            params![id, revision, row.encrypt("subject",d.subject.clone())?, row.encrypt("body",d.body.clone())?],
        )?;
        if let Some(s) = subject {
            d.subject = s;
        }
        if let Some(b) = body {
            d.body = b;
        }
        d.message(self)?;
        if tx.execute("UPDATE drafts SET data=?,revision=revision+1 WHERE id=? AND profile=? AND sender=? AND revision=? AND status='pending' AND (expires IS NULL OR expires>CURRENT_TIMESTAMP)",params![vault.row(self,id,revision.checked_add(1).context("revision overflow")?).encrypt("data",serde_json::to_string(&d)?)?,id,self.name,self.email,revision])? == 0 {
            let (_,current_revision,_) = self.pending_draft(&tx,id)?;
            return Err(DraftChanged {id,current_revision}.into());
        }
        let receipt = self.queue(&tx, &vault, Some(id), None, None)?;
        tx.commit()?;
        Ok(receipt)
    }
    pub fn review(&self, id: i64, revision: Option<i64>) -> Result<Value> {
        let (mut db, vault) = self.db(false)?;
        let tx = db.transaction()?;
        let mut v = self.queue(&tx, &vault, Some(id), None, None)?;
        if let Some(n) = revision
            && v["revision"] != n
        {
            let (subject,body,until):(Cell,Cell,String)=tx.query_row("SELECT subject,body,replace(superseded,' ','T') || 'Z' FROM draft_history WHERE draft_id=? AND revision=?",params![id,n],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).context("revision not found")?;
            let row = vault.row(self, id, n);
            v["subject"] = json!(row.decrypt("subject", subject)?);
            v["body"] = json!(row.decrypt("body", body)?);
            v["status"] = json!("superseded");
            v["revision"] = json!(n);
            v["superseded_at"] = json!(until);
        }
        Ok(v)
    }
    pub fn history(&self, id: i64, before: Option<i64>) -> Result<Value> {
        let (mut db, vault) = self.db(false)?;
        let tx = db.transaction()?;
        let v = self.queue(&tx, &vault, Some(id), None, None)?;
        let mut items = Vec::new();
        let current = v["revision"].as_i64().context("invalid revision")?;
        if before.is_none_or(|n| current < n) {
            items.push(json!({"revision":current,"subject":v["subject"],"status":v["status"],"superseded_at":null,"untrusted":true}));
        }
        let mut stmt=tx.prepare("SELECT revision,subject,replace(superseded,' ','T') || 'Z' FROM draft_history WHERE draft_id=?1 AND (?2 IS NULL OR revision<?2) ORDER BY revision DESC LIMIT 26")?;
        let mut rows = stmt.query(params![id, before])?;
        while let Some(r) = rows.next()? {
            let revision = r.get(0)?;
            let subject = vault
                .row(self, id, revision)
                .decrypt("subject", r.get(1)?)?;
            items.push(json!({"revision":revision,"subject":subject,"status":"superseded","superseded_at":r.get::<_,String>(2)?,"untrusted":true}));
        }
        let more = items.len() > 25;
        items.truncate(25);
        let next = more.then(|| items[24]["revision"].clone());
        Ok(
            json!({"id":id,"current_revision":v["revision"],"items":items,"has_more":more,"next_before":next,"untrusted":true}),
        )
    }
}

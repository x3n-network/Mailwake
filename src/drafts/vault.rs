use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use ring::aead::{self, Aad, LessSafeKey, Nonce, UnboundKey};
use rusqlite::types::Value as Cell;

const CHECK: &[u8] = b"mailwake.queue.v1.check";
const INVALID: &str = "vault authentication failed: check MAILWAKE_VAULT_KEY and queue integrity";
const REQUIRED: &str = "MAILWAKE_VAULT_KEY must be standard base64 for 32 random bytes";

pub(super) struct Vault(Option<LessSafeKey>);

impl Account {
    pub fn vault(&self, enable: bool) -> Result<Value> {
        if !enable {
            return self.vault_status();
        }
        let (db, _) = self.db(true)?;
        if cleanup_pending(&db)? {
            // SQLite can retain old text in page slack even with secure_delete.
            // VACUUM cannot run in the migration transaction. Persist the need
            // for cleanup until both the rebuild and marker update succeed.
            db.execute_batch("VACUUM; UPDATE queue_vault SET cleanup_pending=0 WHERE version=1;")
                .context("vault encrypted; cleanup pending, stop clients, check free space and rerun vault enable with the same key")?;
        }
        Ok(status(true, false, false))
    }

    // Do not run queue migrations or expire drafts during inspection.
    fn vault_status(&self) -> Result<Value> {
        ensure!(self.write, "profile is read-only");
        let path = accounts::private_dir("")?.join("queue.sqlite3");
        if matches!(path.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
            return Ok(status(false, false, false));
        }
        let mut db = accounts::private_reader(&path)?;
        let tx = db.transaction()?;
        if !Vault::exists(&tx)? {
            return Ok(status(false, false, false));
        }
        let locked = std::env::var_os("MAILWAKE_VAULT_KEY").is_none();
        if !locked {
            Vault::load(&tx, false)?;
        }
        Ok(status(true, locked, cleanup_pending(&tx)?))
    }
}

fn cleanup_pending(db: &Connection) -> Result<bool> {
    db.query_row(
        "SELECT cleanup_pending FROM queue_vault WHERE version=1",
        [],
        |r| r.get(0),
    )
    .context("invalid vault metadata")
}

fn status(enabled: bool, locked: bool, pending: bool) -> Value {
    json!({"enabled":enabled,"locked":locked,"scope":"queue","cleanup_pending":pending})
}

impl Vault {
    fn exists(c: &Connection) -> Result<bool> {
        let (exists,guards):(bool,i64)=c.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='queue_vault'), count(*) FROM sqlite_schema WHERE type='trigger' AND name GLOB 'vault_guard_*'",[],|r|Ok((r.get(0)?,r.get(1)?)))?;
        ensure!(
            guards == if exists { 4 } else { 0 },
            "incomplete vault schema"
        );
        Ok(exists)
    }
    // Enabling requires BEGIN IMMEDIATE through schema changes and migration.
    pub(super) fn load(c: &Connection, enable: bool) -> Result<Self> {
        let exists = Self::exists(c)?;
        if !exists && !enable {
            return Ok(Self(None));
        }
        let encoded = std::env::var("MAILWAKE_VAULT_KEY").map_err(|_| anyhow::anyhow!(REQUIRED))?;
        let raw = STANDARD
            .decode(encoded)
            .map_err(|_| anyhow::anyhow!(REQUIRED))?;
        let key = UnboundKey::new(&aead::CHACHA20_POLY1305, &raw)
            .map_err(|_| anyhow::anyhow!(REQUIRED))?;
        let vault = Self(Some(LessSafeKey::new(key)));
        if exists {
            let proof = c
                .query_row("SELECT proof FROM queue_vault WHERE version=1", [], |r| {
                    r.get(0)
                })
                .context("invalid vault metadata")?;
            ensure!(vault.open(CHECK, proof)?.is_empty(), INVALID);
        } else {
            c.execute_batch("CREATE TABLE queue_vault(version INTEGER PRIMARY KEY CHECK(version=1),proof BLOB NOT NULL,cleanup_pending INTEGER NOT NULL DEFAULT 1)")?;
            c.execute(
                "INSERT INTO queue_vault(version,proof) VALUES(1,?)",
                [vault.seal(CHECK, String::new())?],
            )?;
            vault.migrate(c)?;
            // BLOB storage separates ciphertext from legacy TEXT, including arbitrary history strings.
            for (table, test) in [
                ("drafts", "typeof(NEW.data)!='blob'"),
                (
                    "draft_history",
                    "typeof(NEW.subject)!='blob' OR typeof(NEW.body)!='blob'",
                ),
            ] {
                for op in ["INSERT", "UPDATE"] {
                    c.execute_batch(&format!("CREATE TRIGGER vault_guard_{table}_{op} BEFORE {op} ON {table} WHEN {test} BEGIN SELECT RAISE(ABORT,'vault requires encrypted content'); END;"))?;
                }
            }
        }
        Ok(vault)
    }

    fn seal(&self, aad: &[u8], text: String) -> Result<Cell> {
        let Some(key) = &self.0 else {
            return Ok(Cell::Text(text));
        };
        let mut nonce = [0; aead::NONCE_LEN];
        getrandom::fill(&mut nonce)
            .map_err(|_| anyhow::anyhow!("vault random source unavailable"))?;
        let mut data = text.into_bytes();
        key.seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(aad),
            &mut data,
        )
        .map_err(|_| anyhow::anyhow!("vault encryption failed"))?;
        data.extend_from_slice(&nonce);
        Ok(Cell::Blob(data))
    }
    fn open(&self, aad: &[u8], cell: Cell) -> Result<String> {
        match (&self.0, cell) {
            (None, Cell::Text(text)) => Ok(text),
            (Some(key), Cell::Blob(mut data)) if data.len() >= aead::NONCE_LEN => {
                let end = data.len() - aead::NONCE_LEN;
                let (cipher, nonce) = data.split_at_mut(end);
                let nonce = Nonce::try_assume_unique_for_key(nonce)
                    .map_err(|_| anyhow::anyhow!(INVALID))?;
                let len = key
                    .open_in_place(nonce, Aad::from(aad), cipher)
                    .map_err(|_| anyhow::anyhow!(INVALID))?
                    .len();
                data.truncate(len);
                String::from_utf8(data).map_err(|_| anyhow::anyhow!(INVALID))
            }
            _ => anyhow::bail!(INVALID),
        }
    }
    pub(super) fn row<'a>(&'a self, a: &'a Account, id: i64, revision: i64) -> Row<'a> {
        Row {
            vault: self,
            profile: &a.name,
            sender: &a.email,
            id,
            revision,
        }
    }
    fn migrate(&self, c: &Connection) -> Result<()> {
        // Freeze identifiers only, not attachment data. Never silently skip orphan history.
        for table in ["drafts", "draft_history"] {
            let ids = c
                .prepare(&format!("SELECT rowid FROM {table}"))?
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<i64>>>()?;
            for rowid in ids {
                if table == "drafts" {
                    let (profile, sender, revision, data): (String, String, i64, String) = c
                        .query_row(
                            "SELECT profile,sender,revision,data FROM drafts WHERE id=?",
                            [rowid],
                            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                        )?;
                    serde_json::from_str::<Draft>(&data)
                        .map_err(|_| anyhow::anyhow!("invalid draft during vault migration"))?;
                    let row = Row {
                        vault: self,
                        profile: &profile,
                        sender: &sender,
                        id: rowid,
                        revision,
                    };
                    ensure!(
                        c.execute(
                            "UPDATE drafts SET data=? WHERE id=?",
                            params![row.encrypt("data", data)?, rowid]
                        )? == 1,
                        "draft migration failed"
                    );
                } else {
                    let (profile,sender,id,revision,subject,body):(String,String,i64,i64,String,String)=c.query_row("SELECT d.profile,d.sender,d.id,h.revision,h.subject,h.body FROM draft_history h JOIN drafts d ON d.id=h.draft_id WHERE h.rowid=?",[rowid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?)))?;
                    let row = Row {
                        vault: self,
                        profile: &profile,
                        sender: &sender,
                        id,
                        revision,
                    };
                    ensure!(
                        c.execute(
                            "UPDATE draft_history SET subject=?,body=? WHERE rowid=?",
                            params![
                                row.encrypt("subject", subject)?,
                                row.encrypt("body", body)?,
                                rowid
                            ]
                        )? == 1,
                        "history migration failed"
                    );
                }
            }
        }
        Ok(())
    }
}
pub(super) struct Row<'a> {
    vault: &'a Vault,
    profile: &'a str,
    sender: &'a str,
    id: i64,
    revision: i64,
}
impl Row<'_> {
    fn aad(&self, column: &str) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(&(
            "mailwake.queue.v1",
            self.profile,
            self.sender,
            self.id,
            self.revision,
            column,
        ))?)
    }
    pub(super) fn encrypt(&self, column: &str, text: String) -> Result<Cell> {
        self.vault.seal(&self.aad(column)?, text)
    }
    pub(super) fn decrypt(&self, column: &str, cell: Cell) -> Result<String> {
        self.vault.open(&self.aad(column)?, cell)
    }
    pub(super) fn draft(&self, cell: Cell) -> Result<Draft> {
        Ok(serde_json::from_str(&self.decrypt("data", cell)?)?)
    }
}

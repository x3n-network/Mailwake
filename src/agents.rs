use super::*;
use rusqlite::Connection;
#[derive(clap::Subcommand)]
pub enum Command {
    /// Register a new name and print a secret token once
    Add {
        /// Unique name, 1 to 32 ASCII letters, digits, underscores or hyphens, starting with a letter or digit
        name: String,
        /// Choose readonly or assistant permissions within profile limits
        #[arg(long, value_enum)]
        preset: Preset,
    },
    /// List registered names and revocation states without tokens
    List,
    /// Permanently revoke a name for subsequent tool calls
    Revoke {
        /// Active agent name from agent list
        name: String,
    },
    /// List the latest 50 agent activity records
    Audit,
}
#[derive(clap::ValueEnum, Clone, Copy)]
pub enum Preset {
    Assistant,
    Readonly,
}

use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use sha2::{Digest, Sha256};

fn schema(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS agents(
        profile TEXT NOT NULL, sender TEXT NOT NULL, name TEXT NOT NULL,
        preset TEXT NOT NULL CHECK(preset IN ('assistant','readonly')),
        digest BLOB NOT NULL, revoked INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY(profile,sender,name));
        CREATE TABLE IF NOT EXISTS agent_events(
            id INTEGER PRIMARY KEY, profile TEXT NOT NULL, sender TEXT NOT NULL,
            at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, name TEXT, op TEXT NOT NULL, status TEXT NOT NULL);
        CREATE INDEX IF NOT EXISTS agent_events_scope ON agent_events(profile,sender,id);")?;
    Ok(())
}

fn event(db: &Connection, a: &Account, name: Option<&str>, op: &str, status: &str) -> Result<()> {
    db.execute(
        "INSERT INTO agent_events(profile,sender,name,op,status) VALUES(?,?,?,?,?)",
        params![a.name, a.email, name, op, status],
    )?;
    Ok(())
}
fn valid_name(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
pub fn manage(a: &Account, cmd: Command) -> Result<Value> {
    command(&mut accounts::db()?, a, cmd)
}
fn command(db: &mut Connection, a: &Account, cmd: Command) -> Result<Value> {
    schema(db)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let result = match cmd {
        Command::Add { name, preset } => {
            ensure!(valid_name(&name), "invalid agent name");
            let preset = match preset {
                Preset::Assistant => "assistant",
                Preset::Readonly => "readonly",
            };
            let mut bytes = [0u8; 32];
            getrandom::fill(&mut bytes).map_err(|_| anyhow!("agent token generation failed"))?;
            let token = STANDARD.encode(bytes);
            let digest = Sha256::digest(token.as_bytes());
            ensure!(tx.execute("INSERT INTO agents(profile,sender,name,preset,digest) VALUES(?,?,?,?,?) ON CONFLICT(profile,sender,name) DO NOTHING",params![a.name,a.email,name,preset,&digest[..]])?==1,"agent name unavailable");
            event(&tx, a, Some(&name), "add", "ok")?;
            json!({"name":name,"preset":preset,"token":token})
        }
        Command::Revoke { name } => {
            ensure!(tx.execute("UPDATE agents SET revoked=1 WHERE profile=? AND sender=? AND name=? AND revoked=0",params![a.name,a.email,name])?==1,"active agent not found");
            event(&tx, a, Some(&name), "revoke", "ok")?;
            json!({"name":name,"revoked":true})
        }
        Command::List => {
            let mut stmt = tx.prepare(
                "SELECT name,preset,revoked FROM agents WHERE profile=? AND sender=? ORDER BY name",
            )?;
            let agents=stmt.query_map(params![a.name,a.email],|r|Ok(json!({"name":r.get::<_,String>(0)?,"preset":r.get::<_,String>(1)?,"revoked":r.get::<_,bool>(2)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
            json!({"agents":agents})
        }
        Command::Audit => {
            let mut stmt=tx.prepare("SELECT at,name,op,status FROM agent_events WHERE profile=? AND sender=? ORDER BY id DESC LIMIT 50")?;
            let events=stmt.query_map(params![a.name,a.email],|r|Ok(json!({"at":r.get::<_,String>(0)?,"name":r.get::<_,Option<String>>(1)?,"op":r.get::<_,String>(2)?,"status":r.get::<_,String>(3)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
            json!({"events":events})
        }
    };
    tx.commit()?;
    Ok(result)
}

fn read_op(op: &str) -> bool {
    matches!(op, "inbox" | "search" | "read" | "thread" | "attachments")
}
fn valid_op(op: &str) -> bool {
    read_op(op) || matches!(op, "draft" | "reply" | "drafts")
}
pub fn authorize(a: &Account, name: Option<&str>, op: &str) -> Result<()> {
    let token = std::env::var_os("MAILWAKE_AGENT_TOKEN");
    let token = token.as_ref().map(|s| s.to_str().unwrap_or_default());
    check(&mut accounts::db()?, a, name, op, token)
}
fn check(
    db: &mut Connection,
    a: &Account,
    name: Option<&str>,
    op: &str,
    token: Option<&str>,
) -> Result<()> {
    schema(db)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let allowed = valid_op(op)
        && match (name, token) {
            (None, None) => tx.query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM agents WHERE profile=? AND sender=?)",
                params![a.name, a.email],
                |r| r.get::<_, bool>(0),
            )?,
            (Some(name), Some(token)) => {
                let digest = Sha256::digest(token.as_bytes());
                let preset=tx.query_row("SELECT preset FROM agents WHERE profile=? AND sender=? AND name=? AND digest=? AND revoked=0",params![a.name,a.email,name,&digest[..]],|r|r.get::<_,String>(0)).optional()?;
                preset.as_deref() == Some("assistant")
                    || (preset.as_deref() == Some("readonly") && read_op(op))
            }
            _ => false,
        };
    if !allowed {
        let op = if valid_op(op) { op } else { "unknown" };
        event(&tx, a, name.filter(|s| valid_name(s)), op, "denied")?;
    }
    tx.commit()?;
    ensure!(allowed, "agent authorization denied");
    Ok(())
}
/// Record the outcome of an authorized named call, never the response or error.
pub fn finish(a: &Account, name: &str, op: &str, ok: bool) -> Result<()> {
    complete(&accounts::db()?, a, name, op, ok)
}
fn complete(db: &Connection, a: &Account, name: &str, op: &str, ok: bool) -> Result<()> {
    ensure!(valid_name(name) && valid_op(op), "invalid audit metadata");
    event(db, a, Some(name), op, if ok { "ok" } else { "error" })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_and_environment() -> Result<()> {
        #[derive(clap::Parser)]
        struct Agent {
            #[command(subcommand)]
            command: Command,
        }
        let a = Account::load("demo".into())?;
        if std::env::var_os("MAILWAKE_TEST_AGENT_CHILD").is_some() {
            authorize(&a, Some("bot"), "read")?;
            finish(&a, "bot", "read", true)?;
            assert!(authorize(&a, None, "read").is_err());
            manage(
                &a,
                Agent::try_parse_from(["agent", "revoke", "bot"])?.command,
            )?;
            assert!(authorize(&a, Some("bot"), "read").is_err());
            return Ok(());
        }
        assert!(Agent::try_parse_from(["agent", "add", "bot", "--preset", "operator"]).is_err());
        assert!(Agent::try_parse_from(["agent", "add", "bot"]).is_err());
        let dir = tempfile::tempdir()?;
        let home = dir.path().canonicalize()?.join("private");
        let cmd = Agent::try_parse_from(["agent", "add", "bot", "--preset", "assistant"])?.command;
        let mut db = accounts::open(&dir.path().canonicalize()?.join("seed.db"))?;
        let added = command(&mut db, &a, cmd)?;
        drop(db);
        let accounts = home.join("accounts");
        std::fs::create_dir_all(&accounts)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&accounts, std::fs::Permissions::from_mode(0o700))?;
        }
        std::fs::rename(
            dir.path().canonicalize()?.join("seed.db"),
            accounts.join("local.sqlite3"),
        )?;
        let result = std::process::Command::new(std::env::current_exe()?)
            .args(["--exact", "agents::tests::cli_and_environment"])
            .env("MAILWAKE_TEST_AGENT_CHILD", "1")
            .env("MAILWAKE_HOME", home)
            .env("MAILWAKE_AGENT_TOKEN", added["token"].as_str().unwrap())
            .output()?;
        assert!(result.status.success());
        Ok(())
    }
    #[test]
    fn registration_closes_legacy_access_permanently() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().canonicalize()?.join("accounts.db");
        let mut db = accounts::open(&path)?;
        let a = Account::load("demo".into())?;
        check(&mut db, &a, None, "read", None)?;
        let added = command(
            &mut db,
            &a,
            Command::Add {
                name: "bot".into(),
                preset: Preset::Assistant,
            },
        )?;
        let token = added["token"].as_str().unwrap();
        assert!(check(&mut db, &a, None, "read", None).is_err());
        check(&mut db, &a, Some("bot"), "draft", Some(token))?;
        command(&mut db, &a, Command::Revoke { name: "bot".into() })?;
        drop(db);
        let mut db = accounts::open(&path)?;
        assert!(check(&mut db, &a, None, "read", None).is_err());
        assert!(check(&mut db, &a, Some("bot"), "read", Some(token)).is_err());
        assert!(
            command(
                &mut db,
                &a,
                Command::Add {
                    name: "bot".into(),
                    preset: Preset::Readonly
                }
            )
            .is_err()
        );
        Ok(())
    }
    #[test]
    fn readonly_and_scope_are_enforced() -> Result<()> {
        let mut db = Connection::open_in_memory()?;
        let mut a = Account::load("demo".into())?;
        let added = command(
            &mut db,
            &a,
            Command::Add {
                name: "reader".into(),
                preset: Preset::Readonly,
            },
        )?;
        let token = added["token"].as_str().unwrap();
        let name = Some("reader");
        for op in ["inbox", "search", "read", "thread", "attachments"] {
            check(&mut db, &a, name, op, Some(token))?;
        }
        for op in ["draft", "reply", "drafts", "unknown"] {
            assert!(check(&mut db, &a, name, op, Some(token)).is_err());
        }
        assert!(check(&mut db, &a, name, "read", None).is_err());
        assert!(check(&mut db, &a, None, "read", Some(token)).is_err());
        assert!(check(&mut db, &a, name, "read", Some("wrong")).is_err());
        a.name = "other".into();
        assert!(check(&mut db, &a, name, "read", Some(token)).is_err());
        check(&mut db, &a, None, "read", None)?;
        a.name = "demo".into();
        a.email = "other@example.org".into();
        assert!(check(&mut db, &a, name, "read", Some(token)).is_err());
        check(&mut db, &a, None, "read", None)?;
        Ok(())
    }
    #[test]
    fn list_excludes_credentials() -> Result<()> {
        let mut db = Connection::open_in_memory()?;
        let a = Account::load("demo".into())?;
        let added = command(
            &mut db,
            &a,
            Command::Add {
                name: "bot".into(),
                preset: Preset::Assistant,
            },
        )?;
        let token = added["token"].as_str().unwrap();
        assert_eq!(STANDARD.decode(token)?.len(), 32);
        let stored: Vec<u8> = db.query_row("SELECT digest FROM agents", [], |r| r.get(0))?;
        assert!(stored == Sha256::digest(token.as_bytes()).as_slice());
        let list = command(&mut db, &a, Command::List)?;
        assert!(list == json!({"agents":[{"name":"bot","preset":"assistant","revoked":false}]}));
        for name in ["", "bad name", token] {
            assert!(
                command(
                    &mut db,
                    &a,
                    Command::Add {
                        name: name.into(),
                        preset: Preset::Assistant
                    }
                )
                .is_err()
            );
        }
        Ok(())
    }
    #[test]
    fn audit_is_bounded_scoped_and_sanitized() -> Result<()> {
        let mut db = Connection::open_in_memory()?;
        let mut a = Account::load("demo".into())?;
        let added = command(
            &mut db,
            &a,
            Command::Add {
                name: "bot".into(),
                preset: Preset::Assistant,
            },
        )?;
        let token = added["token"].as_str().unwrap();
        for _ in 0..51 {
            assert!(check(&mut db, &a, Some("bot"), "read", Some("invalid")).is_err());
        }
        let err = check(&mut db, &a, Some(token), token, Some(token)).unwrap_err();
        assert!(!err.to_string().contains(token));
        command(&mut db, &a, Command::Revoke { name: "bot".into() })?;
        let audit = command(&mut db, &a, Command::Audit)?;
        assert!(!audit.to_string().contains(token));
        let events = audit["events"].as_array().unwrap();
        assert_eq!(events.len(), 50);
        assert_eq!(events[0]["op"], "revoke");
        assert_eq!(events[1]["status"], "denied");
        a.email = "another@example.org".into();
        assert_eq!(command(&mut db, &a, Command::Audit)?["events"], json!([]));
        Ok(())
    }
    #[test]
    fn completion_records_only_fixed_outcomes() -> Result<()> {
        let mut db = Connection::open_in_memory()?;
        let a = Account::load("demo".into())?;
        let added = command(
            &mut db,
            &a,
            Command::Add {
                name: "bot".into(),
                preset: Preset::Assistant,
            },
        )?;
        for ok in [true, false] {
            check(&mut db, &a, Some("bot"), "reply", added["token"].as_str())?;
            complete(&db, &a, "bot", "reply", ok)?;
        }
        let log = command(&mut db, &a, Command::Audit)?;
        assert_eq!(log["events"][0]["status"], "error");
        assert_eq!(log["events"][1]["status"], "ok");
        assert!(complete(&db, &a, "bot", "invalid operation", false).is_err());
        Ok(())
    }
}

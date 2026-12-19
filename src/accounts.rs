use super::*;
use rusqlite::{Connection, TransactionBehavior};
use std::path::Path;

pub fn db() -> Result<Connection> {
    let dir = private_dir("accounts")?;
    open(&dir.join("local.sqlite3"))
}

pub(super) fn private_dir(subdir: &str) -> Result<std::path::PathBuf> {
    let mut dir = std::env::var_os("MAILWAKE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| dirs::data_local_dir().map(|p| p.join("mailwake")))
        .context("no data directory")?;
    if !subdir.is_empty() {
        dir.push(subdir);
    }
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(&dir)?;
    let meta = dir.symlink_metadata()?;
    ensure!(meta.is_dir(), "expected private storage directory");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(
            meta.permissions().mode() & 0o077 == 0,
            "storage directory must be private"
        );
    }
    Ok(dir.canonicalize()?)
}

#[cfg(unix)]
fn private_file(path: &Path) -> Result<()> {
    use std::fs::{File, OpenOptions, Permissions};
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};

    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
    {
        Ok(_) => return Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.into()),
    }
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_file() && meta.nlink() == 1,
        "expected private database file"
    );
    if meta.mode() & 0o077 != 0 {
        // Repair legacy modes only on the same single-link file we inspected.
        let file = File::open(path)?;
        let current = file.metadata()?;
        ensure!(
            current.dev() == meta.dev() && current.ino() == meta.ino() && current.nlink() == 1,
            "database file changed"
        );
        file.set_permissions(Permissions::from_mode(0o600))?;
    }
    Ok(())
}

pub(super) fn private_reader(path: &Path) -> Result<Connection> {
    use rusqlite::OpenFlags;
    let meta = path.symlink_metadata()?;
    ensure!(meta.is_file(), "expected private database file");
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            meta.nlink() == 1 && meta.mode() & 0o077 == 0,
            "expected private database file"
        );
    }
    let c = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    c.busy_timeout(std::time::Duration::from_secs(2))?;
    Ok(c)
}

pub(super) fn private_connection(path: &Path) -> Result<Connection> {
    use rusqlite::OpenFlags;
    #[cfg(unix)]
    if path != Path::new(":memory:") {
        private_file(path)?;
    }
    let flags = OpenFlags::default() | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    #[cfg(unix)]
    let flags = flags - OpenFlags::SQLITE_OPEN_CREATE;
    let c = Connection::open_with_flags(path, flags)?;
    // Install before schema creation: concurrent first opens may both need a write lock.
    c.busy_timeout(std::time::Duration::from_secs(2))?;
    Ok(c)
}

pub fn open(path: &Path) -> Result<Connection> {
    let c = private_connection(path)?;
    c.execute_batch("CREATE TABLE IF NOT EXISTS profiles(name TEXT PRIMARY KEY,removed INTEGER NOT NULL DEFAULT 0,policy TEXT NOT NULL DEFAULT '{}');")?;
    Ok(c)
}
fn change(
    c: &mut Connection,
    name: &str,
    initial: Option<&str>,
    credential: impl FnOnce() -> Result<()>,
) -> Result<()> {
    ensure!(name != "demo", "choose --profile NAME (demo is reserved)");
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if let Some(policy) = initial {
        ensure!(
            tx.execute(
                "INSERT OR IGNORE INTO profiles(name,policy) VALUES(?,?)",
                [name, policy]
            )? == 1,
            "choose a fresh profile alias"
        );
    } else {
        tx.execute("INSERT INTO profiles(name,removed) VALUES(?,1) ON CONFLICT(name) DO UPDATE SET removed=1, policy='{}'",[name])?;
    }
    credential()?;
    tx.commit()
        .context("keyring changed but local index commit failed")
}
// A rotation finishing after removal must not recreate the keyring item.
pub fn refresh(c: &mut Connection, name: &str, save: impl FnOnce() -> Result<()>) -> Result<()> {
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let removed: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM profiles WHERE name=? AND removed=1)",
        [name],
        |r| r.get(0),
    )?;
    ensure!(!removed, "profile removed");
    save()?;
    Ok(tx.commit()?)
}
pub fn register(a: &Account) -> Result<()> {
    register_with_preset(a, None)
}
pub fn register_with_preset(a: &Account, preset: Option<policy::Preset>) -> Result<()> {
    let initial = preset.map(policy::Preset::initial).transpose()?;
    change(
        &mut db()?,
        &a.name,
        Some(initial.as_deref().unwrap_or("{}")),
        || {
            let key = entry(&a.name)?;
            ensure!(
                matches!(key.get_password(), Err(keyring::Error::NoEntry)),
                "profile exists or keyring unavailable"
            );
            key.set_password(&serde_json::to_string(a)?)
                .map_err(|_| anyhow!("cannot save keyring profile"))
        },
    )
}
fn list(c: &Connection) -> Result<Value> {
    let mut q = c.prepare("SELECT name FROM profiles WHERE removed=0 ORDER BY name")?;
    let names = q
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(json!({"profiles":names}))
}
pub fn profiles() -> Result<Value> {
    list(&db()?)
}
pub fn remove(name: String) -> Result<Value> {
    ensure!(name != "demo", "choose a named profile");
    change(&mut db()?, &name, None, || {
        let _ = Account::load(name.clone())?;
        entry(&name)?
            .delete_credential()
            .map_err(|_| anyhow!("cannot remove keyring profile"))
    })?;
    Ok(json!({"removed":name}))
}
pub fn import(
    name: String,
    path: &Path,
    drafts: bool,
    smtp: bool,
    preset: Option<policy::Preset>,
) -> Result<Value> {
    ensure!(name != "demo", "choose a named profile");
    let a = mobile::import(path, name, drafts, smtp)?;
    register_with_preset(&a, preset)?;
    Ok(json!({"profile":a.name,"read_only":!a.write,"drafts":a.write,"smtp_configured":smtp}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retired_alias_blocks_oauth_refresh() -> Result<()> {
        let mut c = open(":memory:".as_ref())?;
        refresh(&mut c, "work", || Ok(()))?;
        change(&mut c, "work", None, || Ok(()))?;
        assert!(refresh(&mut c, "work", || panic!("must not recreate credential")).is_err());
        Ok(())
    }
    #[test]
    fn registry() -> Result<()> {
        let mut db = open(":memory:".as_ref())?;
        change(&mut db, "office", Some("{}"), || Ok(()))?;
        assert_eq!(list(&db)?, json!({"profiles":["office"]}));
        assert!(change(&mut db, "office", None, || anyhow::bail!("locked")).is_err());
        assert_eq!(list(&db)?["profiles"][0], "office");
        change(&mut db, "office", None, || Ok(()))?;
        assert_eq!(list(&db)?["profiles"], json!([]));
        assert!(change(&mut db, "office", Some("{}"), || Ok(())).is_err());
        Ok(())
    }
    #[test]
    fn trust_required() {
        assert!(
            Cli::try_parse_from([
                "mailwake",
                "--profile",
                "work",
                "import",
                "--mobileconfig",
                "fixture"
            ])
            .is_err()
        );
        assert!(
            Cli::try_parse_from([
                "mailwake",
                "--profile",
                "work",
                "import",
                "--mobileconfig",
                "fixture",
                "--trusted"
            ])
            .is_ok()
        );
    }
}

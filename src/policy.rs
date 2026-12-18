use super::*;
use rusqlite::{Connection, OptionalExtension};
use serde::Deserialize;

const OPS: [&str; 6] = ["read", "draft", "mark", "move", "extract", "send"];
#[derive(Clone, Copy, clap::ValueEnum, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Preset {
    Readonly,
    Assistant,
    Organizer,
    Operator,
}
impl Preset {
    fn apply(self, p: &mut Policy) {
        p.read = true;
        p.draft = matches!(self, Self::Assistant | Self::Operator);
        p.extract = p.draft;
        p.mark = matches!(self, Self::Organizer | Self::Operator);
        p.move_messages = p.mark;
        p.send = false;
    }
    pub fn initial(self) -> Result<String> {
        let mut p = Policy::default();
        self.apply(&mut p);
        Ok(serde_json::to_string(&p)?)
    }
    pub fn preview(self) -> Value {
        let mut p = Policy::default();
        self.apply(&mut p);
        json!({"profile":"demo","preview":true,"simulation":true,"preset":self,"desired":{"read":p.read,"draft":p.draft,"mark":p.mark,"move":p.move_messages,"extract":p.extract,"send":p.send}})
    }
}
#[derive(Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
struct Policy {
    read: bool,
    draft: bool,
    mark: bool,
    #[serde(rename = "move")]
    move_messages: bool,
    extract: bool,
    send: bool,
    hourly_limit: u32,
    #[serde(
        deserialize_with = "addresses",
        skip_serializing_if = "Option::is_none"
    )]
    recipients: Option<Vec<String>>,
}
// Absent means unrestricted; explicit null must not silently disable a list.
fn addresses<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Vec<String>>, D::Error> {
    Vec::deserialize(d).map(Some)
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            read: true,
            draft: true,
            mark: false,
            move_messages: false,
            extract: true,
            send: true,
            hourly_limit: 10,
            recipients: None,
        }
    }
}
impl Policy {
    fn allows(&self, a: &Account, op: &str) -> bool {
        if a.demo() {
            return OPS.contains(&op);
        }
        match op {
            "read" => self.read,
            "draft" => a.write && self.draft,
            "extract" => self.read && self.extract,
            "mark" => a.write && self.mark,
            "move" => a.write && self.move_messages,
            "send" => {
                a.write
                    && a.smtp.is_some()
                    && self.send
                    && self.hourly_limit > 0
                    && self.recipients.as_ref().is_none_or(|r| !r.is_empty())
            }
            _ => false,
        }
    }
    fn parse(raw: &str) -> Result<Self> {
        let p: Self = serde_json::from_str(raw).map_err(|_| anyhow!("invalid policy JSON"))?;
        if let Some(list) = &p.recipients {
            ensure!(list.iter().all(|s| valid(s)), "invalid recipient policy");
        }
        Ok(p)
    }
}
fn valid(s: &str) -> bool {
    !s.contains(char::is_control) && s.parse::<lettre::Address>().is_ok()
}
fn load(c: &Connection, a: &Account) -> Result<Policy> {
    let row = c
        .query_row(
            "SELECT removed,policy FROM profiles WHERE name=?",
            [&a.name],
            |r| Ok((r.get::<_, bool>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?;
    match row {
        None => anyhow::bail!("missing profile policy; check MAILWAKE_HOME"),
        Some((true, _)) => anyhow::bail!("profile removed"),
        Some((false, raw)) => Policy::parse(&raw),
    }
}
// Lock before reading limits so a concurrent policy edit cannot be lost.
fn update_preset(c: &mut Connection, a: &Account, preset: Preset) -> Result<()> {
    let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let mut p = load(&tx, a)?;
    preset.apply(&mut p);
    set(&tx, a, &serde_json::to_string(&p)?)?;
    Ok(tx.commit()?)
}
fn set(c: &Connection, a: &Account, raw: &str) -> Result<()> {
    Policy::parse(raw)?;
    ensure!(c.execute("INSERT INTO profiles(name,policy) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET policy=excluded.policy WHERE removed=0",[&a.name,raw])?==1,"profile removed");
    Ok(())
}
// Serialize the policy check and rolling window across CLI processes.
fn reserve(c: &mut Connection, a: &Account, recipients: &[String]) -> Result<()> {
    let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let p = load(&tx, a)?;
    ensure!(p.allows(a, "send"), "sending disabled");
    ensure!(
        !recipients.is_empty()
            && recipients
                .iter()
                .all(|r| valid(r) && p.recipients.as_ref().is_none_or(|list| list.contains(r))),
        "recipient denied"
    );
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS reservations(name TEXT NOT NULL, at INTEGER NOT NULL);
 DELETE FROM reservations WHERE at<=unixepoch()-3600;",
    )?;
    let count: u32 = tx.query_row(
        "SELECT count(*) FROM reservations WHERE name=?",
        [&a.name],
        |r| r.get(0),
    )?;
    ensure!(count < p.hourly_limit, "hourly send limit reached");
    tx.execute("INSERT INTO reservations VALUES(?,unixepoch())", [&a.name])?;
    Ok(tx.commit()?)
}
fn record(c: &Connection, op: &str, status: &str) -> Result<()> {
    let op = if OPS.contains(&op) { op } else { "other" };
    let status = match status {
        "ok" | "error" | "denied" | "failed" | "approved" | "sent" | "rejected" | "pending"
        | "success" | "attempt" => status,
        _ => "other",
    };
    c.execute_batch("CREATE TABLE IF NOT EXISTS audit(at INTEGER NOT NULL,op TEXT NOT NULL,status TEXT NOT NULL)")?;
    c.execute("INSERT INTO audit VALUES(unixepoch(),?,?)", [op, status])?;
    Ok(())
}

impl Account {
    pub fn audit(&self, op: &str, status: &str) -> Result<()> {
        if self.demo() {
            return Ok(());
        }
        record(&accounts::db()?, op, status)
    }
    pub fn reserve_send(&self, recipients: &[String]) -> Result<()> {
        if self.demo() {
            return Ok(());
        }
        reserve(&mut accounts::db()?, self, recipients)
    }
    fn policy(&self) -> Result<Policy> {
        if self.demo() {
            Ok(Policy::default())
        } else {
            load(&accounts::db()?, self)
        }
    }
    pub fn permit(&self, op: &str) -> Result<()> {
        ensure!(
            self.policy()?.allows(self, op),
            "operation denied by profile policy"
        );
        Ok(())
    }
    pub fn capabilities(&self) -> Result<Value> {
        let p = self.policy()?;
        let mut v = json!({"profile":self.name,"simulation":self.demo(),"interactive_send":!self.demo() && p.allows(self,"send"),"hourly_limit":(!self.demo()).then_some(p.hourly_limit),"recipient_allowlist":p.recipients.is_some()});
        for op in OPS {
            v[op] = json!(p.allows(self, op));
        }
        Ok(v)
    }
    pub fn set_preset(&self, preset: Preset) -> Result<Value> {
        if self.demo() {
            return Ok(preset.preview());
        }
        update_preset(&mut accounts::db()?, self, preset)?;
        self.capabilities()
    }
    pub fn set_policy(&self, path: &std::path::Path) -> Result<Value> {
        ensure!(!self.demo(), "choose a named profile");
        let meta = path.symlink_metadata()?;
        ensure!(
            meta.is_file() && meta.len() <= 65536,
            "expected regular policy file up to 64 KiB"
        );
        set(&accounts::db()?, self, &std::fs::read_to_string(path)?)?;
        self.capabilities()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn atomic_limit() -> Result<()> {
        let d = tempfile::tempdir()?;
        let path = d.path().canonicalize()?.join("local.db");
        let mut c = accounts::open(&path)?;
        let a = fixture();
        set(
            &c,
            &a,
            r#"{"hourly_limit":1,"recipients":["a@example.org"]}"#,
        )?;
        assert!(
            reserve(
                &mut c,
                &a,
                &["a@example.org".into(), "b@example.org".into()]
            )
            .is_err()
        );
        assert!(reserve(&mut c, &a, &[]).is_err());
        let send = || {
            reserve(
                &mut accounts::open(&path).unwrap(),
                &a,
                &["a@example.org".into()],
            )
        };
        std::thread::scope(|s| {
            let left = s.spawn(send);
            let right = s.spawn(send);
            assert_ne!(left.join().unwrap().is_ok(), right.join().unwrap().is_ok());
        });
        assert!(send().is_err());
        c.execute("UPDATE reservations SET at=at-3601", [])?;
        send()?;
        Ok(())
    }
    #[test]
    fn private_audit() -> Result<()> {
        let c = accounts::open(":memory:".as_ref())?;
        record(&c, "send", "ok")?;
        record(&c, "a@example.org", "fixture-secret")?;
        let raw = c.query_row("SELECT group_concat(op||':'||status) FROM audit", [], |r| {
            r.get::<_, String>(0)
        })?;
        assert_eq!(raw, "send:ok,other:other");
        Ok(())
    }
    fn fixture() -> Account {
        let mut a = Account::load("demo".into()).unwrap();
        a.name = "work".into();
        a.smtp = Some("smtp.example.org".into());
        a
    }
    #[test]
    fn preset_update_preserves_limits_and_ceiling() -> Result<()> {
        let mut c = accounts::open(":memory:".as_ref())?;
        let mut a = fixture();
        set(
            &c,
            &a,
            r#"{"recipients":["a@example.org"],"hourly_limit":1}"#,
        )?;
        reserve(&mut c, &a, &["a@example.org".into()])?;
        update_preset(&mut c, &a, Preset::Operator)?;
        let p = load(&c, &a)?;
        assert!(p.mark && p.move_messages && p.draft && !p.allows(&a, "send"));
        assert_eq!(p.hourly_limit, 1);
        assert_eq!(p.recipients.as_ref().unwrap(), &["a@example.org"]);
        assert_eq!(
            c.query_row("SELECT count(*) FROM reservations", [], |r| r
                .get::<_, i64>(0))?,
            1
        );
        a.write = false;
        for op in ["draft", "mark", "move", "send"] {
            assert!(!p.allows(&a, op));
        }
        set(&c, &a, r#"{"recipients":[],"hourly_limit":0}"#)?;
        update_preset(&mut c, &a, Preset::Assistant)?;
        let p = load(&c, &a)?;
        assert_eq!(p.recipients, Some(vec![]));
        assert_eq!(p.hourly_limit, 0);
        Ok(())
    }
    #[test]
    fn preset_storage_errors() -> Result<()> {
        let mut c = accounts::open(":memory:".as_ref())?;
        let a = fixture();
        assert!(update_preset(&mut c, &a, Preset::Operator).is_err());
        c.execute(
            "INSERT INTO profiles(name,policy) VALUES('work','broken')",
            [],
        )?;
        assert!(update_preset(&mut c, &a, Preset::Operator).is_err());
        assert!(load(&c, &a).is_err());
        set(&c, &a, &Preset::Readonly.initial()?)?;
        c.execute_batch("PRAGMA query_only=ON")?;
        assert!(update_preset(&mut c, &a, Preset::Operator).is_err());
        assert!(!load(&c, &a)?.draft);
        Ok(())
    }
    #[test]
    fn missing_policy_fails_closed() -> Result<()> {
        let c = accounts::open(":memory:".as_ref())?;
        assert!(load(&c, &fixture()).is_err());
        Ok(())
    }
    #[test]
    fn grants() -> Result<()> {
        let c = accounts::open(":memory:".as_ref())?;
        let mut a = fixture();
        set(&c, &a, "{}")?;
        let p = load(&c, &a)?;
        for op in ["draft", "read", "send", "extract"] {
            assert!(p.allows(&a, op));
        }
        for op in ["mark", "move", "other"] {
            assert!(!p.allows(&a, op));
        }
        set(
            &c,
            &a,
            r#"{"mark":true,"move":true,"read":false,"extract":true}"#,
        )?;
        let p = load(&c, &a)?;
        assert!(p.allows(&a, "mark") && p.allows(&a, "move"));
        assert!(!p.allows(&a, "extract"));
        a.write = false;
        assert!(!p.allows(&a, "draft") && !p.allows(&a, "send") && !p.allows(&a, "move"));
        assert!(set(&c, &a, r#"{"sends":true}"#).is_err());
        assert!(set(&c, &a, r#"{"recipients":["bad"]}"#).is_err());
        let demo = Account::load("demo".into())?;
        assert!(demo.permit("send").is_ok());
        assert!(demo.permit("unknown").is_err());
        assert_eq!(demo.capabilities()?["simulation"], true);
        Ok(())
    }
}

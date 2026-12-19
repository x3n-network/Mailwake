use super::*;
use std::path::Path;

// Read a single managed email payload. Never install unrelated profile settings.
pub fn load(path: &Path) -> Result<Account> {
    import(path, "mobile-check".into(), false, false)
}
fn hostname(host: &str) -> bool {
    host.len() <= 253
        && host.contains('.')
        && host.split('.').all(|s| {
            (1..=63).contains(&s.len())
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}
pub fn import(path: &Path, name: String, drafts: bool, smtp: bool) -> Result<Account> {
    let meta = path
        .symlink_metadata()
        .context("cannot open mail profile")?;
    ensure!(
        meta.is_file() && meta.len() <= 1_048_576,
        "expected a regular profile under 1 MiB"
    );
    let root = plist::Value::from_file(path).context("invalid mail profile")?;
    let payloads = root
        .as_dictionary()
        .and_then(|r| r.get("PayloadContent"))
        .and_then(plist::Value::as_array)
        .context("invalid mail profile")?;
    let mut matches = payloads
        .iter()
        .filter_map(plist::Value::as_dictionary)
        .filter(|m| {
            m.get("PayloadType").and_then(plist::Value::as_string) == Some("com.apple.mail.managed")
        });
    let m = matches.next().context("no mail payload")?;
    ensure!(
        matches.next().is_none(),
        "multiple mail accounts are not supported"
    );
    let text = |k: &str| {
        m.get(k)
            .and_then(plist::Value::as_string)
            .filter(|v| !v.is_empty() && !v.contains(char::is_control))
            .context("missing or invalid mail field")
    };
    ensure!(
        text("EmailAccountType")? == "EmailTypeIMAP"
            && text("IncomingMailServerAuthentication")? == "EmailAuthPassword"
            && m.get("IncomingMailServerUseSSL")
                .and_then(plist::Value::as_boolean)
                == Some(true)
            && m.get("IncomingMailServerPortNumber")
                .and_then(plist::Value::as_unsigned_integer)
                == Some(993),
        "requires IMAP password authentication on TLS port 993"
    );
    let host = text("IncomingMailServerHostName")?;
    ensure!(hostname(host), "invalid IMAP hostname");
    let email = text("IncomingMailServerUsername")?;
    let password = text("IncomingPassword")?;
    if drafts || smtp {
        ensure!(
            email.parse::<lettre::Address>().is_ok()
                && (!m.contains_key("EmailAddress") || text("EmailAddress")? == email),
            "drafts require matching mailbox and login"
        );
    }
    let smtp = if smtp {
        let server = text("OutgoingMailServerHostName")?;
        let same = "OutgoingPasswordSameAsIncomingPassword";
        let explicit = "OutgoingPassword";
        ensure!(
            hostname(server)
                && text("OutgoingMailServerAuthentication")? == "EmailAuthPassword"
                && text("OutgoingMailServerUsername")? == email
                && m.get("OutgoingMailServerUseSSL")
                    .and_then(plist::Value::as_boolean)
                    == Some(true)
                && m.get("OutgoingMailServerPortNumber")
                    .and_then(plist::Value::as_unsigned_integer)
                    == Some(465)
                && (m.contains_key(explicit)
                    || m.get(same).and_then(plist::Value::as_boolean) == Some(true))
                && (!m.contains_key(explicit) || text(explicit)? == password),
            "requires SMTP TLS 465 with matching password credentials"
        );
        Some(server.into())
    } else {
        None
    };
    Ok(Account {
        name,
        email: email.into(),
        imap: host.into(),
        password: password.into(),
        agent: None,
        oauth: None,
        write: drafts || smtp.is_some(),
        smtp,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trusted_import() -> Result<()> {
        let file = tempfile::NamedTempFile::new()?;
        let mut payload = json!({"PayloadType":"com.apple.mail.managed","EmailAccountType":"EmailTypeIMAP","IncomingMailServerAuthentication":"EmailAuthPassword","IncomingMailServerUseSSL":true,"IncomingMailServerPortNumber":993,"IncomingMailServerHostName":"imap.example.org","IncomingMailServerUsername":"a@example.org","IncomingPassword":"fixture","OutgoingMailServerHostName":"smtp.example.org","OutgoingMailServerUsername":"a@example.org","OutgoingMailServerPortNumber":465,"OutgoingMailServerAuthentication":"EmailAuthPassword","OutgoingMailServerUseSSL":true,"OutgoingPasswordSameAsIncomingPassword":true});
        let save = |v: &Value| plist::to_file_xml(file.path(), &json!({"PayloadContent":[v]}));
        save(&payload)?;
        let parse = |drafts, smtp| import(file.path(), "work".into(), drafts, smtp);
        let a = parse(false, false)?;
        assert!(!a.write && a.smtp.is_none() && a.name == "work");
        assert!(parse(true, false)?.write);
        assert_eq!(parse(true, true)?.smtp.as_deref(), Some("smtp.example.org"));
        payload["OutgoingMailServerPortNumber"] = json!(587);
        save(&payload)?;
        assert!(parse(true, true).is_err());
        assert!(load(file.path()).is_ok());
        Ok(())
    }
}

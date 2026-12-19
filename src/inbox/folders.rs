use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
pub(crate) fn checked(name: &str) -> Result<&str> {
    ensure!(
        !name.trim().is_empty()
            && name.len() <= 512
            && name.is_ascii()
            && !name.contains(char::is_control)
            && !name.contains(['"', '\\']),
        "unsupported mailbox name"
    );
    Ok(if name.eq_ignore_ascii_case("INBOX") {
        "INBOX"
    } else {
        name
    })
}
pub(super) fn demo_len(folder: &str) -> Result<usize> {
    match folder {
        "INBOX" => Ok(DEMO.len()),
        "Archive" => Ok(1),
        name if name.eq_ignore_ascii_case("Trash") => Ok(0),
        _ => anyhow::bail!("unknown demo folder"),
    }
}
impl Account {
    pub fn folders(&self) -> Result<Value> {
        let names = if self.demo() {
            vec!["INBOX".into(), "Archive".into(), "Trash".into()]
        } else {
            let mut s = self.login(self.access()?)?;
            s.list(Some(""), Some("*"))
                .context("folder list failed")?
                .iter()
                .map(|n| n.name().to_owned())
                .collect::<Vec<String>>()
        };
        let items: Vec<_> = names
            .iter()
            .map(|name| json!({"name":name,"supported":checked(name).is_ok(),"untrusted":true}))
            .collect();
        Ok(json!({"profile":self.name,"items":items}))
    }
    pub(super) fn scoped(&self, folder: &str, epoch: u32, uid: u32) -> String {
        if folder != "INBOX" {
            format!("{}:{}:{epoch}:{uid}", self.name, B64.encode(folder))
        } else if self.demo() {
            format!("demo-{uid}")
        } else {
            format!("{}-{epoch}-{uid}", self.name)
        }
    }
    pub(crate) fn folder_for(&self, id: &str) -> Result<String> {
        ensure!(
            !id.contains('@'),
            "use the MailWake id from inbox or search, not the Message-ID"
        );
        if !id.contains(':') {
            return Ok("INBOX".into());
        }
        let mut fields = id.split(':');
        ensure!(fields.next() == Some(self.name.as_str()), "wrong profile");
        let token = fields.next().context("missing folder")?;
        ensure!(token.len() <= 684, "invalid folder");
        let name = String::from_utf8(B64.decode(token)?)?;
        ensure!(checked(&name)? != "INBOX", "invalid folder ID");
        Ok(name)
    }
    pub(crate) fn uid(&self, id: &str, folder: &str, epoch: u32) -> Result<u32> {
        let uid = id
            .rsplit(['-', ':'])
            .next()
            .and_then(|x| x.parse::<u32>().ok())
            .context("invalid UID")?;
        ensure!(
            epoch > 0 && uid > 0 && self.scoped(folder, epoch, uid) == id,
            "stale or wrong profile/folder ID"
        );
        Ok(uid)
    }
}

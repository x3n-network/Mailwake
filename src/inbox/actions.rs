use super::*;
use imap::types::Flag;
type Session = imap::Session<imap::Connection>;
#[derive(Subcommand)]
pub enum Mark {
    #[command(name = "mark-read")]
    /// Mark a message as read
    Seen {
        /// MailWake message ID from inbox, browse or search
        id: String,
    },
    #[command(name = "mark-unread")]
    /// Mark a message as unread
    Unseen {
        /// MailWake message ID from inbox, browse or search
        id: String,
    },
    /// Flag a message
    Flag {
        /// MailWake message ID from inbox, browse or search
        id: String,
    },
    /// Clear a message flag
    Unflag {
        /// MailWake message ID from inbox, browse or search
        id: String,
    },
}
fn flags(s: &mut Session, uid: u32) -> Result<(bool, bool)> {
    let rows = s
        .uid_fetch(uid.to_string(), "(UID FLAGS)")
        .context("flag fetch failed")?;
    let row = rows
        .iter()
        .find(|r| r.uid == Some(uid))
        .context("message not found")?;
    Ok((
        !row.flags().contains(&Flag::Seen),
        row.flags().contains(&Flag::Flagged),
    ))
}
impl Account {
    fn select_message(&self, id: &str, folder: &str) -> Result<(Session, u32)> {
        let mut s = self.login(self.access()?)?;
        let mb = s.select(folder).context("cannot select folder")?;
        ensure!(!mb.is_read_only, "read-only folder");
        let uid = self.uid(id, folder, mb.uid_validity.context("missing UIDVALIDITY")?)?;
        Ok((s, uid))
    }
    pub fn mark(&self, cmd: Mark) -> Result<Value> {
        let (id, action, change, seen_flag, set) = match cmd {
            Mark::Seen { id } => (id, "mark-read", r"+FLAGS.SILENT (\Seen)", true, true),
            Mark::Unseen { id } => (id, "mark-unread", r"-FLAGS.SILENT (\Seen)", true, false),
            Mark::Flag { id } => (id, "flag", r"+FLAGS.SILENT (\Flagged)", false, true),
            Mark::Unflag { id } => (id, "unflag", r"-FLAGS.SILENT (\Flagged)", false, false),
        };
        let folder = self.folder_for(&id)?;
        let (unread, flagged) = if self.demo() {
            let (_, unread, flagged) = self.fetch(&id)?;
            if seen_flag {
                (!set, flagged)
            } else {
                (unread, set)
            }
        } else {
            let (mut s, uid) = self.select_message(&id, &folder)?;
            flags(&mut s, uid)?;
            ensure!(
                ask(&format!("{action} {id} in {folder:?}? Type {action}"))? == action,
                "cancelled"
            );
            s.uid_store(uid.to_string(), change)
                .context("STORE outcome uncertain; refresh before retrying")?;
            let state = flags(&mut s, uid).context("STORE unverified; refresh before retrying")?;
            ensure!(
                if seen_flag { !state.0 } else { state.1 } == set,
                "flag readback mismatch; refresh"
            );
            state
        };
        Ok(
            json!({"profile":self.name,"id":id,"action":action,"simulated":self.demo(),"unread":unread,"flagged":flagged}),
        )
    }
}

#[derive(Subcommand)]
pub enum Relocate {
    /// Move a message to the archive
    Archive {
        /// MailWake message ID from inbox, browse or search
        id: String,
        /// Mailbox folder name
        #[arg(long, default_value = "Archive")]
        folder: String,
    },
    /// Move a message to a folder
    Move {
        /// MailWake message ID from inbox, browse or search
        id: String,
        /// Destination folder name as shown by folders
        folder: String,
    },
    /// Move only, never permanently delete
    Trash {
        /// MailWake message ID from inbox, browse or search
        id: String,
        /// Mailbox folder name
        #[arg(long, default_value = "Trash")]
        folder: String,
    },
}
impl Account {
    pub fn relocate(&self, cmd: Relocate) -> Result<Value> {
        let (action, id, target) = match cmd {
            Relocate::Archive { id, folder } => ("archive", id, folder),
            Relocate::Move { id, folder } => ("move", id, folder),
            Relocate::Trash { id, folder } => ("trash", id, folder),
        };
        let dest = checked(&target)?;
        let source = self.folder_for(&id)?;
        ensure!(source != dest, "already in destination");
        let is_trash = action == "trash" || dest.eq_ignore_ascii_case("Trash");
        let confirm = || -> Result<()> {
            let word = if is_trash { "TRASH" } else { "MOVE" };
            ensure!(
                ask(&format!(
                    "{action} {id} from {source:?} to {dest:?}? Type {word}"
                ))? == word,
                "cancelled"
            );
            Ok(())
        };
        let mut result = json!({"profile":self.name,"id":id,"action":action,"destination":dest,"simulated":self.demo()});
        if self.demo() {
            self.fetch(&id)?;
            demo_len(dest)?;
            if is_trash {
                confirm()?;
            }
            return Ok(result);
        }
        let (mut s, uid) = self.select_message(&id, &source)?;
        ensure!(s.capabilities()?.has_str("MOVE"), "server MOVE required");
        let before = s
            .status(dest, "(UIDVALIDITY UIDNEXT)")
            .context("cannot inspect destination")?;
        let epoch = before
            .uid_validity
            .filter(|v| *v > 0)
            .context("missing destination UIDVALIDITY")?;
        let next = before
            .uid_next
            .filter(|v| *v > 0)
            .context("missing destination UIDNEXT")?;
        let rows = s
            .uid_fetch(uid.to_string(), "(UID BODY.PEEK[HEADER])")
            .context("cannot read source")?;
        let header = rows
            .iter()
            .find(|r| r.uid == Some(uid))
            .and_then(|r| r.header())
            .context("missing source header")?;
        confirm()?;
        s.uid_mv(uid.to_string(), dest)
            .context("MOVE outcome uncertain; inspect both folders before retrying")?;
        let moved = (|| -> Result<u32> {
            ensure!(
                s.uid_search(format!("UID {uid}"))?.is_empty(),
                "source still present"
            );
            let after = s.examine(dest)?;
            ensure!(after.uid_validity == Some(epoch), "destination changed");
            let end = after.uid_next.context("missing UIDNEXT")?;
            ensure!(
                end > next && end - next <= 50,
                "ambiguous destination range"
            );
            let rows = s.uid_fetch(format!("{next}:{}", end - 1), "(UID BODY.PEEK[HEADER])")?;
            let mut matches = rows
                .iter()
                .filter(|r| r.header() == Some(header))
                .filter_map(|r| r.uid)
                .filter(|u| (next..end).contains(u));
            let found = matches.next().context("missing moved message")?;
            ensure!(matches.next().is_none(), "ambiguous move");
            Ok(found)
        })()
        .context("MOVE unverified; inspect both folders before retrying")?;
        result["destination_id"] = json!(self.scoped(dest, epoch, moved));
        Ok(result)
    }
}

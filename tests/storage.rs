use std::{path::Path, process::Command};

fn command(home: &Path, action: &str) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mailwake"));
    cmd.env("MAILWAKE_HOME", home).arg(action);
    cmd
}

const STORES: [(&str, &str); 2] = [
    ("accounts", "accounts/local.sqlite3"),
    ("drafts", "queue.sqlite3"),
];

#[cfg(unix)]
mod unix {
    use super::*;
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn creates_private_databases_and_repairs_existing_modes() {
        for (action, relative) in STORES {
            let tmp = tempfile::tempdir().unwrap();
            let home = tmp.path().join("private");
            let path = home.join(relative);
            assert!(command(&home, action).output().unwrap().status.success());
            assert_eq!(mode(path.parent().unwrap()), 0o700);
            assert_eq!(mode(&path), 0o600);
            fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
            assert!(command(&home, action).output().unwrap().status.success());
            assert_eq!(mode(&path), 0o600);
        }
    }

    #[test]
    fn rejects_links_without_changing_target() {
        for (action, relative) in STORES {
            let tmp = tempfile::tempdir().unwrap();
            let home = tmp.path().join("private");
            let path = home.join(relative);
            assert!(command(&home, action).output().unwrap().status.success());
            fs::remove_file(&path).unwrap();
            let target = tmp.path().join("target");
            fs::write(&target, []).unwrap();
            fs::set_permissions(&target, fs::Permissions::from_mode(0o644)).unwrap();
            for hard in [true, false] {
                if hard {
                    fs::hard_link(&target, &path).unwrap();
                } else {
                    symlink(&target, &path).unwrap();
                }
                assert!(!command(&home, action).output().unwrap().status.success());
                assert_eq!(mode(&target), 0o644);
                assert_eq!(fs::metadata(&target).unwrap().len(), 0);
                fs::remove_file(&path).unwrap();
            }
        }
    }
}

#[test]
fn busy_waits_are_bounded() {
    use std::time::{Duration, Instant};
    for (action, relative) in STORES {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("private");
        assert!(command(&home, action).output().unwrap().status.success());
        let db = rusqlite::Connection::open(home.join(relative)).unwrap();
        db.execute_batch("BEGIN EXCLUSIVE").unwrap();
        let start = Instant::now();
        let result = command(&home, action).output().unwrap();
        let elapsed = start.elapsed();
        assert!(!result.status.success());
        assert!(
            (Duration::from_secs(1)..Duration::from_secs(4)).contains(&elapsed),
            "{action}: {elapsed:?}"
        );
        db.execute_batch("ROLLBACK").unwrap();
        assert!(command(&home, action).output().unwrap().status.success());
    }
}

#[test]
fn simultaneous_first_use_initializes_both_databases() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("private");
    let gate = std::sync::Barrier::new(8);
    std::thread::scope(|scope| {
        for (action, _) in STORES.into_iter().cycle().take(8) {
            let mut cmd = command(&home, action);
            let gate = &gate;
            scope.spawn(move || {
                gate.wait();
                let out = cmd.output().unwrap();
                assert!(out.status.success(), "{action}: {out:?}");
            });
        }
    });
    for (_, relative) in STORES {
        let db = rusqlite::Connection::open(home.join(relative)).unwrap();
        let check: String = db
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .unwrap();
        assert_eq!(check, "ok");
    }
}

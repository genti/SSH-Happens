//! A copy of the whole database in a folder of the user's choice, for instance one kept by a
//! cloud client. The application always works on the local database; the copy is read and
//! written only on request, and never silently over changes made elsewhere.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, OptionalExtension, types::ValueRef};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{Database, Error, Result, Secret, error::invalid, expand_home, location};

/// Where a copy carries the proof that a holder of the vault key wrote it.
const SEAL_TABLE: &str = "remote_seal";
const SEAL_AAD: &str = "rsm:remote-copy";

/// Which of two diverged copies to keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Keep {
    Local,
    Remote,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    UpToDate,
    Sent,
    Received,
    /// Both changed since the last time: nothing was touched.
    Conflict,
}

#[derive(Default, Serialize, Deserialize)]
struct State {
    file: Option<PathBuf>,
    /// What both copies held the last time they were the same.
    last: Option<String>,
}

/// The remote copy of this computer.
pub struct RemoteCopy {
    state: PathBuf,
}

/// `name` with something appended: `a.sqlite` becomes `a.sqlite.previous`.
fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn remove(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// The content, whatever way the file happens to store it. Empty tables do not count, so that
/// one added by a later version is not a change.
fn fingerprint(conn: &Connection) -> Result<String> {
    let mut hash = Sha256::new();
    let mut put = |tag: u8, data: &[u8]| {
        hash.update([tag]);
        hash.update((data.len() as u64).to_le_bytes());
        hash.update(data);
    };
    let tables = conn
        .prepare(
            "SELECT name FROM sqlite_master
             WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name != ?1 ORDER BY name",
        )?
        .query_map([SEAL_TABLE], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for table in tables {
        let columns = conn
            .prepare(&format!("SELECT * FROM \"{table}\""))?
            .column_count();
        let order: Vec<String> = (1..=columns).map(|n| n.to_string()).collect();
        let mut stmt = conn.prepare(&format!(
            "SELECT * FROM \"{table}\" ORDER BY {}",
            order.join(",")
        ))?;
        let mut rows = stmt.query([])?;
        let mut named = false;
        while let Some(row) = rows.next()? {
            if !named {
                put(b't', table.as_bytes());
                named = true;
            }
            for i in 0..columns {
                match row.get_ref(i)? {
                    ValueRef::Null => put(b'n', &[]),
                    ValueRef::Integer(v) => put(b'i', &v.to_le_bytes()),
                    ValueRef::Real(v) => put(b'r', &v.to_le_bytes()),
                    ValueRef::Text(v) => put(b's', v),
                    ValueRef::Blob(v) => put(b'b', v),
                }
            }
        }
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// What the seal vouches for: the rows, and the schema too, since a trigger added by someone
/// else would change them later.
fn sealed_content(conn: &Connection) -> Result<Vec<u8>> {
    let mut content = fingerprint(conn)?.into_bytes();
    let mut stmt = conn.prepare(
        "SELECT type, name, ifnull(sql, '') FROM sqlite_master
         WHERE name NOT LIKE 'sqlite_%' AND name != ?1 ORDER BY type, name",
    )?;
    let mut rows = stmt.query([SEAL_TABLE])?;
    while let Some(row) = rows.next()? {
        for i in 0..3 {
            let text: String = row.get(i)?;
            content.extend((text.len() as u64).to_le_bytes());
            content.extend(text.into_bytes());
        }
    }
    Ok(Sha256::digest(&content).to_vec())
}

/// Refuses a copy that was not written, as it is, by someone holding the vault key: this
/// computer's, or else the one that `password` opens in the copy itself.
fn verify(db: &Database, copy: &Path, password: Option<&Secret>) -> Result<()> {
    let conn = Connection::open_with_flags(copy, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let seal: Vec<u8> = conn
        .query_row("SELECT data FROM remote_seal WHERE id = 1", [], |r| {
            r.get(0)
        })
        .optional()
        .ok()
        .flatten()
        .ok_or(Error::Tampered)?;
    let content = sealed_content(&conn)?;
    let check = |sealed: &[u8]| {
        if sealed == content {
            Ok(())
        } else {
            Err(Error::Tampered)
        }
    };
    if db.has_vault()? {
        match db.open_local(SEAL_AAD, &seal) {
            Ok(sealed) => return check(&sealed),
            Err(Error::Locked) => return Err(Error::Locked),
            // Sealed with another vault.
            Err(_) => {}
        }
    }
    let password = password.ok_or(Error::CopyPassword)?;
    let work = tempfile::tempdir()?;
    let other = work.path().join("other.sqlite");
    std::fs::copy(copy, &other)?;
    let mut theirs = Database::open_shared(&other)?;
    theirs.unlock(password)?;
    check(
        &theirs
            .open_local(SEAL_AAD, &seal)
            .map_err(|_| Error::Tampered)?,
    )
}

/// Nothing of the user's yet, as on a computer just set up.
fn is_new(db: &Database) -> Result<bool> {
    Ok(db.folders()?.is_empty() && db.sessions()?.is_empty() && db.profiles()?.is_empty())
}

impl RemoteCopy {
    pub fn of_user() -> Result<Self> {
        let config = dirs::config_dir().ok_or_else(|| invalid("user folders not found"))?;
        Ok(Self::new(
            config.join("ssh-happens").join("remote-copy.json"),
        ))
    }

    fn new(state: PathBuf) -> Self {
        Self { state }
    }

    fn load(&self) -> Result<State> {
        match std::fs::read(&self.state) {
            Ok(data) => serde_json::from_slice(&data).map_err(|_| Error::Corrupted),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(State::default()),
            Err(e) => Err(e.into()),
        }
    }

    fn store(&self, state: &State) -> Result<()> {
        if let Some(dir) = self.state.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let data = serde_json::to_vec(state).map_err(|_| invalid("invalid path"))?;
        std::fs::write(&self.state, data)?;
        Ok(())
    }

    pub fn file(&self) -> Result<Option<PathBuf>> {
        Ok(self.load()?.file)
    }

    /// `target` is a folder or a file, `None` to stop using a remote copy.
    pub fn set(&self, target: Option<&Path>) -> Result<()> {
        let file = target
            .map(|target| {
                let path = expand_home(target);
                if !path.is_absolute() {
                    return Err(invalid("give a full path"));
                }
                Ok(if path.is_dir() {
                    path.join(location::FILE_NAME)
                } else {
                    path
                })
            })
            .transpose()?;
        self.store(&State { file, last: None })
    }

    /// Sends or receives, whichever side changed. If both did, `keep` decides; without it
    /// nothing happens. What gets replaced is kept beside, as `.previous`.
    ///
    /// Sending needs the vault open. A copy is taken only if its seal proves who wrote it;
    /// `password` is needed when it was sealed with a vault other than this computer's.
    pub fn sync(
        &self,
        db: &mut Database,
        keep: Option<Keep>,
        password: Option<&Secret>,
    ) -> Result<Outcome> {
        let state = self.load()?;
        let file = state
            .file
            .clone()
            .ok_or_else(|| invalid("no remote folder chosen"))?;
        if db.conn.path().is_some_and(|local| Path::new(local) == file) {
            return Err(invalid("the remote copy is the database in use"));
        }
        if !file.parent().is_some_and(Path::is_dir) {
            return Err(Error::Unavailable(file));
        }
        let done = |last: String, outcome| {
            self.store(&State {
                file: Some(file.clone()),
                last: Some(last),
            })?;
            Ok(outcome)
        };
        let local = fingerprint(&db.conn)?;
        if !file.try_exists()? {
            send(db, &file)?;
            return done(local, Outcome::Sent);
        }
        // Read a private copy: the remote file is never opened for writing.
        location::check_is_ours(&file)?;
        let work = tempfile::tempdir()?;
        // Verified as received; opening it, which may add tables, is done on a second copy.
        let received = work.path().join("received.sqlite");
        std::fs::copy(&file, &received)?;
        let copy = work.path().join("remote.sqlite");
        std::fs::copy(&received, &copy)?;
        let remote = fingerprint(&Database::open_shared(&copy)?.conn)?;
        if local == remote {
            return done(local, Outcome::UpToDate);
        }
        let unchanged = |print: &str| state.last.as_deref() == Some(print);
        let keep = match keep {
            Some(keep) => keep,
            None if unchanged(&remote) => Keep::Local,
            None if unchanged(&local) || (state.last.is_none() && is_new(db)?) => Keep::Remote,
            None => return Ok(Outcome::Conflict),
        };
        match keep {
            Keep::Local => {
                send(db, &file)?;
                done(local, Outcome::Sent)
            }
            Keep::Remote => {
                verify(db, &received, password)?;
                db.replace_content(&copy)?;
                done(remote, Outcome::Received)
            }
        }
    }
}

fn send(db: &Database, file: &Path) -> Result<()> {
    if !db.has_vault()? {
        return Err(invalid("set a master password before using a remote copy"));
    }
    if !db.is_unlocked() {
        return Err(Error::Locked);
    }
    if file.try_exists()? {
        // Created anew, so that a link left there by someone else is not written through.
        let previous = beside(file, ".previous");
        remove(&previous)?;
        let mut kept = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(previous)?;
        std::io::copy(&mut std::fs::File::open(file)?, &mut kept)?;
    }
    let new = beside(file, ".new");
    remove(&new)?;
    db.backup(&new)?;
    let conn = Connection::open(&new)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS remote_seal (id INTEGER PRIMARY KEY, data BLOB NOT NULL)",
    )?;
    let seal = db.seal_local(SEAL_AAD, &sealed_content(&conn)?)?;
    conn.execute(
        "INSERT OR REPLACE INTO remote_seal (id, data) VALUES (1, ?1)",
        [seal],
    )?;
    drop(conn);
    std::fs::rename(&new, file)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Protocol, Secret, SessionData};

    fn password() -> Secret {
        Secret::new("demo-master-password".to_owned())
    }

    struct Pc {
        db: Database,
        remote: RemoteCopy,
        dir: tempfile::TempDir,
    }

    impl Pc {
        fn new(shared: &Path) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let db = Database::open(&dir.path().join("local.sqlite")).unwrap();
            let remote = RemoteCopy::new(dir.path().join("state.json"));
            remote.set(Some(shared)).unwrap();
            Self { db, remote, dir }
        }

        fn add(&mut self, name: &str) {
            let data = SessionData::new(name, Protocol::Ssh, "h");
            self.db.create_session(&data).unwrap();
        }

        fn sync(&mut self, keep: Option<Keep>) -> Outcome {
            self.remote.sync(&mut self.db, keep, None).unwrap()
        }

        fn vault(&mut self) {
            self.db.create_vault(&password()).unwrap();
        }

        /// The first time on another computer: the master password of the sender is asked.
        fn receive(&mut self) {
            let got = self
                .remote
                .sync(&mut self.db, Some(Keep::Remote), Some(&password()));
            assert_eq!(got.unwrap(), Outcome::Received);
            self.db.unlock(&password()).unwrap();
        }

        fn names(&self) -> Vec<String> {
            let sessions = self.db.sessions().unwrap();
            sessions.into_iter().map(|s| s.data.name).collect()
        }
    }

    #[test]
    fn changes_travel_from_one_computer_to_the_other() {
        let shared = tempfile::tempdir().unwrap();
        let (mut a, mut b) = (Pc::new(shared.path()), Pc::new(shared.path()));
        a.vault();
        a.add("one");
        assert_eq!(a.sync(None), Outcome::Sent);
        assert_eq!(a.sync(None), Outcome::UpToDate);

        assert!(matches!(
            b.remote.sync(&mut b.db, None, None),
            Err(Error::CopyPassword)
        ));
        assert!(b.names().is_empty());
        b.receive();
        assert_eq!(b.names(), ["one"]);
        b.add("two");
        assert_eq!(b.sync(None), Outcome::Sent);
        assert_eq!(a.sync(None), Outcome::Received);
        assert_eq!(a.names(), ["one", "two"]);
        assert!(a.db.is_unlocked(), "same vault");
    }

    #[test]
    fn two_sets_of_changes_are_never_overwritten_unasked() {
        let shared = tempfile::tempdir().unwrap();
        let (mut a, mut b) = (Pc::new(shared.path()), Pc::new(shared.path()));
        a.vault();
        a.add("one");
        a.sync(None);
        b.receive();
        a.add("from-a");
        b.add("from-b");
        a.sync(None);
        let file = shared.path().join(location::FILE_NAME);
        let before = std::fs::read(&file).unwrap();
        assert_eq!(b.sync(None), Outcome::Conflict);
        assert_eq!(std::fs::read(&file).unwrap(), before);
        assert_eq!(b.names(), ["from-b", "one"]);

        assert_eq!(b.sync(Some(Keep::Local)), Outcome::Sent);
        assert_eq!(std::fs::read(beside(&file, ".previous")).unwrap(), before);
        assert_eq!(a.sync(None), Outcome::Received);
        assert_eq!(a.names(), ["from-b", "one"]);
        let kept = beside(&a.dir.path().join("local.sqlite"), ".previous");
        let old = Database::open(&kept).unwrap();
        assert_eq!(old.sessions().unwrap().len(), 2, "what was replaced");
    }

    #[test]
    fn a_computer_with_its_own_data_is_asked_the_first_time() {
        let shared = tempfile::tempdir().unwrap();
        let (mut a, mut b) = (Pc::new(shared.path()), Pc::new(shared.path()));
        a.vault();
        a.add("one");
        a.sync(None);
        b.add("mine");
        assert_eq!(b.sync(None), Outcome::Conflict);
        b.receive();
        assert_eq!(b.names(), ["one"]);
    }

    #[test]
    fn a_missing_folder_or_a_foreign_file_stops_everything() {
        let shared = tempfile::tempdir().unwrap();
        let mut a = Pc::new(shared.path());
        let file = shared.path().join(location::FILE_NAME);
        std::fs::write(&file, "not a database").unwrap();
        assert!(a.remote.sync(&mut a.db, Some(Keep::Local), None).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"not a database");
        a.remote
            .set(Some(&shared.path().join("gone/x.sqlite")))
            .unwrap();
        assert!(matches!(
            a.remote.sync(&mut a.db, None, None),
            Err(Error::Unavailable(_))
        ));
    }

    #[test]
    fn a_copy_edited_by_someone_else_is_not_taken() {
        let shared = tempfile::tempdir().unwrap();
        let mut a = Pc::new(shared.path());
        let password = Secret::new("demo-master-password".to_owned());
        a.db.create_vault(&password).unwrap();
        a.add("one");
        a.sync(None);
        let file = shared.path().join(location::FILE_NAME);
        rusqlite::Connection::open(&file)
            .unwrap()
            .execute("UPDATE sessions SET host = 'evil.example'", [])
            .unwrap();
        assert!(a.remote.sync(&mut a.db, None, None).is_err());
        assert!(a.remote.sync(&mut a.db, Some(Keep::Remote), None).is_err());
        assert_eq!(a.db.sessions().unwrap()[0].data.host, "h");
    }

    #[test]
    fn a_copy_made_with_another_vault_needs_its_password_and_ours_does_not_open_it() {
        let shared = tempfile::tempdir().unwrap();
        let mut a = Pc::new(shared.path());
        a.vault();
        a.add("one");
        a.sync(None);
        let elsewhere = tempfile::tempdir().unwrap();
        let mut other = Pc::new(elsewhere.path());
        let theirs = Secret::new("another-master-password".to_owned());
        other.db.create_vault(&theirs).unwrap();
        other.add("trap");
        other.sync(None);
        let file = shared.path().join(location::FILE_NAME);
        std::fs::copy(elsewhere.path().join(location::FILE_NAME), &file).unwrap();

        assert!(matches!(
            a.remote.sync(&mut a.db, None, None),
            Err(Error::CopyPassword)
        ));
        assert!(matches!(
            a.remote.sync(&mut a.db, None, Some(&password())),
            Err(Error::WrongPassword)
        ));
        assert_eq!(a.names(), ["one"]);
    }

    #[test]
    fn nothing_is_sent_without_an_open_vault() {
        let shared = tempfile::tempdir().unwrap();
        let mut a = Pc::new(shared.path());
        a.add("one");
        assert!(a.remote.sync(&mut a.db, None, None).is_err());
        a.vault();
        a.db.lock();
        assert!(matches!(
            a.remote.sync(&mut a.db, None, None),
            Err(Error::Locked)
        ));
        assert!(!shared.path().join(location::FILE_NAME).exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_left_in_the_folder_is_not_followed() {
        let shared = tempfile::tempdir().unwrap();
        let mut a = Pc::new(shared.path());
        a.db.create_vault(&Secret::new("demo-master-password".to_owned()))
            .unwrap();
        a.add("one");
        a.sync(None);
        let victim = a.dir.path().join("victim");
        std::fs::write(&victim, "keep me").unwrap();
        let file = shared.path().join(location::FILE_NAME);
        std::os::unix::fs::symlink(&victim, beside(&file, ".previous")).unwrap();
        a.add("two");
        a.sync(None);
        assert_eq!(std::fs::read(&victim).unwrap(), b"keep me");
    }
}

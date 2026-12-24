//! Where the database is: the local default, or a place chosen by the user, for example a
//! folder on a network share.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use crate::{Database, Error, Result, error::invalid, expand_home};

const APP: &str = "ssh-happens";
pub const FILE_NAME: &str = "ssh-happens.sqlite";
/// The names used before the application was renamed: what is found under them stays in use.
const OLD_APP: &str = "remote-sessions-manager";
const OLD_FILE_NAME: &str = "rsm.sqlite";

/// `old` only if it is there and `new` is not.
fn current_or_old(new: PathBuf, old: PathBuf) -> PathBuf {
    if !new.exists() && old.exists() {
        old
    } else {
        new
    }
}

/// `SSHH_DB`, or the name it had before.
fn from_environment() -> Option<std::ffi::OsString> {
    std::env::var_os("SSHH_DB").or_else(|| std::env::var_os("RSM_DB"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Default,
    /// Chosen in the application and remembered on this computer.
    Chosen,
    /// Set with `SSHH_DB`.
    Environment,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub path: PathBuf,
    pub source: Source,
}

/// The two files of this computer that decide where the database is.
struct Paths {
    /// Holds the chosen path, if any.
    pointer: PathBuf,
    default: PathBuf,
}

impl Paths {
    fn of_user() -> Result<Self> {
        let missing = || invalid("user folders not found");
        Self::in_dirs(
            &dirs::data_dir().ok_or_else(missing)?,
            &dirs::config_dir().ok_or_else(missing)?,
        )
    }

    fn in_dirs(data: &Path, config: &Path) -> Result<Self> {
        let paths = Self {
            pointer: current_or_old(
                config.join(APP).join("database-path"),
                config.join(OLD_APP).join("database-path"),
            ),
            default: current_or_old(
                data.join(APP).join(FILE_NAME),
                data.join(OLD_APP).join(OLD_FILE_NAME),
            ),
        };
        for file in [&paths.pointer, &paths.default] {
            if let Some(dir) = file.parent() {
                std::fs::create_dir_all(dir)?;
            }
        }
        Ok(paths)
    }

    fn location(&self) -> Result<Location> {
        let (path, source) = match std::fs::read_to_string(&self.pointer) {
            Ok(text) if !text.trim().is_empty() => (PathBuf::from(text.trim()), Source::Chosen),
            Ok(_) => (self.default.clone(), Source::Default),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                (self.default.clone(), Source::Default)
            }
            Err(e) => return Err(e.into()),
        };
        Ok(Location { path, source })
    }

    fn choose(&self, current: Option<&Database>, target: Option<&Path>) -> Result<Database> {
        let Some(target) = target else {
            let db = Location {
                path: self.default.clone(),
                source: Source::Default,
            }
            .open()?;
            match std::fs::remove_file(&self.pointer) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
            return Ok(db);
        };
        let mut path = expand_home(target);
        if !path.is_absolute() {
            return Err(invalid("give a full path"));
        }
        if path.is_dir() {
            path = current_or_old(path.join(FILE_NAME), path.join(OLD_FILE_NAME));
        }
        let text = path.to_str().ok_or_else(|| invalid("invalid path"))?;
        if path.exists() {
            check_is_ours(&path)?;
        } else {
            // A new place starts as a copy of what is in use; nothing is ever overwritten.
            let current = current.ok_or_else(|| Error::Unavailable(path.clone()))?;
            current.backup(&path)?;
        }
        let db = Location {
            path: path.clone(),
            source: Source::Chosen,
        }
        .open()?;
        std::fs::write(&self.pointer, text)?;
        Ok(db)
    }
}

/// An existing file is used only if it already is one of our databases.
pub(crate) fn check_is_ours(path: &Path) -> Result<()> {
    let foreign = || invalid("the file exists and is not an SSH Happens database");
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| foreign())?;
    let ours = conn.query_row(
        "SELECT count(*) = 3 FROM sqlite_master
         WHERE type = 'table' AND name IN ('meta', 'sessions', 'secrets')",
        [],
        |r| r.get::<_, bool>(0),
    );
    match ours {
        Ok(true) => Ok(()),
        _ => Err(foreign()),
    }
}

impl Location {
    /// The database this computer uses.
    pub fn current() -> Result<Self> {
        if let Some(path) = from_environment() {
            return Ok(Self {
                path: path.into(),
                source: Source::Environment,
            });
        }
        Paths::of_user()?.location()
    }

    /// Opens the database. A chosen file that is missing is an error: an unmounted share
    /// must not turn into a new, empty database.
    pub fn open(&self) -> Result<Database> {
        match self.source {
            Source::Default => Database::open(&self.path),
            Source::Environment => Database::open_shared(&self.path),
            Source::Chosen if self.path.is_file() => Database::open_shared(&self.path),
            Source::Chosen => Err(Error::Unavailable(self.path.clone())),
        }
    }

    /// Changes the database used by this computer and opens it. `target` is a folder or a
    /// file, `None` the local default. A missing file is created as a copy of `current`.
    pub fn choose(current: Option<&Database>, target: Option<&Path>) -> Result<Database> {
        if from_environment().is_some() {
            return Err(invalid("the SSHH_DB variable already sets the database"));
        }
        Paths::of_user()?.choose(current, target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Protocol, SessionData};

    /// Bytes 18 and 19 of the header: 1 is a rollback journal, 2 is WAL.
    fn journal(path: &Path) -> u8 {
        std::fs::read(path).unwrap()[18]
    }

    #[test]
    fn moving_to_a_share_copies_once_and_never_recreates() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths {
            pointer: dir.path().join("pointer"),
            default: dir.path().join("local.sqlite"),
        };
        let mut local = paths.location().unwrap().open().unwrap();
        local
            .create_session(&SessionData::new("a", Protocol::Ssh, "h"))
            .unwrap();
        assert_eq!(journal(&paths.default), 2);

        let share = dir.path().join("share");
        std::fs::create_dir(&share).unwrap();
        let shared = paths.choose(Some(&local), Some(&share)).unwrap();
        assert_eq!(shared.sessions().unwrap().len(), 1);
        let file = share.join(FILE_NAME);
        assert_eq!(journal(&file), 1, "WAL does not work on network shares");
        assert_eq!(paths.location().unwrap().path, file);
        drop(shared);

        // A second computer finds it there and does not overwrite it.
        let other = Database::open_in_memory().unwrap();
        let again = paths.choose(Some(&other), Some(&share)).unwrap();
        assert_eq!(again.sessions().unwrap().len(), 1);
        drop(again);

        // Share not mounted.
        std::fs::rename(&file, dir.path().join("away")).unwrap();
        assert!(matches!(
            paths.location().unwrap().open(),
            Err(Error::Unavailable(_))
        ));
        assert!(!file.exists());
        assert!(paths.choose(None, Some(&share)).is_err());

        paths.choose(None, None).unwrap();
        assert_eq!(paths.location().unwrap().source, Source::Default);
    }

    #[test]
    fn foreign_files_are_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths {
            pointer: dir.path().join("pointer"),
            default: dir.path().join("local.sqlite"),
        };
        let other = dir.path().join("other.sqlite");
        let conn = Connection::open(&other).unwrap();
        conn.execute_batch("CREATE TABLE t (x)").unwrap();
        drop(conn);
        let before = std::fs::read(&other).unwrap();
        assert!(paths.choose(None, Some(&other)).is_err());
        assert_eq!(std::fs::read(&other).unwrap(), before);
        assert!(!paths.pointer.exists());
    }

    #[test]
    fn data_left_under_the_old_name_stays_in_use() {
        let dir = tempfile::tempdir().unwrap();
        let (data, config) = (dir.path().join("data"), dir.path().join("config"));

        // A new installation uses the new name and creates nothing under the old one.
        let fresh = Paths::in_dirs(&data, &config).unwrap();
        assert_eq!(fresh.default, data.join("ssh-happens/ssh-happens.sqlite"));
        assert_eq!(fresh.pointer, config.join("ssh-happens/database-path"));
        assert!(!data.join("remote-sessions-manager").exists());

        // An existing one is used where it is: nothing is moved or copied.
        for old in [&data, &config] {
            std::fs::create_dir_all(old.join("remote-sessions-manager")).unwrap();
        }
        std::fs::write(data.join("remote-sessions-manager/rsm.sqlite"), "x").unwrap();
        std::fs::write(
            config.join("remote-sessions-manager/database-path"),
            "/s/db",
        )
        .unwrap();
        let upgraded = Paths::in_dirs(&data, &config).unwrap();
        assert_eq!(
            upgraded.default,
            data.join("remote-sessions-manager/rsm.sqlite")
        );
        assert_eq!(upgraded.location().unwrap().path, PathBuf::from("/s/db"));
        assert!(!data.join("ssh-happens/ssh-happens.sqlite").exists());
    }

    #[test]
    fn a_shared_folder_keeps_the_file_it_already_has() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths {
            pointer: dir.path().join("pointer"),
            default: dir.path().join("local.sqlite"),
        };
        let share = dir.path().join("share");
        std::fs::create_dir(&share).unwrap();
        drop(Database::open(&share.join("rsm.sqlite")).unwrap());
        drop(paths.choose(None, Some(&share)).unwrap());
        assert_eq!(paths.location().unwrap().path, share.join("rsm.sqlite"));
        assert!(!share.join(FILE_NAME).exists());
    }
}

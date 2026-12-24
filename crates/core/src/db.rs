use std::{fs::OpenOptions, io::Write, path::Path, time::Duration};

use rusqlite::Connection;

use crate::{Result, error::invalid, vault::Unlocked};

const SCHEMA_VERSION: i64 = 2;

const SCHEMA: &str = "
CREATE TABLE meta (key TEXT PRIMARY KEY, value BLOB NOT NULL);
CREATE TABLE profiles (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    username TEXT NOT NULL,
    domain TEXT NOT NULL,
    auth TEXT NOT NULL,
    key_path TEXT
);
CREATE TABLE folders (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    parent_id INTEGER REFERENCES folders(id),
    name TEXT NOT NULL,
    profile_id INTEGER REFERENCES profiles(id)
);
CREATE TABLE sessions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    folder_id INTEGER REFERENCES folders(id),
    name TEXT NOT NULL,
    protocol TEXT NOT NULL,
    host TEXT NOT NULL,
    port INTEGER NOT NULL,
    cred_mode TEXT NOT NULL,
    profile_id INTEGER REFERENCES profiles(id),
    identity TEXT,
    jump_id INTEGER REFERENCES sessions(id) DEFERRABLE INITIALLY DEFERRED,
    forwards TEXT NOT NULL,
    tags TEXT NOT NULL,
    notes TEXT NOT NULL,
    favorite INTEGER NOT NULL
);
CREATE INDEX sessions_folder ON sessions(folder_id);
CREATE TABLE secrets (
    owner TEXT NOT NULL,
    owner_id INTEGER NOT NULL,
    field TEXT NOT NULL,
    data BLOB NOT NULL,
    PRIMARY KEY (owner, owner_id, field)
);
";

const SCHEMA_V2: &str = "
CREATE TABLE known_hosts (
    kind TEXT NOT NULL,
    host TEXT NOT NULL,
    port INTEGER NOT NULL,
    identity TEXT NOT NULL,
    PRIMARY KEY (kind, host, port)
);
CREATE TABLE keepass_links (
    owner TEXT NOT NULL,
    owner_id INTEGER NOT NULL,
    path TEXT NOT NULL,
    keyfile TEXT,
    uuid TEXT NOT NULL,
    PRIMARY KEY (owner, owner_id)
);
";

/// Added without a new schema version: earlier releases sharing the file can still open it.
const OPTIONAL_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS folder_logos (
    folder_id INTEGER PRIMARY KEY REFERENCES folders(id) ON DELETE CASCADE,
    png BLOB NOT NULL
);
CREATE TABLE IF NOT EXISTS saved_commands (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    command TEXT NOT NULL,
    confirm INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS vpn_profiles (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    kind TEXT NOT NULL,
    target TEXT NOT NULL DEFAULT '',
    options TEXT NOT NULL DEFAULT '',
    command TEXT NOT NULL DEFAULT '',
    down TEXT NOT NULL DEFAULT '',
    probe TEXT NOT NULL DEFAULT '',
    profile_id INTEGER REFERENCES profiles(id) ON DELETE SET NULL
);
CREATE TABLE IF NOT EXISTS vpn_folders (
    folder_id INTEGER PRIMARY KEY REFERENCES folders(id) ON DELETE CASCADE,
    vpn_id INTEGER NOT NULL REFERENCES vpn_profiles(id) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS vpn_sessions (
    session_id INTEGER PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
    vpn_id INTEGER NOT NULL REFERENCES vpn_profiles(id) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS sync_roots (
    folder_id INTEGER PRIMARY KEY REFERENCES folders(id) ON DELETE CASCADE,
    config TEXT NOT NULL
);
-- Marks the sessions that are web pages. In `sessions` they read as SSH, which earlier
-- versions sharing the file understand.
CREATE TABLE IF NOT EXISTS web_sessions (
    session_id INTEGER PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS sync_ids (
    root INTEGER NOT NULL,
    kind TEXT NOT NULL,
    local_id INTEGER NOT NULL,
    uid TEXT NOT NULL,
    PRIMARY KEY (root, kind, local_id)
);
CREATE TABLE IF NOT EXISTS sync_base (root INTEGER PRIMARY KEY, data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS sync_profiles (
    root INTEGER NOT NULL,
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    PRIMARY KEY (root, profile_id)
);
CREATE TABLE IF NOT EXISTS sync_keys (root INTEGER PRIMARY KEY, data BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS sync_review (
    session_id INTEGER PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS sync_times (
    kind TEXT NOT NULL,
    local_id INTEGER NOT NULL,
    at INTEGER NOT NULL,
    PRIMARY KEY (kind, local_id)
);
CREATE TRIGGER IF NOT EXISTS sync_session_added AFTER INSERT ON sessions BEGIN
    INSERT INTO sync_times VALUES ('session', NEW.id, unixepoch())
        ON CONFLICT (kind, local_id) DO UPDATE SET at = excluded.at;
END;
CREATE TRIGGER IF NOT EXISTS sync_session_changed AFTER UPDATE ON sessions
WHEN OLD.folder_id IS NOT NEW.folder_id OR OLD.name IS NOT NEW.name
    OR OLD.protocol IS NOT NEW.protocol OR OLD.host IS NOT NEW.host OR OLD.port IS NOT NEW.port
    OR OLD.jump_id IS NOT NEW.jump_id OR OLD.forwards IS NOT NEW.forwards
    OR OLD.tags IS NOT NEW.tags OR OLD.notes IS NOT NEW.notes
BEGIN
    INSERT INTO sync_times VALUES ('session', NEW.id, unixepoch())
        ON CONFLICT (kind, local_id) DO UPDATE SET at = excluded.at;
END;
CREATE TRIGGER IF NOT EXISTS sync_folder_added AFTER INSERT ON folders BEGIN
    INSERT INTO sync_times VALUES ('folder', NEW.id, unixepoch())
        ON CONFLICT (kind, local_id) DO UPDATE SET at = excluded.at;
END;
CREATE TRIGGER IF NOT EXISTS sync_folder_changed AFTER UPDATE ON folders
WHEN OLD.parent_id IS NOT NEW.parent_id OR OLD.name IS NOT NEW.name
BEGIN
    INSERT INTO sync_times VALUES ('folder', NEW.id, unixepoch())
        ON CONFLICT (kind, local_id) DO UPDATE SET at = excluded.at;
END;
CREATE TRIGGER IF NOT EXISTS sync_profile_added AFTER INSERT ON profiles
BEGIN
    INSERT INTO sync_times VALUES ('profile', NEW.id, unixepoch())
        ON CONFLICT (kind, local_id) DO UPDATE SET at = excluded.at;
END;
CREATE TRIGGER IF NOT EXISTS sync_profile_changed AFTER UPDATE ON profiles
WHEN OLD.name IS NOT NEW.name OR OLD.username IS NOT NEW.username
    OR OLD.domain IS NOT NEW.domain OR OLD.auth IS NOT NEW.auth
BEGIN
    INSERT INTO sync_times VALUES ('profile', NEW.id, unixepoch())
        ON CONFLICT (kind, local_id) DO UPDATE SET at = excluded.at;
END;
CREATE TRIGGER IF NOT EXISTS sync_secret_added AFTER INSERT ON secrets
WHEN NEW.owner = 'profile'
BEGIN
    INSERT INTO sync_times VALUES ('profile', NEW.owner_id, unixepoch())
        ON CONFLICT (kind, local_id) DO UPDATE SET at = excluded.at;
END;
CREATE TRIGGER IF NOT EXISTS sync_secret_changed AFTER UPDATE ON secrets
WHEN NEW.owner = 'profile'
BEGIN
    INSERT INTO sync_times VALUES ('profile', NEW.owner_id, unixepoch())
        ON CONFLICT (kind, local_id) DO UPDATE SET at = excluded.at;
END;
CREATE TRIGGER IF NOT EXISTS sync_secret_removed AFTER DELETE ON secrets
WHEN OLD.owner = 'profile'
BEGIN
    INSERT INTO sync_times VALUES ('profile', OLD.owner_id, unixepoch())
        ON CONFLICT (kind, local_id) DO UPDATE SET at = excluded.at;
END;
";

/// Writes `data` to a temporary file private to the owner, then renames it over `path`.
pub(crate) fn write_private_file(path: &Path, data: &[u8]) -> Result<()> {
    let name = path.file_name().ok_or_else(|| invalid("invalid path"))?;
    let mut temp_name = std::ffi::OsString::from(".");
    temp_name.push(name);
    temp_name.push(format!(".{}.tmp", std::process::id()));
    let temp = path.with_file_name(temp_name);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&temp)?;
    let result = file
        .write_all(data)
        .and_then(|()| file.sync_all())
        .and_then(|()| std::fs::rename(&temp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    Ok(result?)
}

/// The application database: metadata in clear, secrets encrypted.
pub struct Database {
    pub(crate) conn: Connection,
    pub(crate) unlocked: Option<Unlocked>,
}

impl Database {
    /// Opens (or creates) the database file. On Unix it is readable by the owner only.
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_with(path, "WAL")
    }

    /// For a file that may be on a network share, where WAL does not work.
    pub(crate) fn open_shared(path: &Path) -> Result<Self> {
        Self::open_with(path, "DELETE")
    }

    fn open_with(path: &Path, journal: &str) -> Result<Self> {
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(false);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(path)?;
        let conn = Connection::open(path)?;
        conn.pragma_update_and_check(None, "journal_mode", journal, |_| Ok(()))?;
        Self::init(conn)
    }

    /// A complete copy of the database, secrets still encrypted with the master password.
    /// An existing file is never replaced.
    pub fn backup(&self, path: &Path) -> Result<()> {
        let path = crate::expand_home(path);
        let target = path.to_str().ok_or_else(|| invalid("invalid path"))?;
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        // Created empty first, so that it is private from the start.
        options.open(&path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                invalid("the file already exists")
            } else {
                e.into()
            }
        })?;
        if let Err(e) = self.conn.execute("VACUUM INTO ?1", [target]) {
            let _ = std::fs::remove_file(&path);
            return Err(e.into());
        }
        Ok(())
    }

    /// Puts the content of another database in place of this one, keeping what was here in
    /// `<file>.previous`. The vault stays open only if it is the same.
    pub(crate) fn replace_content(&mut self, from: &Path) -> Result<()> {
        if let Some(local) = self.conn.path().filter(|p| !p.is_empty()) {
            let previous = std::path::PathBuf::from(format!("{local}.previous"));
            match std::fs::remove_file(&previous) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => self.backup(&previous)?,
            }
        }
        let vault = self.meta::<serde_json::Value>("vault")?;
        self.conn
            .restore("main", from, None::<fn(rusqlite::backup::Progress)>)?;
        if self.meta::<serde_json::Value>("vault")? != vault {
            self.lock();
        }
        Ok(())
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        // GUI and TUI may use the same file at once.
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.pragma_update(None, "secure_delete", true)?;
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let version: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(invalid("database created by a newer version"));
        }
        if version < 1 {
            tx.execute_batch(SCHEMA)?;
        }
        if version < 2 {
            tx.execute_batch(SCHEMA_V2)?;
        }
        tx.execute_batch(OPTIONAL_SCHEMA)?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        tx.commit()?;
        Ok(Self {
            conn,
            unlocked: None,
        })
    }

    /// Runs `f` in a savepoint, so operations can be nested; an error rolls it back.
    pub(crate) fn atomic<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        self.conn.execute_batch("SAVEPOINT op")?;
        let result = f(self).and_then(|value| {
            self.conn.execute_batch("RELEASE op")?;
            Ok(value)
        });
        if result.is_err() {
            self.conn.execute_batch("ROLLBACK TO op; RELEASE op")?;
        }
        result
    }
}

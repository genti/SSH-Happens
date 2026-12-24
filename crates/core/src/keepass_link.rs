//! Read-only access to KeePass files and links from sessions or profiles to entries.

use std::{
    fs::File,
    path::{Path, PathBuf},
};

use keepass::{
    DatabaseKey,
    db::{GroupRef, fields},
};
use rusqlite::{OptionalExtension, params};

use crate::{Database, Error, Owner, Result, Secret, error::invalid};

const MAX_BYTES: u64 = 100 * 1024 * 1024;

pub struct KeePassEntry {
    pub uuid: String,
    pub group: String,
    pub title: String,
    pub username: String,
    pub url: String,
    pub password: Secret,
}

/// An opened file, kept in memory. Nothing is ever written to it.
pub struct KeePassFile {
    pub path: PathBuf,
    pub entries: Vec<KeePassEntry>,
}

/// Link from a session or profile to an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeePassLink {
    pub path: PathBuf,
    pub keyfile: Option<PathBuf>,
    pub uuid: String,
}

impl KeePassFile {
    pub fn open(path: &Path, password: Option<&Secret>, keyfile: Option<&Path>) -> Result<Self> {
        let path = &crate::expand_home(path);
        let file = File::open(path)?;
        if file.metadata()?.len() > MAX_BYTES {
            return Err(invalid("KeePass file too large"));
        }
        let mut key = DatabaseKey::new();
        if let Some(p) = password.filter(|p| !p.is_empty()) {
            key = key.with_password(p.expose());
        }
        if let Some(k) = keyfile {
            key = key
                .with_keyfile(&mut File::open(crate::expand_home(k))?)
                .map_err(|_| invalid("keyfile cannot be read"))?;
        }
        let db = keepass::Database::open(&mut { file }, key).map_err(|_| {
            invalid("cannot open the KeePass file: wrong password, keyfile or format")
        })?;
        let mut entries = Vec::new();
        collect(db.root(), "", &mut entries);
        Ok(Self {
            path: path.to_owned(),
            entries,
        })
    }

    pub fn entry(&self, uuid: &str) -> Option<&KeePassEntry> {
        self.entries.iter().find(|e| e.uuid == uuid)
    }
}

fn collect(group: GroupRef<'_>, path: &str, out: &mut Vec<KeePassEntry>) {
    for entry in group.entries() {
        let text = |name| entry.get(name).unwrap_or_default().to_owned();
        out.push(KeePassEntry {
            uuid: entry.id().uuid().to_string(),
            group: path.to_owned(),
            title: text(fields::TITLE),
            username: text(fields::USERNAME),
            url: text(fields::URL),
            password: Secret::new(entry.get(fields::PASSWORD).unwrap_or_default()),
        });
    }
    for child in group.groups() {
        let name = if path.is_empty() {
            child.name.clone()
        } else {
            format!("{path}/{}", child.name)
        };
        collect(child, &name, out);
    }
}

fn utf8(path: &Path) -> Result<&str> {
    path.to_str().ok_or_else(|| invalid("invalid path"))
}

impl Database {
    pub fn set_keepass_link(&mut self, owner: Owner, link: Option<&KeePassLink>) -> Result<()> {
        let (table, id) = owner.parts();
        match owner {
            Owner::Session(id) => drop(self.session(id)?),
            Owner::Profile(id) => drop(self.profile(id)?),
        }
        match link {
            None => self.conn.execute(
                "DELETE FROM keepass_links WHERE owner = ?1 AND owner_id = ?2",
                params![table, id],
            )?,
            Some(link) => self.conn.execute(
                "INSERT INTO keepass_links (owner, owner_id, path, keyfile, uuid)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(owner, owner_id) DO UPDATE SET path = ?3, keyfile = ?4, uuid = ?5",
                params![
                    table,
                    id,
                    utf8(&crate::expand_home(&link.path))?,
                    link.keyfile
                        .as_deref()
                        .map(crate::expand_home)
                        .as_deref()
                        .map(utf8)
                        .transpose()?,
                    link.uuid
                ],
            )?,
        };
        Ok(())
    }

    pub fn keepass_link(&self, owner: Owner) -> Result<Option<KeePassLink>> {
        let (table, id) = owner.parts();
        self.conn
            .query_row(
                "SELECT path, keyfile, uuid FROM keepass_links WHERE owner = ?1 AND owner_id = ?2",
                params![table, id],
                |r| {
                    Ok(KeePassLink {
                        path: r.get::<_, String>(0)?.into(),
                        keyfile: r.get::<_, Option<String>>(1)?.map(Into::into),
                        uuid: r.get(2)?,
                    })
                },
            )
            .optional()
            .map_err(Error::from)
    }
}

use std::collections::HashSet;

use rusqlite::{OptionalExtension, Row, params};

use crate::{
    Credentials, Database, Error, Id, Owner, Protocol, Resolved, Result, Session, SessionData,
    error::invalid,
};

const SELECT: &str = "SELECT id, folder_id, name, protocol, host, port, cred_mode, profile_id,
    identity, jump_id, forwards, tags, notes, favorite,
    EXISTS (SELECT 1 FROM web_sessions w WHERE w.session_id = sessions.id) FROM sessions";

fn bad_column(index: usize) -> rusqlite::Error {
    rusqlite::Error::InvalidColumnType(index, "session".into(), rusqlite::types::Type::Text)
}

fn json<T: serde::de::DeserializeOwned>(r: &Row<'_>, index: usize) -> rusqlite::Result<T> {
    serde_json::from_str(&r.get::<_, String>(index)?).map_err(|_| bad_column(index))
}

fn row(r: &Row<'_>) -> rusqlite::Result<Session> {
    let credentials = match r.get::<_, String>(6)?.as_str() {
        "inherit" => Credentials::Inherit,
        "profile" => Credentials::Profile(r.get(7)?),
        "custom" => Credentials::Custom(json(r, 8)?),
        "none" => Credentials::None,
        _ => return Err(bad_column(6)),
    };
    Ok(Session {
        id: r.get(0)?,
        data: SessionData {
            folder_id: r.get(1)?,
            name: r.get(2)?,
            protocol: match Protocol::parse(&r.get::<_, String>(3)?) {
                Some(Protocol::Ssh) if r.get(14)? => Protocol::Web,
                Some(protocol) => protocol,
                None => return Err(bad_column(3)),
            },
            host: r.get(4)?,
            port: r.get(5)?,
            credentials,
            jump_id: r.get(9)?,
            forwards: json(r, 10)?,
            tags: json(r, 11)?,
            notes: r.get(12)?,
            favorite: r.get(13)?,
        },
    })
}

fn to_json<T: serde::Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(|_| invalid("data cannot be serialized"))
}

/// Hosts end up as arguments of external RDP clients: keep them unambiguous.
/// Only pages served over HTTP or HTTPS: no local files, scripts, logins written in the
/// address or the origins of the application itself.
fn web_address(address: &str) -> Result<url::Url> {
    let url = url::Url::parse(address.trim())
        .map_err(|_| invalid("write the whole address, like https://host/page"))?;
    let host = url.host_str().unwrap_or_default();
    if !matches!(url.scheme(), "http" | "https") || host.is_empty() {
        return Err(invalid("the address must start with http:// or https://"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(invalid("do not write user or password in the address"));
    }
    if matches!(host, "tauri.localhost" | "ipc.localhost") {
        return Err(invalid("this address belongs to the application"));
    }
    Ok(url)
}

/// The address of a session, typed or received, is valid for its protocol.
pub(crate) fn check_address(protocol: Protocol, host: &str) -> Result<()> {
    match protocol {
        Protocol::Web => web_address(host).map(drop),
        Protocol::Ssh | Protocol::Rdp => check_host(host),
    }
}

impl SessionData {
    /// The machine and port reached over the network: for a web page, those of its address.
    pub fn endpoint(&self) -> (String, u16) {
        if self.protocol == Protocol::Web
            && let Ok(url) = web_address(&self.host)
            && let Some(host) = url.host_str()
        {
            let host = host.trim_start_matches('[').trim_end_matches(']');
            return (host.to_owned(), url.port_or_known_default().unwrap_or(443));
        }
        (self.host.clone(), self.port)
    }
}

pub fn check_host(host: &str) -> Result<()> {
    if host.is_empty() {
        return Err(invalid("the host is required"));
    }
    if host.starts_with(['-', '/']) || host.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(invalid("invalid host"));
    }
    Ok(())
}

impl Database {
    pub fn sessions(&self) -> Result<Vec<Session>> {
        let mut stmt = self.conn.prepare(SELECT)?;
        let mut out = stmt
            .query_map([], row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        out.sort_by_cached_key(|s| s.data.name.to_lowercase());
        Ok(out)
    }

    pub fn session(&self, id: Id) -> Result<Session> {
        self.conn
            .query_row(&format!("{SELECT} WHERE id = ?1"), [id], row)
            .optional()?
            .ok_or(Error::NotFound("session"))
    }

    fn check_session(&self, id: Option<Id>, data: &SessionData) -> Result<()> {
        if data.name.trim().is_empty() {
            return Err(invalid("the session name is required"));
        }
        check_address(data.protocol, &data.host)?;
        // ";" separates tags in CSV files.
        if data.tags.iter().any(|t| t.contains(';')) {
            return Err(invalid("a tag cannot contain \";\""));
        }
        // For a web page the port comes from the address.
        if data.port == 0 && data.protocol != Protocol::Web {
            return Err(invalid("invalid port"));
        }
        if let Some(folder) = data.folder_id {
            self.folder(folder)?;
        }
        if let Credentials::Profile(profile) = data.credentials {
            self.profile(profile)?;
        }
        // Walk the jump chain: it must end, and never come back here.
        let mut seen: HashSet<Id> = id.into_iter().collect();
        let mut next = data.jump_id;
        while let Some(jump) = next {
            if !seen.insert(jump) {
                return Err(invalid("the jump host chain forms a loop"));
            }
            let session = self.session(jump)?;
            if session.data.protocol != Protocol::Ssh {
                return Err(invalid("the jump host must be an SSH session"));
            }
            next = session.data.jump_id;
        }
        Ok(())
    }

    /// Writes data already checked by the caller (synchronisation).
    pub(crate) fn put_session(&self, id: Option<Id>, data: &SessionData) -> Result<Id> {
        self.write_session(id, data)
    }

    fn write_session(&self, id: Option<Id>, data: &SessionData) -> Result<Id> {
        let (mode, profile, identity) = match &data.credentials {
            Credentials::Inherit => ("inherit", None, None),
            Credentials::Profile(p) => ("profile", Some(*p), None),
            Credentials::Custom(i) => ("custom", None, Some(to_json(i)?)),
            Credentials::None => ("none", None, None),
        };
        let web = data.protocol == Protocol::Web;
        let (host, port) = if web {
            (data.host.trim(), data.endpoint().1)
        } else {
            (data.host.as_str(), data.port)
        };
        // With a NULL id SQLite assigns a new one.
        self.conn.execute(
            "INSERT INTO sessions (id, folder_id, name, protocol, host, port, cred_mode, profile_id,
                 identity, jump_id, forwards, tags, notes, favorite)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
             ON CONFLICT(id) DO UPDATE SET
                 folder_id = ?2, name = ?3, protocol = ?4, host = ?5, port = ?6, cred_mode = ?7,
                 profile_id = ?8, identity = ?9, jump_id = ?10, forwards = ?11, tags = ?12,
                 notes = ?13, favorite = ?14",
            params![
                id,
                data.folder_id,
                data.name.trim(),
                if web { "ssh" } else { data.protocol.as_str() },
                host,
                port,
                mode,
                profile,
                identity,
                data.jump_id,
                to_json(&data.forwards)?,
                to_json(&data.tags)?,
                data.notes,
                data.favorite,
            ],
        )?;
        let id = id.unwrap_or_else(|| self.conn.last_insert_rowid());
        self.conn.execute(
            if web {
                "INSERT OR IGNORE INTO web_sessions (session_id) VALUES (?1)"
            } else {
                "DELETE FROM web_sessions WHERE session_id = ?1"
            },
            [id],
        )?;
        Ok(id)
    }

    pub fn create_session(&mut self, data: &SessionData) -> Result<Id> {
        self.check_session(None, data)?;
        self.write_session(None, data)
    }

    pub fn update_session(&mut self, id: Id, data: &SessionData) -> Result<()> {
        self.session(id)?;
        self.check_session(Some(id), data)?;
        if data.protocol != Protocol::Ssh && self.is_jump_host(id)? {
            return Err(Error::InUse("the session is used as a jump host".into()));
        }
        self.check_redirection(id, data)?;
        self.atomic(|db| {
            let previous = db.session(id)?.data.credentials;
            db.write_session(Some(id), data)?;
            // Credentials moved elsewhere: do not leave orphan secrets behind.
            if matches!(previous, Credentials::Custom(_))
                && !matches!(data.credentials, Credentials::Custom(_))
            {
                db.delete_stored_secrets(Owner::Session(id))?;
            }
            Ok(())
        })
    }

    /// Changing where stored secrets are sent needs an unlocked vault: otherwise whoever
    /// finds the application locked could point them at another server.
    fn check_redirection(&self, id: Id, data: &SessionData) -> Result<()> {
        if self.is_unlocked() || !self.has_vault()? {
            return Ok(());
        }
        let old = self.session(id)?.data;
        let same = old.host == data.host
            && old.port == data.port
            && old.protocol == data.protocol
            && old.jump_id == data.jump_id
            && old.credentials == data.credentials;
        if same {
            return Ok(());
        }
        let mut owners = vec![Owner::Session(id)];
        for (credentials, folder) in [
            (&old.credentials, old.folder_id),
            (&data.credentials, data.folder_id),
        ] {
            let profile = match credentials {
                Credentials::Profile(p) => Some(*p),
                Credentials::Inherit => self
                    .ancestors(folder)?
                    .into_iter()
                    .find_map(|f| f.profile_id),
                Credentials::Custom(_) | Credentials::None => None,
            };
            owners.extend(profile.map(Owner::Profile));
        }
        for owner in owners {
            if self.holds_secret(owner)? {
                return Err(Error::Locked);
            }
        }
        Ok(())
    }

    pub fn move_session(&mut self, id: Id, folder: Option<Id>) -> Result<()> {
        self.session(id)?;
        if let Some(f) = folder {
            self.folder(f)?;
        }
        self.conn.execute(
            "UPDATE sessions SET folder_id = ?2 WHERE id = ?1",
            params![id, folder],
        )?;
        Ok(())
    }

    /// Inserts `data` as a copy of session `source`, secrets included.
    pub(crate) fn clone_session(&mut self, source: Id, data: SessionData) -> Result<Id> {
        let new_id = self.create_session(&data)?;
        self.copy_secrets(Owner::Session(source), Owner::Session(new_id))?;
        if let Some(link) = self.keepass_link(Owner::Session(source))? {
            self.set_keepass_link(Owner::Session(new_id), Some(&link))?;
        }
        Ok(new_id)
    }

    /// Needs an unlocked vault if the session has its own secrets.
    pub fn duplicate_session(&mut self, id: Id) -> Result<Id> {
        let mut data = self.session(id)?.data;
        data.name = format!("{} (copia)", data.name);
        self.atomic(|db| db.clone_session(id, data))
    }

    fn is_jump_host(&self, id: Id) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM sessions WHERE jump_id = ?1)",
            [id],
            |r| r.get(0),
        )?)
    }

    pub(crate) fn remove_session_rows(&mut self, id: Id) -> Result<()> {
        self.delete_secrets(Owner::Session(id))?;
        self.conn
            .execute("DELETE FROM sessions WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn delete_session(&mut self, id: Id) -> Result<()> {
        self.session(id)?;
        if self.is_jump_host(id)? {
            return Err(Error::InUse("the session is used as a jump host".into()));
        }
        self.atomic(|db| db.remove_session_rows(id))
    }

    /// Identity of a session after inheritance. `None`: ask the user.
    pub fn resolve_identity(&self, id: Id) -> Result<Option<Resolved>> {
        let data = self.session(id)?.data;
        let profile = match data.credentials {
            Credentials::Custom(identity) => {
                return Ok(Some(Resolved {
                    identity,
                    owner: Owner::Session(id),
                }));
            }
            Credentials::Profile(p) => Some(p),
            Credentials::Inherit => self
                .ancestors(data.folder_id)?
                .into_iter()
                .find_map(|f| f.profile_id),
            Credentials::None => None,
        };
        profile
            .map(|p| {
                Ok(Resolved {
                    identity: self.profile(p)?.identity,
                    owner: Owner::Profile(p),
                })
            })
            .transpose()
    }
}

use rusqlite::{OptionalExtension, Row, params};

use crate::{AuthMethod, Database, Error, Id, Identity, Owner, Profile, Result, error::invalid};

const SELECT: &str = "SELECT id, name, username, domain, auth, key_path FROM profiles";

pub(crate) fn auth_str(auth: AuthMethod) -> &'static str {
    match auth {
        AuthMethod::Password => "password",
        AuthMethod::KeyFile => "keyfile",
        AuthMethod::StoredKey => "storedkey",
        AuthMethod::Agent => "agent",
    }
}

fn row(r: &Row<'_>) -> rusqlite::Result<Profile> {
    let auth = match r.get::<_, String>(4)?.as_str() {
        "keyfile" => AuthMethod::KeyFile,
        "storedkey" => AuthMethod::StoredKey,
        "agent" => AuthMethod::Agent,
        _ => AuthMethod::Password,
    };
    Ok(Profile {
        id: r.get(0)?,
        name: r.get(1)?,
        identity: Identity {
            username: r.get(2)?,
            domain: r.get(3)?,
            auth,
            key_path: r.get::<_, Option<String>>(5)?.map(Into::into),
        },
    })
}

fn path_text(identity: &Identity) -> Result<Option<&str>> {
    identity
        .key_path
        .as_deref()
        .map(|p| p.to_str().ok_or_else(|| invalid("invalid key path")))
        .transpose()
}

impl Database {
    pub fn profiles(&self) -> Result<Vec<Profile>> {
        let mut stmt = self.conn.prepare(SELECT)?;
        let mut out = stmt
            .query_map([], row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        out.sort_by_key(|p| p.name.to_lowercase());
        Ok(out)
    }

    pub fn profile(&self, id: Id) -> Result<Profile> {
        self.conn
            .query_row(&format!("{SELECT} WHERE id = ?1"), [id], row)
            .optional()?
            .ok_or(Error::NotFound("profile"))
    }

    fn check_profile_name(&self, name: &str, except: Option<Id>) -> Result<()> {
        if name.trim().is_empty() {
            return Err(invalid("the profile name is required"));
        }
        // These words have a special meaning in CSV files.
        if ["inherit", "none", "custom"]
            .iter()
            .any(|w| name.trim().eq_ignore_ascii_case(w))
        {
            return Err(invalid(
                "\"inherit\", \"none\" and \"custom\" are reserved names",
            ));
        }
        let lower = name.trim().to_lowercase();
        if self
            .profiles()?
            .iter()
            .any(|p| Some(p.id) != except && p.name.to_lowercase() == lower)
        {
            return Err(invalid("a profile with this name already exists"));
        }
        Ok(())
    }

    pub fn create_profile(&mut self, name: &str, identity: &Identity) -> Result<Id> {
        self.check_profile_name(name, None)?;
        self.conn.execute(
            "INSERT INTO profiles (name, username, domain, auth, key_path) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                name.trim(),
                identity.username,
                identity.domain,
                auth_str(identity.auth),
                path_text(identity)?
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_profile(&mut self, id: Id, name: &str, identity: &Identity) -> Result<()> {
        self.profile(id)?;
        self.check_profile_name(name, Some(id))?;
        self.conn.execute(
            "UPDATE profiles SET name = ?2, username = ?3, domain = ?4, auth = ?5, key_path = ?6 WHERE id = ?1",
            params![
                id,
                name.trim(),
                identity.username,
                identity.domain,
                auth_str(identity.auth),
                path_text(identity)?
            ],
        )?;
        Ok(())
    }

    /// Refuses to delete a profile that folders or sessions still use.
    pub fn delete_profile(&mut self, id: Id) -> Result<()> {
        self.profile(id)?;
        let used: i64 = self.conn.query_row(
            "SELECT (SELECT COUNT(*) FROM folders WHERE profile_id = ?1)
                  + (SELECT COUNT(*) FROM sessions WHERE profile_id = ?1)",
            [id],
            |r| r.get(0),
        )?;
        if used > 0 {
            return Err(Error::InUse(format!(
                "profile used by {used} items: change them before deleting it"
            )));
        }
        self.atomic(|db| {
            db.delete_secrets(Owner::Profile(id))?;
            db.conn
                .execute("DELETE FROM profiles WHERE id = ?1", [id])?;
            Ok(())
        })
    }
}

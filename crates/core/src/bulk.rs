//! The same change applied to many sessions at once.

use std::path::PathBuf;

use crate::{
    AuthMethod, Credentials, Database, Id, Identity, Result, SecretChanges, error::invalid,
};

/// What to change in the own credentials of a session; `None` keeps what it has.
#[derive(Debug, Default)]
pub struct IdentityChange {
    pub username: Option<String>,
    pub domain: Option<String>,
    pub auth: Option<AuthMethod>,
    /// Only used with [`AuthMethod::KeyFile`].
    pub key_path: Option<PathBuf>,
}

#[derive(Debug)]
pub enum BulkCredentials {
    Inherit,
    None,
    Profile(Id),
    /// Credentials of its own for each session. One that had none starts from the identity it
    /// was using, without its secrets.
    Custom(IdentityChange, SecretChanges),
}

/// `None` (or empty) leaves that part of every session as it is.
#[derive(Debug, Default)]
pub struct BulkEdit {
    pub credentials: Option<BulkCredentials>,
    pub folder_id: Option<Option<Id>>,
    pub port: Option<u16>,
    /// The jump host itself is left alone.
    pub jump_id: Option<Option<Id>>,
    pub add_tags: Vec<String>,
}

impl Database {
    /// Applies `edit` to every session of `ids`: all of them or, on any error, none.
    pub fn update_sessions(&mut self, ids: &[Id], edit: &BulkEdit) -> Result<()> {
        self.atomic(|db| {
            for &id in ids {
                db.update_one(id, edit)?;
            }
            Ok(())
        })
    }

    fn update_one(&mut self, id: Id, edit: &BulkEdit) -> Result<()> {
        let mut data = self.session(id)?.data;
        let name = data.name.clone();
        let mut secrets = &SecretChanges::default();
        match &edit.credentials {
            None => {}
            Some(BulkCredentials::Inherit) => data.credentials = Credentials::Inherit,
            Some(BulkCredentials::None) => data.credentials = Credentials::None,
            Some(BulkCredentials::Profile(p)) => data.credentials = Credentials::Profile(*p),
            Some(BulkCredentials::Custom(change, new_secrets)) => {
                let mut identity = match &data.credentials {
                    Credentials::Custom(identity) => identity.clone(),
                    _ => self
                        .resolve_identity(id)?
                        .map_or_else(Identity::default, |r| r.identity),
                };
                if let Some(username) = &change.username {
                    identity.username.clone_from(username);
                }
                if let Some(domain) = &change.domain {
                    identity.domain.clone_from(domain);
                }
                if let Some(auth) = change.auth {
                    identity.auth = auth;
                    identity.key_path = None;
                }
                if identity.auth == AuthMethod::KeyFile && change.key_path.is_some() {
                    identity.key_path.clone_from(&change.key_path);
                }
                data.credentials = Credentials::Custom(identity);
                secrets = new_secrets;
            }
        }
        if let Some(folder) = edit.folder_id {
            data.folder_id = folder;
        }
        if let Some(port) = edit.port {
            data.port = port;
        }
        if let Some(jump) = edit.jump_id
            && jump != Some(id)
        {
            data.jump_id = jump;
        }
        for tag in &edit.add_tags {
            if !data.tags.contains(tag) {
                data.tags.push(tag.clone());
            }
        }
        self.save_session(Some(id), &data, secrets)
            .map_err(|e| match e {
                // These two make the front end ask to unlock, then retry.
                crate::Error::Locked => e,
                other => invalid(format!("{name}: {other}")),
            })?;
        Ok(())
    }
}

//! Saving a session or profile together with its secrets, as the front ends edit them.

use std::path::PathBuf;

use crate::{
    Database, Forward, ForwardKind, Id, Identity, Owner, Result, Secret, SecretKind, SessionData,
    error::invalid,
};

const MAX_KEY_BYTES: u64 = 64 * 1024;

/// `None` keeps the stored value, an empty value removes it.
#[derive(Debug, Default)]
pub struct SecretChanges {
    pub password: Option<Secret>,
    pub key_passphrase: Option<Secret>,
    /// Private key file to import into the vault.
    pub import_key: Option<PathBuf>,
}

impl Database {
    fn apply_secrets(&mut self, owner: Owner, changes: &SecretChanges) -> Result<()> {
        if let Some(value) = &changes.password {
            self.set_secret(owner, SecretKind::Password, value)?;
        }
        if let Some(value) = &changes.key_passphrase {
            self.set_secret(owner, SecretKind::KeyPassphrase, value)?;
        }
        if let Some(path) = &changes.import_key {
            let path = &crate::expand_home(path);
            if std::fs::metadata(path)?.len() > MAX_KEY_BYTES {
                return Err(invalid("the file given is too large to be a key"));
            }
            let pem = Secret::new(std::fs::read_to_string(path)?);
            if !pem.expose().contains("PRIVATE KEY") && !pem.expose().starts_with("PuTTY-User-Key")
            {
                return Err(invalid("the file given is not a private key"));
            }
            self.set_secret(owner, SecretKind::PrivateKey, &pem)?;
        }
        Ok(())
    }

    /// Creates (`id` none) or updates a session and its secrets, all or nothing.
    pub fn save_session(
        &mut self,
        id: Option<Id>,
        data: &SessionData,
        secrets: &SecretChanges,
    ) -> Result<Id> {
        let mut data = data.clone();
        data.name = data.name.trim().to_owned();
        data.host = data.host.trim().to_owned();
        if data.name.is_empty() {
            data.name = data.host.clone();
        }
        if data.port == 0 {
            data.port = data.protocol.default_port();
        }
        if data.protocol != crate::Protocol::Ssh {
            data.forwards.clear();
        }
        let data = &data;
        self.atomic(|db| {
            let id = match id {
                Some(id) => {
                    db.update_session(id, data)?;
                    id
                }
                None => db.create_session(data)?,
            };
            if matches!(data.credentials, crate::Credentials::Custom(_)) {
                db.apply_secrets(Owner::Session(id), secrets)?;
            }
            Ok(id)
        })
    }

    pub fn save_profile(
        &mut self,
        id: Option<Id>,
        name: &str,
        identity: &Identity,
        secrets: &SecretChanges,
    ) -> Result<Id> {
        self.atomic(|db| {
            let id = match id {
                Some(id) => {
                    db.update_profile(id, name, identity)?;
                    id
                }
                None => db.create_profile(name, identity)?,
            };
            db.apply_secrets(Owner::Profile(id), secrets)?;
            Ok(id)
        })
    }
}

/// Forwards as one line of text: `L:8080:host:80, R:9000:localhost:3000, D:1080`.
/// A bind address may precede the port: `L:0.0.0.0:8080:host:80`.
pub fn parse_forwards(text: &str) -> Result<Vec<Forward>> {
    let bad = |item: &str| invalid(format!("invalid forwarding: \"{item}\""));
    let port = |s: &str, item: &str| {
        s.parse::<u16>()
            .ok()
            .filter(|p| *p > 0)
            .ok_or_else(|| bad(item))
    };
    text.split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(|item| {
            let parts: Vec<&str> = item.split(':').collect();
            let kind = match parts[0].to_ascii_uppercase().as_str() {
                "L" => ForwardKind::Local,
                "R" => ForwardKind::Remote,
                "D" => ForwardKind::Dynamic,
                _ => return Err(bad(item)),
            };
            let (bind_host, bind, dest) = match (kind, &parts[1..]) {
                (ForwardKind::Dynamic, [p]) => ("127.0.0.1", *p, None),
                (ForwardKind::Dynamic, [b, p]) => (*b, *p, None),
                (ForwardKind::Local | ForwardKind::Remote, [p, h, d]) => {
                    ("127.0.0.1", *p, Some((*h, *d)))
                }
                (ForwardKind::Local | ForwardKind::Remote, [b, p, h, d]) => {
                    (*b, *p, Some((*h, *d)))
                }
                _ => return Err(bad(item)),
            };
            let (dest_host, dest_port) = match dest {
                Some((h, d)) if !h.is_empty() => (h.to_owned(), port(d, item)?),
                Some(_) => return Err(bad(item)),
                None => (String::new(), 0),
            };
            Ok(Forward {
                kind,
                bind_host: bind_host.to_owned(),
                bind_port: port(bind, item)?,
                dest_host,
                dest_port,
            })
        })
        .collect()
}

pub fn format_forwards(forwards: &[Forward]) -> String {
    forwards
        .iter()
        .map(|f| {
            let bind = match f.bind_host.as_str() {
                "127.0.0.1" | "" => f.bind_port.to_string(),
                host => format!("{host}:{}", f.bind_port),
            };
            match f.kind {
                ForwardKind::Local => format!("L:{bind}:{}:{}", f.dest_host, f.dest_port),
                ForwardKind::Remote => format!("R:{bind}:{}:{}", f.dest_host, f.dest_port),
                ForwardKind::Dynamic => format!("D:{bind}"),
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

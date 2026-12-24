//! Master password, key hierarchy, encrypted secrets and auto-lock.

use std::time::{Duration, Instant};

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{
    Database, Error, Owner, Result, Secret, SecretKind,
    crypto::{self, KEY_LEN, KdfParams, Key, SALT_LEN},
    error::invalid,
};

pub const MIN_MASTER_PASSWORD_CHARS: usize = 10;
const DEK_AAD: &[u8] = b"rsm:dek:v1";

pub(crate) struct Unlocked {
    dek: Key,
    last_activity: Instant,
}

/// User preferences related to security.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// Zero disables the automatic lock.
    pub auto_lock_secs: u64,
    /// Zero disables clipboard cleaning.
    pub clipboard_clear_secs: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            auto_lock_secs: 10 * 60,
            clipboard_clear_secs: 30,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Header {
    m_kib: u32,
    t: u32,
    p: u32,
    salt: [u8; SALT_LEN],
    wrapped_dek: Vec<u8>,
}

fn secret_aad(owner: Owner, kind: SecretKind) -> Vec<u8> {
    let (table, id) = owner.parts();
    format!("rsm:{table}:{id}:{}", kind.as_str()).into_bytes()
}

fn new_header(password: &Secret, dek: &Key, params: KdfParams) -> Result<Header> {
    if password.expose().chars().count() < MIN_MASTER_PASSWORD_CHARS {
        return Err(invalid(format!(
            "the master password must be at least {MIN_MASTER_PASSWORD_CHARS} characters"
        )));
    }
    let salt = crypto::random::<SALT_LEN>()?;
    let kek = crypto::derive_key(password.expose().as_bytes(), &salt, params)?;
    Ok(Header {
        m_kib: params.m_kib,
        t: params.t,
        p: params.p,
        salt,
        wrapped_dek: crypto::seal(&kek, DEK_AAD, dek.as_slice())?,
    })
}

fn unwrap_dek(header: &Header, password: &Secret) -> Result<Key> {
    let params = KdfParams {
        m_kib: header.m_kib,
        t: header.t,
        p: header.p,
    };
    let kek = crypto::derive_key(password.expose().as_bytes(), &header.salt, params)?;
    let dek = crypto::open(&kek, DEK_AAD, &header.wrapped_dek).map_err(|_| Error::WrongPassword)?;
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    if dek.len() != KEY_LEN {
        return Err(Error::Corrupted);
    }
    key.copy_from_slice(&dek);
    Ok(key)
}

impl Database {
    pub(crate) fn meta<T: serde::de::DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let raw: Option<Vec<u8>> = self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()?;
        raw.map(|v| serde_json::from_slice(&v).map_err(|_| Error::Corrupted))
            .transpose()
    }

    fn set_meta<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        let raw = serde_json::to_vec(value).map_err(|_| Error::Corrupted)?;
        self.conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, raw],
        )?;
        Ok(())
    }

    fn header(&self) -> Result<Header> {
        self.meta("vault")?.ok_or(Error::NotInitialized)
    }

    pub fn settings(&self) -> Result<Settings> {
        Ok(self.meta("settings")?.unwrap_or_default())
    }

    pub fn set_settings(&mut self, settings: Settings) -> Result<()> {
        self.set_meta("settings", &settings)
    }

    pub fn has_vault(&self) -> Result<bool> {
        Ok(self.meta::<Header>("vault")?.is_some())
    }

    pub fn is_unlocked(&self) -> bool {
        self.unlocked.is_some()
    }

    /// Creates the vault and leaves it unlocked.
    pub fn create_vault(&mut self, password: &Secret) -> Result<()> {
        self.create_vault_with(password, KdfParams::default())
    }

    pub(crate) fn create_vault_with(&mut self, password: &Secret, params: KdfParams) -> Result<()> {
        let dek: Key = Zeroizing::new(crypto::random::<KEY_LEN>()?);
        let header = new_header(password, &dek, params)?;
        let raw = serde_json::to_vec(&header).map_err(|_| Error::Corrupted)?;
        // Plain INSERT: a second process must not replace an existing key.
        let inserted = self.conn.execute(
            "INSERT OR IGNORE INTO meta (key, value) VALUES ('vault', ?1)",
            [raw],
        )?;
        if inserted == 0 {
            return Err(Error::AlreadyInitialized);
        }
        self.unlocked = Some(Unlocked {
            dek,
            last_activity: Instant::now(),
        });
        Ok(())
    }

    pub fn unlock(&mut self, password: &Secret) -> Result<()> {
        let dek = unwrap_dek(&self.header()?, password)?;
        self.unlocked = Some(Unlocked {
            dek,
            last_activity: Instant::now(),
        });
        Ok(())
    }

    /// Checks the master password without changing the lock state.
    pub fn verify_master_password(&self, password: &Secret) -> Result<()> {
        unwrap_dek(&self.header()?, password).map(drop)
    }

    pub fn change_master_password(&mut self, old: &Secret, new: &Secret) -> Result<()> {
        let header = self.header()?;
        let dek = unwrap_dek(&header, old)?;
        let params = KdfParams {
            m_kib: header.m_kib,
            t: header.t,
            p: header.p,
        };
        self.set_meta("vault", &new_header(new, &dek, params)?)
    }

    /// Forgets the key; it is wiped from memory.
    pub fn lock(&mut self) {
        self.unlocked = None;
    }

    /// Call on user input, to postpone the automatic lock.
    pub fn touch(&mut self) {
        if let Some(u) = &mut self.unlocked {
            u.last_activity = Instant::now();
        }
    }

    /// Locks if idle for longer than configured. Returns `true` if it locked now.
    pub fn lock_if_idle(&mut self, now: Instant) -> Result<bool> {
        let limit = Duration::from_secs(self.settings()?.auto_lock_secs);
        let expired = self.unlocked.as_ref().is_some_and(|u| {
            !limit.is_zero() && now.saturating_duration_since(u.last_activity) >= limit
        });
        if expired {
            self.lock();
        }
        Ok(expired)
    }

    fn dek(&self) -> Result<&Key> {
        self.unlocked.as_ref().map(|u| &u.dek).ok_or(Error::Locked)
    }

    fn require_owner(&self, owner: Owner) -> Result<()> {
        match owner {
            Owner::Session(id) => self.session(id).map(drop),
            Owner::Profile(id) => self.profile(id).map(drop),
        }
    }

    /// Encrypts something that is not the secret of a session or profile.
    pub(crate) fn seal_local(&self, aad: &str, data: &[u8]) -> Result<Vec<u8>> {
        crypto::seal(self.dek()?, aad.as_bytes(), data)
    }

    pub(crate) fn open_local(&self, aad: &str, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        crypto::open(self.dek()?, aad.as_bytes(), sealed)
    }

    /// Stores a secret; an empty value removes it. Requires the vault to be unlocked.
    pub fn set_secret(&mut self, owner: Owner, kind: SecretKind, value: &Secret) -> Result<()> {
        let dek = self.dek()?;
        self.require_owner(owner)?;
        let (table, id) = owner.parts();
        if value.is_empty() {
            self.conn.execute(
                "DELETE FROM secrets WHERE owner = ?1 AND owner_id = ?2 AND field = ?3",
                params![table, id, kind.as_str()],
            )?;
        } else {
            let data = crypto::seal(dek, &secret_aad(owner, kind), value.expose().as_bytes())?;
            self.conn.execute(
                "INSERT INTO secrets (owner, owner_id, field, data) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(owner, owner_id, field) DO UPDATE SET data = excluded.data",
                params![table, id, kind.as_str(), data],
            )?;
        }
        Ok(())
    }

    pub fn secret(&self, owner: Owner, kind: SecretKind) -> Result<Option<Secret>> {
        let dek = self.dek()?;
        let (table, id) = owner.parts();
        let data: Option<Vec<u8>> = self
            .conn
            .query_row(
                "SELECT data FROM secrets WHERE owner = ?1 AND owner_id = ?2 AND field = ?3",
                params![table, id, kind.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        data.map(|d| {
            let plain = crypto::open(dek, &secret_aad(owner, kind), &d)?;
            let text = std::str::from_utf8(&plain).map_err(|_| Error::Corrupted)?;
            Ok(Secret::new(text))
        })
        .transpose()
    }

    /// Whether a secret exists; works while locked.
    pub fn has_secret(&self, owner: Owner, kind: SecretKind) -> Result<bool> {
        let (table, id) = owner.parts();
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM secrets WHERE owner = ?1 AND owner_id = ?2 AND field = ?3)",
            params![table, id, kind.as_str()],
            |r| r.get(0),
        )?)
    }

    /// Removes the values stored in the vault, not the link to a KeePass entry.
    pub(crate) fn delete_stored_secrets(&mut self, owner: Owner) -> Result<()> {
        let (table, id) = owner.parts();
        self.conn.execute(
            "DELETE FROM secrets WHERE owner = ?1 AND owner_id = ?2",
            params![table, id],
        )?;
        Ok(())
    }

    /// Whether connecting as `owner` would send something secret; works while locked.
    pub(crate) fn holds_secret(&self, owner: Owner) -> Result<bool> {
        let (table, id) = owner.parts();
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM secrets WHERE owner = ?1 AND owner_id = ?2)
                 OR EXISTS (SELECT 1 FROM keepass_links WHERE owner = ?1 AND owner_id = ?2)",
            params![table, id],
            |r| r.get(0),
        )?)
    }

    /// For an owner that is being deleted.
    pub(crate) fn delete_secrets(&mut self, owner: Owner) -> Result<()> {
        self.delete_stored_secrets(owner)?;
        let (table, id) = owner.parts();
        self.conn.execute(
            "DELETE FROM keepass_links WHERE owner = ?1 AND owner_id = ?2",
            params![table, id],
        )?;
        Ok(())
    }

    /// Re-encrypts every secret of `from` for `to` (the owner is part of the authenticated data).
    pub(crate) fn copy_secrets(&mut self, from: Owner, to: Owner) -> Result<()> {
        for kind in [
            SecretKind::Password,
            SecretKind::PrivateKey,
            SecretKind::KeyPassphrase,
        ] {
            if self.has_secret(from, kind)?
                && let Some(value) = self.secret(from, kind)?
            {
                self.set_secret(to, kind, &value)?;
            }
        }
        Ok(())
    }
}

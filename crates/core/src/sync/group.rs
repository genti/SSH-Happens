//! Secrets of shared profiles: encrypted with a key derived from the group passphrase, which
//! each computer keeps in its own vault.

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{
    Error, Result, Secret,
    crypto::{self, KdfParams, Key, SALT_LEN},
    error::invalid,
};

pub const MIN_PASSPHRASE_CHARS: usize = 12;
const CHECK: &[u8] = b"rsm:sync:check:v1";
// The parameters come from the server: stay within what one computer can afford.
const MAX_M_KIB: u32 = 256 * 1024;
const MAX_T: u32 = 10;
const MAX_P: u32 = 4;

/// Written in clear in the remote file: how to derive the key, and a proof to recognise it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct GroupKey {
    m_kib: u32,
    t: u32,
    p: u32,
    salt: [u8; SALT_LEN],
    check: Vec<u8>,
}

impl GroupKey {
    pub(crate) fn create(passphrase: &Secret, params: KdfParams) -> Result<(Self, Key)> {
        if passphrase.expose().chars().count() < MIN_PASSPHRASE_CHARS {
            return Err(invalid(format!(
                "the group passphrase must be at least {MIN_PASSPHRASE_CHARS} characters"
            )));
        }
        let salt = crypto::random::<SALT_LEN>()?;
        let key = crypto::derive_key(passphrase.expose().as_bytes(), &salt, params)?;
        let check = crypto::seal(&key, CHECK, CHECK)?;
        let group = Self {
            m_kib: params.m_kib,
            t: params.t,
            p: params.p,
            salt,
            check,
        };
        Ok((group, key))
    }

    pub(crate) fn derive(&self, passphrase: &Secret) -> Result<Key> {
        if self.m_kib > MAX_M_KIB || self.t > MAX_T || self.p > MAX_P {
            return Err(invalid(
                "unacceptable encryption parameters in the server file",
            ));
        }
        let params = KdfParams {
            m_kib: self.m_kib,
            t: self.t,
            p: self.p,
        };
        let key = crypto::derive_key(passphrase.expose().as_bytes(), &self.salt, params)?;
        crypto::open(&key, CHECK, &self.check).map_err(|_| invalid("wrong group passphrase"))?;
        Ok(key)
    }
}

fn aad(uid: &str, kind: &str) -> Vec<u8> {
    format!("rsm:sync:{uid}:{kind}").into_bytes()
}

pub(crate) fn open(key: &Key, uid: &str, kind: &str, sealed: &[u8]) -> Result<Secret> {
    let plain: Zeroizing<Vec<u8>> = crypto::open(key, &aad(uid, kind), sealed)
        .map_err(|_| invalid("a shared password on the server cannot be read"))?;
    let text = std::str::from_utf8(&plain).map_err(|_| Error::Corrupted)?;
    Ok(Secret::new(text))
}

/// Encrypts `value`, or returns `previous` if it already holds it: an unchanged password must
/// not look like a change.
pub(crate) fn seal(
    key: &Key,
    uid: &str,
    kind: &str,
    value: &Secret,
    previous: Option<&Vec<u8>>,
) -> Result<Vec<u8>> {
    if let Some(old) = previous
        && open(key, uid, kind, old).is_ok_and(|v| v.expose() == value.expose())
    {
        return Ok(old.clone());
    }
    crypto::seal(key, &aad(uid, kind), value.expose().as_bytes())
}

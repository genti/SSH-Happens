//! Thin wrappers over maintained libraries: Argon2id and XChaCha20-Poly1305.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use zeroize::Zeroizing;

use crate::{Error, Result};

pub(crate) const KEY_LEN: usize = 32;
pub(crate) const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const MAX_M_KIB: u32 = 1024 * 1024;
const MAX_T: u32 = 64;
const MAX_P: u32 = 64;

pub(crate) type Key = Zeroizing<[u8; KEY_LEN]>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct KdfParams {
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
}

impl Default for KdfParams {
    fn default() -> Self {
        Self {
            m_kib: 64 * 1024,
            t: 3,
            p: 1,
        }
    }
}

pub(crate) fn random<const N: usize>() -> Result<[u8; N]> {
    let mut buf = [0u8; N];
    getrandom::fill(&mut buf).map_err(|_| Error::Crypto)?;
    Ok(buf)
}

pub(crate) fn derive_key(password: &[u8], salt: &[u8], params: KdfParams) -> Result<Key> {
    // Parameters come from the database: refuse values that would exhaust the machine.
    if params.m_kib > MAX_M_KIB || params.t > MAX_T || params.p > MAX_P {
        return Err(Error::Corrupted);
    }
    let params = Params::new(params.m_kib, params.t, params.p, Some(KEY_LEN))
        .map_err(|_| Error::Corrupted)?;
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password, salt, key.as_mut_slice())
        .map_err(|_| Error::Crypto)?;
    Ok(key)
}

/// Returns `nonce || ciphertext`. `aad` binds the value to the place where it is stored.
pub(crate) fn seal(key: &Key, aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>> {
    let cipher = XChaCha20Poly1305::new_from_slice(key.as_slice()).map_err(|_| Error::Crypto)?;
    let nonce = XNonce::from(random::<NONCE_LEN>()?);
    let ciphertext = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| Error::Crypto)?;
    let mut out = nonce.to_vec();
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

pub(crate) fn open(key: &Key, aad: &[u8], sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let (nonce, ciphertext) = sealed.split_at_checked(NONCE_LEN).ok_or(Error::Corrupted)?;
    let cipher = XChaCha20Poly1305::new_from_slice(key.as_slice()).map_err(|_| Error::Crypto)?;
    let nonce = XNonce::try_from(nonce).map_err(|_| Error::Corrupted)?;
    cipher
        .decrypt(
            &nonce,
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| Error::Corrupted)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAST: KdfParams = KdfParams {
        m_kib: 32,
        t: 1,
        p: 1,
    };

    #[test]
    fn seal_open_roundtrip_and_tamper_detection() {
        let key = derive_key(b"pw", &[1; SALT_LEN], FAST).unwrap();
        let sealed = seal(&key, b"a", b"secret").unwrap();
        assert_eq!(open(&key, b"a", &sealed).unwrap().as_slice(), b"secret");
        assert!(open(&key, b"b", &sealed).is_err(), "aad must be checked");
        let mut bad = sealed.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(open(&key, b"a", &bad).is_err());
        assert!(open(&key, b"a", &sealed[..10]).is_err());
        assert_ne!(sealed, seal(&key, b"a", b"secret").unwrap(), "fresh nonce");
    }

    #[test]
    fn rejects_excessive_parameters() {
        let huge = KdfParams {
            m_kib: u32::MAX,
            ..FAST
        };
        assert!(derive_key(b"pw", &[1; SALT_LEN], huge).is_err());
    }
}

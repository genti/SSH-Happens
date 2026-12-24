/// Errors of the core. Messages never contain secrets.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database not reachable: {0} (is the share mounted?)")]
    Unavailable(std::path::PathBuf),
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("the vault is locked")]
    Locked,
    #[error("the vault already exists")]
    AlreadyInitialized,
    #[error("the vault has not been created yet")]
    NotInitialized,
    #[error("wrong master password")]
    WrongPassword,
    #[error("encrypted data is invalid or has been altered")]
    Corrupted,
    #[error("the remote copy belongs to another vault: give its master password")]
    CopyPassword,
    #[error("the remote copy was altered, or made by something else: it was not taken")]
    Tampered,
    #[error("encryption error")]
    Crypto,
    #[error("{0} not found")]
    NotFound(&'static str),
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    InUse(String),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

pub(crate) fn invalid(message: impl Into<String>) -> Error {
    Error::Invalid(message.into())
}

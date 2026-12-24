use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub type Id = i64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    Ssh,
    Rdp,
    /// A web page; the address is in [`SessionData::host`].
    Web,
}

impl Protocol {
    pub fn default_port(self) -> u16 {
        match self {
            Self::Ssh => 22,
            Self::Rdp => 3389,
            Self::Web => 443,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ssh => "ssh",
            Self::Rdp => "rdp",
            Self::Web => "web",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "ssh" => Some(Self::Ssh),
            "rdp" => Some(Self::Rdp),
            "web" => Some(Self::Web),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuthMethod {
    #[default]
    Password,
    /// Private key read from a file on disk (`key_path`).
    KeyFile,
    /// Private key imported into the vault.
    StoredKey,
    Agent,
}

/// Who to authenticate as. Secrets live in the vault, see [`SecretKind`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    pub username: String,
    pub domain: String,
    pub auth: AuthMethod,
    pub key_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretKind {
    Password,
    PrivateKey,
    KeyPassphrase,
}

impl SecretKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Password => "password",
            Self::PrivateKey => "private_key",
            Self::KeyPassphrase => "key_passphrase",
        }
    }
}

/// Owner of a secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    Session(Id),
    Profile(Id),
}

impl Owner {
    pub(crate) fn parts(self) -> (&'static str, Id) {
        match self {
            Self::Session(id) => ("session", id),
            Self::Profile(id) => ("profile", id),
        }
    }
}

/// Where a session takes its identity from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Credentials {
    /// From the nearest folder that has a profile.
    #[default]
    Inherit,
    Profile(Id),
    /// Identity defined on the session itself.
    Custom(Identity),
    /// No identity: ask at connection time.
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub id: Id,
    pub name: String,
    pub identity: Identity,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub id: Id,
    pub parent_id: Option<Id>,
    pub name: String,
    /// `None` inherits from the parent folder.
    pub profile_id: Option<Id>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ForwardKind {
    Local,
    Remote,
    /// SOCKS proxy: destination fields are unused.
    Dynamic,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Forward {
    pub kind: ForwardKind,
    pub bind_host: String,
    pub bind_port: u16,
    pub dest_host: String,
    pub dest_port: u16,
}

/// Session data as edited by the user; also the input of create/update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionData {
    pub folder_id: Option<Id>,
    pub name: String,
    pub protocol: Protocol,
    pub host: String,
    pub port: u16,
    pub credentials: Credentials,
    pub jump_id: Option<Id>,
    pub forwards: Vec<Forward>,
    pub tags: Vec<String>,
    pub notes: String,
    pub favorite: bool,
}

impl SessionData {
    pub fn new(name: impl Into<String>, protocol: Protocol, host: impl Into<String>) -> Self {
        Self {
            folder_id: None,
            name: name.into(),
            protocol,
            host: host.into(),
            port: protocol.default_port(),
            credentials: Credentials::Inherit,
            jump_id: None,
            forwards: Vec::new(),
            tags: Vec::new(),
            notes: String::new(),
            favorite: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: Id,
    pub data: SessionData,
}

/// Identity that applies to a session after inheritance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub identity: Identity,
    /// Where to read the secrets from.
    pub owner: Owner,
}

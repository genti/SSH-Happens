//! Sharing a top folder with other computers through a file on a server.
//!
//! Only folders and connections travel. Profiles, identities, secrets, favorites, known hosts
//! and KeePass links never leave the computer. The transport is not here: [`Database::sync_merge`]
//! takes the remote file and returns what to write back.

mod group;
mod merge;
mod store;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub use group::MIN_PASSPHRASE_CHARS;
pub use merge::{Content, Item, Snapshot};

use crate::{Id, Result, error::invalid};

const FORMAT: u32 = 2;
/// The entry that stands for the shared folder itself.
const ROOT: &str = "root";
/// A larger remote file is refused.
pub const MAX_REMOTE_BYTES: u64 = 32 * 1024 * 1024;

/// How a shared folder is reached: an SSH server, a file on it, and a local profile to log in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncRoot {
    pub folder_id: Id,
    pub host: String,
    pub port: u16,
    pub path: PathBuf,
    pub profile_id: Id,
}

/// What a synchronisation did here.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Report {
    pub added: Vec<String>,
    pub updated: Vec<String>,
    pub removed: Vec<String>,
    /// Changed on both sides: the most recent change was kept.
    pub conflicts: Vec<String>,
    /// Sessions that use a private jump host: the others receive them without it.
    pub private_jumps: Vec<String>,
}

/// Result of a merge, already applied here. Write `upload` on the server, when present, and
/// then pass the whole value to [`crate::Database::sync_commit`].
#[derive(Debug)]
pub struct Merged {
    pub upload: Option<Vec<u8>>,
    pub report: Report,
    pub(crate) folder_id: Id,
    pub(crate) state: Snapshot,
}

/// What the remote file holds.
struct Remote {
    items: Snapshot,
    key: Option<group::GroupKey>,
}

#[derive(Serialize, Deserialize)]
struct RemoteFile {
    format: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    key: Option<group::GroupKey>,
    items: Snapshot,
}

fn decode(data: &[u8]) -> Result<Remote> {
    let file: RemoteFile = serde_json::from_slice(data)
        .map_err(|_| invalid("il file sul server non è un archivio di connessioni valido"))?;
    if file.format == 0 || file.format > FORMAT {
        return Err(invalid(
            "archivio creato da una versione diversa: aggiorna l'applicazione",
        ));
    }
    Ok(Remote {
        items: file.items,
        key: file.key,
    })
}

fn encode(items: &Snapshot, key: Option<&group::GroupKey>) -> Result<Vec<u8>> {
    serde_json::to_vec_pretty(&RemoteFile {
        format: FORMAT,
        key: key.cloned(),
        items: items.clone(),
    })
    .map_err(|_| invalid("data cannot be serialized"))
}

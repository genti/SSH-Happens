//! Core of SSH Happens: data model, vault, import/export, password generator.
//!
//! Presentation crates (GUI, TUI) use [`Database`] and never touch SQL or cryptography.

mod approved;
mod bulk;
pub mod clipboard;
mod commands;
mod crypto;
mod db;
mod edit;
mod error;
mod folders;
pub mod generator;
mod hosts;
mod keepass_link;
mod location;
mod logo;
mod model;
mod profiles;
pub mod rdm;
mod remote;
mod search;
mod secret;
mod sessions;
pub mod ssh_config;
pub mod sync;
pub mod transfer;
mod vault;
mod vpn;

pub use approved::Approvals;
pub use bulk::{BulkCredentials, BulkEdit, IdentityChange};
pub use commands::SavedCommand;
pub use db::Database;
pub use edit::{SecretChanges, format_forwards, parse_forwards};
pub use error::{Error, Result};
pub use hosts::{HostKind, Trust};
pub use keepass_link::{KeePassEntry, KeePassFile, KeePassLink};
pub use location::{Location, Source};
pub use model::*;
pub use remote::{Keep, Outcome, RemoteCopy};
pub use secret::Secret;
pub use sessions::check_host;
pub use vault::{MIN_MASTER_PASSWORD_CHARS, Settings};
pub use vpn::{Vpn, VpnKind, split_command};

#[cfg(test)]
mod tests;

/// Replaces a leading `~` with the user's home, as a shell would.
pub fn expand_home(path: &std::path::Path) -> std::path::PathBuf {
    match (path.strip_prefix("~"), std::env::home_dir()) {
        (Ok(rest), Some(home)) => home.join(rest),
        _ => path.to_owned(),
    }
}

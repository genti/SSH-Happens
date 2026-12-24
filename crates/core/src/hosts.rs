//! Trusted server identities: SSH host keys and RDP certificates.

use rusqlite::{OptionalExtension, params};

use crate::{Database, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostKind {
    Ssh,
    Rdp,
    /// Certificate of a web page.
    Web,
}

impl HostKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Ssh => "ssh",
            Self::Rdp => "rdp",
            Self::Web => "web",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trust {
    /// Never seen: the user must confirm it.
    Unknown,
    Trusted,
    /// Different from the stored one: the connection must be refused.
    Changed {
        stored: String,
    },
}

impl Database {
    /// `identity` is the public key or certificate fingerprint presented by the server.
    pub fn check_host(
        &self,
        kind: HostKind,
        host: &str,
        port: u16,
        identity: &str,
    ) -> Result<Trust> {
        let stored: Option<String> = self
            .conn
            .query_row(
                "SELECT identity FROM known_hosts WHERE kind = ?1 AND host = ?2 AND port = ?3",
                params![kind.as_str(), host.to_lowercase(), port],
                |r| r.get(0),
            )
            .optional()?;
        Ok(match stored {
            None => Trust::Unknown,
            Some(s) if s == identity => Trust::Trusted,
            Some(stored) => Trust::Changed { stored },
        })
    }

    /// Stores an identity confirmed by the user. Never replaces an existing one.
    pub fn trust_host(
        &mut self,
        kind: HostKind,
        host: &str,
        port: u16,
        identity: &str,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO known_hosts (kind, host, port, identity) VALUES (?1, ?2, ?3, ?4)",
            params![kind.as_str(), host.to_lowercase(), port, identity],
        )?;
        Ok(())
    }

    /// Explicit user action after a legitimate key change. Also forgets the same
    /// server as reached through jump hosts.
    pub fn forget_host(&mut self, kind: HostKind, host: &str, port: u16) -> Result<bool> {
        Ok(self.conn.execute(
            "DELETE FROM known_hosts WHERE kind = ?1 AND port = ?3
             AND (host = ?2 OR substr(host, 1, length(?2) + 5) = ?2 || ' via ')",
            params![kind.as_str(), host.to_lowercase(), port],
        )? > 0)
    }
}

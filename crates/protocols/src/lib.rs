//! Remote protocols behind a common interface. Presentation crates only move bytes and
//! answer the questions asked through [`Ui`].

pub mod check;
pub mod clipboard;
pub mod desktop;
pub mod exec;
pub mod files;
mod forward;
pub mod health;
pub mod local;
pub mod news;
mod patience;
mod plan;
pub mod rdp;
pub mod ssh;
pub mod sync;
mod tunnel;
pub mod update;

use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard},
};

use sshh_core::{Database, Id, Protocol, Secret};
use tokio::sync::mpsc;

pub use plan::{Auth, Hop, Plan, review};
pub use tunnel::Tunnel;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
pub type SharedDb = Arc<Mutex<Database>>;

/// Locks the database; a panic elsewhere does not make it unusable.
pub fn lock(db: &SharedDb) -> MutexGuard<'_, Database> {
    db.lock().unwrap_or_else(|e| e.into_inner())
}

/// Name under which a server identity is remembered. The same address reached through
/// different jump hosts is a different machine.
pub(crate) fn trust_name(jumps: &[Hop], host: &str) -> String {
    if jumps.is_empty() {
        return host.to_owned();
    }
    let path: Vec<String> = jumps
        .iter()
        .map(|j| format!("{}:{}", j.host, j.port))
        .collect();
    format!("{host} via {}", path.join(" > "))
}

/// First connection to a server: the user must accept its identity.
#[derive(Debug, Clone)]
pub struct HostQuestion {
    pub host: String,
    pub port: u16,
    /// Key type or "certificate".
    pub kind: String,
    pub fingerprint: String,
}

#[derive(Debug, Clone)]
pub struct Prompt {
    pub message: String,
    /// Hide what is typed.
    pub secret: bool,
}

/// Questions that only the person in front of the screen can answer.
pub trait Ui: Send + Sync + 'static {
    fn confirm_host(&self, question: HostQuestion) -> BoxFuture<'_, bool>;
    /// `None` cancels.
    fn ask(&self, prompt: Prompt) -> BoxFuture<'_, Option<Secret>>;
}

#[derive(Debug)]
pub enum Command {
    Data(Vec<u8>),
    Resize { cols: u16, rows: u16 },
    Close,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Output(Vec<u8>),
    Notice(String),
    /// The connection broke: nobody on the other side ended the session. [`Event::Closed`]
    /// follows.
    Lost,
    /// Exit status, if the other side reported one.
    Closed(Option<u32>),
}

/// A live session. Dropping `commands` closes it.
pub struct Connection {
    pub commands: mpsc::Sender<Command>,
    pub events: mpsc::Receiver<Event>,
}

pub struct Context {
    pub db: SharedDb,
    pub ui: Arc<dyn Ui>,
    pub cols: u16,
    pub rows: u16,
}

/// Implemented by each protocol.
pub trait Connector: Send + Sync {
    fn connect(&self, plan: Plan, context: Context) -> BoxFuture<'static, Result<Connection>>;
}

pub fn connector(protocol: Protocol) -> Box<dyn Connector> {
    match protocol {
        // A web page has no plan: `Plan` refuses to prepare one.
        Protocol::Ssh | Protocol::Web => Box::new(ssh::SshConnector),
        Protocol::Rdp => Box::new(rdp::RdpConnector),
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Core(#[from] sshh_core::Error),
    #[error("SSH error: {0}")]
    Ssh(#[from] russh::Error),
    #[error("network error: {0}")]
    Io(#[from] std::io::Error),
    #[error("private key: {0}")]
    Key(#[from] russh::keys::Error),
    #[error(
        "WARNING: the identity of {host}:{port} has CHANGED. Possible man-in-the-middle attack.\n\
         Saved:     {stored}\nPresented: {presented}\n\
         Connection blocked. If the change is legitimate, remove the saved key."
    )]
    HostKeyChanged {
        host: String,
        port: u16,
        stored: String,
        presented: String,
    },
    #[error("identity of server {0} not accepted")]
    HostRejected(String),
    #[error("authentication failed for {0}")]
    AuthFailed(String),
    #[error("server {0} does not reply")]
    Timeout(String),
    #[error("{0} already exists")]
    Exists(String),
    #[error("operation cancelled")]
    Cancelled,
    /// A synchronisation changed where a session leads: the user must look before any
    /// password is sent there.
    #[error("{message}")]
    NeedsReview { session: Id, message: String },
    /// Open the file with its password, then retry.
    #[error("open the KeePass file {}", path.display())]
    KeePassLocked {
        path: std::path::PathBuf,
        keyfile: Option<std::path::PathBuf>,
    },
    #[error("{0}")]
    Other(String),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

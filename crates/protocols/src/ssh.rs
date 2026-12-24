//! SSH shell sessions, jump hosts and port forwarding, on top of russh.

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use russh::{
    ChannelMsg, Disconnect,
    client::{self, AuthResult, Handle, KeyboardInteractiveAuthResponse},
    keys::{HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate},
};
use sshh_core::{HostKind, Secret, Trust};
use tokio::{net::TcpStream, sync::mpsc, task::JoinSet};

use crate::{
    Auth, BoxFuture, Command, Connection, Connector, Context, Error, Event, Hop, HostQuestion,
    Plan, Prompt, Result, SharedDb, Ui, forward, lock, patience::Patient, trust_name,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// For the key exchange and for authentication, not counting the user's answers.
pub(crate) const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);

/// Remote port -> local destination of a remote forward.
pub(crate) type RemoteTargets = Arc<HashMap<u32, (String, u16)>>;

pub(crate) struct Client {
    host: String,
    /// Key of the stored identity, see `trust_name`.
    stored_as: String,
    port: u16,
    db: SharedDb,
    ui: Arc<dyn Ui>,
    failure: Arc<Mutex<Option<Error>>>,
    remote: RemoteTargets,
}

fn fingerprint(openssh: &str) -> String {
    PublicKey::from_openssh(openssh).map_or_else(
        |_| openssh.to_owned(),
        |k| format!("{} {}", k.algorithm(), k.fingerprint(HashAlg::Sha256)),
    )
}

impl Client {
    async fn verify(&self, key: &PublicKeyOrCertificate) -> Result<bool> {
        let mut key = key.public_key();
        key.set_comment("");
        let identity = key
            .to_openssh()
            .map_err(|_| Error::Other("invalid server key".into()))?;
        let trust = {
            let mut db = lock(&self.db);
            let mut trust = db.check_host(HostKind::Ssh, &self.stored_as, self.port, &identity)?;
            // Identities saved without the jump path are adopted only if identical.
            if trust == Trust::Unknown
                && self.stored_as != self.host
                && db.check_host(HostKind::Ssh, &self.host, self.port, &identity)? == Trust::Trusted
            {
                db.trust_host(HostKind::Ssh, &self.stored_as, self.port, &identity)?;
                trust = Trust::Trusted;
            }
            trust
        };
        match trust {
            Trust::Trusted => Ok(true),
            Trust::Changed { stored } => Err(Error::HostKeyChanged {
                host: self.host.clone(),
                port: self.port,
                stored: fingerprint(&stored),
                presented: fingerprint(&identity),
            }),
            Trust::Unknown => {
                let question = HostQuestion {
                    host: self.host.clone(),
                    port: self.port,
                    kind: key.algorithm().to_string(),
                    fingerprint: key.fingerprint(HashAlg::Sha256).to_string(),
                };
                if !self.ui.confirm_host(question).await {
                    return Err(Error::HostRejected(self.host.clone()));
                }
                lock(&self.db).trust_host(HostKind::Ssh, &self.stored_as, self.port, &identity)?;
                Ok(true)
            }
        }
    }
}

impl client::Handler for Client {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        match self.verify(key).await {
            Ok(accepted) => Ok(accepted),
            Err(error) => {
                *self.failure.lock().unwrap_or_else(|e| e.into_inner()) = Some(error);
                Ok(false)
            }
        }
    }

    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        channel: russh::Channel<client::Msg>,
        _connected_address: &str,
        connected_port: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        // Only ports we asked to forward are accepted.
        if let Some((host, port)) = self.remote.get(&connected_port).cloned() {
            reply.accept().await;
            tokio::spawn(async move {
                if let Ok(mut local) = TcpStream::connect((host.as_str(), port)).await {
                    let mut remote = channel.into_stream();
                    let _ = tokio::io::copy_bidirectional(&mut local, &mut remote).await;
                }
            });
        }
        Ok(())
    }
}

/// An authenticated chain: the last handle is the target.
pub(crate) struct Chain {
    pub handles: Vec<Arc<Handle<Client>>>,
}

impl Chain {
    pub fn target(&self) -> &Arc<Handle<Client>> {
        // `open` never returns an empty chain.
        &self.handles[self.handles.len() - 1]
    }

    pub async fn close(&self) {
        for handle in self.handles.iter().rev() {
            let _ = handle.disconnect(Disconnect::ByApplication, "", "").await;
        }
    }
}

fn config() -> Arc<client::Config> {
    Arc::new(client::Config {
        keepalive_interval: Some(Duration::from_secs(30)),
        keepalive_max: 3,
        nodelay: true,
        ..Default::default()
    })
}

pub(crate) async fn open_chain(
    hops: &[Hop],
    db: &SharedDb,
    ui: &Arc<dyn Ui>,
    remote: RemoteTargets,
) -> Result<Chain> {
    let mut chain = Chain {
        handles: Vec::new(),
    };
    let patient = Patient::new(ui.clone());
    let ui: Arc<dyn Ui> = patient.clone();
    for (index, hop) in hops.iter().enumerate() {
        let failure = Arc::new(Mutex::new(None));
        let handler = Client {
            host: hop.host.clone(),
            stored_as: trust_name(&hops[..index], &hop.host),
            port: hop.port,
            db: db.clone(),
            ui: ui.clone(),
            failure: failure.clone(),
            remote: if index + 1 == hops.len() {
                remote.clone()
            } else {
                RemoteTargets::default()
            },
        };
        let opening = async {
            Ok::<_, Error>(match chain.handles.last() {
                None => {
                    let socket = tokio::time::timeout(
                        CONNECT_TIMEOUT,
                        TcpStream::connect((hop.host.as_str(), hop.port)),
                    )
                    .await
                    .map_err(|_| Error::Timeout(hop.host.clone()))??;
                    let _ = socket.set_nodelay(true);
                    client::connect_stream(config(), socket, handler).await
                }
                Some(previous) => {
                    let stream = previous
                        .channel_open_direct_tcpip(
                            hop.host.clone(),
                            hop.port.into(),
                            "127.0.0.1",
                            0,
                        )
                        .await?
                        .into_stream();
                    client::connect_stream(config(), stream, handler).await
                }
            })
        };
        let slow = || Error::Timeout(hop.host.clone());
        let connected = patient
            .within(HANDSHAKE_TIMEOUT, opening)
            .await
            .ok_or_else(slow)??;
        // A refused host key explains the failure better than the protocol error.
        let mut handle = match connected {
            Ok(handle) => handle,
            Err(error) => {
                let reason = failure.lock().unwrap_or_else(|e| e.into_inner()).take();
                return Err(reason.unwrap_or(Error::Ssh(error)));
            }
        };
        patient
            .within(
                HANDSHAKE_TIMEOUT,
                authenticate(&mut handle, hop, ui.as_ref()),
            )
            .await
            .ok_or_else(slow)??;
        chain.handles.push(Arc::new(handle));
    }
    if chain.handles.is_empty() {
        return Err(Error::Other("no host to reach".into()));
    }
    Ok(chain)
}

pub(crate) async fn ask(ui: &dyn Ui, message: String, secret: bool) -> Result<Secret> {
    ui.ask(Prompt { message, secret })
        .await
        .ok_or(Error::Cancelled)
}

async fn authenticate(handle: &mut Handle<Client>, hop: &Hop, ui: &dyn Ui) -> Result<()> {
    let user = match &hop.username {
        Some(user) => user.clone(),
        None => ask(ui, format!("User name for {}", hop.host), false)
            .await?
            .expose()
            .to_owned(),
    };
    let who = format!("{user}@{}", hop.host);
    let ok = match &hop.auth {
        Auth::Password(stored) => password(handle, &user, stored.clone(), &who, ui).await?,
        Auth::KeyFile { path, passphrase } => {
            let key = load_key_file(path, passphrase.as_ref(), ui).await?;
            public_key(handle, &user, key).await?
        }
        Auth::StoredKey { pem, passphrase } => {
            let key = decode_key(pem.expose(), passphrase.as_ref(), ui).await?;
            public_key(handle, &user, key).await?
        }
        Auth::Agent => agent(handle, &user).await?,
        Auth::Ask => {
            matches!(agent(handle, &user).await, Ok(true))
                || password(handle, &user, None, &who, ui).await?
        }
    };
    if ok {
        Ok(())
    } else {
        Err(Error::AuthFailed(who))
    }
}

async fn password(
    handle: &mut Handle<Client>,
    user: &str,
    stored: Option<Secret>,
    who: &str,
    ui: &dyn Ui,
) -> Result<bool> {
    let secret = match stored {
        Some(secret) => secret,
        None => ask(ui, format!("Password of {who}"), true).await?,
    };
    if handle
        .authenticate_password(user, secret.expose())
        .await?
        .success()
    {
        return Ok(true);
    }
    // Servers with PAM often offer only keyboard-interactive.
    let mut response = handle
        .authenticate_keyboard_interactive_start(user, None::<String>)
        .await?;
    let mut password_used = false;
    for _ in 0..8 {
        match response {
            KeyboardInteractiveAuthResponse::Success => return Ok(true),
            KeyboardInteractiveAuthResponse::Failure { .. } => return Ok(false),
            KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. } => {
                let mut answers = Vec::new();
                for prompt in prompts {
                    // The stored password answers the first hidden question only.
                    let answer = if !prompt.echo && !password_used {
                        password_used = true;
                        secret.clone()
                    } else {
                        ask(ui, format!("{who}: {}", prompt.prompt), !prompt.echo).await?
                    };
                    answers.push(answer.expose().to_owned());
                }
                response = handle
                    .authenticate_keyboard_interactive_respond(answers)
                    .await?;
            }
        }
    }
    Ok(false)
}

async fn decode_key(pem: &str, passphrase: Option<&Secret>, ui: &dyn Ui) -> Result<PrivateKey> {
    match russh::keys::decode_secret_key(pem, passphrase.map(Secret::expose)) {
        Ok(key) => Ok(key),
        Err(_) if passphrase.is_none() && pem.contains("PRIVATE KEY") => {
            let typed = ask(ui, "Key passphrase".into(), true).await?;
            Ok(russh::keys::decode_secret_key(pem, Some(typed.expose()))?)
        }
        Err(e) => Err(e.into()),
    }
}

async fn load_key_file(
    path: &Path,
    passphrase: Option<&Secret>,
    ui: &dyn Ui,
) -> Result<PrivateKey> {
    let path = sshh_core::expand_home(path);
    let text = Secret::new(
        std::fs::read_to_string(&path)
            .map_err(|e| Error::Other(format!("key {} cannot be read: {e}", path.display())))?,
    );
    decode_key(text.expose(), passphrase, ui).await
}

async fn rsa_hash(handle: &Handle<Client>) -> Result<Option<HashAlg>> {
    Ok(handle.best_supported_rsa_hash().await?.flatten())
}

async fn public_key(handle: &mut Handle<Client>, user: &str, key: PrivateKey) -> Result<bool> {
    let hash = rsa_hash(handle).await?;
    let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash);
    Ok(handle.authenticate_publickey(user, key).await?.success())
}

async fn agent(handle: &mut Handle<Client>, user: &str) -> Result<bool> {
    use russh::keys::agent::client::AgentClient;
    #[cfg(unix)]
    let mut agent = AgentClient::connect_env().await?;
    #[cfg(windows)]
    let mut agent = AgentClient::connect_named_pipe(r"\\.\pipe\openssh-ssh-agent").await?;
    let hash = rsa_hash(handle).await?;
    for identity in agent.request_identities().await? {
        let key = identity.public_key().into_owned();
        let result = handle
            .authenticate_publickey_with(user, key, hash, &mut agent)
            .await
            .map_err(|_| Error::Other("the SSH agent refused to sign".into()))?;
        if matches!(result, AuthResult::Success) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub struct SshConnector;

impl Connector for SshConnector {
    fn connect(&self, plan: Plan, context: Context) -> BoxFuture<'static, Result<Connection>> {
        Box::pin(connect(plan, context))
    }
}

async fn connect(plan: Plan, context: Context) -> Result<Connection> {
    let remote = forward::remote_targets(&plan.forwards);
    let chain = open_chain(&plan.hops, &context.db, &context.ui, remote).await?;
    let shell = async {
        let channel = chain.target().channel_open_session().await?;
        channel
            .request_pty(
                false,
                "xterm-256color",
                context.cols.into(),
                context.rows.into(),
                0,
                0,
                &[],
            )
            .await?;
        channel.request_shell(false).await?;
        Ok::<_, Error>(channel)
    };
    let channel = tokio::time::timeout(HANDSHAKE_TIMEOUT, shell)
        .await
        .map_err(|_| Error::Timeout(plan.name.clone()))??;

    let (command_tx, mut commands) = mpsc::channel::<Command>(256);
    let (events, event_rx) = mpsc::channel::<Event>(256);
    let mut forwards = JoinSet::new();
    forward::start(&plan.forwards, chain.target(), &mut forwards, &events).await;

    let (mut reader, writer) = channel.split();
    // Input has its own task: a server busy sending output must not block typing.
    let mut input = tokio::spawn(async move {
        while let Some(command) = commands.recv().await {
            let sent = match command {
                Command::Data(data) => writer.data_bytes(data).await,
                Command::Resize { cols, rows } => {
                    writer.window_change(cols.into(), rows.into(), 0, 0).await
                }
                Command::Close => break,
            };
            if sent.is_err() {
                break;
            }
        }
    });
    tokio::spawn(async move {
        let mut status = None;
        // The reader ending without the server closing the channel.
        let mut dropped = false;
        loop {
            let message = tokio::select! {
                message = reader.wait() => message,
                _ = &mut input => break,
            };
            let delivered = match message {
                Some(ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. }) => {
                    events.send(Event::Output(data.to_vec())).await
                }
                Some(ChannelMsg::ExitStatus { exit_status }) => {
                    status = Some(exit_status);
                    Ok(())
                }
                Some(ChannelMsg::Close) => break,
                None => {
                    dropped = true;
                    break;
                }
                _ => Ok(()),
            };
            if delivered.is_err() {
                break;
            }
        }
        input.abort();
        // Asked before we close it ourselves.
        if status.is_none() && (dropped || chain.target().is_closed()) {
            let _ = events.send(Event::Lost).await;
        }
        forwards.shutdown().await;
        chain.close().await;
        let _ = events.send(Event::Closed(status)).await;
    });
    Ok(Connection {
        commands: command_tx,
        events: event_rx,
    })
}

//! RDP through an external client: FreeRDP on Linux, mstsc on Windows.
//!
//! Before launching it, the server certificate is read and checked against the trust store.

use std::{process::Stdio, sync::Arc};

use sha2::{Digest, Sha256};
use sshh_core::{HostKind, Secret, Trust};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::mpsc,
    task::JoinSet,
};
use tokio_rustls::{
    TlsConnector,
    rustls::{
        self, DigitallySignedStruct, SignatureScheme,
        client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
        crypto::{CryptoProvider, aws_lc_rs},
        pki_types::{CertificateDer, ServerName, UnixTime},
    },
};
use zeroize::Zeroizing;

use crate::{
    BoxFuture, Command, Connection, Connector, Context, Error, Event, Hop, HostQuestion, Plan,
    Result, forward, lock, ssh, trust_name,
};

/// Accepts any certificate chain: trust is decided by the user on the fingerprint.
/// Handshake signatures are still verified, so the server must own the key.
#[derive(Debug)]
struct PinLater(Arc<CryptoProvider>);

impl ServerCertVerifier for PinLater {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

/// SHA-256 fingerprint of the server certificate, as `aa:bb:...`.
pub async fn certificate_fingerprint(host: &str, port: u16) -> Result<String> {
    tokio::time::timeout(std::time::Duration::from_secs(15), probe(host, port))
        .await
        .map_err(|_| Error::Other(format!("timeout connecting to {host}")))?
}

async fn probe(host: &str, port: u16) -> Result<String> {
    let mut stream = TcpStream::connect((host, port)).await?;
    // X.224 Connection Request asking for TLS or CredSSP (MS-RDPBCGR 2.2.1.1).
    stream
        .write_all(&[3, 0, 0, 19, 14, 0xe0, 0, 0, 0, 0, 0, 1, 0, 8, 0, 3, 0, 0, 0])
        .await?;
    let mut header = [0u8; 4];
    stream.read_exact(&mut header).await?;
    let length = usize::from(u16::from_be_bytes([header[2], header[3]]));
    if header[0] != 3 || !(11..=1024).contains(&length) {
        return Err(Error::Other("the server does not speak RDP".into()));
    }
    let mut body = vec![0; length - 4];
    stream.read_exact(&mut body).await?;
    // Negotiation response (type 2) with a protocol other than plain RDP security.
    if body.len() < 15 || body[7] != 2 || body[11] == 0 {
        return Err(Error::Other(
            "the server does not offer TLS: its identity cannot be verified".into(),
        ));
    }
    let provider = Arc::new(aws_lc_rs::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| Error::Other(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinLater(provider)))
        .with_no_client_auth();
    let name = ServerName::try_from(host.to_owned())
        .map_err(|_| Error::Other("invalid host name".into()))?;
    let tls = TlsConnector::from(Arc::new(config))
        .connect(name, stream)
        .await?;
    let certificate = tls
        .get_ref()
        .1
        .peer_certificates()
        .and_then(|c| c.first())
        .ok_or_else(|| Error::Other("the server sent no certificate".into()))?;
    Ok(Sha256::digest(certificate.as_ref())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(":"))
}

async fn verify(
    context: &Context,
    stored_as: &str,
    host: &str,
    port: u16,
    fingerprint: &str,
) -> Result<()> {
    let trust = lock(&context.db).check_host(HostKind::Rdp, stored_as, port, fingerprint)?;
    match trust {
        Trust::Trusted => Ok(()),
        Trust::Changed { stored } => Err(Error::HostKeyChanged {
            host: host.into(),
            port,
            stored,
            presented: fingerprint.into(),
        }),
        Trust::Unknown => {
            let accepted = context
                .ui
                .confirm_host(HostQuestion {
                    host: host.into(),
                    port,
                    kind: "certificate SHA256".into(),
                    fingerprint: fingerprint.into(),
                })
                .await;
            if !accepted {
                return Err(Error::HostRejected(host.into()));
            }
            lock(&context.db).trust_host(HostKind::Rdp, stored_as, port, fingerprint)?;
            Ok(())
        }
    }
}

/// FreeRDP arguments, one per line. They are sent on stdin, never on the command line.
pub fn freerdp_arguments(
    address: &str,
    username: &str,
    domain: &str,
    password: &Secret,
    fingerprint: &str,
    title: &str,
) -> Result<Secret> {
    let title: String = title.chars().filter(|c| !c.is_control()).collect();
    // Wiped on drop: the last line is the password.
    let mut lines = Zeroizing::new(vec![
        format!("/v:{address}"),
        format!("/u:{username}"),
        format!("/cert:deny,fingerprint:sha256:{fingerprint}"),
        format!("/title:{title}"),
        "+clipboard".into(),
        "+dynamic-resolution".into(),
    ]);
    if !domain.is_empty() {
        lines.push(format!("/d:{domain}"));
    }
    // A line break would let a value inject further options.
    if lines
        .iter()
        .map(String::as_str)
        .chain([password.expose()])
        .any(|v| v.contains(['\n', '\r', '\0']))
    {
        return Err(Error::Other(
            "user name, domain or password contain characters that are not allowed".into(),
        ));
    }
    lines.push(format!("/p:{}", password.expose()));
    let mut text = Zeroizing::new(lines.join("\n"));
    text.push('\n');
    Ok(Secret::new(text.as_str()))
}

fn has_display() -> bool {
    cfg!(not(target_os = "linux"))
        || ["DISPLAY", "WAYLAND_DISPLAY"]
            .iter()
            .any(|v| std::env::var_os(v).is_some_and(|s| !s.is_empty()))
}

pub struct RdpConnector;

impl Connector for RdpConnector {
    fn connect(&self, plan: Plan, context: Context) -> BoxFuture<'static, Result<Connection>> {
        Box::pin(connect(plan, context))
    }
}

/// Ways opened to get to the server, to close when the session ends.
pub(crate) struct Tunnel {
    local: JoinSet<()>,
    chain: Option<ssh::Chain>,
}

impl Tunnel {
    pub(crate) async fn close(mut self) {
        self.local.shutdown().await;
        if let Some(chain) = self.chain {
            chain.close().await;
        }
    }
}

/// A server that can be reached and whose identity is trusted.
pub(crate) struct Reached {
    pub(crate) target: Hop,
    /// Where to connect: the server, or the local end of a tunnel.
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) fingerprint: String,
    pub(crate) tunnel: Tunnel,
}

pub(crate) async fn reach(mut plan: Plan, context: &Context) -> Result<Reached> {
    let target = plan
        .hops
        .pop()
        .ok_or_else(|| Error::Other("no host".into()))?;
    // With jump hosts, the client goes through a local tunnel.
    let mut tunnel = Tunnel {
        local: JoinSet::new(),
        chain: None,
    };
    let (mut host, mut port) = (target.host.clone(), target.port);
    if !plan.hops.is_empty() {
        let jumps =
            ssh::open_chain(&plan.hops, &context.db, &context.ui, Default::default()).await?;
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let local = listener.local_addr()?;
        tunnel.local.spawn(forward::serve(
            listener,
            jumps.target().clone(),
            Some((target.host.clone(), target.port)),
            None,
        ));
        (host, port) = (local.ip().to_string(), local.port());
        tunnel.chain = Some(jumps);
    }
    let fingerprint = certificate_fingerprint(&host, port).await?;
    // Trust is recorded for the real server, not for the tunnel.
    let stored_as = trust_name(&plan.hops, &target.host);
    verify(context, &stored_as, &target.host, target.port, &fingerprint).await?;
    Ok(Reached {
        target,
        host,
        port,
        fingerprint,
        tunnel,
    })
}

/// User name and password, asked when the session has none.
pub(crate) async fn credentials(target: &Hop, context: &Context) -> Result<(String, Secret)> {
    let username = match &target.username {
        Some(u) => u.clone(),
        None => ssh::ask(
            context.ui.as_ref(),
            format!("User name for {}", target.host),
            false,
        )
        .await?
        .expose()
        .to_owned(),
    };
    let password = match &target.auth {
        crate::Auth::Password(Some(p)) => p.clone(),
        _ => {
            let message = format!("Password of {username}@{}", target.host);
            ssh::ask(context.ui.as_ref(), message, true).await?
        }
    };
    Ok((username, password))
}

async fn connect(plan: Plan, context: Context) -> Result<Connection> {
    if !has_display() {
        return Err(Error::Other(
            "no graphical display: RDP is not available in this session".into(),
        ));
    }
    let name = plan.name.clone();
    let Reached {
        target,
        host,
        port,
        fingerprint,
        tunnel,
    } = reach(plan, &context).await?;
    let address = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let (mut client, temporary) = launch(&name, &address, &target, &fingerprint, &context).await?;

    let (command_tx, mut commands) = mpsc::channel(8);
    let (events, event_rx) = mpsc::channel(64);
    let _ = events.try_send(Event::Notice(format!(
        "RDP client started for {}",
        target.host
    )));
    let errors = client.stderr.take();
    tokio::spawn(async move {
        // Keep the end of the client's diagnostics to explain a failure.
        let log = tokio::spawn(async move {
            let mut tail = Vec::new();
            if let Some(mut errors) = errors {
                let mut chunk = [0; 4096];
                while let Ok(n @ 1..) = errors.read(&mut chunk).await {
                    tail.extend_from_slice(&chunk[..n]);
                    let excess = tail.len().saturating_sub(2000);
                    tail.drain(..excess);
                }
            }
            String::from_utf8_lossy(&tail).into_owned()
        });
        let status = loop {
            tokio::select! {
                status = client.wait() => break status.ok(),
                command = commands.recv() => {
                    if matches!(command, Some(Command::Close) | None) {
                        let _ = client.kill().await;
                        break None;
                    }
                }
            }
        };
        let code = status.and_then(|s| s.code());
        if code.is_some_and(|c| c != 0)
            && let Ok(tail) = log.await
        {
            let _ = events.send(Event::Notice(tail)).await;
        }
        if let Some(path) = temporary {
            let _ = std::fs::remove_file(path);
        }
        tunnel.close().await;
        let _ = events.send(Event::Closed(code.map(|c| c as u32))).await;
    });
    Ok(Connection {
        commands: command_tx,
        events: event_rx,
    })
}

/// The client process and a temporary file to remove when it ends.
type Launched = (tokio::process::Child, Option<std::path::PathBuf>);

#[cfg(not(windows))]
async fn launch(
    title: &str,
    address: &str,
    target: &Hop,
    fingerprint: &str,
    context: &Context,
) -> Result<Launched> {
    let (username, password) = credentials(target, context).await?;
    let arguments = freerdp_arguments(
        address,
        &username,
        &target.domain,
        &password,
        fingerprint,
        title,
    )?;
    let mut spawned = None;
    for program in ["xfreerdp3", "xfreerdp"] {
        match tokio::process::Command::new(program)
            .arg("/args-from:stdin")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
        {
            Ok(child) => {
                spawned = Some(child);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    let mut child = spawned.ok_or_else(|| {
        Error::Other("FreeRDP not found: install the freerdp3-x11 package".into())
    })?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(arguments.expose().as_bytes()).await?;
    }
    Ok((child, None))
}

/// mstsc asks for the password itself: there is no safe way to pass it on the command line.
#[cfg(windows)]
async fn launch(
    _title: &str,
    address: &str,
    target: &Hop,
    _fingerprint: &str,
    _context: &Context,
) -> Result<Launched> {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let username = target.username.clone().unwrap_or_default();
    let user = if target.domain.is_empty() {
        username
    } else {
        format!("{}\\{username}", target.domain)
    };
    if user.contains(['\n', '\r']) {
        return Err(Error::Other("invalid user name".into()));
    }
    let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("sshh-{}-{number}.rdp", std::process::id()));
    let file = format!(
        "full address:s:{address}\r\nusername:s:{user}\r\nredirectclipboard:i:1\r\n\
         authentication level:i:2\r\nsmart sizing:i:1\r\n"
    );
    std::fs::write(&path, file)?;
    let child = tokio::process::Command::new("mstsc.exe")
        .arg(&path)
        .stderr(Stdio::piped())
        .spawn()?;
    Ok((child, Some(path)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_cannot_be_injected() {
        let ok =
            freerdp_arguments("h:3389", "u", "", &Secret::new("p w"), "aa", "t\nitle").unwrap();
        assert!(ok.expose().contains("/title:title\n"));
        assert!(ok.expose().ends_with("/p:p w\n"));
        for (user, password) in [("u\n/cert:ignore", "p"), ("u", "p\r\n/drive:x,/")] {
            let r = freerdp_arguments("h:1", user, "", &Secret::new(password), "aa", "t");
            assert!(r.is_err());
        }
    }
}

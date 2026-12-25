//! Local, remote and dynamic (SOCKS5) port forwarding.

use std::{net::IpAddr, sync::Arc};

use russh::client::Handle;
use sshh_core::{Forward, ForwardKind};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    task::JoinSet,
};

use crate::{
    Event,
    ssh::{Client, RemoteTargets},
};

pub(crate) fn remote_targets(forwards: &[Forward]) -> RemoteTargets {
    Arc::new(
        forwards
            .iter()
            .filter(|f| f.kind == ForwardKind::Remote)
            .map(|f| (u32::from(f.bind_port), (f.dest_host.clone(), f.dest_port)))
            .collect(),
    )
}

fn bind_address(host: &str) -> &str {
    if host.is_empty() { "127.0.0.1" } else { host }
}

fn is_loopback(host: &str) -> bool {
    host == "localhost" || host.parse::<IpAddr>().is_ok_and(|a| a.is_loopback())
}

/// Accepts connections on `listener` and carries them to `destination` (SOCKS if `None`,
/// limited to the host and ports of `only` when given).
pub(crate) async fn serve(
    listener: TcpListener,
    handle: Arc<Handle<Client>>,
    destination: Option<(String, u16)>,
    only: Option<(String, Vec<u16>)>,
) {
    let mut connections = JoinSet::new();
    while let Ok((mut socket, origin)) = listener.accept().await {
        let handle = handle.clone();
        let destination = destination.clone();
        let only = only.clone();
        connections.spawn(async move {
            let socks = destination.is_none();
            let (host, port) = match destination {
                Some(d) => d,
                None => match socks_request(&mut socket).await {
                    Ok((host, port)) => {
                        if only.is_some_and(|(only, ports)| {
                            !only.eq_ignore_ascii_case(&host) || !ports.contains(&port)
                        }) {
                            // "Not allowed by ruleset".
                            let _ = socket.write_all(&[5, 2, 0, 1, 0, 0, 0, 0, 0, 0]).await;
                            return;
                        }
                        (host, port)
                    }
                    Err(_) => return,
                },
            };
            let channel = handle
                .channel_open_direct_tcpip(
                    host,
                    port.into(),
                    origin.ip().to_string(),
                    origin.port().into(),
                )
                .await;
            if socks {
                let status = if channel.is_ok() { 0 } else { 5 };
                if socket
                    .write_all(&[5, status, 0, 1, 0, 0, 0, 0, 0, 0])
                    .await
                    .is_err()
                {
                    return;
                }
            }
            if let Ok(channel) = channel {
                let mut stream = channel.into_stream();
                let _ = tokio::io::copy_bidirectional(&mut socket, &mut stream).await;
            }
        });
        // Collect finished connections.
        while connections.try_join_next().is_some() {}
    }
}

/// SOCKS5 CONNECT without authentication; returns the requested destination.
async fn socks_request(socket: &mut TcpStream) -> std::io::Result<(String, u16)> {
    let refuse = || std::io::Error::other("unsupported SOCKS request");
    let mut head = [0u8; 2];
    socket.read_exact(&mut head).await?;
    if head[0] != 5 {
        return Err(refuse());
    }
    let mut methods = vec![0; head[1].into()];
    socket.read_exact(&mut methods).await?;
    if !methods.contains(&0) {
        socket.write_all(&[5, 0xff]).await?;
        return Err(refuse());
    }
    socket.write_all(&[5, 0]).await?;
    let mut request = [0u8; 4];
    socket.read_exact(&mut request).await?;
    if request[..2] != [5, 1] {
        return Err(refuse());
    }
    let host = match request[3] {
        1 => {
            let mut a = [0u8; 4];
            socket.read_exact(&mut a).await?;
            IpAddr::from(a).to_string()
        }
        3 => {
            let mut name = vec![0; socket.read_u8().await?.into()];
            socket.read_exact(&mut name).await?;
            String::from_utf8(name).map_err(|_| refuse())?
        }
        4 => {
            let mut a = [0u8; 16];
            socket.read_exact(&mut a).await?;
            IpAddr::from(a).to_string()
        }
        _ => return Err(refuse()),
    };
    Ok((host, socket.read_u16().await?))
}

/// Starts every forward; failures are reported as notices and do not stop the session.
pub(crate) async fn start(
    forwards: &[Forward],
    handle: &Arc<Handle<Client>>,
    tasks: &mut JoinSet<()>,
    events: &mpsc::Sender<Event>,
) {
    for f in forwards {
        let bind = bind_address(&f.bind_host);
        let label = format!("{bind}:{}", f.bind_port);
        let notice = match f.kind {
            ForwardKind::Remote => match handle.tcpip_forward(bind, f.bind_port.into()).await {
                Ok(_) => format!("remote forwarding active on {label}"),
                Err(e) => format!("remote forwarding {label} refused: {e}"),
            },
            ForwardKind::Local | ForwardKind::Dynamic => {
                match TcpListener::bind((bind, f.bind_port)).await {
                    Ok(listener) => {
                        let destination = (f.kind == ForwardKind::Local)
                            .then(|| (f.dest_host.clone(), f.dest_port));
                        tasks.spawn(serve(listener, handle.clone(), destination, None));
                        let exposed = if is_loopback(bind) {
                            ""
                        } else {
                            " (WARNING: reachable from the network)"
                        };
                        format!("forwarding active on {label}{exposed}")
                    }
                    Err(e) => format!("forwarding {label} not started: {e}"),
                }
            }
        };
        // Before the session starts nobody reads yet: the channel has room for these.
        let _ = events.try_send(Event::Notice(notice));
    }
}

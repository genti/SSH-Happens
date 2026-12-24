//! Is a port open, does a host answer: from this computer, or from a server reached over SSH.
//! From a server no shell is opened: ports are tried through the forwarding channel SSH
//! already has, and `ping` runs as a single command.

use std::{
    io,
    process::Stdio,
    sync::Arc,
    time::{Duration, Instant},
};

use russh::{ChannelOpenFailure, client::Handle};
use sshh_core::Protocol;
use tokio::{net::TcpStream, task::JoinSet};

use crate::{
    Context, Error, Plan, Result,
    exec::{self, printable},
    ssh::{self, Chain, Client, RemoteTargets},
};

/// A diagnosis, not a port scanner.
pub const MAX_PORTS: usize = 64;
const AT_ONCE: usize = 8;
const PORT_TIMEOUT: Duration = Duration::from_secs(5);
const PING_TIMEOUT: Duration = Duration::from_secs(20);
const ALIVE_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Open,
    /// The other side said no. Through a server this also covers "no route" and unknown names.
    Closed,
    /// Nothing came back in time: usually a firewall that drops.
    Silent,
    /// The test could not be run.
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortResult {
    pub port: u16,
    pub state: State,
    pub millis: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ping {
    pub ok: bool,
    pub output: String,
}

/// Ports written as `22, 80 8000-8005`, without repetitions.
pub fn parse_ports(text: &str) -> Result<Vec<u16>> {
    let wrong = |part: &str| Error::Other(format!("invalid port: {part}"));
    let mut ports = Vec::new();
    for part in text
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|p| !p.is_empty())
    {
        let (first, last) = part.split_once('-').unwrap_or((part, part));
        let number = |s: &str| s.parse::<u16>().ok().filter(|&p| p > 0);
        let (Some(first), Some(last)) = (number(first), number(last)) else {
            return Err(wrong(part));
        };
        if first > last {
            return Err(wrong(part));
        }
        for port in first..=last {
            if !ports.contains(&port) {
                ports.push(port);
            }
            if ports.len() > MAX_PORTS {
                return Err(Error::Other(format!("at most {MAX_PORTS} ports at a time")));
            }
        }
    }
    if ports.is_empty() {
        return Err(Error::Other("give at least one port".into()));
    }
    Ok(ports)
}

/// The destination ends up in a command line on the server: only the characters of names and
/// addresses are accepted.
pub fn check_target(host: &str) -> Result<&str> {
    let host = host.trim();
    let usual = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':');
    if host.is_empty() || host.len() > 253 || host.starts_with('-') || !host.chars().all(usual) {
        return Err(Error::Other(
            "invalid destination: type a name or an IP address".into(),
        ));
    }
    Ok(host)
}

fn millis(since: Instant) -> u64 {
    u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX)
}

async fn local_port(host: String, port: u16) -> PortResult {
    let start = Instant::now();
    let connected = tokio::time::timeout(PORT_TIMEOUT, TcpStream::connect((host.as_str(), port)));
    let state = match connected.await {
        Ok(Ok(_)) => State::Open,
        Ok(Err(e)) if e.kind() == io::ErrorKind::ConnectionRefused => State::Closed,
        Ok(Err(e)) if e.kind() == io::ErrorKind::TimedOut => State::Silent,
        Ok(Err(e)) => State::Failed(e.to_string()),
        Err(_) => State::Silent,
    };
    PortResult {
        port,
        state,
        millis: millis(start),
    }
}

async fn remote_port(handle: Arc<Handle<Client>>, host: String, port: u16) -> PortResult {
    let start = Instant::now();
    let opened = tokio::time::timeout(
        PORT_TIMEOUT,
        handle.channel_open_direct_tcpip(host, port.into(), "127.0.0.1", 0),
    );
    let state = match opened.await {
        Ok(Ok(channel)) => {
            let _ = channel.close().await;
            State::Open
        }
        Ok(Err(russh::Error::ChannelOpenFailure(ChannelOpenFailure::ConnectFailed))) => {
            State::Closed
        }
        Ok(Err(russh::Error::ChannelOpenFailure(
            ChannelOpenFailure::AdministrativelyProhibited,
        ))) => {
            State::Failed("the server forbids forwarding: the test cannot be run from here".into())
        }
        Ok(Err(e)) => State::Failed(e.to_string()),
        Err(_) => State::Silent,
    };
    PortResult {
        port,
        state,
        millis: millis(start),
    }
}

/// Is a host there, quickly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alive {
    Ping,
    /// It does not answer `ping`, but the port of the session is open.
    Port,
    No,
}

/// Whether a TCP connection to the port succeeds, quickly. A `ping` answering is not enough to
/// say that a service can be reached.
pub async fn port_open(host: &str, port: u16) -> Result<bool> {
    let host = check_target(host)?;
    let connect = tokio::time::timeout(ALIVE_TIMEOUT, TcpStream::connect((host, port)));
    Ok(matches!(connect.await, Ok(Ok(_))))
}

/// One echo request and, together, a connection to `port`: many servers ignore `ping`.
pub async fn alive(host: &str, port: u16) -> Result<Alive> {
    let host = check_target(host)?;
    let args: &[&str] = if cfg!(windows) {
        &["-n", "1", "-w", "1000"]
    } else {
        &["-c", "1", "-W", "1"]
    };
    let ping = tokio::process::Command::new("ping")
        .args(args)
        .arg(host)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .status();
    let connect = tokio::time::timeout(ALIVE_TIMEOUT, TcpStream::connect((host, port)));
    let (ping, connect) = tokio::join!(tokio::time::timeout(ALIVE_TIMEOUT, ping), connect);
    Ok(match (ping, connect) {
        (Ok(Ok(status)), _) if status.success() => Alive::Ping,
        (_, Ok(Ok(_))) => Alive::Port,
        _ => Alive::No,
    })
}

/// Where the tests start from.
pub struct Checker {
    /// `None` is this computer.
    chain: Option<Chain>,
}

/// Starts from the server of `plan`, logging in like any other connection to it.
pub async fn open(plan: Plan, context: Context) -> Result<Checker> {
    if plan.protocol != Protocol::Ssh {
        return Err(Error::Other(
            "the test can only start from an SSH host".into(),
        ));
    }
    let chain = ssh::open_chain(
        &plan.hops,
        &context.db,
        &context.ui,
        RemoteTargets::default(),
    )
    .await?;
    Ok(Checker { chain: Some(chain) })
}

impl Checker {
    pub fn here() -> Self {
        Self { chain: None }
    }

    /// Tries each port; the results come back in the order asked.
    pub async fn ports(&self, host: &str, ports: &[u16]) -> Result<Vec<PortResult>> {
        let host = check_target(host)?;
        let mut pending = JoinSet::new();
        let mut results = Vec::new();
        for (index, &port) in ports.iter().enumerate() {
            if pending.len() == AT_ONCE
                && let Some(Ok(done)) = pending.join_next().await
            {
                results.push(done);
            }
            let host = host.to_owned();
            match &self.chain {
                Some(chain) => {
                    let handle = chain.target().clone();
                    pending.spawn(async move { (index, remote_port(handle, host, port).await) })
                }
                None => pending.spawn(async move { (index, local_port(host, port).await) }),
            };
        }
        while let Some(done) = pending.join_next().await {
            if let Ok(done) = done {
                results.push(done);
            }
        }
        results.sort_by_key(|(index, _)| *index);
        Ok(results.into_iter().map(|(_, result)| result).collect())
    }

    /// Three echo requests. From a server it needs a Unix `ping`.
    pub async fn ping(&self, host: &str) -> Result<Ping> {
        let host = check_target(host)?;
        let late = || Error::Other("ping did not finish in time".into());
        match &self.chain {
            None => {
                let args: &[&str] = if cfg!(windows) {
                    &["-n", "3", "-w", "2000"]
                } else {
                    &["-c", "3", "-W", "2"]
                };
                let run = tokio::process::Command::new("ping")
                    .args(args)
                    .arg(host)
                    .kill_on_drop(true)
                    .output();
                let out = tokio::time::timeout(PING_TIMEOUT, run)
                    .await
                    .map_err(|_| late())??;
                let mut text = out.stdout;
                text.extend_from_slice(&out.stderr);
                Ok(Ping {
                    ok: out.status.success(),
                    output: printable(&text),
                })
            }
            Some(chain) => {
                let command = format!("ping -c 3 -W 2 {host} 2>&1");
                let out = exec::on_chain(chain, &command, PING_TIMEOUT).await?;
                if out.timed_out {
                    return Err(late());
                }
                Ok(Ping {
                    ok: out.status == Some(0),
                    output: out.text,
                })
            }
        }
    }

    pub async fn close(&self) {
        if let Some(chain) = &self.chain {
            chain.close().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_and_destinations_are_validated() {
        assert_eq!(
            parse_ports("22, 80;443 8000-8002 22").unwrap(),
            [22, 80, 443, 8000, 8001, 8002]
        );
        for bad in ["", "0", "65536", "90-80", "http", "1-100", "22-"] {
            assert!(parse_ports(bad).is_err(), "{bad}");
        }
        for good in [" db-01.lan ", "10.0.0.1", "fe80::1", "my_host"] {
            assert!(check_target(good).is_ok(), "{good}");
        }
        for bad in ["", "-c", "a b", "a;reboot", "$(id)", "a|b", "`x`", "%PATH%"] {
            assert!(check_target(bad).is_err(), "{bad}");
        }
    }

    #[tokio::test]
    async fn a_host_is_there_if_it_answers_or_its_port_is_open() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        assert_ne!(alive("127.0.0.1", port).await.unwrap(), Alive::No);
        // Reserved for documentation: nothing answers.
        assert_eq!(alive("192.0.2.1", 22).await.unwrap(), Alive::No);
        assert!(alive("a;b", 22).await.is_err());
        assert!(port_open("127.0.0.1", port).await.unwrap());
        drop(listener);
        // The machine answers ping, the service does not.
        assert!(!port_open("127.0.0.1", port).await.unwrap());
    }

    #[tokio::test]
    async fn from_here_open_and_closed_ports_are_told_apart() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let open = listener.local_addr().unwrap().port();
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let closed = free.local_addr().unwrap().port();
        drop(free);
        let found = Checker::here()
            .ports("127.0.0.1", &[open, closed])
            .await
            .unwrap();
        let states: Vec<_> = found.into_iter().map(|r| (r.port, r.state)).collect();
        assert_eq!(states, [(open, State::Open), (closed, State::Closed)]);
    }
}

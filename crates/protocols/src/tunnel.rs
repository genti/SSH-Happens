//! A web page seen from an SSH host: a SOCKS port on this computer that leads, through the
//! host's chain, to the server of that page and nowhere else. The port on this computer asks
//! for no password: while it is open, other programs here can use it too.

use std::sync::Arc;

use tokio::{net::TcpListener, task::JoinHandle};

use crate::{
    Plan, Result, SharedDb, Ui, forward,
    ssh::{Chain, RemoteTargets, open_chain},
    trust_name,
};

/// The ports a page on `port` may ask for: the usual web pair goes together, because a
/// server commonly sends the plain address to the encrypted one.
fn reachable(port: u16) -> Vec<u16> {
    match port {
        80 | 443 => vec![80, 443],
        other => vec![other],
    }
}

fn bare(host: &str) -> &str {
    host.trim_matches(['[', ']'])
}

pub struct Tunnel {
    host: String,
    ports: Vec<u16>,
    plan: Plan,
    chain: Chain,
    port: u16,
    listening: JoinHandle<()>,
}

impl Tunnel {
    /// `plan` comes from [`Plan::through`]; `host` is the server of the page, as its address
    /// writes it, and `port` the one of its address.
    pub async fn open(
        plan: Plan,
        host: &str,
        port: u16,
        db: &SharedDb,
        ui: &Arc<dyn Ui>,
    ) -> Result<Self> {
        let (only, ports) = (bare(host).to_owned(), reachable(port));
        let chain = open_chain(&plan.hops, db, ui, RemoteTargets::default()).await?;
        // Loopback only, on a port the system picks.
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        let listening = tokio::spawn(forward::serve(
            listener,
            chain.target().clone(),
            None,
            Some((only.clone(), ports.clone())),
        ));
        Ok(Self {
            host: only,
            ports,
            plan,
            chain,
            port,
            listening,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Name under which the certificate of `host` is remembered: the same address seen from
    /// another network is another machine.
    pub fn trust_name(&self, host: &str) -> String {
        trust_name(&self.plan.hops, host)
    }

    /// `false` once the SSH connection is gone.
    pub fn alive(&self) -> bool {
        !self.chain.target().is_closed()
    }

    /// Whether the page at this address can be loaded through this tunnel.
    pub fn leads_to(&self, host: &str, port: u16) -> bool {
        self.host.eq_ignore_ascii_case(bare(host)) && self.ports.contains(&port)
    }

    pub async fn close(self) {
        self.listening.abort();
        self.chain.close().await;
    }
}

impl Drop for Tunnel {
    /// A tunnel replaced without being closed must not leave its port open.
    fn drop(&mut self) {
        self.listening.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_reaches_its_own_port_and_the_web_pair_goes_together() {
        assert_eq!(reachable(8443), [8443]);
        assert_eq!(reachable(80), [80, 443]);
        assert_eq!(reachable(443), [80, 443]);
    }
}

//! A web page seen from an SSH host: a SOCKS port on this computer that leads, through the
//! host's chain, to the server of that page and nowhere else.

use std::sync::Arc;

use tokio::{net::TcpListener, task::JoinHandle};

use crate::{
    Plan, Result, SharedDb, Ui, forward,
    ssh::{Chain, RemoteTargets, open_chain},
    trust_name,
};

pub struct Tunnel {
    plan: Plan,
    chain: Chain,
    port: u16,
    listening: JoinHandle<()>,
}

impl Tunnel {
    /// `plan` comes from [`Plan::through`]; `host` is the server of the page, as its address
    /// writes it.
    pub async fn open(plan: Plan, host: &str, db: &SharedDb, ui: &Arc<dyn Ui>) -> Result<Self> {
        let chain = open_chain(&plan.hops, db, ui, RemoteTargets::default()).await?;
        // Loopback only, on a port the system picks.
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        let only = host.trim_matches(['[', ']']).to_owned();
        let listening = tokio::spawn(forward::serve(
            listener,
            chain.target().clone(),
            None,
            Some(only),
        ));
        Ok(Self {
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

    pub async fn close(self) {
        self.listening.abort();
        self.chain.close().await;
    }
}

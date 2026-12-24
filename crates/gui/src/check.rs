//! Port and ping tests: thin command over `sshh_protocols::check`.

use std::sync::Arc;

use serde::Serialize;
use sshh_core::Id;
use sshh_protocols::{
    Context, Plan,
    check::{self, Alive, Checker, State},
};
use tauri::{AppHandle, State as Managed};

use crate::{
    commands::{Reply, State as Shared},
    connections::opening,
    sync::Quiet,
};

#[derive(Serialize)]
pub struct Port {
    port: u16,
    /// `open`, `closed`, `silent` or `failed`.
    state: &'static str,
    message: String,
    millis: u64,
}

#[derive(Serialize)]
pub struct Ping {
    ok: bool,
    output: String,
}

#[derive(Serialize)]
pub struct Checked {
    ports: Vec<Port>,
    ping: Option<Ping>,
}

async fn run(checker: &Checker, host: &str, ports: Option<Vec<u16>>) -> Reply<Checked> {
    let Some(ports) = ports else {
        let ping = checker.ping(host).await?;
        return Ok(Checked {
            ports: Vec::new(),
            ping: Some(Ping {
                ok: ping.ok,
                output: ping.output,
            }),
        });
    };
    let ports = checker
        .ports(host, &ports)
        .await?
        .into_iter()
        .map(|r| {
            let (state, message) = match r.state {
                State::Open => ("open", String::new()),
                State::Closed => ("closed", String::new()),
                State::Silent => ("silent", String::new()),
                State::Failed(message) => ("failed", message),
            };
            Port {
                port: r.port,
                state,
                message,
                millis: r.millis,
            }
        })
        .collect();
    Ok(Checked { ports, ping: None })
}

/// Tries `ports` of `host`, or pings it when no ports are given, from this computer or from
/// the server of `session_id`.
#[tauri::command]
pub async fn check_run(
    app: AppHandle,
    state: Managed<'_, Shared>,
    session_id: Option<Id>,
    host: String,
    ports: Option<String>,
    attempt: u64,
) -> Reply<Checked> {
    state.db().touch();
    // Wrong input is reported before logging in anywhere.
    check::check_target(&host)?;
    let ports = ports.as_deref().map(check::parse_ports).transpose()?;
    let Some(session_id) = session_id else {
        return run(&Checker::here(), &host, ports).await;
    };
    let (_, checker) = opening(
        &app,
        &state,
        session_id,
        None,
        attempt,
        (80, 24),
        check::open,
    )
    .await?;
    let result = run(&checker, &host, ports).await;
    checker.close().await;
    result
}

#[derive(Serialize)]
pub struct Availability {
    up: bool,
    detail: String,
}

/// The coloured dot next to a session. From this computer, or through its jump host when it
/// has one; nothing is ever asked.
#[tauri::command]
pub async fn available(state: Managed<'_, Shared>, session_id: Id) -> Reply<Availability> {
    let mut session = state.db().session(session_id)?.data;
    (session.host, session.port) = session.endpoint();
    let (up, detail) = match session.jump_id {
        None => match check::alive(&session.host, session.port).await? {
            Alive::Ping => (true, "replies to ping".into()),
            Alive::Port => (
                true,
                format!("port {} open (no reply to ping)", session.port),
            ),
            Alive::No => (false, format!("no ping and port {} closed", session.port)),
        },
        Some(jump) => {
            let plan = {
                let keepass = state.keepass.lock().unwrap_or_else(|e| e.into_inner());
                Plan::prepare(&state.db(), jump, &keepass)?
            };
            let context = Context {
                db: state.database.clone(),
                ui: Arc::new(Quiet),
                cols: 80,
                rows: 24,
            };
            let checker = check::open(plan, context).await?;
            let found = checker.ports(&session.host, &[session.port]).await;
            checker.close().await;
            let up = found?.first().is_some_and(|r| r.state == State::Open);
            let word = if up { "open" } else { "unreachable" };
            (
                up,
                format!("port {} {word} from the jump host", session.port),
            )
        }
    };
    Ok(Availability { up, detail })
}

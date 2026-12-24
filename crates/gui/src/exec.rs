//! Saved commands: kept by `sshh_core`, run by `sshh_protocols::exec`. The web view picks a
//! command by id: it cannot send the text to run.

use sshh_core::{Id, SavedCommand};
use std::sync::Arc;

use serde::Serialize;
use sshh_protocols::{Context, Error, Plan, exec};
use tauri::{AppHandle, State as Managed};

use crate::{
    commands::{Failure, Reply, State},
    connections::opening,
    sync::Quiet,
};

#[derive(Serialize)]
pub struct Command {
    id: Id,
    name: String,
    command: String,
    confirm: bool,
}

#[tauri::command]
pub fn saved_commands(state: Managed<'_, State>) -> Reply<Vec<Command>> {
    let commands = state.db().saved_commands()?;
    Ok(commands
        .into_iter()
        .map(
            |SavedCommand {
                 id,
                 name,
                 command,
                 confirm,
             }| Command {
                id,
                name,
                command,
                confirm,
            },
        )
        .collect())
}

#[tauri::command]
pub fn save_command(
    state: Managed<'_, State>,
    id: Option<Id>,
    name: String,
    command: String,
    confirm: bool,
) -> Reply<Id> {
    Ok(state.db().save_command(id, &name, &command, confirm)?)
}

#[tauri::command]
pub fn delete_command(state: Managed<'_, State>, id: Id) -> Reply {
    Ok(state.db().delete_command(id)?)
}

#[derive(Serialize)]
pub struct Output {
    status: Option<u32>,
    text: String,
    truncated: bool,
    timed_out: bool,
}

#[tauri::command]
pub async fn run_command(
    app: AppHandle,
    state: Managed<'_, State>,
    session_id: Id,
    command_id: Id,
    attempt: u64,
    quiet: bool,
) -> Reply<Output> {
    let command = {
        let mut db = state.db();
        db.touch();
        db.saved_command(command_id)?.command
    };
    let out = if quiet {
        unattended(&state, session_id, &command).await?
    } else {
        opening(
            &app,
            &state,
            session_id,
            None,
            attempt,
            (80, 24),
            |plan, context| async move { exec::run(plan, context, &command).await },
        )
        .await?
        .1
    };
    Ok(Output {
        status: out.status,
        text: out.text,
        truncated: out.truncated,
        timed_out: out.timed_out,
    })
}

/// The fixed script of the health table: the web view chooses the host, not what runs.
#[tauri::command]
pub async fn host_health(state: Managed<'_, State>, session_id: Id) -> Reply<Output> {
    state.db().touch();
    let out = unattended(&state, session_id, sshh_protocols::health::SCRIPT).await?;
    Ok(Output {
        status: out.status,
        text: out.text,
        truncated: out.truncated,
        timed_out: out.timed_out,
    })
}

/// One host of many: nothing is asked, because questions from several hosts at once could not
/// be told apart. An unknown server identity is refused, never accepted.
async fn unattended(state: &State, session_id: Id, command: &str) -> Reply<exec::Output> {
    let plan = {
        let keepass = state.keepass.lock().unwrap_or_else(|e| e.into_inner());
        Plan::prepare(&state.db(), session_id, &keepass)?
    };
    let context = Context {
        db: state.database.clone(),
        ui: Arc::new(Quiet),
        cols: 80,
        rows: 24,
    };
    exec::run(plan, context, command).await.map_err(|e| {
        let advice = match e {
            Error::HostRejected(_) => "server identity never confirmed: connect once by hand",
            Error::Cancelled => "a password or passphrase that is not saved is needed",
            _ => return Failure::from(e),
        };
        Failure {
            kind: "error",
            message: advice.into(),
            ..Default::default()
        }
    })
}

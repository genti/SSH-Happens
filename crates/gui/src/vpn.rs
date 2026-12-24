//! VPN profiles and the clients they run, each in a terminal of the window.

use std::collections::HashMap;

use serde::Serialize;
use sshh_core::{Approvals, Database, Id, Owner, SecretKind, Vpn, split_command};
use sshh_protocols::{Command, check, local};
use tauri::{
    State as Managed,
    ipc::{Channel, InvokeResponseBody},
};

use crate::{
    commands::{Failure, Reply, State},
    connections::adopt,
};

fn refused(message: &str) -> Failure {
    Failure {
        kind: "error",
        message: message.into(),
        ..Default::default()
    }
}

#[derive(Serialize)]
pub struct Commands {
    up: String,
    down: String,
}

fn commands_of(db: &Database, vpn: &Vpn) -> Reply<Commands> {
    Ok(Commands {
        up: vpn.up_command(&db.vpn_username(vpn)?),
        down: vpn.down_command(),
    })
}

/// The command about to run here, once this computer has agreed to it.
fn line_to_run(db: &Database, vpn_id: Id, down: bool, approvals: &Approvals) -> Reply<String> {
    let commands = commands_of(db, &db.vpn(vpn_id)?)?;
    let line = if down { commands.down } else { commands.up };
    if !approvals.contains(&line)? {
        return Err(Failure {
            kind: "approve",
            message: line,
            ..Default::default()
        });
    }
    Ok(line)
}

#[derive(Serialize)]
pub struct Entry {
    #[serde(flatten)]
    vpn: Vpn,
    commands: Commands,
}

#[derive(Serialize)]
pub struct Vpns {
    list: Vec<Entry>,
    folders: HashMap<Id, Id>,
    sessions: HashMap<Id, Id>,
}

#[tauri::command]
pub fn vpns(state: Managed<'_, State>) -> Reply<Vpns> {
    let db = state.db();
    let list = db
        .vpns()?
        .into_iter()
        .map(|vpn| {
            let commands = commands_of(&db, &vpn)?;
            Ok(Entry { vpn, commands })
        })
        .collect::<Reply<_>>()?;
    Ok(Vpns {
        list,
        folders: db.folder_vpns()?,
        sessions: db.session_vpns()?,
    })
}

/// The commands a profile would run, to show them while it is being written.
#[tauri::command]
pub fn vpn_preview(state: Managed<'_, State>, vpn: Vpn) -> Reply<Commands> {
    commands_of(&state.db(), &vpn)
}

#[tauri::command]
pub fn save_vpn(state: Managed<'_, State>, vpn: Vpn) -> Reply<Id> {
    let mut db = state.db();
    db.touch();
    let id = db.save_vpn(&vpn)?;
    // Written on this computer by its user: no need to ask again.
    let commands = commands_of(&db, &db.vpn(id)?)?;
    let approvals = Approvals::of_user()?;
    for line in [commands.up, commands.down] {
        approvals.add(&line)?;
    }
    Ok(id)
}

/// The user has read `line` and wants it to run here.
#[tauri::command]
pub fn vpn_approve(state: Managed<'_, State>, vpn_id: Id, down: bool, line: String) -> Reply {
    let db = state.db();
    let commands = commands_of(&db, &db.vpn(vpn_id)?)?;
    // What was read must still be what is saved.
    if line != if down { commands.down } else { commands.up } {
        return Err(refused("the command has changed: start again"));
    }
    Ok(Approvals::of_user()?.add(&line)?)
}

#[tauri::command]
pub fn delete_vpn(state: Managed<'_, State>, id: Id) -> Reply {
    let mut db = state.db();
    db.touch();
    Ok(db.delete_vpn(id)?)
}

#[tauri::command]
pub fn assign_vpn(
    state: Managed<'_, State>,
    folder_id: Option<Id>,
    session_id: Option<Id>,
    vpn_id: Option<Id>,
) -> Reply {
    let mut db = state.db();
    db.touch();
    if let Some(folder) = folder_id {
        db.set_folder_vpn(folder, vpn_id)?;
    }
    if let Some(session) = session_id {
        db.set_session_vpn(session, vpn_id)?;
    }
    Ok(())
}

/// Whether the session can be reached as things are: then no VPN is needed, or it is up.
#[tauri::command]
pub async fn vpn_reachable(state: Managed<'_, State>, session_id: Id) -> Reply<bool> {
    let (host, port) = {
        let db = state.db();
        match db
            .vpn_for_session(session_id)?
            .and_then(|v| v.probe_address())
        {
            Some(address) => address,
            None => {
                // With jump hosts, the first one is what must be reached from here.
                let mut session = db.session(session_id)?.data;
                for _ in 0..16 {
                    let Some(jump) = session.jump_id else { break };
                    session = db.session(jump)?.data;
                }
                session.endpoint()
            }
        }
    };
    Ok(check::port_open(&host, port).await?)
}

/// Runs the client of a profile (or its disconnect command) in a new terminal.
#[tauri::command]
pub fn vpn_start(
    state: Managed<'_, State>,
    vpn_id: Id,
    down: bool,
    cols: u16,
    rows: u16,
    output: Channel<InvokeResponseBody>,
) -> Reply<u64> {
    let line = line_to_run(&state.db(), vpn_id, down, &Approvals::of_user()?)?;
    let connection = local::spawn(&split_command(&line)?, cols, rows)?;
    let id = adopt(&state, connection, output);
    state.connections.vpn_of(id, vpn_id);
    Ok(id)
}

/// Types the saved password into a VPN client, when the user says it is asking for it. The
/// web view never sees it, and it can only go to a terminal started for that profile.
#[tauri::command]
pub async fn vpn_password(state: Managed<'_, State>, id: u64) -> Reply {
    let vpn_id = state
        .connections
        .vpn_running(id)
        .ok_or_else(|| refused("the VPN client is no longer running"))?;
    let password = {
        let db = state.db();
        let profile = db
            .vpn(vpn_id)?
            .profile_id
            .ok_or_else(|| refused("the VPN has no login profile"))?;
        db.secret(Owner::Profile(profile), SecretKind::Password)?
            .ok_or_else(|| refused("the login profile has no saved password"))?
    };
    let mut typed = password.expose().as_bytes().to_vec();
    typed.push(b'\r');
    if let Some(commands) = state.connections.input(id) {
        let _ = commands.send(Command::Data(typed)).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_from_the_database_waits_for_this_computer_to_agree() {
        let dir = std::env::temp_dir().join(format!("sshh-vpn-test-{}", std::process::id()));
        let approvals = Approvals::new(dir.join("approved.json"));
        let mut db = Database::open_in_memory().unwrap();
        let vpn: Vpn = serde_json::from_value(serde_json::json!({
            "id": 0, "name": "planted", "kind": "custom", "target": "", "options": "",
            "command": "touch /tmp/planted", "down": "", "probe": "", "profile_id": null
        }))
        .unwrap();
        let id = db.save_vpn(&vpn).unwrap();
        let asked = line_to_run(&db, id, false, &approvals).unwrap_err();
        assert_eq!(
            (asked.kind, asked.message.as_str()),
            ("approve", "touch /tmp/planted")
        );
        approvals.add("touch /tmp/planted").unwrap();
        let run = line_to_run(&db, id, false, &approvals);
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(run.ok().unwrap(), "touch /tmp/planted");
    }
}

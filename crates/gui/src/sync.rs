//! Shared folders: configuration and synchronisation.

use std::{sync::Arc, time::Duration};

use serde::Serialize;
use sshh_core::{
    Id, Secret,
    sync::{Report, SyncRoot},
};
use sshh_protocols::{BoxFuture, Context, HostQuestion, Prompt, Ui, sync::synchronise};
use tauri::{AppHandle, State as Managed};

use crate::{
    commands::{Reply, State},
    connections::web_ui,
};

/// At start-up the application does not wait longer than this for a server.
const STARTUP_LIMIT: Duration = Duration::from_secs(5);

/// Answers no to everything: nothing pops up while the application is starting.
pub(crate) struct Quiet;

impl Ui for Quiet {
    fn confirm_host(&self, _: HostQuestion) -> BoxFuture<'_, bool> {
        Box::pin(async { false })
    }
    fn ask(&self, _: Prompt) -> BoxFuture<'_, Option<Secret>> {
        Box::pin(async { None })
    }
}

#[derive(Serialize)]
pub struct SharedFolder {
    #[serde(flatten)]
    root: SyncRoot,
    profiles: Vec<Id>,
    has_passphrase: bool,
}

#[tauri::command]
pub fn sync_roots(state: Managed<'_, State>) -> Reply<Vec<SharedFolder>> {
    let db = state.db();
    db.sync_roots()?
        .into_iter()
        .map(|root| {
            Ok(SharedFolder {
                profiles: db.sync_shared_profiles(root.folder_id)?,
                has_passphrase: db.has_group_passphrase(root.folder_id)?,
                root,
            })
        })
        .collect()
}

/// With `keep_mine_private` what the folder holds now is moved aside and never sent.
#[tauri::command]
pub fn sync_save(
    state: Managed<'_, State>,
    root: SyncRoot,
    keep_mine_private: bool,
    shared: Vec<Id>,
    passphrase: Option<String>,
) -> Reply {
    let passphrase = passphrase.map(Secret::new).filter(|p| !p.is_empty());
    let mut db = state.db();
    db.set_sync_root(&root)?;
    if let Some(passphrase) = passphrase {
        db.set_group_passphrase(root.folder_id, &passphrase)?;
    }
    db.share_profiles(root.folder_id, &shared)?;
    if keep_mine_private {
        db.set_aside(root.folder_id)?;
    }
    Ok(())
}

#[tauri::command]
pub fn sync_stop(state: Managed<'_, State>, folder: Id) -> Reply {
    Ok(state.db().remove_sync_root(folder)?)
}

#[tauri::command]
pub async fn sync_now(
    app: AppHandle,
    state: Managed<'_, State>,
    folder: Id,
    startup: bool,
) -> Reply<Report> {
    let context = Context {
        db: state.database.clone(),
        ui: if startup {
            Arc::new(Quiet)
        } else {
            web_ui(&app, &state)
        },
        cols: 80,
        rows: 24,
    };
    Ok(synchronise(folder, context, startup.then_some(STARTUP_LIMIT)).await?)
}

/// The user has seen where a session changed by a synchronisation now leads.
#[tauri::command]
pub fn mark_reviewed(state: Managed<'_, State>, session_id: Id) -> Reply {
    Ok(state.db().reviewed(session_id)?)
}

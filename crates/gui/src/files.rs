//! File transfer panel: thin commands over `sshh_protocols::files`.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use serde::Serialize;
use sshh_core::Id;
use sshh_protocols::files::{self, Entry, Files, Progress, Transfer};
use tauri::{AppHandle, State as Managed, ipc::Channel};

use crate::{
    commands::{Failure, Reply, State},
    connections::opening,
};

#[derive(Clone)]
struct Open {
    files: Arc<Files>,
    /// Set to stop the running transfers.
    stop: Arc<AtomicBool>,
}

/// Open file sessions, by id.
#[derive(Default)]
pub struct FileSessions(Mutex<HashMap<u64, Open>>);

impl FileSessions {
    fn lock(&self) -> MutexGuard<'_, HashMap<u64, Open>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn get(&self, id: u64) -> Reply<Open> {
        self.lock().get(&id).cloned().ok_or_else(|| Failure {
            kind: "error",
            message: "the connection is closed".into(),
            ..Default::default()
        })
    }

    pub fn any_open(&self) -> bool {
        !self.lock().is_empty()
    }
}

#[derive(Serialize)]
pub struct Row {
    name: String,
    dir: bool,
    size: u64,
}

#[derive(Serialize)]
pub struct Listing {
    path: String,
    entries: Vec<Row>,
}

#[derive(Serialize)]
pub struct Opened {
    id: u64,
    listing: Listing,
}

async fn listing(files: &Files, path: &str) -> Reply<Listing> {
    let path = files.resolve(path).await?;
    let entries = files
        .list(&path)
        .await?
        .into_iter()
        .map(|Entry { name, dir, size }| Row { name, dir, size })
        .collect();
    Ok(Listing { path, entries })
}

#[tauri::command]
pub async fn files_open(
    app: AppHandle,
    state: Managed<'_, State>,
    session_id: Id,
    attempt: u64,
) -> Reply<Opened> {
    let (id, files) = opening(
        &app,
        &state,
        session_id,
        None,
        attempt,
        (80, 24),
        files::open,
    )
    .await?;
    let listing = listing(&files, ".").await?;
    let open = Open {
        files: Arc::new(files),
        stop: Arc::default(),
    };
    state.files.lock().insert(id, open);
    Ok(Opened { id, listing })
}

#[tauri::command]
pub async fn files_list(state: Managed<'_, State>, id: u64, path: String) -> Reply<Listing> {
    state.db().touch();
    listing(&state.files.get(id)?.files, &path).await
}

#[tauri::command]
pub async fn files_mkdir(state: Managed<'_, State>, id: u64, path: String) -> Reply {
    state.db().touch();
    Ok(state.files.get(id)?.files.mkdir(&path).await?)
}

#[derive(Clone, Serialize)]
pub struct Step {
    name: String,
    done: u64,
    size: u64,
}

/// Reports a few times a second and stops when asked.
fn progress(channel: Channel<Step>, stop: Arc<AtomicBool>) -> Progress {
    stop.store(false, Ordering::SeqCst);
    let last = Mutex::new(Instant::now());
    Arc::new(move |name, done, size| {
        let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
        if done >= size || last.elapsed() > Duration::from_millis(150) {
            *last = Instant::now();
            let name = name.to_owned();
            let _ = channel.send(Step { name, done, size });
        }
        !stop.load(Ordering::SeqCst)
    })
}

fn summary(done: &Transfer) -> String {
    let mut text = format!("{} file, {} byte", done.files, done.bytes);
    if !done.skipped.is_empty() {
        text.push_str(&format!(
            "; {} items skipped (links or unusable names)",
            done.skipped.len()
        ));
    }
    text
}

#[tauri::command]
pub async fn files_download(
    state: Managed<'_, State>,
    id: u64,
    remote: String,
    into: PathBuf,
    overwrite: bool,
    steps: Channel<Step>,
) -> Reply<String> {
    state.db().touch();
    let open = state.files.get(id)?;
    let progress = progress(steps, open.stop);
    let done = open
        .files
        .download(&remote, &into, overwrite, &progress)
        .await?;
    Ok(summary(&done))
}

#[tauri::command]
pub async fn files_upload(
    state: Managed<'_, State>,
    id: u64,
    local: PathBuf,
    into: String,
    overwrite: bool,
    steps: Channel<Step>,
) -> Reply<String> {
    state.db().touch();
    let open = state.files.get(id)?;
    let progress = progress(steps, open.stop);
    let done = open
        .files
        .upload(&local, &into, overwrite, &progress)
        .await?;
    Ok(summary(&done))
}

#[tauri::command]
pub fn files_cancel(state: Managed<'_, State>, id: u64) {
    if let Ok(open) = state.files.get(id) {
        open.stop.store(true, Ordering::SeqCst);
    }
}

#[tauri::command]
pub async fn files_close(state: Managed<'_, State>, id: u64) -> Reply {
    let open = state.files.lock().remove(&id);
    if let Some(open) = open {
        open.stop.store(true, Ordering::SeqCst);
        // A transfer still running closes the connection when it drops it.
        if let Some(files) = Arc::into_inner(open.files) {
            files.close().await;
        }
    }
    Ok(())
}

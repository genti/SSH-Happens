//! Remote desktops drawn inside the window.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
};

use serde::{Deserialize, Serialize};
use sshh_core::Id;
use sshh_protocols::desktop::{self, Input, Update};
use tauri::{
    AppHandle, Manager as _, State as Managed,
    ipc::{Channel, InvokeResponseBody},
};
use tokio::sync::{Semaphore, mpsc};

use crate::{
    commands::{Reply, State},
    connections::{Quick, opening},
};

#[derive(Clone)]
struct Live {
    input: mpsc::Sender<Input>,
    /// One change at a time: the next is sent when this one has been drawn.
    drawn: Arc<Semaphore>,
}

#[derive(Default)]
pub struct Desktops(Arc<Mutex<HashMap<u64, Live>>>);

impl Desktops {
    fn guard(&self) -> MutexGuard<'_, HashMap<u64, Live>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn any_open(&self) -> bool {
        !self.guard().is_empty()
    }
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Message {
    Size { width: u16, height: u16 },
    Closed { reason: Option<String> },
}

/// What the web view reports.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Event {
    Move {
        x: u16,
        y: u16,
    },
    Button {
        button: u8,
        down: bool,
    },
    Wheel {
        vertical: bool,
        units: i16,
    },
    Key {
        code: u8,
        extended: bool,
        down: bool,
    },
    Release,
}

impl From<Event> for Input {
    fn from(event: Event) -> Self {
        match event {
            Event::Move { x, y } => Input::Move { x, y },
            Event::Button { button, down } => Input::Button { button, down },
            Event::Wheel { vertical, units } => Input::Wheel { vertical, units },
            Event::Key {
                code,
                extended,
                down,
            } => Input::Key {
                code,
                extended,
                down,
            },
            Event::Release => Input::ReleaseAll,
        }
    }
}

/// Pixels travel as bytes: x, y, width and height (little endian), then RGBA.
async fn pump(
    app: AppHandle,
    mut updates: mpsc::Receiver<Update>,
    output: Channel<InvokeResponseBody>,
    drawn: Arc<Semaphore>,
) {
    let json = |message: &Message| {
        serde_json::to_string(message)
            .is_ok_and(|json| output.send(InvokeResponseBody::Json(json)).is_ok())
    };
    while let Some(update) = updates.recv().await {
        let delivered = match update {
            // It goes to the system clipboard, never to the web view.
            Update::Clipboard(content) => {
                app.state::<State>().set_clipboard_content(content);
                true
            }
            Update::Size { width, height } => json(&Message::Size { width, height }),
            Update::Closed(reason) => json(&Message::Closed { reason }),
            Update::Pixels {
                x,
                y,
                width,
                height,
                rgba,
            } => {
                match drawn.acquire().await {
                    Ok(permit) => permit.forget(),
                    Err(_) => return,
                }
                let mut bytes = Vec::with_capacity(8 + rgba.len());
                for value in [x, y, width, height] {
                    bytes.extend_from_slice(&value.to_le_bytes());
                }
                bytes.extend_from_slice(&rgba);
                output.send(InvokeResponseBody::Raw(bytes)).is_ok()
            }
        };
        if !delivered {
            return;
        }
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn desktop_open(
    app: AppHandle,
    state: Managed<'_, State>,
    session_id: Id,
    quick: Option<Quick>,
    attempt: u64,
    width: u16,
    height: u16,
    output: Channel<InvokeResponseBody>,
) -> Reply<u64> {
    let (id, opened) = opening(
        &app,
        &state,
        session_id,
        quick,
        attempt,
        (0, 0),
        |plan, context| desktop::open(plan, context, width, height),
    )
    .await?;
    let drawn = Arc::new(Semaphore::new(1));
    let live = state.desktops.0.clone();
    state.desktops.guard().insert(
        id,
        Live {
            input: opened.input,
            drawn: drawn.clone(),
        },
    );
    tauri::async_runtime::spawn(async move {
        pump(app, opened.updates, output, drawn).await;
        live.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    });
    Ok(id)
}

#[tauri::command]
pub async fn desktop_input(state: Managed<'_, State>, id: u64, event: Event) -> Reply {
    state.db().touch();
    let live = state.desktops.guard().get(&id).cloned();
    if let Some(live) = live {
        let _ = live.input.send(event.into()).await;
    }
    Ok(())
}

/// The desktop has the attention: offer it what the local clipboard holds. Nothing leaves
/// until the remote computer pastes.
#[tauri::command]
pub async fn desktop_clipboard(state: Managed<'_, State>, id: u64) -> Reply {
    let live = state.desktops.guard().get(&id).cloned();
    if let Some(live) = live
        && let Some(content) = state.clipboard_content()
    {
        let _ = live.input.send(Input::Clipboard(content)).await;
    }
    Ok(())
}

#[tauri::command]
pub fn desktop_drawn(state: Managed<'_, State>, id: u64) {
    if let Some(live) = state.desktops.guard().get(&id) {
        live.drawn.add_permits(1);
    }
}

#[tauri::command]
pub fn desktop_close(state: Managed<'_, State>, id: u64) {
    if let Some(live) = state.desktops.guard().remove(&id) {
        live.drawn.close();
    }
}

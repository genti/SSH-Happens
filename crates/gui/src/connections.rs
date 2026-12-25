//! Live sessions and the questions they ask to the user.

use std::{
    collections::HashMap,
    future::Future,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
};

use serde::{Deserialize, Serialize};
use sshh_core::{Id, Protocol, Secret};
use sshh_protocols::{
    BoxFuture, Command, Connection, Context, Event, HostQuestion, Plan, Prompt, Ui, connector,
};
use tauri::{
    AppHandle, Emitter, State as Managed,
    ipc::{Channel, InvokeResponseBody},
};
use tokio::sync::{Semaphore, mpsc, oneshot};

use crate::commands::{Failure, Reply, State};

type Answers = Arc<Mutex<HashMap<u64, oneshot::Sender<Option<Secret>>>>>;

#[derive(Default)]
pub struct Connections {
    next: AtomicU64,
    live: Arc<Mutex<HashMap<u64, Live>>>,
    pending: Answers,
    /// Terminals running a VPN client, with the profile they run.
    vpns: Mutex<HashMap<u64, Id>>,
    /// Connections still being opened, by the id chosen by the web view.
    opening: Mutex<HashMap<u64, oneshot::Sender<()>>>,
}

#[derive(Clone)]
struct Live {
    commands: mpsc::Sender<Command>,
    /// Bytes the web view can still receive before it confirms what it has drawn.
    window: Arc<Semaphore>,
}

/// Output in flight towards the web view: beyond this the server is made to wait.
const WINDOW: usize = 512 * 1024;
/// Largest block sent at once.
const BLOCK: usize = 64 * 1024;

fn guard<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Serialize)]
struct Question {
    id: u64,
    /// `confirm`, `secret` or `text`.
    kind: &'static str,
    message: String,
}

struct WebUi {
    app: AppHandle,
    pending: Answers,
    next: AtomicU64,
    base: u64,
}

impl WebUi {
    async fn question(&self, kind: &'static str, message: String) -> Option<Secret> {
        // Unique across connections: each gets its own range.
        let id = (self.base << 16) | self.next.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = oneshot::channel();
        guard(&self.pending).insert(id, sender);
        self.app
            .emit("question", Question { id, kind, message })
            .ok()?;
        receiver.await.ok().flatten()
    }
}

impl Ui for WebUi {
    fn confirm_host(&self, q: HostQuestion) -> BoxFuture<'_, bool> {
        Box::pin(async move {
            let message = format!(
                "First connection to {}:{}\n\n{}\n{}\n\nCompare the fingerprint before accepting.",
                q.host, q.port, q.kind, q.fingerprint
            );
            self.question("confirm", message).await.is_some()
        })
    }

    fn ask(&self, prompt: Prompt) -> BoxFuture<'_, Option<Secret>> {
        let kind = if prompt.secret { "secret" } else { "text" };
        Box::pin(self.question(kind, prompt.message))
    }
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Message {
    Notice { text: String },
    Lost,
    Closed { code: Option<u32> },
}

/// Terminal output travels as raw bytes, everything else as JSON.
fn send(output: &Channel<InvokeResponseBody>, message: &Message) -> bool {
    serde_json::to_string(message)
        .is_ok_and(|json| output.send(InvokeResponseBody::Json(json)).is_ok())
}

/// Sends output no faster than the web view draws it, then the final message.
async fn pump(
    mut events: mpsc::Receiver<Event>,
    output: Channel<InvokeResponseBody>,
    window: Arc<Semaphore>,
) {
    let mut next = None;
    loop {
        let event = match next.take() {
            Some(event) => event,
            None => match events.recv().await {
                Some(event) => event,
                None => return,
            },
        };
        let delivered = match event {
            Event::Output(mut bytes) => {
                // Join what is already waiting: fewer, larger messages.
                while bytes.len() < BLOCK {
                    match events.try_recv() {
                        Ok(Event::Output(more)) => bytes.extend_from_slice(&more),
                        Ok(other) => {
                            next = Some(other);
                            break;
                        }
                        Err(_) => break,
                    }
                }
                let cost = u32::try_from(bytes.len().min(WINDOW)).unwrap_or(u32::MAX);
                match window.acquire_many(cost).await {
                    Ok(permit) => permit.forget(),
                    // Closed by `disconnect`.
                    Err(_) => return,
                }
                output.send(InvokeResponseBody::Raw(bytes)).is_ok()
            }
            Event::Notice(text) => send(&output, &Message::Notice { text }),
            Event::Lost => send(&output, &Message::Lost),
            Event::Closed(code) => send(&output, &Message::Closed { code }),
        };
        if !delivered {
            return;
        }
    }
}

/// A connection typed on the spot, not stored.
#[derive(Deserialize)]
pub struct Quick {
    protocol: Protocol,
    host: String,
    /// Zero means the default port.
    port: u16,
    username: String,
}

/// Questions of one operation, shown in the window.
pub(crate) fn web_ui(app: &AppHandle, state: &State) -> Arc<dyn Ui> {
    let id = state.connections.next.fetch_add(1, Ordering::Relaxed) + 1;
    Arc::new(WebUi {
        app: app.clone(),
        pending: state.connections.pending.clone(),
        next: AtomicU64::new(0),
        base: id,
    })
}

/// Runs `open` for a session, asking its questions in the window, until it succeeds or the
/// web view gives up on `attempt`.
pub(crate) async fn opening<T, F: Future<Output = sshh_protocols::Result<T>>>(
    app: &AppHandle,
    state: &State,
    session_id: Id,
    quick: Option<Quick>,
    attempt: u64,
    (cols, rows): (u16, u16),
    open: impl FnOnce(Plan, Context) -> F,
) -> Reply<(u64, T)> {
    // Read everything first: no lock is held while talking to the network.
    let plan = match quick {
        Some(q) => Plan::quick(q.protocol, &q.host, q.port, &q.username)?,
        None => {
            let keepass = guard(&state.keepass);
            Plan::prepare(&state.db(), session_id, &keepass)?
        }
    };
    asking(app, state, plan, attempt, (cols, rows), open).await
}

/// [`opening`] with the plan already made.
pub(crate) async fn asking<T, F: Future<Output = sshh_protocols::Result<T>>>(
    app: &AppHandle,
    state: &State,
    plan: Plan,
    attempt: u64,
    (cols, rows): (u16, u16),
    open: impl FnOnce(Plan, Context) -> F,
) -> Reply<(u64, T)> {
    let id = state.connections.next.fetch_add(1, Ordering::Relaxed) + 1;
    let ui = Arc::new(WebUi {
        app: app.clone(),
        pending: state.connections.pending.clone(),
        next: AtomicU64::new(0),
        base: id,
    });
    let context = Context {
        db: state.database.clone(),
        ui,
        cols,
        rows,
    };
    let (cancel, cancelled) = oneshot::channel();
    guard(&state.connections.opening).insert(attempt, cancel);
    let connected = tokio::select! {
        connected = open(plan, context) => connected,
        _ = cancelled => Err(sshh_protocols::Error::Cancelled),
    };
    guard(&state.connections.opening).remove(&attempt);
    // Questions of an abandoned connection must not stay on screen.
    let abandoned: Vec<u64> = guard(&state.connections.pending)
        .keys()
        .copied()
        .filter(|question| question >> 16 == id)
        .collect();
    for question in abandoned {
        guard(&state.connections.pending).remove(&question);
        let _ = app.emit("question-gone", question);
    }
    Ok((id, connected.map_err(Failure::from)?))
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn connect(
    app: AppHandle,
    state: Managed<'_, State>,
    session_id: Id,
    quick: Option<Quick>,
    attempt: u64,
    cols: u16,
    rows: u16,
    output: Channel<InvokeResponseBody>,
    // A retry nobody is watching: what would be asked is refused instead.
    unattended: bool,
) -> Reply<u64> {
    let (id, connection) = opening(
        &app,
        &state,
        session_id,
        quick,
        attempt,
        (cols, rows),
        |plan, mut context| {
            if unattended {
                context.ui = Arc::new(crate::sync::Quiet);
            }
            connector(plan.protocol).connect(plan, context)
        },
    )
    .await?;
    keep(&state, id, connection, output);
    Ok(id)
}

fn keep(state: &State, id: u64, connection: Connection, output: Channel<InvokeResponseBody>) {
    let window = Arc::new(Semaphore::new(WINDOW));
    let live = state.connections.live.clone();
    guard(&live).insert(
        id,
        Live {
            commands: connection.commands,
            window: window.clone(),
        },
    );
    tauri::async_runtime::spawn(async move {
        pump(connection.events, output, window).await;
        guard(&live).remove(&id);
    });
}

/// Takes in a connection that was not opened through [`connect`].
pub(crate) fn adopt(
    state: &State,
    connection: Connection,
    output: Channel<InvokeResponseBody>,
) -> u64 {
    let id = state.connections.next.fetch_add(1, Ordering::Relaxed) + 1;
    keep(state, id, connection, output);
    id
}

/// The unlocked KeePass files, for a plan.
pub(crate) fn keepass_plan<T>(
    state: &State,
    plan: impl FnOnce(&[sshh_core::KeePassFile]) -> T,
) -> T {
    plan(&guard(&state.keepass))
}

/// Gives up a connection that is still being opened.
#[tauri::command]
pub fn cancel_connect(state: Managed<'_, State>, attempt: u64) {
    if let Some(cancel) = guard(&state.connections.opening).remove(&attempt) {
        let _ = cancel.send(());
    }
}

fn live(state: &State, id: u64) -> Option<Live> {
    guard(&state.connections.live).get(&id).cloned()
}

#[tauri::command]
pub async fn send_input(state: Managed<'_, State>, id: u64, data: String) -> Reply {
    state.db().touch();
    if let Some(live) = live(&state, id) {
        // A closed session ignores input.
        let _ = live.commands.send(Command::Data(data.into_bytes())).await;
    }
    Ok(())
}

/// The web view has drawn `bytes` of output: more can be sent.
#[tauri::command]
pub fn acknowledge(state: Managed<'_, State>, id: u64, bytes: usize) {
    if let Some(live) = live(&state, id) {
        live.window.add_permits(bytes.min(WINDOW));
    }
}

#[tauri::command]
pub async fn resize(state: Managed<'_, State>, id: u64, cols: u16, rows: u16) -> Reply {
    if let Some(live) = live(&state, id) {
        let _ = live.commands.send(Command::Resize { cols, rows }).await;
    }
    Ok(())
}

#[tauri::command]
pub async fn disconnect(state: Managed<'_, State>, id: u64) -> Reply {
    let live = guard(&state.connections.live).remove(&id);
    if let Some(live) = live {
        live.window.close();
        let _ = live.commands.send(Command::Close).await;
    }
    Ok(())
}

impl Connections {
    pub(crate) fn vpn_of(&self, id: u64, vpn: Id) {
        guard(&self.vpns).insert(id, vpn);
    }

    /// The profile of a terminal whose VPN client is still running.
    pub(crate) fn vpn_running(&self, id: u64) -> Option<Id> {
        guard(&self.live).contains_key(&id).then_some(())?;
        guard(&self.vpns).get(&id).copied()
    }

    pub(crate) fn input(&self, id: u64) -> Option<mpsc::Sender<Command>> {
        guard(&self.live).get(&id).map(|l| l.commands.clone())
    }

    /// Whether closing the window would end open sessions.
    pub fn any_open(&self) -> bool {
        !guard(&self.live).is_empty()
    }
}

/// `None` cancels. For a confirmation any value means yes.
#[tauri::command]
pub fn answer(state: Managed<'_, State>, id: u64, value: Option<String>) {
    if let Some(sender) = guard(&state.connections.pending).remove(&id) {
        let _ = sender.send(value.map(Secret::new));
    }
}

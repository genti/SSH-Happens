//! State of the application and key handling. No terminal access here, so it can be tested.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::Result;
use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use sshh_core::{
    Database, HostKind, Id, KeePassFile, Owner, Protocol,
    clipboard::{ClipboardCleaner, SystemClipboard},
    generator::Generated,
};
use sshh_protocols::{Connection, Event, SharedDb, lock};
use tokio::sync::mpsc::error::TryRecvError;

use crate::{
    dialogs::{Choices, Purpose},
    form::{Form, FormResult},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Sessions,
    Profiles,
}

pub enum Row {
    Folder {
        id: Id,
        name: String,
        depth: usize,
        open: bool,
    },
    Session {
        id: Id,
        name: String,
        detail: String,
        depth: usize,
        favorite: bool,
    },
    Profile {
        id: Id,
        name: String,
        detail: String,
    },
}

pub enum Deletion {
    Folder(Id),
    Session(Id),
    Profile(Id),
    ForgetHost(HostKind, String, u16),
    Quit,
}

pub enum Modal {
    Form {
        form: Form,
        purpose: Purpose,
        choices: Choices,
    },
    Confirm {
        text: String,
        what: Deletion,
    },
    Message(String),
    Generated(Generated),
}

/// What must be wiped on time even while a session owns the terminal.
pub struct Secrets {
    database: SharedDb,
    keepass: Mutex<Vec<KeePassFile>>,
    clipboard: Mutex<(SystemClipboard, ClipboardCleaner)>,
    auto_locked: AtomicBool,
}

fn guard<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Secrets {
    /// Auto-lock and clipboard cleaning. Safe to call from any thread, at any time.
    pub fn housekeep(&self) {
        let now = Instant::now();
        {
            let (board, cleaner) = &mut *guard(&self.clipboard);
            let _ = cleaner.tick(board, now);
        }
        if lock(&self.database).lock_if_idle(now).unwrap_or(false) {
            self.forget();
            self.auto_locked.store(true, Ordering::SeqCst);
        }
    }

    pub fn forget(&self) {
        guard(&self.keepass).clear();
        self.flush_clipboard();
    }

    pub fn flush_clipboard(&self) {
        let (board, cleaner) = &mut *guard(&self.clipboard);
        let _ = cleaner.flush(board);
    }

    pub fn keepass(&self) -> MutexGuard<'_, Vec<KeePassFile>> {
        guard(&self.keepass)
    }
}

pub struct App {
    pub database: SharedDb,
    pub view: View,
    pub rows: Vec<Row>,
    pub selected: usize,
    /// First visible row, set while drawing; used by the mouse.
    pub offset: usize,
    pub list_area: ratatui::layout::Rect,
    pub expanded: HashSet<Id>,
    pub search: String,
    pub searching: bool,
    pub modal: Option<Modal>,
    pub status: String,
    pub secrets: Arc<Secrets>,
    /// Session to open; the main loop owns the terminal.
    pub connect: Option<Id>,
    /// Session whose files are to be transferred.
    pub transfer: Option<Id>,
    /// External clients still running.
    pub running: Vec<(String, Connection)>,
    pub quit: bool,
    pending_g: bool,
}

impl App {
    pub fn new(database: SharedDb) -> Result<Self> {
        let secrets = Arc::new(Secrets {
            database: database.clone(),
            keepass: Mutex::default(),
            clipboard: Mutex::default(),
            auto_locked: AtomicBool::new(false),
        });
        let mut app = Self {
            database,
            view: View::Sessions,
            rows: Vec::new(),
            selected: 0,
            offset: 0,
            list_area: Default::default(),
            expanded: HashSet::new(),
            search: String::new(),
            searching: false,
            modal: None,
            status: "? lists the keys".into(),
            secrets,
            connect: None,
            transfer: None,
            running: Vec::new(),
            quit: false,
            pending_g: false,
        };
        app.refresh()?;
        Ok(app)
    }

    pub fn db(&self) -> MutexGuard<'_, Database> {
        lock(&self.database)
    }

    pub fn info(&mut self, message: impl Into<String>) {
        self.status = message.into();
    }

    pub fn remember_keepass(&mut self, file: KeePassFile) {
        let mut open = self.secrets.keepass();
        open.retain(|f| f.path != file.path);
        open.push(file);
    }

    pub fn refresh(&mut self) -> Result<()> {
        let rows = match self.view {
            View::Profiles => {
                let profiles = self.db().profiles()?;
                profiles
                    .into_iter()
                    .map(|p| Row::Profile {
                        id: p.id,
                        detail: if p.identity.domain.is_empty() {
                            p.identity.username
                        } else {
                            format!("{}\\{}", p.identity.domain, p.identity.username)
                        },
                        name: p.name,
                    })
                    .collect()
            }
            View::Sessions => self.session_rows()?,
        };
        self.rows = rows;
        self.selected = self.selected.min(self.rows.len().saturating_sub(1));
        Ok(())
    }

    fn session_rows(&self) -> Result<Vec<Row>> {
        let db = self.db();
        let row = |s: &sshh_core::Session, depth| Row::Session {
            id: s.id,
            name: s.data.name.clone(),
            detail: format!(
                "{} {}:{}",
                s.data.protocol.as_str(),
                s.data.host,
                s.data.port
            ),
            depth,
            favorite: s.data.favorite,
        };
        if !self.search.is_empty() {
            return Ok(db.search(&self.search)?.iter().map(|s| row(s, 0)).collect());
        }
        let mut folders: HashMap<Option<Id>, Vec<sshh_core::Folder>> = HashMap::new();
        for f in db.folders()? {
            folders.entry(f.parent_id).or_default().push(f);
        }
        let mut sessions: HashMap<Option<Id>, Vec<sshh_core::Session>> = HashMap::new();
        for s in db.sessions()? {
            sessions.entry(s.data.folder_id).or_default().push(s);
        }
        // An explicit stack: folder depth has no limit.
        enum Item<'a> {
            Folder(&'a sshh_core::Folder, usize),
            Sessions(Option<Id>, usize),
        }
        let mut stack = vec![Item::Sessions(None, 0)];
        stack.extend(
            folders
                .get(&None)
                .into_iter()
                .flatten()
                .rev()
                .map(|f| Item::Folder(f, 0)),
        );
        let mut out = Vec::new();
        while let Some(item) = stack.pop() {
            match item {
                Item::Folder(folder, depth) => {
                    let open = self.expanded.contains(&folder.id);
                    out.push(Row::Folder {
                        id: folder.id,
                        name: folder.name.clone(),
                        depth,
                        open,
                    });
                    if open {
                        stack.push(Item::Sessions(Some(folder.id), depth + 1));
                        stack.extend(
                            folders
                                .get(&Some(folder.id))
                                .into_iter()
                                .flatten()
                                .rev()
                                .map(|f| Item::Folder(f, depth + 1)),
                        );
                    }
                }
                Item::Sessions(folder, depth) => {
                    out.extend(
                        sessions
                            .get(&folder)
                            .into_iter()
                            .flatten()
                            .map(|s| row(s, depth)),
                    );
                }
            }
        }
        Ok(out)
    }

    pub fn current(&self) -> Option<&Row> {
        self.rows.get(self.selected)
    }

    /// Folder that receives new items.
    fn current_folder(&self) -> Option<Id> {
        match self.current() {
            Some(Row::Folder { id, .. }) => Some(*id),
            Some(Row::Session { id, .. }) => self.db().session(*id).ok()?.data.folder_id,
            _ => None,
        }
    }

    fn move_by(&mut self, delta: isize) {
        let last = self.rows.len().saturating_sub(1);
        self.selected = self.selected.saturating_add_signed(delta).min(last);
    }

    fn activate(&mut self) -> Result<()> {
        match self.current() {
            Some(Row::Folder { id, .. }) => {
                let id = *id;
                if !self.expanded.remove(&id) {
                    self.expanded.insert(id);
                }
                self.refresh()?;
            }
            Some(Row::Session { id, .. }) => self.connect = Some(*id),
            Some(Row::Profile { id, .. }) => self.profile_form(Some(*id))?,
            None => {}
        }
        Ok(())
    }

    fn collapse(&mut self) -> Result<()> {
        let parent = match self.current() {
            Some(Row::Folder { id, open: true, .. }) => {
                let id = *id;
                self.expanded.remove(&id);
                return self.refresh();
            }
            Some(Row::Folder { id, .. }) => self.db().folder(*id)?.parent_id,
            Some(Row::Session { id, .. }) => self.db().session(*id)?.data.folder_id,
            _ => None,
        };
        if let Some(parent) = parent
            && let Some(i) = self
                .rows
                .iter()
                .position(|r| matches!(r, Row::Folder { id, .. } if *id == parent))
        {
            self.selected = i;
        }
        Ok(())
    }

    fn owner(&self) -> Option<Owner> {
        match self.current()? {
            Row::Session { id, .. } => Some(Owner::Session(*id)),
            Row::Profile { id, .. } => Some(Owner::Profile(*id)),
            Row::Folder { .. } => None,
        }
    }

    fn copy_password(&mut self) -> Result<()> {
        let Some(owner) = self.owner() else {
            return Ok(());
        };
        // For a session, the password may come from its profile.
        let owner = match owner {
            Owner::Session(id) => self.db().resolve_identity(id)?.map(|r| r.owner),
            p => Some(p),
        };
        let secret = match owner {
            Some(o) if self.has_password(o) => {
                self.db().secret(o, sshh_core::SecretKind::Password)?
            }
            _ => None,
        };
        match secret {
            Some(secret) => self.copy(secret),
            None => self.info("No saved password"),
        }
        Ok(())
    }

    pub fn copy(&mut self, secret: sshh_core::Secret) {
        let delay = self.db().settings().map_or(30, |s| s.clipboard_clear_secs);
        let copied = {
            let (board, cleaner) = &mut *self
                .secrets
                .clipboard
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            cleaner.copy(board, secret, Duration::from_secs(delay), Instant::now())
        };
        match copied {
            Ok(()) if delay > 0 => self.info(format!("Copied: clipboard cleared in {delay} s")),
            Ok(()) => self.info("Copied"),
            Err(e) => self.info(format!("Clipboard not available: {e}")),
        }
    }

    pub fn flush_clipboard(&mut self) {
        self.secrets.flush_clipboard();
    }

    fn ask_delete(&mut self) {
        let (text, what) = match self.current() {
            Some(Row::Folder { id, name, .. }) => (
                format!("Delete folder \"{name}\" and everything in it?"),
                Deletion::Folder(*id),
            ),
            Some(Row::Session { id, name, .. }) => (
                format!("Delete session \"{name}\"?"),
                Deletion::Session(*id),
            ),
            Some(Row::Profile { id, name, .. }) => (
                format!("Delete profile \"{name}\"?"),
                Deletion::Profile(*id),
            ),
            None => return,
        };
        self.modal = Some(Modal::Confirm { text, what });
    }

    fn ask_forget_host(&mut self) -> Result<()> {
        if let Some(Row::Session { id, .. }) = self.current() {
            let data = self.db().session(*id)?.data;
            let kind = if data.protocol == Protocol::Ssh {
                HostKind::Ssh
            } else {
                HostKind::Rdp
            };
            self.modal = Some(Modal::Confirm {
                text: format!(
                    "Forget the saved identity of {}:{}?\nDo this only if you know why it changed.",
                    data.host, data.port
                ),
                what: Deletion::ForgetHost(kind, data.host, data.port),
            });
        }
        Ok(())
    }

    fn confirmed(&mut self, what: Deletion) -> Result<()> {
        match what {
            Deletion::Folder(id) => self.db().delete_folder(id)?,
            Deletion::Session(id) => self.db().delete_session(id)?,
            Deletion::Profile(id) => self.db().delete_profile(id)?,
            Deletion::ForgetHost(kind, host, port) => {
                let found = self.db().forget_host(kind, &host, port)?;
                self.info(if found {
                    "Identity removed"
                } else {
                    "No saved identity"
                });
            }
            Deletion::Quit => self.quit = true,
        }
        self.refresh()
    }

    fn duplicate(&mut self) -> Result<()> {
        match self.current() {
            Some(Row::Session { id, .. }) => {
                let id = *id;
                self.db().duplicate_session(id)?;
            }
            Some(Row::Folder { id, .. }) => {
                let id = *id;
                let parent = self.db().folder(id)?.parent_id;
                self.db().duplicate_folder(id, parent)?;
            }
            _ => return Ok(()),
        }
        self.info("Duplicated");
        self.refresh()
    }

    fn toggle_favorite(&mut self) -> Result<()> {
        if let Some(Row::Session { id, .. }) = self.current() {
            let id = *id;
            let mut data = self.db().session(id)?.data;
            data.favorite = !data.favorite;
            self.db().update_session(id, &data)?;
            self.refresh()?;
        }
        Ok(())
    }

    /// Periodic work. Returns `true` if the screen must be redrawn.
    pub fn tick(&mut self) -> bool {
        self.secrets.housekeep();
        let mut changed = false;
        if self.secrets.auto_locked.swap(false, Ordering::SeqCst) {
            self.modal = None;
            self.info("Vault locked after inactivity (u unlocks)");
            changed = true;
        }
        let mut notices = Vec::new();
        self.running.retain_mut(|(name, connection)| {
            loop {
                match connection.events.try_recv() {
                    Ok(Event::Notice(n)) => notices.push(format!("{name}: {n}")),
                    Ok(Event::Lost) => notices.push(format!("{name}: connection lost")),
                    Ok(Event::Closed(code)) => {
                        notices.push(match code {
                            Some(0) | None => format!("{name}: session closed"),
                            Some(c) => format!("{name}: client ended with code {c}"),
                        });
                        return false;
                    }
                    Ok(Event::Output(_)) => {}
                    Err(e) => return e == TryRecvError::Empty,
                }
            }
        });
        if !notices.is_empty() {
            let text = notices.join("\n");
            if text.lines().count() > 1 {
                self.modal = Some(Modal::Message(text));
            } else {
                self.info(text);
            }
            changed = true;
        }
        changed
    }

    pub fn key(&mut self, key: KeyEvent) {
        self.db().touch();
        if let Err(e) = self.handle_key(key) {
            self.info(e.to_string());
        }
    }

    fn handle_key(&mut self, key: KeyEvent) -> Result<()> {
        if let Some(modal) = self.modal.take() {
            return self.modal_key(modal, key);
        }
        if self.searching {
            match key.code {
                KeyCode::Esc => {
                    self.searching = false;
                    self.search.clear();
                }
                KeyCode::Enter => {
                    self.searching = false;
                    return Ok(());
                }
                KeyCode::Down => self.move_by(1),
                KeyCode::Up => self.move_by(-1),
                KeyCode::Backspace => {
                    self.search.pop();
                    self.selected = 0;
                }
                KeyCode::Char(c) => {
                    self.search.push(c);
                    self.selected = 0;
                }
                _ => {}
            }
            return self.refresh();
        }
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let was_g = std::mem::take(&mut self.pending_g);
        match key.code {
            KeyCode::Char('c') if control => self.ask_quit(),
            KeyCode::Char('d') if control => self.move_by(10),
            KeyCode::Char('u') if control => self.move_by(-10),
            KeyCode::Char('q') => self.ask_quit(),
            KeyCode::Char('j') | KeyCode::Down => self.move_by(1),
            KeyCode::Char('k') | KeyCode::Up => self.move_by(-1),
            KeyCode::PageDown => self.move_by(10),
            KeyCode::PageUp => self.move_by(-10),
            KeyCode::Char('g') if was_g => self.selected = 0,
            KeyCode::Char('g') => self.pending_g = true,
            KeyCode::Home => self.selected = 0,
            KeyCode::Char('G') | KeyCode::End => self.selected = self.rows.len().saturating_sub(1),
            KeyCode::Char('l') | KeyCode::Right => {
                if matches!(self.current(), Some(Row::Folder { open: false, .. })) {
                    self.activate()?;
                } else {
                    self.move_by(1);
                }
            }
            KeyCode::Char('h') | KeyCode::Left => self.collapse()?,
            KeyCode::Enter | KeyCode::Char('o') => self.activate()?,
            KeyCode::Char('/') if self.view == View::Sessions => {
                self.searching = true;
                self.selected = 0;
            }
            KeyCode::Esc => {
                self.search.clear();
                self.view = View::Sessions;
                self.refresh()?;
            }
            KeyCode::Tab | KeyCode::Char('p') => {
                self.view = match self.view {
                    View::Sessions => View::Profiles,
                    View::Profiles => View::Sessions,
                };
                self.selected = 0;
                self.refresh()?;
            }
            KeyCode::Char('a') => match self.view {
                View::Sessions => self.session_form(None, self.current_folder())?,
                View::Profiles => self.profile_form(None)?,
            },
            KeyCode::Char('A') if self.view == View::Sessions => {
                self.folder_form(None, self.current_folder())?;
            }
            KeyCode::Char('e') => match self.current() {
                Some(Row::Folder { id, .. }) => self.folder_form(Some(*id), None)?,
                Some(Row::Session { id, .. }) => self.session_form(Some(*id), None)?,
                Some(Row::Profile { id, .. }) => self.profile_form(Some(*id))?,
                None => {}
            },
            KeyCode::Char('d') | KeyCode::Delete => self.ask_delete(),
            KeyCode::Char('y') => self.duplicate()?,
            KeyCode::Char('m') => match self.current() {
                Some(Row::Folder { id, .. }) => self.move_form(Purpose::MoveFolder(*id))?,
                Some(Row::Session { id, .. }) => self.move_form(Purpose::MoveSession(*id))?,
                _ => {}
            },
            KeyCode::Char('f') => self.toggle_favorite()?,
            KeyCode::Char('c') => self.copy_password()?,
            KeyCode::Char('T') => {
                if let Some(Row::Session { id, .. }) = self.current() {
                    self.transfer = Some(*id);
                }
            }
            // Changes made elsewhere to a shared database.
            KeyCode::F(5) => self.refresh()?,
            KeyCode::Char('K') => {
                if let Some(owner) = self.owner() {
                    self.keepass_form(owner)?;
                }
            }
            KeyCode::Char('F') => self.ask_forget_host()?,
            KeyCode::Char('P') => self.generator_form(),
            KeyCode::Char('I') => self.import_csv_form(),
            KeyCode::Char('H') => self.import_ssh_form(),
            KeyCode::Char('X') => self.export_form(),
            KeyCode::Char('B') => self.backup_form(),
            KeyCode::Char('R') => self.import_rdm_form(),
            KeyCode::Char('S') => self.settings_form()?,
            KeyCode::Char('M') => self.change_master(),
            KeyCode::Char('u') => self.ask_master_password()?,
            KeyCode::Char('L') => {
                self.db().lock();
                self.secrets.forget();
                self.info("Vault locked");
            }
            KeyCode::Char('?') => self.modal = Some(Modal::Message(HELP.into())),
            _ => {}
        }
        Ok(())
    }

    fn ask_quit(&mut self) {
        if self.running.is_empty() {
            self.quit = true;
        } else {
            self.modal = Some(Modal::Confirm {
                text: "Quitting closes the open RDP clients. Quit?".into(),
                what: Deletion::Quit,
            });
        }
    }

    fn modal_key(&mut self, modal: Modal, key: KeyEvent) -> Result<()> {
        match modal {
            Modal::Form {
                mut form,
                purpose,
                choices,
            } => match form.key(key) {
                FormResult::Editing => {
                    self.modal = Some(Modal::Form {
                        form,
                        purpose,
                        choices,
                    });
                }
                FormResult::Cancel => {}
                FormResult::Submit => match self.submit(&form, &purpose, &choices) {
                    Ok(next) => {
                        self.modal = next;
                        self.refresh()?;
                    }
                    Err(e) => {
                        form.error = Some(e.to_string());
                        self.modal = Some(Modal::Form {
                            form,
                            purpose,
                            choices,
                        });
                    }
                },
            },
            Modal::Confirm { text, what } => match key.code {
                KeyCode::Char('s' | 'y') => self.confirmed(what)?,
                KeyCode::Char('n') | KeyCode::Esc => {}
                _ => self.modal = Some(Modal::Confirm { text, what }),
            },
            Modal::Message(text) => {
                if !matches!(key.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q')) {
                    self.modal = Some(Modal::Message(text));
                }
            }
            Modal::Generated(generated) => match key.code {
                KeyCode::Char('c') => {
                    self.copy(generated.value.clone());
                    self.modal = Some(Modal::Generated(generated));
                }
                KeyCode::Char('r') => self.generator_form(),
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => {}
                _ => self.modal = Some(Modal::Generated(generated)),
            },
        }
        Ok(())
    }

    pub fn paste(&mut self, text: &str) {
        if let Some(Modal::Form { form, .. }) = &mut self.modal {
            form.paste(text);
        }
    }

    pub fn mouse(&mut self, event: MouseEvent) {
        if self.modal.is_some() {
            return;
        }
        self.db().touch();
        match event.kind {
            MouseEventKind::ScrollDown => self.move_by(3),
            MouseEventKind::ScrollUp => self.move_by(-3),
            MouseEventKind::Down(MouseButton::Left) => {
                let inside = self
                    .list_area
                    .contains(ratatui::layout::Position::new(event.column, event.row));
                if inside {
                    let index = self.offset + usize::from(event.row - self.list_area.y);
                    if index >= self.rows.len() {
                        return;
                    }
                    // A second click on the selected row opens it.
                    if index == self.selected {
                        if let Err(e) = self.activate() {
                            self.info(e.to_string());
                        }
                    } else {
                        self.selected = index;
                    }
                }
            }
            _ => {}
        }
    }
}

pub const HELP: &str = "\
j/k ↑↓  move         gg/G  top/bottom      Ctrl-d/u  jump
h/l     close/open   Enter connect         /         search
T       files (SFTP)
a  new session       A  new folder         e  edit
d  delete            y  duplicate          m  move
f  favorite          c  copy password      K  link KeePass
p  profiles          P  generator          F  forget host key
H  import ssh cfg    I  import CSV         X  export CSV
u  unlock            L  lock               M  master password
S  settings          B  backup             R  import from RDM
q  quit              F5 reload the database

Mouse: click selects, second click opens, wheel scrolls.";

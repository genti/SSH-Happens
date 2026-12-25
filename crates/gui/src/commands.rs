//! Data commands. Secrets travel only from the web view to the backend, except for
//! generated passwords, which have to be shown.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use serde::{Deserialize, Serialize};
use sshh_core::clipboard::Clipboard as _;
use sshh_core::{
    AuthMethod, BulkCredentials, BulkEdit, Credentials, Database, Forward, HostKind, Id, Identity,
    IdentityChange, KeePassFile, KeePassLink, Keep, Location, Outcome, Owner, Protocol, RemoteCopy,
    Secret, SecretChanges, SecretKind, SessionData, Settings, Source,
    clipboard::{ClipboardCleaner, SystemClipboard},
    format_forwards, generator, parse_forwards,
    transfer::{CsvTable, DuplicatePolicy, ExportPasswords, Field, Mapping},
};
use sshh_protocols::clipboard::Content;
use sshh_protocols::{SharedDb, lock};
use tauri::State as Managed;

use crate::connections::Connections;
use crate::files::FileSessions;

/// Error sent to the web view; `kind` lets it react (ask for a password and retry).
#[derive(Debug, Default, Serialize)]
pub struct Failure {
    pub kind: &'static str,
    pub message: String,
    pub path: Option<PathBuf>,
    pub keyfile: Option<PathBuf>,
    /// The session to look at, for `review`.
    pub session: Option<Id>,
}

impl From<sshh_core::Error> for Failure {
    fn from(e: sshh_core::Error) -> Self {
        Self {
            kind: match e {
                sshh_core::Error::Locked => "locked",
                sshh_core::Error::CopyPassword => "copy-password",
                sshh_core::Error::Tampered => "tampered",
                _ => "error",
            },
            message: e.to_string(),
            ..Default::default()
        }
    }
}

impl From<sshh_protocols::Error> for Failure {
    fn from(e: sshh_protocols::Error) -> Self {
        use sshh_protocols::Error as E;
        match e {
            E::Core(e) => e.into(),
            E::KeePassLocked {
                ref path,
                ref keyfile,
            } => Self {
                kind: "keepass",
                message: e.to_string(),
                path: Some(path.clone()),
                keyfile: keyfile.clone(),
                ..Default::default()
            },
            E::HostKeyChanged { .. } => Self {
                kind: "hostkey",
                message: e.to_string(),
                ..Default::default()
            },
            E::NeedsReview { session, .. } => Self {
                kind: "review",
                message: e.to_string(),
                session: Some(session),
                ..Default::default()
            },
            E::Exists(_) => Self {
                kind: "exists",
                message: e.to_string(),
                ..Default::default()
            },
            E::Io(_) | E::Ssh(_) | E::Timeout(_) => Self {
                kind: "network",
                message: e.to_string(),
                ..Default::default()
            },
            E::Cancelled => Self {
                kind: "cancelled",
                message: e.to_string(),
                ..Default::default()
            },
            _ => Self {
                kind: "error",
                message: e.to_string(),
                ..Default::default()
            },
        }
    }
}

pub type Reply<T = ()> = Result<T, Failure>;

pub struct State {
    pub database: SharedDb,
    pub keepass: Mutex<Vec<KeePassFile>>,
    pub connections: Connections,
    pub desktops: crate::desktop::Desktops,
    pub files: FileSessions,
    /// Why the configured database could not be opened.
    unavailable: Mutex<Option<String>>,
    clipboard: Mutex<(SystemClipboard, ClipboardCleaner)>,
}

fn guard<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl State {
    pub fn new(database: SharedDb, unavailable: Option<String>) -> Self {
        Self {
            database,
            keepass: Mutex::default(),
            connections: Connections::default(),
            desktops: Default::default(),
            files: FileSessions::default(),
            unavailable: Mutex::new(unavailable),
            clipboard: Mutex::default(),
        }
    }

    pub fn db(&self) -> MutexGuard<'_, Database> {
        lock(&self.database)
    }

    /// Puts another database in place of the current one; its vault starts locked.
    fn replace_database(&self, database: Database) {
        *self.db() = database;
        *guard(&self.unavailable) = None;
        self.forget_secrets();
    }

    pub fn tick_clipboard(&self, now: Instant) {
        let (board, cleaner) = &mut *guard(&self.clipboard);
        let _ = cleaner.tick(board, now);
    }

    /// What is selected in a terminal, for the middle button.
    pub fn select(&self, text: &str) {
        // Without it, selecting just does not offer a paste.
        let _ = guard(&self.clipboard).0.set_primary(text);
    }

    /// The text of the clipboard, for "Paste" in the menu of a terminal.
    pub fn clipboard_text(&self) -> Result<Option<String>, String> {
        use sshh_core::clipboard::Readable;
        let (board, cleaner) = &mut *guard(&self.clipboard);
        match cleaner.readable(board) {
            Ok(Readable::Text(text)) => Ok(Some(text)),
            Ok(Readable::Guarded) => Err("a saved password: paste it with Ctrl+Shift+V".into()),
            // An empty clipboard, or one that holds no text.
            Err(_) => Ok(None),
        }
    }

    pub fn selection(&self) -> Option<String> {
        guard(&self.clipboard).0.primary()
    }

    /// What the local clipboard holds, for a remote desktop. Files come first: copying them
    /// also leaves their names as text.
    pub fn clipboard_content(&self) -> Option<Content> {
        let board = &mut guard(&self.clipboard).0;
        if let Ok(files) = board.files()
            && !files.is_empty()
        {
            return Some(Content::Files(files));
        }
        if let Ok(text) = board.get()
            && !text.is_empty()
        {
            return Some(Content::Text(Secret::new(text)));
        }
        let (width, height, rgba) = board.image().ok()?;
        Some(Content::Image {
            width,
            height,
            rgba,
        })
    }

    /// Puts on the local clipboard what was copied on a remote desktop.
    pub fn set_clipboard_content(&self, content: Content) {
        let board = &mut guard(&self.clipboard).0;
        // A clipboard that cannot take it keeps what it had.
        let _ = match content {
            Content::Text(text) => board.set(text.expose()),
            Content::Image {
                width,
                height,
                rgba,
            } => board.set_image(width, height, rgba),
            Content::Files(files) => board.set_files(&files),
        };
    }

    /// On lock and exit: drop KeePass contents and clean the clipboard.
    pub fn forget_secrets(&self) {
        guard(&self.keepass).clear();
        let (board, cleaner) = &mut *guard(&self.clipboard);
        let _ = cleaner.flush(board);
    }

    /// For a password the web view has not seen, and must not get back through "Paste".
    fn copy_guarded(&self, secret: Secret) -> Reply<u64> {
        self.put(secret, true)
    }

    fn copy(&self, secret: Secret) -> Reply<u64> {
        self.put(secret, false)
    }

    fn put(&self, secret: Secret, guarded: bool) -> Reply<u64> {
        let delay = self.db().settings()?.clipboard_clear_secs;
        let (board, cleaner) = &mut *guard(&self.clipboard);
        let (after, now) = (Duration::from_secs(delay), Instant::now());
        if guarded {
            cleaner.copy_guarded(board, secret, after, now)
        } else {
            cleaner.copy(board, secret, after, now)
        }
        .map_err(|e| Failure {
            kind: "error",
            message: format!("clipboard not available: {e}"),
            ..Default::default()
        })?;
        Ok(delay)
    }
}

#[derive(Serialize)]
pub struct VaultState {
    has_vault: bool,
    unlocked: bool,
}

#[tauri::command]
pub fn vault_state(state: Managed<'_, State>) -> Reply<VaultState> {
    let db = state.db();
    Ok(VaultState {
        has_vault: db.has_vault()?,
        unlocked: db.is_unlocked(),
    })
}

// Key derivation takes a while: `async` keeps it off the UI thread.
#[tauri::command(async)]
pub fn create_vault(state: Managed<'_, State>, password: String) -> Reply {
    Ok(state.db().create_vault(&Secret::new(password))?)
}

#[tauri::command(async)]
pub fn unlock(state: Managed<'_, State>, password: String) -> Reply {
    Ok(state.db().unlock(&Secret::new(password))?)
}

#[tauri::command]
pub fn lock_vault(state: Managed<'_, State>) {
    state.db().lock();
    state.forget_secrets();
}

#[tauri::command(async)]
pub fn change_master(state: Managed<'_, State>, old: String, new: String) -> Reply {
    Ok(state
        .db()
        .change_master_password(&Secret::new(old), &Secret::new(new))?)
}

#[derive(serde::Serialize)]
pub struct Newer {
    version: String,
    /// Whether the application can install it itself.
    installs: bool,
}

/// The later version published, if any.
#[tauri::command(async)]
pub fn newer_version() -> Result<Option<Newer>, String> {
    use sshh_protocols::update;
    let version = update::newer(env!("CARGO_PKG_VERSION")).map_err(|e| e.to_string())?;
    Ok(version.map(|version| Newer {
        version,
        installs: update::way() != update::Way::ByHand,
    }))
}

/// Only after the user said yes. Closes the application when an installer takes over.
#[tauri::command(async)]
pub fn install_update(app: tauri::AppHandle) -> Result<(), String> {
    use sshh_protocols::update;
    let installed = update::install(env!("CARGO_PKG_VERSION")).map_err(|e| e.to_string())?;
    if installed.is_some() && update::way() == update::Way::Installer {
        app.exit(0);
    }
    Ok(())
}

#[tauri::command(async)]
pub fn open_download_page() -> Result<(), String> {
    sshh_protocols::update::open_download_page().map_err(|e| e.to_string())
}

#[derive(serde::Serialize)]
pub struct News {
    id: String,
    added: String,
    product: String,
    title: String,
    summary: String,
}

/// The vulnerabilities last added to the catalogue of those used in attacks.
#[tauri::command(async)]
pub fn security_news() -> Result<Vec<News>, String> {
    let found = sshh_protocols::news::latest(8).map_err(|e| e.to_string())?;
    Ok(found
        .into_iter()
        .map(|v| News {
            id: v.id,
            added: v.added,
            product: v.product,
            title: v.title,
            summary: v.summary,
        })
        .collect())
}

#[tauri::command(async)]
pub fn open_cve(id: String) -> Result<(), String> {
    sshh_protocols::news::open(&id).map_err(|e| e.to_string())
}

/// Closes the application after the user confirmed to drop the open sessions.
#[tauri::command]
pub fn quit(app: tauri::AppHandle) {
    app.exit(0);
}

#[tauri::command]
pub fn activity(state: Managed<'_, State>) {
    state.db().touch();
}

#[derive(Serialize)]
pub struct SessionDto {
    id: Id,
    folder_id: Option<Id>,
    name: String,
    protocol: Protocol,
    host: String,
    port: u16,
    /// `inherit`, `none`, `custom` or `profile`.
    credentials: &'static str,
    profile_id: Option<Id>,
    identity: Identity,
    has_password: bool,
    has_link: bool,
    jump_id: Option<Id>,
    forwards: String,
    tags: Vec<String>,
    notes: String,
    favorite: bool,
}

#[derive(Serialize)]
pub struct FolderDto {
    id: Id,
    parent_id: Option<Id>,
    name: String,
    profile_id: Option<Id>,
    /// A `data:` address, ready for an image.
    logo: Option<String>,
}

#[derive(Serialize)]
pub struct ProfileDto {
    id: Id,
    name: String,
    identity: Identity,
    has_password: bool,
}

#[derive(Serialize)]
pub struct Tree {
    folders: Vec<FolderDto>,
    sessions: Vec<SessionDto>,
    profiles: Vec<ProfileDto>,
}

#[tauri::command(async)]
pub fn tree(state: Managed<'_, State>) -> Reply<Tree> {
    let db = state.db();
    let mut logos = db.folder_logos()?;
    let folders = db
        .folders()?
        .into_iter()
        .map(|f| FolderDto {
            id: f.id,
            parent_id: f.parent_id,
            name: f.name,
            profile_id: f.profile_id,
            logo: logos
                .remove(&f.id)
                .map(|png| format!("data:image/png;base64,{}", BASE64.encode(png))),
        })
        .collect();
    let sessions = db
        .sessions()?
        .into_iter()
        .map(|s| {
            let owner = Owner::Session(s.id);
            let (credentials, profile_id, identity) = match s.data.credentials {
                Credentials::Inherit => ("inherit", None, Identity::default()),
                Credentials::None => ("none", None, Identity::default()),
                Credentials::Custom(identity) => ("custom", None, identity),
                Credentials::Profile(p) => ("profile", Some(p), Identity::default()),
            };
            Ok(SessionDto {
                id: s.id,
                folder_id: s.data.folder_id,
                name: s.data.name,
                protocol: s.data.protocol,
                host: s.data.host,
                port: s.data.port,
                credentials,
                profile_id,
                identity,
                has_password: db.has_secret(owner, SecretKind::Password)?,
                has_link: db.keepass_link(owner)?.is_some(),
                jump_id: s.data.jump_id,
                forwards: format_forwards(&s.data.forwards),
                tags: s.data.tags,
                notes: s.data.notes,
                favorite: s.data.favorite,
            })
        })
        .collect::<Reply<_>>()?;
    let profiles = db
        .profiles()?
        .into_iter()
        .map(|p| {
            Ok(ProfileDto {
                has_password: db.has_secret(Owner::Profile(p.id), SecretKind::Password)?,
                id: p.id,
                name: p.name,
                identity: p.identity,
            })
        })
        .collect::<Reply<_>>()?;
    Ok(Tree {
        folders,
        sessions,
        profiles,
    })
}

#[tauri::command(async)]
pub fn search(state: Managed<'_, State>, query: String) -> Reply<Vec<Id>> {
    Ok(state
        .db()
        .search(&query)?
        .into_iter()
        .map(|s| s.id)
        .collect())
}

#[derive(Deserialize)]
pub struct IdentityInput {
    username: String,
    domain: String,
    auth: AuthMethod,
    key_path: String,
    /// Empty keeps the stored one, unless `clear_password`.
    password: String,
    clear_password: bool,
    passphrase: String,
}

impl IdentityInput {
    fn split(self) -> (Identity, SecretChanges) {
        let path = Some(PathBuf::from(self.key_path.trim())).filter(|p| !p.as_os_str().is_empty());
        let identity = Identity {
            username: self.username.trim().to_owned(),
            domain: self.domain.trim().to_owned(),
            auth: self.auth,
            key_path: path.clone().filter(|_| self.auth == AuthMethod::KeyFile),
        };
        let password = Secret::new(self.password);
        let secrets = SecretChanges {
            password: if self.clear_password {
                Some(Secret::default())
            } else {
                Some(password).filter(|p| !p.is_empty())
            },
            key_passphrase: Some(Secret::new(self.passphrase)).filter(|p| !p.is_empty()),
            import_key: path.filter(|_| self.auth == AuthMethod::StoredKey),
        };
        (identity, secrets)
    }
}

#[derive(Deserialize)]
pub struct SessionInput {
    folder_id: Option<Id>,
    name: String,
    protocol: Protocol,
    host: String,
    /// Zero means the default port.
    port: u16,
    credentials: String,
    profile_id: Option<Id>,
    identity: IdentityInput,
    jump_id: Option<Id>,
    forwards: String,
    tags: Vec<String>,
    notes: String,
    favorite: bool,
}

#[tauri::command(async)]
pub fn save_session(state: Managed<'_, State>, id: Option<Id>, input: SessionInput) -> Reply<Id> {
    let (identity, secrets) = input.identity.split();
    let credentials = match (input.credentials.as_str(), input.profile_id) {
        ("inherit", _) => Credentials::Inherit,
        ("custom", _) => Credentials::Custom(identity),
        ("profile", Some(p)) => Credentials::Profile(p),
        _ => Credentials::None,
    };
    let forwards: Vec<Forward> = parse_forwards(&input.forwards)?;
    let data = SessionData {
        folder_id: input.folder_id,
        name: input.name,
        protocol: input.protocol,
        host: input.host,
        port: input.port,
        credentials,
        jump_id: input.jump_id,
        forwards,
        tags: input.tags,
        notes: input.notes,
        favorite: input.favorite,
    };
    Ok(state.db().save_session(id, &data, &secrets)?)
}

/// Empty texts and missing values leave that part of each session as it is.
#[derive(Deserialize)]
pub struct BulkInput {
    /// "", "inherit", "none", "profile" or "custom".
    credentials: String,
    profile_id: Option<Id>,
    username: String,
    domain: String,
    auth: Option<AuthMethod>,
    key_path: String,
    password: String,
    clear_password: bool,
    passphrase: String,
    /// "" keeps, "root" or a folder id.
    folder: String,
    port: Option<u16>,
    /// "" keeps, "none" or a session id.
    jump: String,
    tags: Vec<String>,
}

/// `""` keeps, `empty` clears, anything else is an id.
fn choice(value: &str, empty: &str) -> Reply<Option<Option<Id>>> {
    Ok(match value {
        "" => None,
        v if v == empty => Some(None),
        v => Some(Some(v.parse().map_err(|_| {
            Failure::from(sshh_core::Error::Invalid("invalid value".into()))
        })?)),
    })
}

#[tauri::command(async)]
pub fn update_sessions(state: Managed<'_, State>, ids: Vec<Id>, input: BulkInput) -> Reply {
    let text = |value: String| Some(value.trim().to_owned()).filter(|v| !v.is_empty());
    let credentials = match input.credentials.as_str() {
        "" => None,
        "inherit" => Some(BulkCredentials::Inherit),
        "none" => Some(BulkCredentials::None),
        "profile" => Some(BulkCredentials::Profile(input.profile_id.ok_or_else(
            || Failure::from(sshh_core::Error::Invalid("choose a profile".into())),
        )?)),
        _ => {
            let secret =
                |value: String| Some(Secret::new(value)).filter(|s| !s.expose().is_empty());
            let key = text(input.key_path).map(PathBuf::from);
            let secrets = SecretChanges {
                password: if input.clear_password {
                    Some(Secret::new(String::new()))
                } else {
                    secret(input.password)
                },
                key_passphrase: secret(input.passphrase),
                import_key: key
                    .clone()
                    .filter(|_| input.auth == Some(AuthMethod::StoredKey)),
            };
            let change = IdentityChange {
                username: text(input.username),
                domain: text(input.domain),
                auth: input.auth,
                key_path: key.filter(|_| input.auth != Some(AuthMethod::StoredKey)),
            };
            Some(BulkCredentials::Custom(change, secrets))
        }
    };
    let edit = BulkEdit {
        credentials,
        folder_id: choice(&input.folder, "root")?,
        port: input.port.filter(|p| *p > 0),
        jump_id: choice(&input.jump, "none")?,
        add_tags: input.tags,
    };
    Ok(state.db().update_sessions(&ids, &edit)?)
}

#[tauri::command]
pub fn delete_session(state: Managed<'_, State>, id: Id) -> Reply {
    Ok(state.db().delete_session(id)?)
}

#[tauri::command]
pub fn duplicate_session(state: Managed<'_, State>, id: Id) -> Reply {
    state.db().duplicate_session(id)?;
    Ok(())
}

#[tauri::command]
pub fn move_session(state: Managed<'_, State>, id: Id, folder_id: Option<Id>) -> Reply {
    Ok(state.db().move_session(id, folder_id)?)
}

#[tauri::command]
pub fn save_folder(
    state: Managed<'_, State>,
    id: Option<Id>,
    parent_id: Option<Id>,
    name: String,
    profile_id: Option<Id>,
) -> Reply<Id> {
    let mut db = state.db();
    let id = match id {
        Some(id) => {
            db.rename_folder(id, &name)?;
            id
        }
        None => db.create_folder(parent_id, &name)?,
    };
    db.set_folder_profile(id, profile_id)?;
    Ok(id)
}

/// `path` is a PNG file; `None` removes the logo.
#[tauri::command(async)]
pub fn set_folder_logo(state: Managed<'_, State>, id: Id, path: Option<String>) -> Reply {
    let mut db = state.db();
    match path {
        Some(path) => db.set_folder_logo(id, path.as_ref())?,
        None => db.remove_folder_logo(id)?,
    }
    Ok(())
}

#[tauri::command]
pub fn delete_folder(state: Managed<'_, State>, id: Id) -> Reply {
    Ok(state.db().delete_folder(id)?)
}

#[tauri::command(async)]
pub fn duplicate_folder(state: Managed<'_, State>, id: Id) -> Reply {
    let mut db = state.db();
    let parent = db.folder(id)?.parent_id;
    db.duplicate_folder(id, parent)?;
    Ok(())
}

#[tauri::command]
pub fn move_folder(state: Managed<'_, State>, id: Id, parent_id: Option<Id>) -> Reply {
    Ok(state.db().move_folder(id, parent_id)?)
}

#[tauri::command(async)]
pub fn save_profile(
    state: Managed<'_, State>,
    id: Option<Id>,
    name: String,
    identity: IdentityInput,
) -> Reply<Id> {
    let (identity, secrets) = identity.split();
    Ok(state.db().save_profile(id, &name, &identity, &secrets)?)
}

#[tauri::command]
pub fn delete_profile(state: Managed<'_, State>, id: Id) -> Reply {
    Ok(state.db().delete_profile(id)?)
}

#[tauri::command]
pub fn forget_host(state: Managed<'_, State>, session_id: Id) -> Reply<bool> {
    let mut db = state.db();
    let data = db.session(session_id)?.data;
    let kind = match data.protocol {
        Protocol::Ssh => HostKind::Ssh,
        Protocol::Rdp => HostKind::Rdp,
        Protocol::Web => HostKind::Web,
    };
    let (host, port) = data.endpoint();
    Ok(db.forget_host(kind, &host, port)?)
}

#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "lowercase")]
pub enum GeneratorInput {
    Password {
        length: usize,
        lowercase: bool,
        uppercase: bool,
        digits: bool,
        symbols: bool,
        exclude_ambiguous: bool,
    },
    Passphrase {
        words: usize,
        separator: String,
        capitalize: bool,
        digit: bool,
    },
}

#[derive(Serialize)]
pub struct GeneratedDto {
    value: String,
    entropy_bits: f64,
}

#[tauri::command]
pub fn generate(options: GeneratorInput) -> Reply<GeneratedDto> {
    let generated = match options {
        GeneratorInput::Password {
            length,
            lowercase,
            uppercase,
            digits,
            symbols,
            exclude_ambiguous,
        } => generator::password(&generator::PasswordOptions {
            length,
            lowercase,
            uppercase,
            digits,
            symbols,
            exclude_ambiguous,
        })?,
        GeneratorInput::Passphrase {
            words,
            separator,
            capitalize,
            digit,
        } => generator::passphrase(&generator::PassphraseOptions {
            words,
            separator,
            capitalize,
            digit,
        })?,
    };
    Ok(GeneratedDto {
        value: generated.value.expose().to_owned(),
        entropy_bits: generated.entropy_bits,
    })
}

/// What a session signs in with, after inheritance. Never the secrets themselves.
#[derive(Serialize)]
pub struct LoginDto {
    identity: Identity,
    /// Name of the access profile the identity comes from, if not the session's own.
    profile: Option<String>,
    has_password: bool,
    /// The secrets are in a KeePass file, read only when connecting.
    in_keepass: bool,
}

#[tauri::command(async)]
pub fn login(state: Managed<'_, State>, session_id: Id) -> Reply<Option<LoginDto>> {
    let db = state.db();
    let Some(resolved) = db.resolve_identity(session_id)? else {
        return Ok(None);
    };
    let profile = match resolved.owner {
        Owner::Profile(p) => Some(db.profile(p)?.name),
        _ => None,
    };
    Ok(Some(LoginDto {
        has_password: db.has_secret(resolved.owner, SecretKind::Password)?,
        in_keepass: db.keepass_link(resolved.owner)?.is_some(),
        identity: resolved.identity,
        profile,
    }))
}

/// Copies a stored password without showing it to the web view. Returns the clean delay.
#[tauri::command(async)]
pub fn copy_password(state: Managed<'_, State>, session_id: Id) -> Reply<u64> {
    let secret = {
        let db = state.db();
        match db.resolve_identity(session_id)? {
            Some(r) => db.secret(r.owner, SecretKind::Password)?,
            None => None,
        }
    };
    let secret = secret.ok_or_else(|| Failure {
        kind: "error",
        message: "no saved password".into(),
        ..Default::default()
    })?;
    state.copy_guarded(secret)
}

#[tauri::command(async)]
pub fn select_text(state: Managed<'_, State>, text: String) {
    state.select(&text);
}

/// Only when the user chooses "Paste".
#[tauri::command(async)]
pub fn clipboard_text(state: Managed<'_, State>) -> Result<Option<String>, String> {
    state.clipboard_text()
}

/// For a middle click in a terminal.
#[tauri::command(async)]
pub fn selected_text(state: Managed<'_, State>) -> Option<String> {
    state.selection()
}

#[tauri::command]
pub fn copy_text(state: Managed<'_, State>, text: String) -> Reply<u64> {
    state.copy(Secret::new(text))
}

#[derive(Serialize)]
pub struct ImportResult {
    headers: Vec<String>,
    preview: Vec<Vec<String>>,
    /// Field name and chosen column, to let the user change the mapping.
    mapping: Vec<(&'static str, Option<usize>)>,
    rows: usize,
    created: usize,
    updated: usize,
    skipped: usize,
    errors: Vec<(u64, String)>,
}

#[tauri::command(async)]
pub fn import_csv(
    state: Managed<'_, State>,
    path: PathBuf,
    mapping: Option<HashMap<String, Option<usize>>>,
    policy: String,
    dry_run: bool,
) -> Reply<ImportResult> {
    let table = CsvTable::read(&path)?;
    let map = match mapping {
        None => Mapping::guess(&table.headers),
        Some(chosen) => {
            let mut map = Mapping::default();
            for field in Field::ALL {
                map.set(field, chosen.get(field.header()).copied().flatten());
            }
            map
        }
    };
    let policy = match policy.as_str() {
        "overwrite" => DuplicatePolicy::Overwrite,
        "both" => DuplicatePolicy::KeepBoth,
        _ => DuplicatePolicy::Skip,
    };
    // Without a host column there is nothing to forecast yet: show the file.
    let report = if map.get(Field::Host).is_some() {
        state.db().import_csv(&table, &map, policy, dry_run)?
    } else {
        Default::default()
    };
    Ok(ImportResult {
        headers: table.headers.clone(),
        preview: table.preview(&map, 8),
        mapping: Field::ALL
            .into_iter()
            .map(|f| (f.header(), map.get(f)))
            .collect(),
        rows: table.row_count(),
        created: report.created,
        updated: report.updated,
        skipped: report.skipped,
        errors: report
            .errors
            .into_iter()
            .map(|e| (e.line, e.message))
            .collect(),
    })
}

#[tauri::command(async)]
pub fn import_ssh_config(state: Managed<'_, State>, path: PathBuf) -> Reply<String> {
    let report = state.db().import_ssh_config(&path)?;
    let mut text = format!(
        "{} sessions imported, {} already present",
        report.created, report.skipped
    );
    for warning in report.warnings {
        text.push('\n');
        text.push_str(&warning);
    }
    Ok(text)
}

#[tauri::command(async)]
pub fn export_csv(
    state: Managed<'_, State>,
    path: PathBuf,
    master_password: Option<String>,
) -> Reply<(usize, usize)> {
    let master = master_password.map(Secret::new);
    let passwords = match &master {
        Some(master_password) => ExportPasswords::Include { master_password },
        None => ExportPasswords::Exclude,
    };
    let report = state.db().export_csv_file(&path, passwords)?;
    Ok((report.sessions, report.passwords))
}

#[derive(Serialize)]
pub struct EntryDto {
    uuid: String,
    group: String,
    title: String,
    username: String,
    url: String,
}

fn entry_list(file: &KeePassFile) -> Vec<EntryDto> {
    file.entries
        .iter()
        .map(|e| EntryDto {
            uuid: e.uuid.clone(),
            group: e.group.clone(),
            title: e.title.clone(),
            username: e.username.clone(),
            url: e.url.clone(),
        })
        .collect()
}

/// Opens a KeePass file and keeps it in memory until lock. Returns entries without passwords.
#[tauri::command(async)]
pub fn keepass_open(
    state: Managed<'_, State>,
    path: PathBuf,
    password: String,
    keyfile: Option<PathBuf>,
) -> Reply<Vec<EntryDto>> {
    let file = KeePassFile::open(&path, Some(&Secret::new(password)), keyfile.as_deref())?;
    let entries = entry_list(&file);
    let mut open = guard(&state.keepass);
    open.retain(|f| f.path != file.path);
    open.push(file);
    Ok(entries)
}

#[derive(Serialize)]
pub struct KeePassDto {
    path: PathBuf,
    entries: Vec<EntryDto>,
}

/// The files opened since the last lock.
#[tauri::command]
pub fn keepass_files(state: Managed<'_, State>) -> Vec<KeePassDto> {
    guard(&state.keepass)
        .iter()
        .map(|f| KeePassDto {
            path: f.path.clone(),
            entries: entry_list(f),
        })
        .collect()
}

#[tauri::command]
pub fn keepass_close(state: Managed<'_, State>, path: PathBuf) {
    guard(&state.keepass).retain(|f| f.path != path);
}

/// Puts the user name or the password of an entry on the clipboard, which is cleared later.
/// Returns after how many seconds.
#[tauri::command]
pub fn keepass_copy(
    state: Managed<'_, State>,
    path: PathBuf,
    uuid: String,
    password: bool,
) -> Reply<u64> {
    let value = {
        let open = guard(&state.keepass);
        let entry = open
            .iter()
            .find(|f| f.path == path)
            .and_then(|f| f.entry(&uuid))
            .ok_or_else(|| {
                sshh_core::Error::Invalid("the KeePass file is no longer open".into())
            })?;
        if password {
            entry.password.clone()
        } else {
            Secret::new(&entry.username)
        }
    };
    if password {
        state.copy_guarded(value)
    } else {
        state.copy(value)
    }
}

#[derive(Serialize, Deserialize)]
pub struct LinkDto {
    path: PathBuf,
    keyfile: Option<PathBuf>,
    uuid: String,
}

fn owner(kind: &str, id: Id) -> Owner {
    if kind == "profile" {
        Owner::Profile(id)
    } else {
        Owner::Session(id)
    }
}

#[tauri::command]
pub fn get_keepass_link(state: Managed<'_, State>, kind: String, id: Id) -> Reply<Option<LinkDto>> {
    Ok(state.db().keepass_link(owner(&kind, id))?.map(|l| LinkDto {
        path: l.path,
        keyfile: l.keyfile,
        uuid: l.uuid,
    }))
}

#[tauri::command]
pub fn keepass_link(
    state: Managed<'_, State>,
    kind: String,
    id: Id,
    link: Option<LinkDto>,
) -> Reply {
    let link = link.map(|l| KeePassLink {
        path: l.path,
        keyfile: l.keyfile,
        uuid: l.uuid,
    });
    Ok(state
        .db()
        .set_keepass_link(owner(&kind, id), link.as_ref())?)
}

/// Import from Remote Desktop Manager; returns a summary to show.
#[tauri::command(async)]
pub fn import_rdm(
    state: Managed<'_, State>,
    path: PathBuf,
    csv: Option<PathBuf>,
    dry_run: bool,
) -> Reply<String> {
    let report = state.db().import_rdm(&path, csv.as_deref(), dry_run)?;
    let mut text = format!(
        "{} new sessions, {} already present, {} profiles, {} passwords",
        report.created, report.skipped, report.profiles, report.passwords
    );
    for warning in report.warnings {
        text.push('\n');
        text.push_str(&warning);
    }
    Ok(text)
}

#[derive(Serialize)]
pub struct DatabaseInfo {
    path: PathBuf,
    /// `default`, `chosen` or `environment`.
    source: &'static str,
    error: Option<String>,
}

#[tauri::command]
pub fn database_info(state: Managed<'_, State>) -> Reply<DatabaseInfo> {
    let location = Location::current()?;
    Ok(DatabaseInfo {
        path: location.path,
        source: match location.source {
            Source::Default => "default",
            Source::Chosen => "chosen",
            Source::Environment => "environment",
        },
        error: guard(&state.unavailable).clone(),
    })
}

/// `path` is a folder or a file; `None` goes back to the local database.
#[tauri::command(async)]
pub fn choose_database(state: Managed<'_, State>, path: Option<PathBuf>) -> Reply {
    if state.connections.any_open() || state.desktops.any_open() || state.files.any_open() {
        return Err(sshh_core::Error::Invalid("close the open sessions first".into()).into());
    }
    let database = {
        let current = state.db();
        // The stand-in in memory must not be copied anywhere.
        let real = guard(&state.unavailable).is_none();
        Location::choose(real.then_some(&*current), path.as_deref())?
    };
    state.replace_database(database);
    Ok(())
}

#[tauri::command(async)]
pub fn retry_database(state: Managed<'_, State>) -> Reply {
    let database = Location::current()?.open()?;
    state.replace_database(database);
    Ok(())
}

#[tauri::command]
pub fn remote_file() -> Reply<Option<PathBuf>> {
    Ok(RemoteCopy::of_user()?.file()?)
}

/// `path` is a folder or a file; `None` stops using a remote copy.
#[tauri::command]
pub fn set_remote(path: Option<PathBuf>) -> Reply {
    Ok(RemoteCopy::of_user()?.set(path.as_deref())?)
}

#[tauri::command(async)]
pub fn sync_remote(
    state: Managed<'_, State>,
    keep: Option<Keep>,
    password: Option<String>,
) -> Reply<Outcome> {
    let password = password.map(Secret::new);
    let outcome = RemoteCopy::of_user()?.sync(&mut state.db(), keep, password.as_ref())?;
    if outcome == Outcome::Received {
        state.forget_secrets();
    }
    Ok(outcome)
}

/// A full copy of the database, secrets still encrypted.
#[tauri::command(async)]
pub fn backup(state: Managed<'_, State>, path: PathBuf) -> Reply {
    Ok(state.db().backup(&path)?)
}

#[tauri::command]
pub fn get_settings(state: Managed<'_, State>) -> Reply<Settings> {
    Ok(state.db().settings()?)
}

#[tauri::command]
pub fn set_settings(state: Managed<'_, State>, settings: Settings) -> Reply {
    Ok(state.db().set_settings(settings)?)
}

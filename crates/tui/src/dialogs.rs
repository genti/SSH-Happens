//! The forms of the application: how they are built and what they save.

use std::path::PathBuf;

use anyhow::{Result, bail};
use sshh_core::{
    AuthMethod, Credentials, Id, Identity, KeePassFile, KeePassLink, Owner, Protocol, Secret,
    SecretChanges, SecretKind, SessionData, Settings, format_forwards, generator, parse_forwards,
    ssh_config,
    transfer::{CsvTable, DuplicatePolicy, ExportPasswords, Mapping},
};

use crate::{
    app::{App, Modal},
    form::{Field, Form},
};

pub enum Purpose {
    CreateVault,
    Unlock,
    ChangeMaster,
    Session {
        id: Option<Id>,
    },
    Folder {
        id: Option<Id>,
        parent: Option<Id>,
    },
    Profile {
        id: Option<Id>,
    },
    MoveSession(Id),
    MoveFolder(Id),
    Generator,
    ImportCsv,
    ImportSshConfig,
    ExportCsv,
    Backup,
    ImportRdm,
    KeePassOpen(Owner),
    KeePassPick {
        owner: Owner,
        path: PathBuf,
        keyfile: Option<PathBuf>,
        uuids: Vec<String>,
    },
    Settings,
}

/// Choices of a form with the ids behind them.
pub struct Choices {
    pub folders: Vec<(Option<Id>, String)>,
    pub profiles: Vec<(Id, String)>,
    pub jumps: Vec<(Option<Id>, String)>,
}

const AUTHS: [(AuthMethod, &str); 4] = [
    (AuthMethod::Password, "password"),
    (AuthMethod::KeyFile, "key file"),
    (AuthMethod::StoredKey, "key in the vault"),
    (AuthMethod::Agent, "ssh-agent"),
];

fn auth_field(value: AuthMethod) -> Field {
    let index = AUTHS.iter().position(|(a, _)| *a == value).unwrap_or(0);
    let labels = AUTHS.iter().map(|(_, l)| (*l).to_owned()).collect();
    Field::choice("auth", "Authentication", labels, index)
}

fn opt_path(text: &str) -> Option<PathBuf> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    Some(sshh_core::expand_home(std::path::Path::new(text)))
}

impl App {
    pub fn folder_choices(&self) -> Result<Vec<(Option<Id>, String)>> {
        let db = self.db();
        let mut out = Vec::new();
        for folder in db.folders()? {
            out.push((Some(folder.id), db.folder_path(Some(folder.id))?.join("/")));
        }
        out.sort_by_key(|(_, path)| path.to_lowercase());
        out.insert(0, (None, "(root)".into()));
        Ok(out)
    }

    fn open_form(&mut self, form: Form, purpose: Purpose, choices: Choices) {
        self.modal = Some(Modal::Form {
            form,
            purpose,
            choices,
        });
    }

    fn empty_choices() -> Choices {
        Choices {
            folders: Vec::new(),
            profiles: Vec::new(),
            jumps: Vec::new(),
        }
    }

    pub fn ask_master_password(&mut self) -> Result<()> {
        if self.db().has_vault()? {
            let form = Form::new(
                "Unlock the vault (Esc: browse only)",
                vec![Field::secret("master", "Master password")],
            );
            self.open_form(form, Purpose::Unlock, Self::empty_choices());
        } else {
            let form = Form::new(
                "Create the vault (at least 10 characters)",
                vec![
                    Field::secret("master", "Master password"),
                    Field::secret("again", "Repeat"),
                ],
            );
            self.open_form(form, Purpose::CreateVault, Self::empty_choices());
        }
        Ok(())
    }

    pub fn change_master(&mut self) {
        let form = Form::new(
            "Change master password",
            vec![
                Field::secret("old", "Current"),
                Field::secret("master", "New"),
                Field::secret("again", "Repeat"),
            ],
        );
        self.open_form(form, Purpose::ChangeMaster, Self::empty_choices());
    }

    pub fn session_form(&mut self, id: Option<Id>, folder: Option<Id>) -> Result<()> {
        let (data, profiles, sessions) = {
            let db = self.db();
            let data = match id {
                Some(id) => db.session(id)?.data,
                None => {
                    let mut d = SessionData::new("", Protocol::Ssh, "");
                    d.folder_id = folder;
                    d
                }
            };
            (data, db.profiles()?, db.sessions()?)
        };
        let choices = Choices {
            folders: self.folder_choices()?,
            profiles: profiles.iter().map(|p| (p.id, p.name.clone())).collect(),
            jumps: std::iter::once((None, "(none)".to_owned()))
                .chain(
                    sessions
                        .iter()
                        .filter(|s| s.data.protocol == Protocol::Ssh && Some(s.id) != id)
                        .map(|s| (Some(s.id), s.data.name.clone())),
                )
                .collect(),
        };
        let mut credentials = vec![
            "from the folder".to_owned(),
            "none (ask)".into(),
            "its own".into(),
        ];
        credentials.extend(profiles.iter().map(|p| format!("profile: {}", p.name)));
        let (mode, identity) = match &data.credentials {
            Credentials::Inherit => (0, Identity::default()),
            Credentials::None => (1, Identity::default()),
            Credentials::Custom(i) => (2, i.clone()),
            Credentials::Profile(p) => (
                3 + profiles.iter().position(|x| x.id == *p).unwrap_or(0),
                Identity::default(),
            ),
        };
        let position = |list: &[(Option<Id>, String)], value| {
            list.iter().position(|(i, _)| *i == value).unwrap_or(0)
        };
        let names = |list: &[(Option<Id>, String)]| list.iter().map(|(_, n)| n.clone()).collect();
        let port = if id.is_some() {
            data.port.to_string()
        } else {
            String::new()
        };
        const OWN: &[usize] = &[2];
        let fields = vec![
            Field::text("name", "Name", &data.name),
            Field::choice(
                "protocol",
                "Protocol",
                vec!["ssh".into(), "rdp".into(), "web".into()],
                match data.protocol {
                    Protocol::Ssh => 0,
                    Protocol::Rdp => 1,
                    Protocol::Web => 2,
                },
            ),
            Field::text("host", "Host (web: https://…)", &data.host),
            Field::text("port", "Port (empty: default)", &port),
            Field::choice(
                "folder",
                "Folder",
                names(&choices.folders),
                position(&choices.folders, data.folder_id),
            ),
            Field::choice("credentials", "Credentials", credentials, mode),
            Field::text("username", "  User name", &identity.username).only_if("credentials", OWN),
            Field::text("domain", "  Domain", &identity.domain).only_if("credentials", OWN),
            auth_field(identity.auth).only_if("credentials", OWN),
            Field::secret("password", "  Password (empty: unchanged)").only_if("credentials", OWN),
            Field::flag("clear", "  Remove saved password", false).only_if("credentials", OWN),
            Field::text(
                "key_path",
                "  Key file / to import",
                &identity
                    .key_path
                    .as_ref()
                    .map_or_else(String::new, |p| p.to_string_lossy().into_owned()),
            )
            .only_if("credentials", OWN),
            Field::secret("passphrase", "  Key passphrase").only_if("credentials", OWN),
            Field::choice(
                "jump",
                "Jump host",
                names(&choices.jumps),
                position(&choices.jumps, data.jump_id),
            ),
            Field::text(
                "forwards",
                "Forward (L:/R:/D:)",
                &format_forwards(&data.forwards),
            )
            .only_if("protocol", &[0]),
            Field::text("tags", "Tags (separated by ;)", &data.tags.join(";")),
            Field::text("notes", "Notes", &data.notes),
            Field::flag("favorite", "Favorite", data.favorite),
        ];
        let title = if id.is_some() {
            "Edit session"
        } else {
            "New session"
        };
        self.open_form(Form::new(title, fields), Purpose::Session { id }, choices);
        Ok(())
    }

    pub fn folder_form(&mut self, id: Option<Id>, parent: Option<Id>) -> Result<()> {
        let (name, current, profiles) = {
            let db = self.db();
            let folder = id.map(|i| db.folder(i)).transpose()?;
            (
                folder.as_ref().map_or_else(String::new, |f| f.name.clone()),
                folder.and_then(|f| f.profile_id),
                db.profiles()?,
            )
        };
        let mut labels = vec!["(inherit)".to_owned()];
        labels.extend(profiles.iter().map(|p| p.name.clone()));
        let index = current
            .and_then(|c| profiles.iter().position(|p| p.id == c))
            .map_or(0, |i| i + 1);
        let choices = Choices {
            profiles: profiles.iter().map(|p| (p.id, p.name.clone())).collect(),
            ..Self::empty_choices()
        };
        let form = Form::new(
            if id.is_some() { "Folder" } else { "New folder" },
            vec![
                Field::text("name", "Name", &name),
                Field::choice("profile", "Profile", labels, index),
            ],
        );
        self.open_form(form, Purpose::Folder { id, parent }, choices);
        Ok(())
    }

    pub fn profile_form(&mut self, id: Option<Id>) -> Result<()> {
        let (name, identity) = match id {
            Some(id) => {
                let p = self.db().profile(id)?;
                (p.name, p.identity)
            }
            None => Default::default(),
        };
        let key_path = identity
            .key_path
            .as_ref()
            .map_or_else(String::new, |p| p.to_string_lossy().into_owned());
        let form = Form::new(
            if id.is_some() {
                "Profile"
            } else {
                "New profile"
            },
            vec![
                Field::text("name", "Name", &name),
                Field::text("username", "User name", &identity.username),
                Field::text("domain", "Domain", &identity.domain),
                auth_field(identity.auth),
                Field::secret("password", "Password (empty: unchanged)"),
                Field::flag("clear", "Remove saved password", false),
                Field::text("key_path", "Key file / to import", &key_path),
                Field::secret("passphrase", "Key passphrase"),
            ],
        );
        self.open_form(form, Purpose::Profile { id }, Self::empty_choices());
        Ok(())
    }

    pub fn move_form(&mut self, purpose: Purpose) -> Result<()> {
        let folders = self.folder_choices()?;
        let labels = folders.iter().map(|(_, n)| n.clone()).collect();
        let choices = Choices {
            folders,
            ..Self::empty_choices()
        };
        let form = Form::new(
            "Move to",
            vec![Field::choice("folder", "Folder", labels, 0)],
        );
        self.open_form(form, purpose, choices);
        Ok(())
    }

    pub fn generator_form(&mut self) {
        let form = Form::new(
            "Password generator",
            vec![
                Field::choice(
                    "mode",
                    "Type",
                    vec!["password".into(), "passphrase".into()],
                    0,
                ),
                Field::text("length", "Length", "20").only_if("mode", &[0]),
                Field::flag("lower", "Lowercase", true).only_if("mode", &[0]),
                Field::flag("upper", "Uppercase", true).only_if("mode", &[0]),
                Field::flag("digits", "Digits", true).only_if("mode", &[0]),
                Field::flag("symbols", "Symbols", true).only_if("mode", &[0]),
                Field::flag("ambiguous", "Exclude ambiguous", false).only_if("mode", &[0]),
                Field::text("words", "Words", "6").only_if("mode", &[1]),
                Field::text("separator", "Separator", "-").only_if("mode", &[1]),
                Field::flag("capitalize", "Capitalize words", false).only_if("mode", &[1]),
                Field::flag("digit", "Add a digit", false).only_if("mode", &[1]),
            ],
        );
        self.open_form(form, Purpose::Generator, Self::empty_choices());
    }

    pub fn import_csv_form(&mut self) {
        let form = Form::new(
            "Import CSV",
            vec![
                Field::text("path", "File", ""),
                Field::choice(
                    "duplicates",
                    "Duplicates",
                    vec!["skip".into(), "overwrite".into(), "keep both".into()],
                    0,
                ),
                Field::flag("confirm", "Import (no: preview only)", false),
            ],
        );
        self.open_form(form, Purpose::ImportCsv, Self::empty_choices());
    }

    pub fn import_ssh_form(&mut self) {
        let default = std::env::home_dir()
            .map(|h| h.join(".ssh").join("config").to_string_lossy().into_owned())
            .unwrap_or_default();
        let form = Form::new(
            "Import SSH configuration",
            vec![Field::text("path", "File", &default)],
        );
        self.open_form(form, Purpose::ImportSshConfig, Self::empty_choices());
    }

    pub fn export_form(&mut self) {
        let form = Form::new(
            "Export CSV",
            vec![
                Field::text("path", "Destination file", "sessions.csv"),
                Field::flag("passwords", "Include UNENCRYPTED passwords", false),
                Field::secret("master", "Repeat the master password").only_if("passwords", &[1]),
            ],
        );
        self.open_form(form, Purpose::ExportCsv, Self::empty_choices());
    }

    pub fn import_rdm_form(&mut self) {
        let form = Form::new(
            "Import from Remote Desktop Manager",
            vec![
                Field::text("path", ".rdm or .csv file", ""),
                Field::text("csv", "CSV with passwords", ""),
                Field::flag("confirm", "Import (no: preview only)", false),
            ],
        );
        self.open_form(form, Purpose::ImportRdm, Self::empty_choices());
    }

    pub fn backup_form(&mut self) {
        let form = Form::new(
            "Database backup (new file)",
            vec![Field::text("path", "File", "ssh-happens-backup.sqlite")],
        );
        self.open_form(form, Purpose::Backup, Self::empty_choices());
    }

    pub fn keepass_form(&mut self, owner: Owner) -> Result<()> {
        let link = self.db().keepass_link(owner)?;
        let show =
            |p: Option<&PathBuf>| p.map_or_else(String::new, |p| p.to_string_lossy().into_owned());
        let form = Form::new(
            "Link a KeePass entry (empty file: unlink)",
            vec![
                Field::text("path", ".kdbx file", &show(link.as_ref().map(|l| &l.path))),
                Field::secret("password", "File password"),
                Field::text(
                    "keyfile",
                    "Keyfile (optional)",
                    &show(link.as_ref().and_then(|l| l.keyfile.as_ref())),
                ),
            ],
        );
        self.open_form(form, Purpose::KeePassOpen(owner), Self::empty_choices());
        Ok(())
    }

    pub fn settings_form(&mut self) -> Result<()> {
        let s = self.db().settings()?;
        let form = Form::new(
            "Settings (0: never)",
            vec![
                Field::text(
                    "lock",
                    "Lock after (seconds)",
                    &s.auto_lock_secs.to_string(),
                ),
                Field::text(
                    "clipboard",
                    "Clear clipboard after (seconds)",
                    &s.clipboard_clear_secs.to_string(),
                ),
            ],
        );
        self.open_form(form, Purpose::Settings, Self::empty_choices());
        Ok(())
    }

    /// Applies a submitted form. `Ok(Some(modal))` replaces it; an error keeps it open.
    pub fn submit(
        &mut self,
        form: &Form,
        purpose: &Purpose,
        choices: &Choices,
    ) -> Result<Option<Modal>> {
        let secrets = |form: &Form, auth: AuthMethod| SecretChanges {
            password: if form.flag("clear") {
                Some(Secret::default())
            } else {
                Some(form.secret("password")).filter(|p| !p.is_empty())
            },
            key_passphrase: Some(form.secret("passphrase")).filter(|p| !p.is_empty()),
            import_key: opt_path(form.text("key_path")).filter(|_| auth == AuthMethod::StoredKey),
        };
        let identity = |form: &Form| {
            let auth = AUTHS[form.index("auth")].0;
            Identity {
                username: form.text("username").trim().to_owned(),
                domain: form.text("domain").trim().to_owned(),
                auth,
                key_path: opt_path(form.text("key_path")).filter(|_| auth == AuthMethod::KeyFile),
            }
        };
        match purpose {
            Purpose::CreateVault => {
                if form.secret("master") != form.secret("again") {
                    bail!("the two passwords do not match");
                }
                self.db().create_vault(&form.secret("master"))?;
                self.info("Vault created");
            }
            Purpose::Unlock => {
                self.db().unlock(&form.secret("master"))?;
                self.info("Vault unlocked");
            }
            Purpose::ChangeMaster => {
                if form.secret("master") != form.secret("again") {
                    bail!("the two passwords do not match");
                }
                self.db()
                    .change_master_password(&form.secret("old"), &form.secret("master"))?;
                self.info("Master password changed");
            }
            Purpose::Session { id } => {
                let protocol = match form.index("protocol") {
                    1 => Protocol::Rdp,
                    2 => Protocol::Web,
                    _ => Protocol::Ssh,
                };
                let mut data = match id {
                    Some(id) => self.db().session(*id)?.data,
                    None => SessionData::new("", protocol, ""),
                };
                data.protocol = protocol;
                data.name = form.text("name").to_owned();
                data.host = form.text("host").to_owned();
                data.port = match form.text("port").trim() {
                    "" => 0,
                    p => p.parse().map_err(|_| anyhow::anyhow!("invalid port"))?,
                };
                data.folder_id = choices.folders[form.index("folder")].0;
                data.credentials = match form.index("credentials") {
                    0 => Credentials::Inherit,
                    1 => Credentials::None,
                    2 => Credentials::Custom(identity(form)),
                    n => Credentials::Profile(choices.profiles[n - 3].0),
                };
                data.jump_id = choices.jumps[form.index("jump")].0;
                data.forwards = parse_forwards(form.text("forwards"))?;
                data.tags = form
                    .text("tags")
                    .split(';')
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .map(str::to_owned)
                    .collect();
                data.notes = form.text("notes").to_owned();
                data.favorite = form.flag("favorite");
                let auth = AUTHS[form.index("auth")].0;
                self.db().save_session(*id, &data, &secrets(form, auth))?;
                self.info("Session saved");
            }
            Purpose::Folder { id, parent } => {
                let profile = form
                    .index("profile")
                    .checked_sub(1)
                    .map(|i| choices.profiles[i].0);
                let name = form.text("name");
                let mut db = self.db();
                let id = match id {
                    Some(id) => {
                        db.rename_folder(*id, name)?;
                        *id
                    }
                    None => db.create_folder(*parent, name)?,
                };
                db.set_folder_profile(id, profile)?;
                drop(db);
                self.expanded.extend(parent.iter());
                self.info("Folder saved");
            }
            Purpose::Profile { id } => {
                let identity = identity(form);
                self.db().save_profile(
                    *id,
                    form.text("name"),
                    &identity,
                    &secrets(form, identity.auth),
                )?;
                self.info("Profile saved");
            }
            Purpose::MoveSession(id) => {
                let folder = choices.folders[form.index("folder")].0;
                self.db().move_session(*id, folder)?;
                self.expanded.extend(folder);
            }
            Purpose::MoveFolder(id) => {
                let folder = choices.folders[form.index("folder")].0;
                self.db().move_folder(*id, folder)?;
                self.expanded.extend(folder);
            }
            Purpose::Generator => {
                let number = |key: &str| form.text(key).trim().parse().unwrap_or(0);
                let generated = if form.index("mode") == 0 {
                    generator::password(&generator::PasswordOptions {
                        length: number("length"),
                        lowercase: form.flag("lower"),
                        uppercase: form.flag("upper"),
                        digits: form.flag("digits"),
                        symbols: form.flag("symbols"),
                        exclude_ambiguous: form.flag("ambiguous"),
                    })?
                } else {
                    generator::passphrase(&generator::PassphraseOptions {
                        words: number("words"),
                        separator: form.text("separator").to_owned(),
                        capitalize: form.flag("capitalize"),
                        digit: form.flag("digit"),
                    })?
                };
                return Ok(Some(Modal::Generated(generated)));
            }
            Purpose::ImportCsv => {
                let path =
                    opt_path(form.text("path")).ok_or_else(|| anyhow::anyhow!("give the file"))?;
                let table = CsvTable::read(&path)?;
                let policy = [
                    DuplicatePolicy::Skip,
                    DuplicatePolicy::Overwrite,
                    DuplicatePolicy::KeepBoth,
                ][form.index("duplicates")];
                let mapping = Mapping::guess(&table.headers);
                let real = form.flag("confirm");
                let report = self.db().import_csv(&table, &mapping, policy, !real)?;
                let mut text = format!(
                    "{}: {} new, {} updated, {} skipped, {} errors\n",
                    if real {
                        "Import"
                    } else {
                        "Preview (nothing has been saved)"
                    },
                    report.created,
                    report.updated,
                    report.skipped,
                    report.errors.len()
                );
                for e in &report.errors {
                    text.push_str(&format!("line {}: {}\n", e.line, e.message));
                }
                return Ok(Some(Modal::Message(text)));
            }
            Purpose::ImportSshConfig => {
                let path =
                    opt_path(form.text("path")).ok_or_else(|| anyhow::anyhow!("give the file"))?;
                let report = self.db().import_ssh_config(&path)?;
                let mut text = format!(
                    "Imported {} sessions into folder \"{}\", {} already present\n",
                    report.created,
                    ssh_config::IMPORT_FOLDER,
                    report.skipped
                );
                text.push_str(&report.warnings.join("\n"));
                return Ok(Some(Modal::Message(text)));
            }
            Purpose::ExportCsv => {
                let path =
                    opt_path(form.text("path")).ok_or_else(|| anyhow::anyhow!("give the file"))?;
                let master = form.secret("master");
                let passwords = if form.flag("passwords") {
                    ExportPasswords::Include {
                        master_password: &master,
                    }
                } else {
                    ExportPasswords::Exclude
                };
                let report = self.db().export_csv_file(&path, passwords)?;
                return Ok(Some(Modal::Message(format!(
                    "Exported {} sessions ({} passwords) to {}",
                    report.sessions,
                    report.passwords,
                    path.display()
                ))));
            }
            Purpose::ImportRdm => {
                let path =
                    opt_path(form.text("path")).ok_or_else(|| anyhow::anyhow!("give the file"))?;
                let csv = opt_path(form.text("csv"));
                let real = form.flag("confirm");
                let report = self.db().import_rdm(&path, csv.as_deref(), !real)?;
                let mut text = format!(
                    "{}: {} new, {} already present, {} profiles, {} passwords\n",
                    if real {
                        "Import"
                    } else {
                        "Preview (nothing has been saved)"
                    },
                    report.created,
                    report.skipped,
                    report.profiles,
                    report.passwords
                );
                text.push_str(&report.warnings.join("\n"));
                return Ok(Some(Modal::Message(text)));
            }
            Purpose::Backup => {
                let path =
                    opt_path(form.text("path")).ok_or_else(|| anyhow::anyhow!("give the file"))?;
                self.db().backup(&path)?;
                self.info(format!("Backup saved to {}", path.display()));
            }
            Purpose::KeePassOpen(owner) => {
                let Some(path) = opt_path(form.text("path")) else {
                    self.db().set_keepass_link(*owner, None)?;
                    self.info("KeePass link removed");
                    return Ok(None);
                };
                let path = std::path::absolute(path)?;
                let keyfile = opt_path(form.text("keyfile"))
                    .map(std::path::absolute)
                    .transpose()?;
                let file =
                    KeePassFile::open(&path, Some(&form.secret("password")), keyfile.as_deref())?;
                if file.entries.is_empty() {
                    bail!("the file has no entries");
                }
                let labels = file
                    .entries
                    .iter()
                    .map(|e| format!("{}/{} ({})", e.group, e.title, e.username))
                    .collect();
                let uuids = file.entries.iter().map(|e| e.uuid.clone()).collect();
                self.remember_keepass(file);
                let next = Form::new(
                    "Choose the entry (←→)",
                    vec![Field::choice("entry", "Entry", labels, 0)],
                );
                return Ok(Some(Modal::Form {
                    form: next,
                    purpose: Purpose::KeePassPick {
                        owner: *owner,
                        path,
                        keyfile,
                        uuids,
                    },
                    choices: Self::empty_choices(),
                }));
            }
            Purpose::KeePassPick {
                owner,
                path,
                keyfile,
                uuids,
            } => {
                let link = KeePassLink {
                    path: path.clone(),
                    keyfile: keyfile.clone(),
                    uuid: uuids[form.index("entry")].clone(),
                };
                self.db().set_keepass_link(*owner, Some(&link))?;
                self.info("KeePass entry linked");
            }
            Purpose::Settings => {
                let number = |key: &str| {
                    form.text(key)
                        .trim()
                        .parse()
                        .map_err(|_| anyhow::anyhow!("invalid value"))
                };
                self.db().set_settings(Settings {
                    auto_lock_secs: number("lock")?,
                    clipboard_clear_secs: number("clipboard")?,
                })?;
                self.info("Settings saved");
            }
        }
        Ok(None)
    }

    pub fn has_password(&self, owner: Owner) -> bool {
        self.db()
            .has_secret(owner, SecretKind::Password)
            .unwrap_or(false)
    }
}

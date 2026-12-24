//! CSV import and export. The format is documented in `docs/csv.md`.

use std::{
    io::{Read, Write},
    path::Path,
};

use zeroize::{Zeroize, Zeroizing};

use crate::rdm::{self, Kind};
use crate::{
    AuthMethod, Credentials, Database, Error, Id, Identity, Owner, Protocol, Result, Secret,
    SecretKind, SessionData, error::invalid, profiles::auth_str,
};

const MAX_BYTES: usize = 10 * 1024 * 1024;

/// Columns understood by the importer, in export order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Folder,
    Name,
    Protocol,
    Host,
    Port,
    Profile,
    Username,
    Domain,
    Auth,
    Password,
    KeyPath,
    JumpHost,
    Tags,
    Notes,
    Favorite,
}

impl Field {
    pub const ALL: [Field; 15] = [
        Self::Folder,
        Self::Name,
        Self::Protocol,
        Self::Host,
        Self::Port,
        Self::Profile,
        Self::Username,
        Self::Domain,
        Self::Auth,
        Self::Password,
        Self::KeyPath,
        Self::JumpHost,
        Self::Tags,
        Self::Notes,
        Self::Favorite,
    ];

    /// Header written on export; the first of the accepted aliases.
    pub fn header(self) -> &'static str {
        self.aliases()[0]
    }

    fn aliases(self) -> &'static [&'static str] {
        match self {
            Self::Folder => &["folder", "cartella", "group", "gruppo"],
            Self::Name => &["name", "nome", "title"],
            Self::Protocol => &["protocol", "protocollo", "type"],
            Self::Host => &["host", "hostname", "address", "indirizzo", "ip", "server"],
            Self::Port => &["port", "porta"],
            Self::Profile => &["profile", "profilo"],
            Self::Username => &["username", "user", "utente", "login"],
            Self::Domain => &["domain", "dominio"],
            Self::Auth => &["auth", "autenticazione"],
            Self::Password => &["password"],
            Self::KeyPath => &["key_path", "keypath", "keyfile", "chiave"],
            Self::JumpHost => &["jump_host", "jumphost"],
            Self::Tags => &["tags", "tag"],
            Self::Notes => &["notes", "note", "description"],
            Self::Favorite => &["favorite", "preferito"],
        }
    }
}

/// Which file column feeds each field.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Mapping {
    columns: [Option<usize>; Field::ALL.len()],
}

impl Mapping {
    pub fn guess(headers: &[String]) -> Self {
        let mut mapping = Self::default();
        for field in Field::ALL {
            let found = headers.iter().position(|h| {
                let h = h.trim().to_lowercase();
                field.aliases().contains(&h.as_str())
            });
            mapping.set(field, found);
        }
        if is_rdm(headers) {
            let column = |name: &str| {
                headers
                    .iter()
                    .position(|h| h.trim().eq_ignore_ascii_case(name))
            };
            for (field, name) in [
                (Field::Protocol, "ConnectionType"),
                (Field::Username, "CredentialUserName"),
                (Field::Domain, "CredentialDomain"),
                (Field::Password, "CredentialPassword"),
            ] {
                mapping.set(field, column(name));
            }
        }
        mapping
    }

    pub fn set(&mut self, field: Field, column: Option<usize>) {
        self.columns[field as usize] = column;
    }

    pub fn get(&self, field: Field) -> Option<usize> {
        self.columns[field as usize]
    }
}

/// A Remote Desktop Manager export: its folders are written `A\B`, and it has its own
/// names for the types of connection.
fn is_rdm(headers: &[String]) -> bool {
    ["ConnectionType", "Name", "Group"]
        .iter()
        .all(|name| headers.iter().any(|h| h.trim().eq_ignore_ascii_case(name)))
}

struct Row {
    line: u64,
    cells: Vec<String>,
}

impl Drop for Row {
    fn drop(&mut self) {
        self.cells.zeroize();
    }
}

/// A parsed file. It may hold passwords: it is wiped on drop and has no `Debug`.
pub struct CsvTable {
    pub headers: Vec<String>,
    pub delimiter: char,
    rows: Vec<Row>,
    errors: Vec<RowError>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowError {
    /// Line in the file, starting from 1.
    pub line: u64,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DuplicatePolicy {
    Skip,
    Overwrite,
    KeepBoth,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ImportReport {
    pub created: usize,
    pub updated: usize,
    pub skipped: usize,
    pub errors: Vec<RowError>,
}

pub enum ExportPasswords<'a> {
    Exclude,
    /// Writes passwords in clear text. Asks for the master password again.
    Include {
        master_password: &'a Secret,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportReport {
    pub sessions: usize,
    pub passwords: usize,
}

/// Reads at most `limit` bytes; a longer file is refused without loading it.
pub(crate) fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    std::fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > limit {
        return Err(invalid("file too large"));
    }
    Ok(data)
}

fn detect_delimiter(text: &str) -> u8 {
    let mut counts = [(b',', 0), (b';', 0), (b'\t', 0)];
    let mut quoted = false;
    for byte in text.bytes() {
        match byte {
            b'"' => quoted = !quoted,
            b'\n' if !quoted => break,
            _ if !quoted => {
                for (delimiter, n) in &mut counts {
                    if byte == *delimiter {
                        *n += 1;
                    }
                }
            }
            _ => {}
        }
    }
    let best = counts.iter().map(|(_, n)| *n).max().unwrap_or(0);
    counts
        .iter()
        .find(|(_, n)| *n == best)
        .map_or(b',', |(d, _)| *d)
}

impl CsvTable {
    /// Reads and parses a file; `~` is the user's home.
    pub fn read(path: &Path) -> Result<Self> {
        let data = Zeroizing::new(read_limited(&crate::expand_home(path), MAX_BYTES as u64)?);
        Self::parse(&data)
    }

    pub fn parse(data: &[u8]) -> Result<Self> {
        if data.len() > MAX_BYTES {
            return Err(invalid("file too large (10 MB limit)"));
        }
        let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
        let text = std::str::from_utf8(data).map_err(|_| invalid("the file is not UTF-8"))?;
        let delimiter = detect_delimiter(text);
        let mut reader = csv::ReaderBuilder::new()
            .delimiter(delimiter)
            .from_reader(data);
        let headers: Vec<String> = reader
            .headers()
            .map_err(|_| invalid("CSV header cannot be read"))?
            .iter()
            .map(str::to_owned)
            .collect();
        let mut rows = Vec::new();
        let mut errors = Vec::new();
        for record in reader.records() {
            match record {
                Ok(record) => rows.push(Row {
                    line: record.position().map_or(0, |p| p.line()),
                    cells: record.iter().map(str::to_owned).collect(),
                }),
                // The library's message may quote the content: use our own.
                Err(e) => errors.push(RowError {
                    line: e.position().map_or(0, |p| p.line()),
                    message: "malformed row, or wrong number of columns".into(),
                }),
            }
        }
        Ok(Self {
            headers,
            delimiter: char::from(delimiter),
            rows,
            errors,
        })
    }

    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// First rows for display, with the password column masked.
    pub fn preview(&self, mapping: &Mapping, limit: usize) -> Vec<Vec<String>> {
        self.rows
            .iter()
            .take(limit)
            .map(|row| {
                row.cells
                    .iter()
                    .enumerate()
                    .map(|(i, cell)| {
                        // Columns that look like passwords are hidden even if unmapped.
                        let header = self.headers.get(i).map_or("", String::as_str);
                        let header = header.to_lowercase();
                        let secret = mapping.get(Field::Password) == Some(i)
                            || ["pass", "pwd", "secret"].iter().any(|w| header.contains(w));
                        if secret && !cell.is_empty() {
                            "••••••".into()
                        } else {
                            cell.clone()
                        }
                    })
                    .collect()
            })
            .collect()
    }
}

/// Characters that make a spreadsheet treat a cell as a formula, plus the guard itself.
const GUARDED: [char; 7] = ['=', '+', '-', '@', '\t', '\r', '\''];

fn guard(text: &str) -> String {
    if text.starts_with(GUARDED) {
        format!("'{text}")
    } else {
        text.to_owned()
    }
}

fn unguard(text: &str) -> &str {
    match text.strip_prefix('\'') {
        Some(rest) if rest.starts_with(GUARDED) => rest,
        _ => text,
    }
}

fn join_path<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    parts
        .into_iter()
        .map(|p| p.replace('\\', "\\\\").replace('/', "\\/"))
        .collect::<Vec<_>>()
        .join("/")
}

fn split_path(path: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut chars = path.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => current.extend(chars.next()),
            '/' => parts.push(std::mem::take(&mut current)),
            _ => current.push(c),
        }
    }
    parts.push(current);
    parts.retain(|p| !p.trim().is_empty());
    parts
}

struct Cells<'a> {
    row: &'a Row,
    mapping: &'a Mapping,
    rdm: bool,
}

impl<'a> Cells<'a> {
    fn folders(&self) -> Vec<String> {
        let path = self.text(Field::Folder);
        if !self.rdm {
            return split_path(path);
        }
        path.split('\\')
            .filter(|p| !p.trim().is_empty())
            .map(str::to_owned)
            .collect()
    }

    fn mapped(&self, field: Field) -> bool {
        self.mapping.get(field).is_some()
    }

    fn raw(&self, field: Field) -> &'a str {
        self.mapping
            .get(field)
            .and_then(|i| self.row.cells.get(i))
            .map_or("", String::as_str)
    }

    fn text(&self, field: Field) -> &'a str {
        unguard(self.raw(field).trim())
    }
}

enum Outcome {
    Created(Id),
    Updated(Id),
    Skipped,
    /// The row only described a folder.
    Folder,
}

impl Database {
    /// Imports a parsed file. With `dry_run` nothing is saved: the report is a forecast.
    /// Bad rows are reported and skipped; the others are saved together.
    pub fn import_csv(
        &mut self,
        table: &CsvTable,
        mapping: &Mapping,
        policy: DuplicatePolicy,
        dry_run: bool,
    ) -> Result<ImportReport> {
        if mapping.get(Field::Host).is_none() {
            return Err(invalid("map a column to the host"));
        }
        let has_passwords = mapping.get(Field::Password).is_some_and(|i| {
            table
                .rows
                .iter()
                .any(|r| r.cells.get(i).is_some_and(|c| !c.is_empty()))
        });
        if has_passwords && !self.is_unlocked() {
            return Err(Error::Locked);
        }
        self.conn.execute_batch("SAVEPOINT import")?;
        let result = self.import_rows(table, mapping, policy);
        let end = if dry_run || result.is_err() {
            "ROLLBACK TO import; RELEASE import"
        } else {
            "RELEASE import"
        };
        self.conn.execute_batch(end)?;
        result
    }

    fn import_rows(
        &mut self,
        table: &CsvTable,
        mapping: &Mapping,
        policy: DuplicatePolicy,
    ) -> Result<ImportReport> {
        let mut report = ImportReport {
            errors: table.errors.clone(),
            ..Default::default()
        };
        // Jump hosts may appear later in the file: link them at the end.
        let mut jumps = Vec::new();
        for row in &table.rows {
            let cells = Cells {
                row,
                mapping,
                rdm: is_rdm(&table.headers),
            };
            match self.atomic(|db| db.import_row(&cells, policy)) {
                Ok(Outcome::Skipped) => report.skipped += 1,
                Ok(Outcome::Folder) => {}
                Ok(outcome) => {
                    let id = match outcome {
                        Outcome::Created(id) => {
                            report.created += 1;
                            id
                        }
                        Outcome::Updated(id) => {
                            report.updated += 1;
                            id
                        }
                        Outcome::Skipped | Outcome::Folder => continue,
                    };
                    if cells.mapped(Field::JumpHost) {
                        jumps.push((row.line, id, cells.text(Field::JumpHost)));
                    }
                }
                Err(e @ (Error::Invalid(_) | Error::InUse(_) | Error::NotFound(_))) => {
                    report.errors.push(RowError {
                        line: row.line,
                        message: e.to_string(),
                    })
                }
                Err(e) => return Err(e),
            }
        }
        for (line, id, path) in jumps {
            if let Err(e) = self.link_jump(id, path) {
                report.errors.push(RowError {
                    line,
                    message: format!("session imported without jump host: {e}"),
                });
            }
        }
        report.errors.sort_by_key(|e| e.line);
        Ok(report)
    }

    fn link_jump(&mut self, id: Id, path: &str) -> Result<()> {
        let mut data = self.session(id)?.data;
        let mut parts = split_path(path);
        data.jump_id = match parts.pop() {
            None => None,
            Some(name) => {
                let mut folder = None;
                for part in &parts {
                    folder = Some(
                        self.child_folder(folder, part)?
                            .ok_or(Error::NotFound("jump host folder"))?
                            .id,
                    );
                }
                let found = self.sessions_named(folder, &name)?;
                match found.as_slice() {
                    [one] => Some(*one),
                    [] => return Err(Error::NotFound("jump host")),
                    _ => return Err(invalid("several sessions have the jump host's name")),
                }
            }
        };
        self.update_session(id, &data)
    }

    fn sessions_named(&self, folder: Option<Id>, name: &str) -> Result<Vec<Id>> {
        let lower = name.trim().to_lowercase();
        let mut stmt = self
            .conn
            .prepare("SELECT id, name FROM sessions WHERE folder_id IS ?1 ORDER BY id")?;
        let mut out = Vec::new();
        for row in stmt.query_map([folder], |r| {
            Ok((r.get::<_, Id>(0)?, r.get::<_, String>(1)?))
        })? {
            let (id, other) = row?;
            if other.to_lowercase() == lower {
                out.push(id);
            }
        }
        Ok(out)
    }

    fn import_row(&mut self, cells: &Cells<'_>, policy: DuplicatePolicy) -> Result<Outcome> {
        let host = cells.text(Field::Host);
        let name = match cells.text(Field::Name) {
            "" => host,
            name => name,
        };
        let mut folder = None;
        for part in cells.folders() {
            folder = Some(match self.child_folder(folder, &part)? {
                Some(f) => f.id,
                None => self.create_folder(folder, &part)?,
            });
        }
        let kind = cells.rdm.then(|| rdm::kind(cells.text(Field::Protocol)));
        if kind == Some(Kind::Folder) {
            return Ok(Outcome::Folder);
        }
        let existing = self.sessions_named(folder, name)?.first().copied();
        let target = match (existing, policy) {
            (Some(_), DuplicatePolicy::Skip) => return Ok(Outcome::Skipped),
            (Some(id), DuplicatePolicy::Overwrite) => Some(id),
            _ => None,
        };
        // When overwriting, unmapped columns keep their current value.
        let mut data = match target {
            Some(id) => self.session(id)?.data,
            None => SessionData::new(name, Protocol::Ssh, host),
        };
        data.folder_id = folder;
        data.name = name.to_owned();
        data.host = host.to_owned();
        // An empty cell keeps the value of the session being overwritten.
        let previous = data.protocol;
        match cells.text(Field::Protocol) {
            "" => {}
            _ if kind == Some(Kind::Ssh) => data.protocol = Protocol::Ssh,
            _ if kind == Some(Kind::Rdp) => data.protocol = Protocol::Rdp,
            text => {
                data.protocol = Protocol::parse(text).ok_or_else(|| invalid("unknown protocol"))?;
            }
        }
        match cells.text(Field::Port) {
            "" if target.is_none() || data.protocol != previous => {
                data.port = data.protocol.default_port();
            }
            "" => {}
            text => data.port = text.parse().map_err(|_| invalid("invalid port"))?,
        }
        if cells.mapped(Field::Tags) {
            data.tags = cells
                .text(Field::Tags)
                .split(';')
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
                .collect();
        }
        if cells.mapped(Field::Notes) {
            data.notes = cells.text(Field::Notes).to_owned();
        }
        if cells.mapped(Field::Favorite) {
            data.favorite = matches!(
                cells.text(Field::Favorite).to_lowercase().as_str(),
                "1" | "true" | "yes" | "si" | "sì"
            );
        }
        // Neither trimmed nor unguarded: a password is taken exactly as written.
        let password = Secret::new(cells.raw(Field::Password));
        if let Some(credentials) = self.row_credentials(cells, &data.credentials)? {
            data.credentials = credentials;
        }
        if !password.is_empty() && !matches!(data.credentials, Credentials::Custom(_)) {
            return Err(invalid(
                "there is a password but the credentials are not the session's own",
            ));
        }
        let id = match target {
            Some(id) => {
                self.update_session(id, &data)?;
                id
            }
            None => self.create_session(&data)?,
        };
        // An empty cell never erases a stored password.
        if !password.is_empty() {
            self.set_secret(Owner::Session(id), SecretKind::Password, &password)?;
        }
        Ok(match target {
            Some(_) => Outcome::Updated(id),
            None => Outcome::Created(id),
        })
    }

    /// `None` means that the file says nothing about credentials.
    fn row_credentials(
        &self,
        cells: &Cells<'_>,
        current: &Credentials,
    ) -> Result<Option<Credentials>> {
        let own_fields = [Field::Username, Field::Domain, Field::Auth, Field::KeyPath];
        let has_own = own_fields.iter().any(|f| !cells.text(*f).is_empty())
            || !cells.raw(Field::Password).is_empty();
        let custom = || -> Result<Credentials> {
            let mut identity = match current {
                Credentials::Custom(identity) => identity.clone(),
                _ => Identity::default(),
            };
            if cells.mapped(Field::Username) {
                identity.username = cells.text(Field::Username).to_owned();
            }
            if cells.mapped(Field::Domain) {
                identity.domain = cells.text(Field::Domain).to_owned();
            }
            if cells.mapped(Field::KeyPath) {
                let path = cells.text(Field::KeyPath);
                identity.key_path = (!path.is_empty()).then(|| path.into());
            }
            if cells.mapped(Field::Auth) {
                identity.auth = match cells.text(Field::Auth).to_lowercase().as_str() {
                    "" if identity.key_path.is_some() => AuthMethod::KeyFile,
                    "" | "password" => AuthMethod::Password,
                    "keyfile" => AuthMethod::KeyFile,
                    "storedkey" => AuthMethod::StoredKey,
                    "agent" => AuthMethod::Agent,
                    _ => return Err(invalid("unknown authentication method")),
                };
            }
            Ok(Credentials::Custom(identity))
        };
        let profile = cells.text(Field::Profile);
        Ok(match profile.to_lowercase().as_str() {
            "" if has_own => Some(custom()?),
            "" => None,
            "custom" => Some(custom()?),
            _ if has_own => {
                return Err(invalid(
                    "the row gives both a profile and its own credentials",
                ));
            }
            "inherit" => Some(Credentials::Inherit),
            "none" => Some(Credentials::None),
            lower => Some(Credentials::Profile(
                self.profiles()?
                    .iter()
                    .find(|p| p.name.to_lowercase() == lower)
                    .ok_or(Error::NotFound("profile"))?
                    .id,
            )),
        })
    }

    /// Writes all sessions as CSV. Profile passwords and imported keys are never exported.
    pub fn export_csv(
        &self,
        writer: impl Write,
        passwords: ExportPasswords<'_>,
    ) -> Result<ExportReport> {
        let include = match passwords {
            ExportPasswords::Exclude => false,
            ExportPasswords::Include { master_password } => {
                self.verify_master_password(master_password)?;
                if !self.is_unlocked() {
                    return Err(Error::Locked);
                }
                true
            }
        };
        let fields: Vec<Field> = Field::ALL
            .into_iter()
            .filter(|f| include || *f != Field::Password)
            .collect();
        let write_error = |_| Error::Io(std::io::Error::other("scrittura CSV fallita"));
        let mut out = csv::Writer::from_writer(writer);
        out.write_record(fields.iter().map(|f| f.header()))
            .map_err(write_error)?;
        let sessions = self.sessions()?;
        let profiles = self.profiles()?;
        let mut report = ExportReport {
            sessions: sessions.len(),
            passwords: 0,
        };
        for session in &sessions {
            let data = &session.data;
            let identity = match &data.credentials {
                Credentials::Custom(identity) => Some(identity),
                _ => None,
            };
            let mut record = Vec::with_capacity(fields.len());
            for field in &fields {
                let value = match field {
                    Field::Folder => {
                        let path = self.folder_path(data.folder_id)?;
                        guard(&join_path(path.iter().map(String::as_str)))
                    }
                    Field::Name => guard(&data.name),
                    Field::Protocol => data.protocol.as_str().into(),
                    Field::Host => guard(&data.host),
                    Field::Port => data.port.to_string(),
                    Field::Profile => match &data.credentials {
                        Credentials::Inherit => "inherit".into(),
                        Credentials::None => "none".into(),
                        Credentials::Custom(_) => "custom".into(),
                        Credentials::Profile(id) => guard(
                            &profiles
                                .iter()
                                .find(|p| p.id == *id)
                                .ok_or(Error::NotFound("profile"))?
                                .name,
                        ),
                    },
                    Field::Username => identity.map_or_else(String::new, |i| guard(&i.username)),
                    Field::Domain => identity.map_or_else(String::new, |i| guard(&i.domain)),
                    Field::Auth => identity.map_or_else(String::new, |i| auth_str(i.auth).into()),
                    Field::KeyPath => identity
                        .and_then(|i| i.key_path.as_ref())
                        .map_or_else(String::new, |p| guard(&p.to_string_lossy())),
                    Field::Password => {
                        let secret = match identity {
                            Some(_) => {
                                self.secret(Owner::Session(session.id), SecretKind::Password)?
                            }
                            None => None,
                        };
                        report.passwords += usize::from(secret.is_some());
                        // Passwords are written verbatim: other tools must read them as they are.
                        secret.map_or_else(String::new, |s| s.expose().to_owned())
                    }
                    Field::JumpHost => match data.jump_id {
                        Some(jump) => {
                            let target = self.session(jump)?.data;
                            let mut path = self.folder_path(target.folder_id)?;
                            path.push(target.name);
                            guard(&join_path(path.iter().map(String::as_str)))
                        }
                        None => String::new(),
                    },
                    Field::Tags => guard(&data.tags.join(";")),
                    Field::Notes => guard(&data.notes),
                    Field::Favorite => data.favorite.to_string(),
                };
                record.push(Zeroizing::new(value));
            }
            out.write_record(record.iter().map(|v| v.as_bytes()))
                .map_err(write_error)?;
        }
        out.flush()?;
        Ok(report)
    }

    /// Exports to a file readable by the owner only (on Unix), replacing it atomically.
    pub fn export_csv_file(
        &self,
        path: &Path,
        passwords: ExportPasswords<'_>,
    ) -> Result<ExportReport> {
        let mut buffer = Zeroizing::new(Vec::new());
        let report = self.export_csv(&mut *buffer, passwords)?;
        crate::db::write_private_file(&crate::expand_home(path), &buffer)?;
        Ok(report)
    }
}

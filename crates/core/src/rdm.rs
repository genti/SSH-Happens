//! Import from Remote Desktop Manager: a `.rdm` (XML) export, a CSV export, or both.
//!
//! The XML file has the structure and the links between sessions and shared credentials, but
//! its passwords are encrypted by Remote Desktop Manager and are not read. The CSV export
//! has them in clear text.

use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

use zeroize::Zeroizing;

use crate::{
    Credentials, Database, Error, Id, Identity, Owner, Protocol, Result, Secret, SecretKind,
    SessionData, error::invalid, expand_home, transfer::read_limited,
};

const MAX_BYTES: u64 = 20 * 1024 * 1024;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RdmReport {
    pub created: usize,
    /// Already present in the same folder.
    pub skipped: usize,
    /// Shared credentials turned into profiles.
    pub profiles: usize,
    pub passwords: usize,
    pub warnings: Vec<String>,
}

#[derive(Default)]
struct Entry {
    id: String,
    name: String,
    group: String,
    kind: Kind,
    host: String,
    port: Option<u16>,
    username: String,
    domain: String,
    password: Secret,
    /// Id of the entry that holds the credentials.
    credential: String,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    #[default]
    Other,
    Folder,
    Ssh,
    Rdp,
    Credential,
}

/// Names used by the XML export and by the CSV export.
pub(crate) fn kind(text: &str) -> Kind {
    let text = text.to_ascii_lowercase();
    if text == "group" {
        Kind::Folder
    } else if text.starts_with("ssh") {
        Kind::Ssh
    } else if text.starts_with("rdp") {
        Kind::Rdp
    } else if text.starts_with("credential") {
        Kind::Credential
    } else {
        Kind::Other
    }
}

fn parse_xml(text: &str) -> Result<Vec<Entry>> {
    // DTDs are refused by the parser: no entity expansion.
    let document = roxmltree::Document::parse(text)
        .map_err(|_| invalid("the .rdm file is not readable XML (is it password protected?)"))?;
    if !document.root_element().has_tag_name("RDMExport") {
        return Err(invalid("the file is not a Remote Desktop Manager export"));
    }
    let entries = document
        .descendants()
        .filter(|n| n.has_tag_name("Connection"))
        .map(|node| {
            // First text of the element reached by following `path`.
            let text = |path: &[&str]| {
                path.iter()
                    .try_fold(node, |n, tag| n.children().find(|c| c.has_tag_name(*tag)))
                    .and_then(|n| n.text())
                    .unwrap_or_default()
                    .trim()
                    .to_owned()
            };
            let anywhere = |tag: &str| {
                node.descendants()
                    .filter(|n| n.has_tag_name(tag))
                    .find_map(|n| n.text())
                    .unwrap_or_default()
                    .trim()
                    .to_owned()
            };
            let kind = kind(&text(&["ConnectionType"]));
            let (mut host, mut port) = match kind {
                Kind::Ssh => (
                    text(&["Terminal", "Host"]),
                    text(&["Terminal", "HostPort"]).parse().ok(),
                ),
                _ => (text(&["Url"]), None),
            };
            if let Some((name, number)) = host.split_once(':')
                && let Ok(number) = number.parse()
            {
                (host, port) = (name.to_owned(), Some(number));
            }
            Entry {
                id: text(&["ID"]),
                name: text(&["Name"]),
                group: text(&["Group"]),
                kind,
                host,
                port,
                username: anywhere("UserName"),
                domain: anywhere("Domain"),
                password: Secret::default(),
                credential: text(&["CredentialConnectionID"]),
            }
        })
        .collect();
    Ok(entries)
}

fn parse_csv(data: &[u8]) -> Result<Vec<Entry>> {
    let mut reader = csv::Reader::from_reader(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data));
    let unreadable = || invalid("Remote Desktop Manager CSV cannot be read");
    let headers = reader.headers().map_err(|_| unreadable())?.clone();
    let column = |name: &str| headers.iter().position(|h| h.eq_ignore_ascii_case(name));
    if column("ConnectionType").is_none() || column("Name").is_none() {
        return Err(invalid(
            "the CSV lacks the Remote Desktop Manager columns (ConnectionType, Name)",
        ));
    }
    let columns = [
        "ConnectionType",
        "Name",
        "Group",
        "Host",
        "Port",
        "CredentialUserName",
        "CredentialDomain",
        "CredentialPassword",
    ]
    .map(column);
    reader
        .records()
        .map(|record| {
            let record = record.map_err(|_| unreadable())?;
            let cell = |i: usize| columns[i].and_then(|c| record.get(c)).unwrap_or_default();
            Ok(Entry {
                kind: kind(cell(0)),
                name: cell(1).trim().to_owned(),
                group: cell(2).trim().to_owned(),
                host: cell(3).trim().to_owned(),
                port: cell(4).trim().parse().ok(),
                username: cell(5).trim().to_owned(),
                domain: cell(6).trim().to_owned(),
                password: Secret::new(cell(7)),
                ..Default::default()
            })
        })
        .collect()
}

/// Adds to the XML entries what only the CSV knows.
fn merge(entries: &mut [Entry], csv: Vec<Entry>, warnings: &mut Vec<String>) {
    let key = |e: &Entry| (e.group.to_lowercase(), e.name.to_lowercase());
    let mut by_key: HashMap<_, Vec<Entry>> = HashMap::new();
    for row in csv {
        by_key.entry(key(&row)).or_default().push(row);
    }
    for entry in entries.iter_mut().filter(|e| e.kind != Kind::Folder) {
        match by_key.get_mut(&key(entry)).map(Vec::as_mut_slice) {
            Some([row]) => {
                if entry.host.is_empty() {
                    entry.host = std::mem::take(&mut row.host);
                }
                entry.port = entry.port.or(row.port);
                if entry.username.is_empty() {
                    entry.username = std::mem::take(&mut row.username);
                }
                if entry.domain.is_empty() {
                    entry.domain = std::mem::take(&mut row.domain);
                }
                entry.password = std::mem::take(&mut row.password);
            }
            Some(_) => warnings.push(format!(
                "{}: several entries with the same name in the CSV, password not imported",
                entry.name
            )),
            None => {}
        }
    }
}

impl Database {
    /// `file` is a `.rdm` or a CSV export; `csv` optionally adds the passwords to a `.rdm`.
    /// With `dry_run` nothing is saved.
    pub fn import_rdm(
        &mut self,
        file: &Path,
        csv: Option<&Path>,
        dry_run: bool,
    ) -> Result<RdmReport> {
        let read = |path: &Path| -> Result<Zeroizing<Vec<u8>>> {
            Ok(Zeroizing::new(read_limited(&expand_home(path), MAX_BYTES)?))
        };
        let mut report = RdmReport::default();
        let data = read(file)?;
        let start = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data);
        let entries = if start.trim_ascii_start().starts_with(b"<") {
            let text = std::str::from_utf8(start).map_err(|_| invalid("the file is not UTF-8"))?;
            let mut entries = parse_xml(text)?;
            if let Some(csv) = csv {
                merge(&mut entries, parse_csv(&read(csv)?)?, &mut report.warnings);
            }
            entries
        } else {
            parse_csv(&data)?
        };
        if entries.iter().any(|e| !e.password.is_empty()) && !self.is_unlocked() {
            return Err(Error::Locked);
        }
        self.conn.execute_batch("SAVEPOINT rdm")?;
        let result = self.save_rdm(&entries, &mut report);
        self.conn.execute_batch(if dry_run || result.is_err() {
            "ROLLBACK TO rdm; RELEASE rdm"
        } else {
            "RELEASE rdm"
        })?;
        result.map(|()| report)
    }

    /// Creates the folders of a `A\B\C` path.
    fn rdm_folder(&mut self, group: &str) -> Result<Option<Id>> {
        let mut folder = None;
        for part in group.split('\\').map(str::trim).filter(|p| !p.is_empty()) {
            folder = Some(match self.child_folder(folder, part)? {
                Some(f) => f.id,
                None => self.create_folder(folder, part)?,
            });
        }
        Ok(folder)
    }

    /// The profile for a shared credential, created on first use.
    fn rdm_profile(&mut self, entry: &Entry, report: &mut RdmReport) -> Result<Id> {
        let identity = Identity {
            username: entry.username.clone(),
            domain: entry.domain.clone(),
            ..Default::default()
        };
        let base = if entry.name.is_empty() {
            "credenziali"
        } else {
            &entry.name
        };
        let mut name = base.to_owned();
        for n in 2.. {
            match self
                .profiles()?
                .into_iter()
                .find(|p| p.name.eq_ignore_ascii_case(&name))
            {
                // Same name and account: it is the one imported before.
                Some(p) if p.identity == identity => return Ok(p.id),
                Some(_) => name = format!("{base} ({n})"),
                None => break,
            }
        }
        let id = self.create_profile(&name, &identity)?;
        report.profiles += 1;
        if !entry.password.is_empty() {
            self.set_secret(Owner::Profile(id), SecretKind::Password, &entry.password)?;
            report.passwords += 1;
        }
        Ok(id)
    }

    fn save_rdm(&mut self, entries: &[Entry], report: &mut RdmReport) -> Result<()> {
        let credentials: HashMap<&str, &Entry> = entries
            .iter()
            .filter(|e| !e.id.is_empty())
            .map(|e| (e.id.as_str(), e))
            .collect();
        let mut missing = 0;
        let mut unsupported = HashSet::new();
        for entry in entries {
            let protocol = match entry.kind {
                Kind::Folder => {
                    self.rdm_folder(&entry.group)?;
                    continue;
                }
                Kind::Ssh => Protocol::Ssh,
                Kind::Rdp => Protocol::Rdp,
                Kind::Credential => continue,
                Kind::Other => {
                    unsupported.insert(entry.name.clone());
                    continue;
                }
            };
            let folder = self.rdm_folder(&entry.group)?;
            let exists = self.sessions()?.iter().any(|s| {
                s.data.folder_id == folder && s.data.name.eq_ignore_ascii_case(&entry.name)
            });
            if exists {
                report.skipped += 1;
                continue;
            }
            let mut data = SessionData::new(entry.name.clone(), protocol, entry.host.clone());
            data.folder_id = folder;
            if let Some(port) = entry.port.filter(|p| *p > 0) {
                data.port = port;
            }
            let shared = credentials.get(entry.credential.as_str());
            data.credentials = match shared {
                Some(shared) => Credentials::Profile(self.rdm_profile(shared, report)?),
                None if !entry.username.is_empty() || !entry.password.is_empty() => {
                    Credentials::Custom(Identity {
                        username: entry.username.clone(),
                        domain: entry.domain.clone(),
                        ..Default::default()
                    })
                }
                None => {
                    missing += usize::from(!entry.credential.is_empty());
                    Credentials::Inherit
                }
            };
            match self.create_session(&data) {
                Ok(id) => {
                    report.created += 1;
                    if matches!(data.credentials, Credentials::Custom(_))
                        && !entry.password.is_empty()
                    {
                        self.set_secret(Owner::Session(id), SecretKind::Password, &entry.password)?;
                        report.passwords += 1;
                    }
                }
                Err(e @ Error::Invalid(_)) => {
                    report.warnings.push(format!("{}: {e}", entry.name));
                }
                Err(e) => return Err(e),
            }
        }
        if missing > 0 {
            report.warnings.push(format!(
                "{missing} sessions use credentials that are not in the export: \
                 include those entries or assign a profile"
            ));
        }
        if !unsupported.is_empty() {
            report.warnings.push(format!(
                "{} entries of unsupported types ignored",
                unsupported.len()
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<RDMExport><Connections>
 <Connection><ConnectionType>Group</ConnectionType><Group>Clienti\Acme</Group><ID>g</ID><Name>Acme</Name></Connection>
 <Connection><ConnectionType>Credential</ConnectionType><ID>c1</ID><Name>root acme</Name>
  <Credentials><UserName>root</UserName></Credentials></Connection>
 <Connection><ConnectionType>SSHShell</ConnectionType><ID>s1</ID><Name>web</Name><Group>Clienti\Acme</Group>
  <CredentialConnectionID>c1</CredentialConnectionID>
  <Terminal><Host>10.0.0.1</Host><HostPort>2222</HostPort></Terminal></Connection>
 <Connection><ConnectionType>SSHShell</ConnectionType><ID>s2</ID><Name>db</Name><Group>Clienti\Acme</Group>
  <CredentialConnectionID>altrove</CredentialConnectionID><Terminal><Host>10.0.0.2</Host></Terminal></Connection>
 <Connection><ConnectionType>RDPConfigured</ConnectionType><ID>r1</ID><Name>dc</Name><Group>Clienti</Group>
  <Url>dc.example.com:3390</Url><RDP><UserName>admin</UserName><SafePassword>cifrata</SafePassword></RDP></Connection>
</Connections></RDMExport>"#;

    const CSV: &str = "ConnectionType,Name,Group,Host,Port,CredentialUserName,CredentialPassword\n\
        RDP (Microsoft Remote Desktop),dc,Clienti,dc.example.com,3390,admin,rdp-pw\n\
        Credential,root acme,,,,root,ssh-pw\n\
        SSH terminal,web,Clienti\\Acme,10.0.0.1,2222,,\n";

    fn files() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let (rdm, csv) = (dir.path().join("a.rdm"), dir.path().join("a.csv"));
        std::fs::write(&rdm, XML).unwrap();
        std::fs::write(&csv, CSV).unwrap();
        (dir, rdm, csv)
    }

    fn password(db: &Database, owner: Owner) -> String {
        let secret = db.secret(owner, SecretKind::Password).unwrap().unwrap();
        secret.expose().to_owned()
    }

    #[test]
    fn folders_shared_credentials_and_passwords() {
        let (_dir, rdm, csv) = files();
        let mut db = Database::open_in_memory().unwrap();
        db.create_vault(&Secret::new("master password")).unwrap();
        let preview = db.import_rdm(&rdm, Some(&csv), true).unwrap();
        assert!(db.sessions().unwrap().is_empty() && db.profiles().unwrap().is_empty());
        let report = db.import_rdm(&rdm, Some(&csv), false).unwrap();
        assert_eq!(preview, report);
        assert_eq!(
            (report.created, report.profiles, report.passwords),
            (3, 1, 2)
        );
        assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);

        let sessions = db.sessions().unwrap();
        let by_name = |n: &str| sessions.iter().find(|s| s.data.name == n).unwrap();
        let web = by_name("web");
        assert_eq!(
            db.folder_path(web.data.folder_id).unwrap(),
            ["Clienti", "Acme"]
        );
        assert_eq!((web.data.host.as_str(), web.data.port), ("10.0.0.1", 2222));
        let resolved = db.resolve_identity(web.id).unwrap().unwrap();
        assert_eq!(resolved.identity.username, "root");
        assert_eq!(password(&db, resolved.owner), "ssh-pw");
        let dc = by_name("dc");
        assert_eq!(
            (dc.data.host.as_str(), dc.data.port),
            ("dc.example.com", 3390)
        );
        assert_eq!(password(&db, Owner::Session(dc.id)), "rdp-pw");
        assert_eq!(by_name("db").data.credentials, Credentials::Inherit);

        let again = db.import_rdm(&rdm, Some(&csv), false).unwrap();
        assert_eq!((again.created, again.skipped, again.profiles), (0, 3, 0));
    }

    #[test]
    fn csv_alone_and_locked_vault() {
        let (_dir, rdm, csv) = files();
        let mut db = Database::open_in_memory().unwrap();
        assert!(matches!(
            db.import_rdm(&csv, None, false),
            Err(Error::Locked)
        ));
        // Without passwords no vault is needed.
        assert_eq!(db.import_rdm(&rdm, None, false).unwrap().created, 3);
        db.create_vault(&Secret::new("master password")).unwrap();
        let mut other = Database::open_in_memory().unwrap();
        other.create_vault(&Secret::new("master password")).unwrap();
        let report = other.import_rdm(&csv, None, false).unwrap();
        assert_eq!((report.created, report.passwords), (2, 1));
    }
}

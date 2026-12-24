//! VPN profiles: which client to run, on this computer, before reaching some sessions. They
//! stay in this database and are never synchronised, like saved commands.

use std::collections::HashMap;

use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::{Database, Error, Id, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VpnKind {
    OpenFortiVpn,
    NetExtender,
    NetworkManager,
    WireGuard,
    Custom,
}

impl VpnKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::OpenFortiVpn => "openfortivpn",
            Self::NetExtender => "netextender",
            Self::NetworkManager => "networkmanager",
            Self::WireGuard => "wireguard",
            Self::Custom => "custom",
        }
    }

    fn parse(text: &str) -> Self {
        match text {
            "openfortivpn" => Self::OpenFortiVpn,
            "netextender" => Self::NetExtender,
            "networkmanager" => Self::NetworkManager,
            "wireguard" => Self::WireGuard,
            _ => Self::Custom,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vpn {
    /// Zero for one not yet saved.
    #[serde(default)]
    pub id: Id,
    pub name: String,
    pub kind: VpnKind,
    /// Server, connection name or configuration, depending on the kind.
    pub target: String,
    /// More arguments for the client.
    pub options: String,
    /// Replaces the command built from the fields above.
    pub command: String,
    /// Replaces the command that disconnects.
    pub down: String,
    /// `host:port` that answers only with the VPN up; empty uses the session's own address.
    pub probe: String,
    /// Credential profile giving user name and password.
    pub profile_id: Option<Id>,
}

/// Splits a command line into program and arguments, honouring quotes and backslashes. No
/// shell is involved, so `;`, `|` and `$` are ordinary characters.
pub fn split_command(line: &str) -> Result<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match (c, quote) {
            (_, _) if c.is_control() => {
                return Err(Error::Invalid("the command must fit on one line".into()));
            }
            ('\'' | '"', None) => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (_, Some(q)) if c == q => quote = None,
            ('\\', None | Some('"')) => word.get_or_insert_default().extend(chars.next()),
            (' ', None) => words.extend(word.take()),
            _ => word.get_or_insert_default().push(c),
        }
    }
    if quote.is_some() {
        return Err(Error::Invalid("unclosed quotes".into()));
    }
    words.extend(word);
    Ok(words)
}

/// Writes a value as one word for [`split_command`].
fn quoted(value: &str) -> String {
    let plain = !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_alphanumeric() || "-_./:@%+=,".contains(c));
    if plain {
        value.to_owned()
    } else {
        format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

/// Arguments are visible to every process: no password or one-time code goes there.
fn refuse_secrets(words: &[String]) -> Result<()> {
    let program = words.iter().map(String::as_str);
    let short_is_secret = program.clone().any(|w| {
        matches!(
            w.rsplit('/').next(),
            Some("openfortivpn" | "nxcli" | "netExtender")
        )
    });
    let found = program.into_iter().any(|w| {
        let name = w.split('=').next().unwrap_or(w);
        matches!(name, "--password" | "--otp")
            || short_is_secret
                && (w.starts_with("-p") && !w.starts_with("--") || w.starts_with("-o"))
    });
    if found {
        return Err(Error::Invalid(
            "do not put passwords or codes in the command: every process would see them. The client asks for them".into(),
        ));
    }
    Ok(())
}

impl Vpn {
    /// The command that connects.
    pub fn up_command(&self, username: &str) -> String {
        if !self.command.trim().is_empty() {
            return self.command.trim().to_owned();
        }
        if self.target.trim().is_empty() {
            return String::new();
        }
        let target = quoted(self.target.trim());
        let base = match self.kind {
            VpnKind::OpenFortiVpn if username.is_empty() => format!("sudo openfortivpn {target}"),
            VpnKind::OpenFortiVpn => {
                format!("sudo openfortivpn {target} -u {}", quoted(username))
            }
            VpnKind::NetExtender => format!("nxcli connect {target}"),
            VpnKind::NetworkManager => format!("nmcli --ask connection up {target}"),
            VpnKind::WireGuard => format!("sudo wg-quick up {target}"),
            VpnKind::Custom => return String::new(),
        };
        format!("{base} {}", self.options.trim())
            .trim_end()
            .to_owned()
    }

    /// The command that disconnects; empty when stopping the client is enough.
    pub fn down_command(&self) -> String {
        if !self.down.trim().is_empty() {
            return self.down.trim().to_owned();
        }
        let target = quoted(self.target.trim());
        match self.kind {
            VpnKind::NetExtender => format!("nxcli disconnect {target}"),
            VpnKind::NetworkManager => format!("nmcli connection down {target}"),
            VpnKind::WireGuard => format!("sudo wg-quick down {target}"),
            VpnKind::OpenFortiVpn | VpnKind::Custom => String::new(),
        }
    }

    fn check(&self) -> Result<()> {
        let target = self.target.trim();
        if self.command.trim().is_empty() {
            if self.kind == VpnKind::Custom {
                return Err(Error::Invalid("write the command that connects".into()));
            }
            if target.is_empty() {
                return Err(Error::Invalid(
                    "give the server, connection or configuration".into(),
                ));
            }
            if target.starts_with('-') {
                return Err(Error::Invalid(
                    "the first field cannot start with “-”".into(),
                ));
            }
        }
        for line in [self.up_command(""), self.down_command()] {
            refuse_secrets(&split_command(&line)?)?;
        }
        let probe = self.probe.trim();
        if !probe.is_empty() && self.probe_address().is_none() {
            return Err(Error::Invalid("the test address is host:port".into()));
        }
        Ok(())
    }

    pub fn probe_address(&self) -> Option<(String, u16)> {
        let (host, port) = self.probe.trim().rsplit_once(':')?;
        let port = port.parse().ok().filter(|p| *p != 0)?;
        (!host.is_empty()).then(|| (host.to_owned(), port))
    }
}

const SELECT: &str = "SELECT id, name, kind, target, options, command, down, probe, profile_id \
                      FROM vpn_profiles";

fn row(r: &Row<'_>) -> rusqlite::Result<Vpn> {
    Ok(Vpn {
        id: r.get(0)?,
        name: r.get(1)?,
        kind: VpnKind::parse(&r.get::<_, String>(2)?),
        target: r.get(3)?,
        options: r.get(4)?,
        command: r.get(5)?,
        down: r.get(6)?,
        probe: r.get(7)?,
        profile_id: r.get(8)?,
    })
}

impl Database {
    pub fn vpns(&self) -> Result<Vec<Vpn>> {
        let mut stmt = self
            .conn
            .prepare(&format!("{SELECT} ORDER BY lower(name), id"))?;
        let found = stmt.query_map([], row)?.collect::<rusqlite::Result<_>>()?;
        Ok(found)
    }

    pub fn vpn(&self, id: Id) -> Result<Vpn> {
        self.conn
            .query_row(&format!("{SELECT} WHERE id = ?1"), [id], row)
            .optional()?
            .ok_or_else(|| Error::Invalid("the VPN no longer exists".into()))
    }

    /// The user name the VPN takes from its credential profile; empty without one.
    pub fn vpn_username(&self, vpn: &Vpn) -> Result<String> {
        Ok(match vpn.profile_id {
            Some(id) => self.profile(id)?.identity.username,
            None => String::new(),
        })
    }

    /// Creates a VPN profile, or replaces the one with the same id.
    pub fn save_vpn(&mut self, vpn: &Vpn) -> Result<Id> {
        vpn.check()?;
        let name = Some(vpn.name.trim())
            .filter(|n| !n.is_empty())
            .ok_or_else(|| Error::Invalid("give the VPN a name".into()))?;
        let values = params![
            name,
            vpn.kind.as_str(),
            vpn.target.trim(),
            vpn.options.trim(),
            vpn.command.trim(),
            vpn.down.trim(),
            vpn.probe.trim(),
            vpn.profile_id,
        ];
        if vpn.id == 0 {
            self.conn.execute(
                "INSERT INTO vpn_profiles (name, kind, target, options, command, down, probe, profile_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                values,
            )?;
            return Ok(self.conn.last_insert_rowid());
        }
        self.vpn(vpn.id)?;
        self.conn.execute(
            &format!(
                "UPDATE vpn_profiles SET name = ?1, kind = ?2, target = ?3, options = ?4,
                 command = ?5, down = ?6, probe = ?7, profile_id = ?8 WHERE id = {}",
                vpn.id
            ),
            values,
        )?;
        Ok(vpn.id)
    }

    pub fn delete_vpn(&mut self, id: Id) -> Result<()> {
        self.conn
            .execute("DELETE FROM vpn_profiles WHERE id = ?1", [id])?;
        Ok(())
    }

    fn links(&self, sql: &str) -> Result<HashMap<Id, Id>> {
        let mut stmt = self.conn.prepare(sql)?;
        let found = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(found)
    }

    /// VPN by folder.
    pub fn folder_vpns(&self) -> Result<HashMap<Id, Id>> {
        self.links("SELECT folder_id, vpn_id FROM vpn_folders")
    }

    /// VPN by session, for those with their own.
    pub fn session_vpns(&self) -> Result<HashMap<Id, Id>> {
        self.links("SELECT session_id, vpn_id FROM vpn_sessions")
    }

    pub fn set_folder_vpn(&mut self, folder: Id, vpn: Option<Id>) -> Result<()> {
        match vpn {
            Some(vpn) => self.conn.execute(
                "INSERT INTO vpn_folders VALUES (?1, ?2)
                 ON CONFLICT (folder_id) DO UPDATE SET vpn_id = excluded.vpn_id",
                [folder, vpn],
            )?,
            None => self
                .conn
                .execute("DELETE FROM vpn_folders WHERE folder_id = ?1", [folder])?,
        };
        Ok(())
    }

    pub fn set_session_vpn(&mut self, session: Id, vpn: Option<Id>) -> Result<()> {
        match vpn {
            Some(vpn) => self.conn.execute(
                "INSERT INTO vpn_sessions VALUES (?1, ?2)
                 ON CONFLICT (session_id) DO UPDATE SET vpn_id = excluded.vpn_id",
                [session, vpn],
            )?,
            None => self
                .conn
                .execute("DELETE FROM vpn_sessions WHERE session_id = ?1", [session])?,
        };
        Ok(())
    }

    /// The session's own VPN, or the one of its nearest folder.
    pub fn vpn_for_session(&self, session: Id) -> Result<Option<Vpn>> {
        if let Some(id) = self.session_vpns()?.get(&session) {
            return self.vpn(*id).map(Some);
        }
        let links = self.folder_vpns()?;
        let parents: HashMap<Id, Option<Id>> = self
            .folders()?
            .into_iter()
            .map(|f| (f.id, f.parent_id))
            .collect();
        let mut folder = self.session(session)?.data.folder_id;
        // Bounded: a damaged database must not loop.
        for _ in 0..=parents.len() {
            let Some(id) = folder else { break };
            if let Some(vpn) = links.get(&id) {
                return self.vpn(*vpn).map(Some);
            }
            folder = parents.get(&id).copied().flatten();
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vpn(kind: VpnKind, target: &str) -> Vpn {
        Vpn {
            id: 0,
            name: "ufficio".into(),
            kind,
            target: target.into(),
            options: String::new(),
            command: String::new(),
            down: String::new(),
            probe: String::new(),
            profile_id: None,
        }
    }

    #[test]
    fn commands_are_built_from_the_fields() {
        let forti = vpn(VpnKind::OpenFortiVpn, "vpn.example.test:443");
        assert_eq!(
            forti.up_command("mario rossi"),
            "sudo openfortivpn vpn.example.test:443 -u \"mario rossi\""
        );
        assert_eq!(forti.down_command(), "");
        let wg = vpn(VpnKind::WireGuard, "wg0");
        assert_eq!(wg.up_command(""), "sudo wg-quick up wg0");
        assert_eq!(wg.down_command(), "sudo wg-quick down wg0");
    }

    #[test]
    fn words_are_split_without_a_shell() {
        assert_eq!(
            split_command(r#"a "b c" 'd;e' f\ g """#).unwrap(),
            ["a", "b c", "d;e", "f g", ""]
        );
        assert!(split_command("a \"b").is_err());
        let odd = "x\"y\\z w";
        assert_eq!(split_command(&quoted(odd)).unwrap(), [odd]);
    }

    #[test]
    fn secrets_are_not_accepted_in_a_command() {
        let mut db = Database::open_in_memory().unwrap();
        for command in [
            "sudo openfortivpn h -p secret",
            "sudo /usr/bin/openfortivpn h --otp=123456",
            "nxcli connect x -psecret",
            "client --password secret",
        ] {
            let mut bad = vpn(VpnKind::Custom, "");
            bad.command = command.into();
            assert!(db.save_vpn(&bad).is_err(), "{command}");
        }
        assert!(db.save_vpn(&vpn(VpnKind::OpenFortiVpn, "-x")).is_err());
        let mut fine = vpn(VpnKind::Custom, "");
        fine.command = "ssh -p 2222 gateway".into();
        db.save_vpn(&fine).unwrap();
    }

    #[test]
    fn a_session_takes_the_vpn_of_its_nearest_folder() {
        let mut db = Database::open_in_memory().unwrap();
        let outer = db.create_folder(None, "clienti").unwrap();
        let inner = db.create_folder(Some(outer), "acme").unwrap();
        let session = db
            .create_session(&crate::SessionData {
                folder_id: Some(inner),
                ..crate::SessionData::new("web", crate::Protocol::Ssh, "10.0.0.1")
            })
            .unwrap();
        let a = db.save_vpn(&vpn(VpnKind::WireGuard, "a")).unwrap();
        let b = db.save_vpn(&vpn(VpnKind::WireGuard, "b")).unwrap();
        assert_eq!(db.vpn_for_session(session).unwrap(), None);
        db.set_folder_vpn(outer, Some(a)).unwrap();
        assert_eq!(db.vpn_for_session(session).unwrap().unwrap().id, a);
        db.set_folder_vpn(inner, Some(b)).unwrap();
        assert_eq!(db.vpn_for_session(session).unwrap().unwrap().id, b);
        db.set_session_vpn(session, Some(a)).unwrap();
        assert_eq!(db.vpn_for_session(session).unwrap().unwrap().id, a);
        db.delete_vpn(a).unwrap();
        assert_eq!(db.vpn_for_session(session).unwrap().unwrap().id, b);
    }
}

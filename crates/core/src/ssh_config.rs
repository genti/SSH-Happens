//! Import of OpenSSH client configuration (`~/.ssh/config`).

use std::{collections::HashMap, io::BufReader, path::Path};

use ssh2_config::{ForwardDestination, ForwardListen, ParseRule, SshConfig};

use crate::{
    AuthMethod, Credentials, Database, Forward, ForwardKind, Id, Identity, Protocol, Result,
    SessionData, error::invalid,
};

pub const IMPORT_FOLDER: &str = "ssh config";

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SshImportReport {
    pub created: usize,
    pub skipped: usize,
    pub warnings: Vec<String>,
}

fn listen(value: &ForwardListen) -> Option<(String, u16)> {
    match value {
        ForwardListen::Port(port) => Some(("127.0.0.1".into(), *port)),
        ForwardListen::Host { host, port } => Some((host.clone(), *port)),
        ForwardListen::UnixSocket(_) => None,
    }
}

fn forward(
    kind: ForwardKind,
    from: &ForwardListen,
    to: Option<&ForwardDestination>,
) -> Option<Forward> {
    let (bind_host, bind_port) = listen(from)?;
    let (dest_host, dest_port) = match to {
        Some(ForwardDestination::Host { host, port }) => (host.clone(), *port),
        Some(ForwardDestination::UnixSocket(_)) => return None,
        None if kind == ForwardKind::Dynamic => (String::new(), 0),
        None => return None,
    };
    Some(Forward {
        kind,
        bind_host,
        bind_port,
        dest_host,
        dest_port,
    })
}

impl Database {
    /// Imports every `Host` alias without wildcards into the folder [`IMPORT_FOLDER`].
    /// Aliases already present there are skipped.
    pub fn import_ssh_config(&mut self, path: &Path) -> Result<SshImportReport> {
        let file = std::fs::File::open(crate::expand_home(path))?;
        let config = SshConfig::default()
            .parse(&mut BufReader::new(file), ParseRule::ALLOW_UNKNOWN_FIELDS)
            .map_err(|_| invalid("SSH configuration file cannot be read"))?;
        let aliases: Vec<String> = config
            .get_hosts()
            .iter()
            .filter(|h| h.criteria.is_none())
            .flat_map(|h| &h.pattern)
            .filter(|c| !c.negated && !c.pattern.contains(['*', '?']))
            .map(|c| c.pattern.clone())
            .collect();
        self.atomic(|db| {
            let folder = match db.child_folder(None, IMPORT_FOLDER)? {
                Some(f) => f.id,
                None => db.create_folder(None, IMPORT_FOLDER)?,
            };
            let mut report = SshImportReport::default();
            let mut ids: HashMap<String, Id> = db
                .sessions()?
                .into_iter()
                .filter(|s| s.data.folder_id == Some(folder))
                .map(|s| (s.data.name, s.id))
                .collect();
            let mut jumps = Vec::new();
            for alias in &aliases {
                if ids.contains_key(alias) {
                    report.skipped += 1;
                    continue;
                }
                let params = config.query(alias);
                let host = params
                    .host_name
                    .as_deref()
                    .unwrap_or(alias)
                    .replace("%h", alias);
                let mut data = SessionData::new(alias.clone(), Protocol::Ssh, host);
                data.folder_id = Some(folder);
                data.port = params.port.unwrap_or(22);
                let key = params
                    .identity_file
                    .as_ref()
                    .and_then(|f| f.first())
                    .cloned();
                if key.is_some() || params.user.is_some() {
                    data.credentials = Credentials::Custom(Identity {
                        username: params.user.clone().unwrap_or_default(),
                        domain: String::new(),
                        auth: if key.is_some() {
                            AuthMethod::KeyFile
                        } else {
                            AuthMethod::Agent
                        },
                        key_path: key,
                    });
                }
                data.forwards = params
                    .local_forward
                    .iter()
                    .filter_map(|f| forward(ForwardKind::Local, &f.listen, Some(&f.destination)))
                    .chain(params.remote_forward.iter().filter_map(|f| {
                        forward(ForwardKind::Remote, &f.listen, f.destination.as_ref())
                    }))
                    .chain(
                        params
                            .dynamic_forward
                            .iter()
                            .filter_map(|f| forward(ForwardKind::Dynamic, f, None)),
                    )
                    .collect();
                match db.create_session(&data) {
                    Ok(id) => {
                        report.created += 1;
                        ids.insert(alias.clone(), id);
                        if let Some(chain) = params.proxy_jump.clone() {
                            jumps.push((alias.clone(), id, chain));
                        }
                    }
                    Err(e) => report.warnings.push(format!("{alias}: {e}")),
                }
            }
            for (alias, id, chain) in jumps {
                // Only jumps that name another imported alias can be represented.
                match chain.as_slice() {
                    [one] if one.eq_ignore_ascii_case("none") => {}
                    [one] if ids.contains_key(one) => {
                        let mut data = db.session(id)?.data;
                        data.jump_id = ids.get(one).copied();
                        if let Err(e) = db.update_session(id, &data) {
                            report.warnings.push(format!("{alias}: {e}"));
                        }
                    }
                    _ => report.warnings.push(format!(
                        "{alias}: ProxyJump \"{}\" not imported (define it as a Host)",
                        chain.join(",")
                    )),
                }
            }
            Ok(report)
        })
    }
}

//! Everything needed to connect, read from the database before any network activity.

use std::path::PathBuf;

use sshh_core::{
    AuthMethod, Database, Forward, Id, KeePassFile, Owner, Protocol, Resolved, Secret, SecretKind,
    sync::SyncRoot,
};

use crate::{Error, Result};

#[derive(Debug)]
pub enum Auth {
    Password(Option<Secret>),
    KeyFile {
        path: PathBuf,
        passphrase: Option<Secret>,
    },
    StoredKey {
        pem: Secret,
        passphrase: Option<Secret>,
    },
    Agent,
    /// No identity configured: try the agent, then ask.
    Ask,
}

#[derive(Debug)]
pub struct Hop {
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub domain: String,
    pub auth: Auth,
}

#[derive(Debug)]
pub struct Plan {
    pub name: String,
    pub protocol: Protocol,
    /// Jump hosts first, the target last.
    pub hops: Vec<Hop>,
    pub forwards: Vec<Forward>,
}

impl Plan {
    /// A connection typed on the spot, kept nowhere: user and password are asked when needed.
    pub fn quick(protocol: Protocol, host: &str, port: u16, username: &str) -> Result<Self> {
        let host = host.trim();
        sshh_core::check_host(host)?;
        let username = Some(username.trim().to_owned()).filter(|u| !u.is_empty());
        Ok(Self {
            name: host.to_owned(),
            protocol,
            hops: vec![Hop {
                host: host.to_owned(),
                port: if port == 0 {
                    protocol.default_port()
                } else {
                    port
                },
                username,
                domain: String::new(),
                auth: Auth::Ask,
            }],
            forwards: Vec::new(),
        })
    }

    /// The server of a shared folder, reached with the profile chosen for it.
    pub fn for_sync(db: &Database, root: &SyncRoot) -> Result<Self> {
        let profile = db.profile(root.profile_id)?;
        let resolved = Resolved {
            identity: profile.identity,
            owner: Owner::Profile(profile.id),
        };
        Ok(Self {
            name: root.host.clone(),
            protocol: Protocol::Ssh,
            hops: vec![Hop {
                host: root.host.clone(),
                port: root.port,
                username: Some(resolved.identity.username.clone()).filter(|u| !u.is_empty()),
                domain: String::new(),
                auth: auth(db, Some(&resolved))?,
            }],
            forwards: Vec::new(),
        })
    }

    /// The chain a web session goes through; `None` when its page is loaded from here.
    pub fn through(db: &Database, page: Id, keepass: &[KeePassFile]) -> Result<Option<Self>> {
        let data = db.session(page)?.data;
        if db.needs_review(page)? {
            return Err(review(db, page)?);
        }
        data.jump_id
            .map(|jump| Self::prepare(db, jump, keepass))
            .transpose()
    }

    pub fn prepare(db: &Database, session: Id, keepass: &[KeePassFile]) -> Result<Self> {
        let target = db.session(session)?.data;
        if target.protocol == Protocol::Web {
            return Err(Error::Other(
                "web pages open in the application window (GUI)".into(),
            ));
        }
        let mut chain = vec![session];
        let mut next = target.jump_id;
        while let Some(id) = next {
            if chain.contains(&id) {
                return Err(Error::Other("the jump host chain forms a loop".into()));
            }
            chain.push(id);
            next = db.session(id)?.data.jump_id;
        }
        for &id in &chain {
            if db.needs_review(id)? {
                return Err(review(db, id)?);
            }
        }
        let hops = chain
            .into_iter()
            .rev()
            .map(|id| hop(db, id, keepass))
            .collect::<Result<_>>()?;
        Ok(Self {
            name: target.name,
            protocol: target.protocol,
            hops,
            forwards: target.forwards,
        })
    }
}

fn hop(db: &Database, id: Id, keepass: &[KeePassFile]) -> Result<Hop> {
    let data = db.session(id)?.data;
    let resolved = db.resolve_identity(id)?;
    // A link on the session wins over one on its profile.
    let mut link = db.keepass_link(Owner::Session(id))?;
    if link.is_none()
        && let Some(r) = &resolved
    {
        link = db.keepass_link(r.owner)?;
    }
    let entry =
        match &link {
            None => None,
            Some(link) => {
                let file = keepass
                    .iter()
                    .find(|f| f.path == link.path)
                    .ok_or_else(|| Error::KeePassLocked {
                        path: link.path.clone(),
                        keyfile: link.keyfile.clone(),
                    })?;
                Some(file.entry(&link.uuid).ok_or_else(|| {
                    Error::Other("the linked KeePass entry no longer exists".into())
                })?)
            }
        };
    let identity = resolved.as_ref().map(|r| &r.identity);
    let mut username = identity
        .map(|i| i.username.clone())
        .filter(|u| !u.is_empty());
    if username.is_none() {
        username = entry.map(|e| e.username.clone()).filter(|u| !u.is_empty());
    }
    let auth = match entry {
        Some(e) if identity.is_none_or(|i| i.auth == AuthMethod::Password) => {
            Auth::Password(Some(e.password.clone()))
        }
        _ => auth(db, resolved.as_ref())?,
    };
    Ok(Hop {
        host: data.host,
        port: data.port,
        username,
        domain: identity.map(|i| i.domain.clone()).unwrap_or_default(),
        auth,
    })
}

/// How to authenticate with an identity and the secrets of its owner.
fn auth(db: &Database, resolved: Option<&Resolved>) -> Result<Auth> {
    let Some(r) = resolved else {
        return Ok(Auth::Ask);
    };
    let secret = |kind| -> Result<Option<Secret>> {
        if db.has_secret(r.owner, kind)? {
            Ok(db.secret(r.owner, kind)?)
        } else {
            Ok(None)
        }
    };
    Ok(match r.identity.auth {
        AuthMethod::Password => Auth::Password(secret(SecretKind::Password)?),
        AuthMethod::KeyFile => Auth::KeyFile {
            path: r
                .identity
                .key_path
                .clone()
                .ok_or_else(|| Error::Other("the key path is missing".into()))?,
            passphrase: secret(SecretKind::KeyPassphrase)?,
        },
        AuthMethod::StoredKey => Auth::StoredKey {
            pem: secret(SecretKind::PrivateKey)?
                .ok_or_else(|| Error::Other("no key saved in the vault".into()))?,
            passphrase: secret(SecretKind::KeyPassphrase)?,
        },
        AuthMethod::Agent => Auth::Agent,
    })
}

/// What to show before using a session that sync changed, as the error that asks for it.
pub fn review(db: &Database, id: Id) -> Result<Error> {
    let data = db.session(id)?.data;
    // The address of a web page already says its port.
    let port = match data.protocol {
        Protocol::Web => String::new(),
        _ => format!(":{}", data.port),
    };
    let mut message = format!(
        "Sync changed where “{}” leads: now {}{port} ({})",
        data.name,
        data.host,
        data.protocol.as_str()
    );
    if let Some(jump) = data.jump_id {
        message += &format!(", through “{}”", db.session(jump)?.data.name);
    }
    if !data.forwards.is_empty() {
        message += &format!(
            ", with these forwards: {}",
            sshh_core::format_forwards(&data.forwards)
        );
    }
    Ok(Error::NeedsReview {
        session: id,
        message,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quick_connection_gets_the_usual_port_and_rejects_bad_hosts() {
        let plan = Plan::quick(Protocol::Rdp, " 10.0.0.1 ", 0, "").unwrap();
        let hop = &plan.hops[0];
        assert_eq!((hop.host.as_str(), hop.port), ("10.0.0.1", 3389));
        assert!(hop.username.is_none());
        for bad in ["", "-oProxyCommand=x", "a b"] {
            assert!(Plan::quick(Protocol::Ssh, bad, 22, "u").is_err(), "{bad}");
        }
    }
}

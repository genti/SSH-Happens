//! The part of synchronisation that reads and writes the local database.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::{OptionalExtension, params};

use super::{
    Content, Item, Merged, ROOT, Report, Snapshot, SyncRoot, decode, encode,
    group::{self, GroupKey},
    merge,
};
use crate::{
    AuthMethod, Credentials, Database, Error, Id, Identity, Owner, Result, Secret, SecretKind,
    Session, SessionData, check_host,
    crypto::{KdfParams, Key},
    error::invalid,
    sessions::check_address,
};

const SECRET_KINDS: [SecretKind; 3] = [
    SecretKind::Password,
    SecretKind::PrivateKey,
    SecretKind::KeyPassphrase,
];

/// Local identifiers of the entries in a snapshot.
#[derive(Default)]
struct Ids {
    folders: HashMap<String, Id>,
    sessions: HashMap<String, Id>,
    profiles: HashMap<String, Id>,
}

/// The local content of a shared folder.
struct Local {
    items: Snapshot,
    ids: Ids,
    private_jumps: Vec<String>,
    /// Entries with nothing to say about the profile: not a change to send.
    silent: HashSet<String>,
    /// Among them, those with a profile chosen on this computer: it is not replaced either.
    own: HashSet<String>,
}

fn new_uid() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| Error::Corrupted)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Gives an entry of `snapshot` the shared profile it has in `from`.
fn adopt_profile(snapshot: &mut Snapshot, from: &Snapshot, uid: &str) {
    if let Some(mut other) = from.get(uid).cloned()
        && let Some(item) = snapshot.get_mut(uid)
        && let Some(profile) = item.content.profile_mut()
    {
        *profile = other.content.profile_mut().and_then(|p| p.clone());
    }
}

/// Data from the server goes through the same rules as data typed by the user.
fn check(items: &Snapshot) -> Result<()> {
    for item in items.values() {
        if !matches!(item.content, Content::Root { .. }) && item.content.name().trim().is_empty() {
            return Err(invalid("the server holds an entry without a name"));
        }
        if let Content::Session {
            protocol,
            host,
            port,
            tags,
            ..
        } = &item.content
        {
            check_address(*protocol, host)?;
            if *port == 0 || tags.iter().any(|t| t.contains(';')) {
                return Err(invalid("the server holds an invalid session"));
            }
        }
    }
    Ok(())
}

impl Database {
    pub fn sync_roots(&self) -> Result<Vec<SyncRoot>> {
        let mut stmt = self
            .conn
            .prepare("SELECT folder_id, config FROM sync_roots ORDER BY folder_id")?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.iter()
            .map(|json| serde_json::from_str(json).map_err(|_| Error::Corrupted))
            .collect()
    }

    /// Shares a top folder. A different server or file starts from scratch.
    pub fn set_sync_root(&mut self, root: &SyncRoot) -> Result<()> {
        if self.folder(root.folder_id)?.parent_id.is_some() {
            return Err(invalid("only top folders can be synced"));
        }
        self.profile(root.profile_id)?;
        check_host(&root.host)?;
        if root.port == 0 || root.path.as_os_str().is_empty() {
            return Err(invalid("the server port and file path are required"));
        }
        let old = self
            .sync_roots()?
            .into_iter()
            .find(|r| r.folder_id == root.folder_id);
        let json = serde_json::to_string(root).map_err(|_| invalid("invalid path"))?;
        self.atomic(|db| {
            if old.is_some_and(|o| o.host != root.host || o.path != root.path) {
                db.forget_sync_state(root.folder_id)?;
            }
            db.conn.execute(
                "INSERT OR REPLACE INTO sync_roots (folder_id, config) VALUES (?1, ?2)",
                params![root.folder_id, json],
            )?;
            Ok(())
        })
    }

    /// Stops sharing. Nothing is deleted here or on the server.
    pub fn remove_sync_root(&mut self, folder: Id) -> Result<()> {
        self.atomic(|db| {
            db.forget_sync_state(folder)?;
            db.conn
                .execute("DELETE FROM sync_roots WHERE folder_id = ?1", [folder])?;
            Ok(())
        })
    }

    /// Profiles published with a shared folder.
    pub fn sync_shared_profiles(&self, root: Id) -> Result<Vec<Id>> {
        let mut stmt = self
            .conn
            .prepare("SELECT profile_id FROM sync_profiles WHERE root = ?1 ORDER BY 1")?;
        let ids = stmt
            .query_map([root], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(ids)
    }

    pub fn share_profiles(&mut self, root: Id, profiles: &[Id]) -> Result<()> {
        for &id in profiles {
            if self.profile(id)?.identity.auth == AuthMethod::KeyFile {
                return Err(invalid(
                    "a profile with a key file cannot be shared: the file is only on your computer",
                ));
            }
        }
        self.atomic(|db| {
            db.conn
                .execute("DELETE FROM sync_profiles WHERE root = ?1", [root])?;
            for &id in profiles {
                db.conn.execute(
                    "INSERT OR IGNORE INTO sync_profiles (root, profile_id) VALUES (?1, ?2)",
                    params![root, id],
                )?;
            }
            Ok(())
        })
    }

    /// The passphrase goes in the vault: it must be unlocked.
    pub fn set_group_passphrase(&mut self, root: Id, passphrase: &Secret) -> Result<()> {
        if passphrase.expose().chars().count() < super::MIN_PASSPHRASE_CHARS {
            return Err(invalid(format!(
                "the group passphrase must be at least {} characters",
                super::MIN_PASSPHRASE_CHARS
            )));
        }
        let sealed =
            self.seal_local(&format!("rsm:sync:{root}"), passphrase.expose().as_bytes())?;
        self.conn.execute(
            "INSERT OR REPLACE INTO sync_keys (root, data) VALUES (?1, ?2)",
            params![root, sealed],
        )?;
        Ok(())
    }

    pub fn has_group_passphrase(&self, root: Id) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM sync_keys WHERE root = ?1",
                [root],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    fn group_passphrase(&self, root: Id) -> Result<Option<Secret>> {
        let sealed: Option<Vec<u8>> = self
            .conn
            .query_row("SELECT data FROM sync_keys WHERE root = ?1", [root], |r| {
                r.get(0)
            })
            .optional()?;
        sealed
            .map(|data| {
                let plain = self.open_local(&format!("rsm:sync:{root}"), &data)?;
                let text = std::str::from_utf8(&plain).map_err(|_| Error::Corrupted)?;
                Ok(Secret::new(text))
            })
            .transpose()
    }

    /// The key for shared secrets, when this synchronisation needs one.
    fn group_key(
        &self,
        root: Id,
        remote: Option<&GroupKey>,
        kdf: KdfParams,
    ) -> Result<(Option<GroupKey>, Option<Key>)> {
        let passphrase = self.group_passphrase(root)?;
        if let Some(group) = remote {
            let passphrase = passphrase.ok_or_else(|| {
                invalid(
                    "this folder has shared logins: enter the group passphrase in Sync › Set up",
                )
            })?;
            let key = group.derive(&passphrase)?;
            return Ok((Some(group.clone()), Some(key)));
        }
        let secrets = self
            .sync_shared_profiles(root)?
            .into_iter()
            .try_fold(false, |any, id| {
                SECRET_KINDS.iter().try_fold(any, |any, &kind| {
                    Ok::<_, Error>(any || self.has_secret(Owner::Profile(id), kind)?)
                })
            })?;
        match passphrase {
            _ if !secrets => Ok((None, None)),
            Some(passphrase) => {
                let (group, key) = GroupKey::create(&passphrase, kdf)?;
                Ok((Some(group), Some(key)))
            }
            None => Err(invalid("sharing passwords requires a group passphrase")),
        }
    }

    /// Moves what a folder holds into a private top folder, so that it is not shared.
    pub fn set_aside(&mut self, folder: Id) -> Result<()> {
        let name = self.folder(folder)?.name;
        let folders: Vec<Id> = self
            .folders()?
            .into_iter()
            .filter(|f| f.parent_id == Some(folder))
            .map(|f| f.id)
            .collect();
        let sessions: Vec<Id> = self
            .sessions()?
            .into_iter()
            .filter(|s| s.data.folder_id == Some(folder))
            .map(|s| s.id)
            .collect();
        if folders.is_empty() && sessions.is_empty() {
            return Ok(());
        }
        self.atomic(|db| {
            let mut title = format!("{name} (mine only)");
            let mut n = 2;
            while db.child_folder(None, &title)?.is_some() {
                title = format!("{name} (mine only {n})");
                n += 1;
            }
            let aside = db.create_folder(None, &title)?;
            // What was inherited from the folder stays.
            db.set_folder_profile(aside, db.folder(folder)?.profile_id)?;
            for id in folders {
                db.move_folder(id, Some(aside))?;
            }
            for id in sessions {
                db.conn.execute(
                    "UPDATE sessions SET folder_id = ?2 WHERE id = ?1",
                    params![id, aside],
                )?;
            }
            Ok(())
        })
    }

    fn forget_sync_state(&mut self, folder: Id) -> Result<()> {
        for table in ["sync_ids", "sync_base", "sync_keys", "sync_profiles"] {
            self.conn
                .execute(&format!("DELETE FROM {table} WHERE root = ?1"), [folder])?;
        }
        Ok(())
    }

    fn sync_base(&self, root: Id) -> Result<Snapshot> {
        let json: Option<String> = self
            .conn
            .query_row("SELECT data FROM sync_base WHERE root = ?1", [root], |r| {
                r.get(0)
            })
            .optional()?;
        json.map_or_else(
            || Ok(Snapshot::new()),
            |j| serde_json::from_str(&j).map_err(|_| Error::Corrupted),
        )
    }

    fn uid_of(&self, root: Id, kind: &str, id: Id) -> Result<String> {
        let found: Option<String> = self
            .conn
            .query_row(
                "SELECT uid FROM sync_ids WHERE root = ?1 AND kind = ?2 AND local_id = ?3",
                params![root, kind, id],
                |r| r.get(0),
            )
            .optional()?;
        match found {
            Some(uid) => Ok(uid),
            None => {
                let uid = new_uid()?;
                self.bind_uid(root, kind, id, &uid)?;
                Ok(uid)
            }
        }
    }

    fn bind_uid(&self, root: Id, kind: &str, id: Id, uid: &str) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO sync_ids (root, kind, local_id, uid) VALUES (?1, ?2, ?3, ?4)",
            params![root, kind, id, uid],
        )?;
        Ok(())
    }

    fn changed_at(&self, kind: &str, id: Id) -> Result<u64> {
        let at: Option<i64> = self
            .conn
            .query_row(
                "SELECT at FROM sync_times WHERE kind = ?1 AND local_id = ?2",
                params![kind, id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(at.and_then(|at| u64::try_from(at).ok()).unwrap_or(0))
    }

    /// The shared profiles as entries. `reference` is what was there before.
    fn snapshot_profiles(
        &self,
        root: Id,
        reference: &Snapshot,
        key: Option<&Key>,
        local: &mut Local,
    ) -> Result<HashMap<Id, String>> {
        let mut uids = HashMap::new();
        for id in self.sync_shared_profiles(root)? {
            let profile = self.profile(id)?;
            let uid = self.uid_of(root, "profile", id)?;
            let previous = reference.get(&uid).map(|i| &i.content);
            let mut name = profile.name;
            let mut secrets = BTreeMap::new();
            if let Some(Content::Profile {
                name: theirs,
                secrets: old,
                ..
            }) = previous
            {
                // Renamed here only to avoid a clash with a private profile.
                if name.starts_with(&format!("{theirs} (condiviso")) {
                    name.clone_from(theirs);
                }
                if key.is_none() {
                    secrets.clone_from(old);
                }
            }
            for kind in SECRET_KINDS {
                if let Some(key) = key
                    && self.has_secret(Owner::Profile(id), kind)?
                    && let Some(value) = self.secret(Owner::Profile(id), kind)?
                {
                    let old = match previous {
                        Some(Content::Profile { secrets, .. }) => secrets.get(kind.as_str()),
                        _ => None,
                    };
                    let sealed = group::seal(key, &uid, kind.as_str(), &value, old)?;
                    secrets.insert(kind.as_str().to_owned(), sealed);
                }
            }
            local.ids.profiles.insert(uid.clone(), id);
            uids.insert(id, uid.clone());
            local.items.insert(
                uid,
                Item {
                    parent: None,
                    modified: self.changed_at("profile", id)?,
                    content: Content::Profile {
                        name,
                        username: profile.identity.username,
                        domain: profile.identity.domain,
                        auth: profile.identity.auth,
                        secrets,
                    },
                },
            );
        }
        Ok(uids)
    }

    /// The content of a shared folder as it is here.
    fn sync_snapshot(
        &self,
        root: Id,
        base: &Snapshot,
        reference: &Snapshot,
        key: Option<&Key>,
    ) -> Result<Local> {
        let mut local = Local {
            items: Snapshot::new(),
            ids: Ids::default(),
            private_jumps: Vec::new(),
            silent: HashSet::new(),
            own: HashSet::new(),
        };
        let shared = self.snapshot_profiles(root, reference, key, &mut local)?;
        let folders = self.folders()?;
        let mut inside = vec![root];
        let mut index = 0;
        while index < inside.len() {
            let parent = Some(inside[index]);
            inside.extend(
                folders
                    .iter()
                    .filter(|f| f.parent_id == parent)
                    .map(|f| f.id),
            );
            index += 1;
        }
        let mut logos = self.folder_logos()?;
        let mut folder_uids = HashMap::new();
        for &id in &inside[1..] {
            folder_uids.insert(id, self.uid_of(root, "folder", id)?);
        }
        let top = self.folder(root)?;
        let profile = top.profile_id.and_then(|p| shared.get(&p).cloned());
        // Nothing to say about a folder that never had anything to do with shared profiles.
        if profile.is_some() || reference.contains_key(ROOT) {
            if profile.is_none() && (top.profile_id.is_some() || !base.contains_key(ROOT)) {
                local.silent.insert(ROOT.to_owned());
                if top.profile_id.is_some() {
                    local.own.insert(ROOT.to_owned());
                }
            }
            local.items.insert(
                ROOT.to_owned(),
                Item {
                    parent: None,
                    modified: self.changed_at("folder", root)?,
                    content: Content::Root { profile },
                },
            );
        }
        for folder in folders.iter().filter(|f| folder_uids.contains_key(&f.id)) {
            let uid = folder_uids[&folder.id].clone();
            local.ids.folders.insert(uid.clone(), folder.id);
            let profile = folder.profile_id.and_then(|p| shared.get(&p).cloned());
            if profile.is_none() && (folder.profile_id.is_some() || !base.contains_key(&uid)) {
                local.silent.insert(uid.clone());
                if folder.profile_id.is_some() {
                    local.own.insert(uid.clone());
                }
            }
            local.items.insert(
                uid,
                Item {
                    parent: folder.parent_id.and_then(|p| folder_uids.get(&p).cloned()),
                    modified: self.changed_at("folder", folder.id)?,
                    content: Content::Folder {
                        name: folder.name.clone(),
                        logo: logos.remove(&folder.id),
                        profile,
                    },
                },
            );
        }
        let members: HashSet<Id> = inside.iter().copied().collect();
        let sessions: Vec<Session> = self
            .sessions()?
            .into_iter()
            .filter(|s| s.data.folder_id.is_some_and(|f| members.contains(&f)))
            .collect();
        let mut session_uids = HashMap::new();
        for session in &sessions {
            session_uids.insert(session.id, self.uid_of(root, "session", session.id)?);
        }
        for session in sessions {
            let data = session.data;
            let jump = data.jump_id.and_then(|j| session_uids.get(&j).cloned());
            if data.jump_id.is_some() && jump.is_none() {
                local.private_jumps.push(data.name.clone());
            }
            let uid = session_uids[&session.id].clone();
            local.ids.sessions.insert(uid.clone(), session.id);
            let profile = match data.credentials {
                Credentials::Profile(p) => shared.get(&p).cloned(),
                _ => None,
            };
            let own = !matches!(data.credentials, Credentials::Inherit);
            if profile.is_none() && (own || !base.contains_key(&uid)) {
                local.silent.insert(uid.clone());
                if own {
                    local.own.insert(uid.clone());
                }
            }
            local.items.insert(
                uid,
                Item {
                    parent: data.folder_id.and_then(|f| folder_uids.get(&f).cloned()),
                    modified: self.changed_at("session", session.id)?,
                    content: Content::Session {
                        name: data.name,
                        protocol: data.protocol,
                        host: data.host,
                        port: data.port,
                        tags: data.tags,
                        notes: data.notes,
                        jump,
                        forwards: data.forwards,
                        profile,
                    },
                },
            );
        }
        Ok(local)
    }

    /// Merges the file read from the server (`None` if it does not exist yet) into the shared
    /// folder. Either everything is applied or nothing is.
    pub fn sync_merge(&mut self, folder: Id, remote: Option<&[u8]>) -> Result<Merged> {
        self.sync_merge_with(folder, remote, KdfParams::default())
    }

    pub(crate) fn sync_merge_with(
        &mut self,
        folder: Id,
        remote: Option<&[u8]>,
        kdf: KdfParams,
    ) -> Result<Merged> {
        self.folder(folder)?;
        let remote = remote.map(decode).transpose()?;
        let missing = remote.is_none();
        if let Some(remote) = &remote {
            check(&remote.items)?;
        }
        let (group, key) =
            self.group_key(folder, remote.as_ref().and_then(|r| r.key.as_ref()), kdf)?;
        let remote_items = remote.map(|r| r.items);
        // A copy of the database as it was, kept only if this synchronisation changes it.
        let copy = self
            .conn
            .path()
            .filter(|p| !p.is_empty())
            .map(|p| (format!("{p}.before-sync.tmp"), format!("{p}.before-sync")));
        if let Some((temp, _)) = &copy {
            let _ = std::fs::remove_file(temp);
            self.backup(temp.as_ref())?;
        }
        let merged = self.atomic(|db| {
            // A file that disappeared is recreated: it does not mean "delete everything".
            let base = match remote_items {
                Some(_) => db.sync_base(folder)?,
                None => Snapshot::new(),
            };
            let remote = remote_items.unwrap_or_default();
            // What the others have, seen through what was agreed last time.
            let mut reference = remote.clone();
            reference.extend(base.clone());
            let Local {
                items: mut local,
                mut ids,
                private_jumps,
                mut silent,
                mut own,
            } = db.sync_snapshot(folder, &base, &reference, key.as_ref())?;

            for (mine, theirs) in merge::twins(&base, &local, &remote) {
                for (kind, map) in [
                    ("folder", &mut ids.folders),
                    ("session", &mut ids.sessions),
                    ("profile", &mut ids.profiles),
                ] {
                    if let Some(id) = map.remove(&mine) {
                        db.bind_uid(folder, kind, id, &theirs)?;
                        map.insert(theirs.clone(), id);
                    }
                }
                for set in [&mut silent, &mut own] {
                    if set.remove(&mine) {
                        set.insert(theirs.clone());
                    }
                }
                local = local
                    .into_iter()
                    .map(|(uid, mut item)| {
                        if item.parent.as_ref() == Some(&mine) {
                            item.parent = Some(theirs.clone());
                        }
                        if let Content::Session { jump, .. } = &mut item.content
                            && jump.as_ref() == Some(&mine)
                        {
                            *jump = Some(theirs.clone());
                        }
                        if let Some(profile) = item.content.profile_mut()
                            && profile.as_ref() == Some(&mine)
                        {
                            *profile = Some(theirs.clone());
                        }
                        (if uid == mine { theirs.clone() } else { uid }, item)
                    })
                    .collect();
            }

            // Nothing to say is no change: show what the others have in its place.
            let mut before = local.clone();
            for uid in &silent {
                adopt_profile(&mut local, &reference, uid);
            }

            let (state, conflicts) = merge::merge(&base, &local, &remote);
            // A choice made here is not overwritten, so it is no difference to apply.
            for uid in &own {
                adopt_profile(&mut before, &state, uid);
            }
            let mut report = db.sync_apply(folder, &before, &state, ids, key.as_ref())?;
            report.conflicts = conflicts;
            report.private_jumps = private_jumps;
            let upload = (missing || remote != state)
                .then(|| encode(&state, group.as_ref()))
                .transpose()?;
            Ok(Merged {
                upload,
                report,
                folder_id: folder,
                state,
            })
        });
        if let Some((temp, kept)) = &copy {
            let changed = merged.as_ref().is_ok_and(|m| {
                let r = &m.report;
                !(r.added.is_empty() && r.updated.is_empty() && r.removed.is_empty())
            });
            if changed {
                std::fs::rename(temp, kept)?;
            } else {
                let _ = std::fs::remove_file(temp);
            }
        }
        merged
    }

    /// Remembers what both sides now agree on. Call it once the server has the merged file.
    pub fn sync_commit(&mut self, merged: &Merged) -> Result<()> {
        let json = serde_json::to_string(&merged.state).map_err(|_| Error::Corrupted)?;
        self.conn.execute(
            "INSERT OR REPLACE INTO sync_base (root, data) VALUES (?1, ?2)",
            params![merged.folder_id, json],
        )?;
        Ok(())
    }

    fn sync_apply(
        &mut self,
        root: Id,
        before: &Snapshot,
        after: &Snapshot,
        mut ids: Ids,
        key: Option<&Key>,
    ) -> Result<Report> {
        let mut report = Report::default();
        let changed: BTreeMap<&String, &Item> = after
            .iter()
            .filter(|(uid, item)| before.get(*uid).is_none_or(|old| !old.same(item)))
            .collect();

        // Profiles first: folders and sessions point at them.
        for (uid, item) in &changed {
            let Content::Profile {
                name,
                username,
                domain,
                auth,
                secrets,
            } = &item.content
            else {
                continue;
            };
            let identity = Identity {
                username: username.clone(),
                domain: domain.clone(),
                auth: *auth,
                key_path: None,
            };
            let existing = ids.profiles.get(*uid).copied();
            let others: HashSet<String> = self
                .profiles()?
                .into_iter()
                .filter(|p| Some(p.id) != existing)
                .map(|p| p.name.to_lowercase())
                .collect();
            let mut free = name.trim().to_owned();
            let mut n = 1;
            while others.contains(&free.to_lowercase()) {
                free = match n {
                    1 => format!("{} (condiviso)", name.trim()),
                    _ => format!("{} (condiviso {n})", name.trim()),
                };
                n += 1;
            }
            let id = match existing {
                Some(id) => {
                    self.update_profile(id, &free, &identity)?;
                    report.updated.push(free.clone());
                    id
                }
                None => {
                    let id = self.create_profile(&free, &identity)?;
                    self.bind_uid(root, "profile", id, uid)?;
                    ids.profiles.insert((*uid).clone(), id);
                    report.added.push(free.clone());
                    id
                }
            };
            self.conn.execute(
                "INSERT OR IGNORE INTO sync_profiles (root, profile_id) VALUES (?1, ?2)",
                params![root, id],
            )?;
            for kind in SECRET_KINDS {
                let owner = Owner::Profile(id);
                match (secrets.get(kind.as_str()), key) {
                    (Some(sealed), Some(key)) => {
                        let value = group::open(key, uid, kind.as_str(), sealed)?;
                        self.set_secret(owner, kind, &value)?;
                    }
                    (None, _) if self.has_secret(owner, kind)? => {
                        self.set_secret(owner, kind, &Secret::new(""))?;
                    }
                    _ => {}
                }
            }
            self.set_changed_at("profile", id, item.modified)?;
        }
        let shared: HashSet<Id> = ids.profiles.values().copied().collect();
        // The profile of a folder follows the others, unless a private one was chosen here.
        let folder_profile = |current: Option<Id>, wanted: Option<&String>, ids: &Ids| match current
        {
            Some(id) if !shared.contains(&id) => current,
            _ => wanted.and_then(|uid| ids.profiles.get(uid).copied()),
        };
        if let Some((_, item)) = changed.iter().find(|(uid, _)| uid.as_str() == ROOT)
            && let Content::Root { profile } = &item.content
        {
            let current = self.folder(root)?.profile_id;
            self.set_folder_profile(root, folder_profile(current, profile.as_ref(), &ids))?;
        }

        // Folders: create the missing ones first, then give each its place and name.
        for (uid, item) in &changed {
            if matches!(item.content, Content::Folder { .. }) && !ids.folders.contains_key(*uid) {
                self.conn.execute(
                    "INSERT INTO folders (parent_id, name) VALUES (?1, ?2)",
                    params![root, uid],
                )?;
                let id = self.conn.last_insert_rowid();
                self.bind_uid(root, "folder", id, uid)?;
                ids.folders.insert((*uid).clone(), id);
            }
        }
        let parent_of = |item: &Item, ids: &Ids| {
            item.parent
                .as_ref()
                .and_then(|p| ids.folders.get(p).copied())
                .unwrap_or(root)
        };
        for (uid, item) in &changed {
            let Content::Folder {
                name,
                logo,
                profile,
            } = &item.content
            else {
                continue;
            };
            let id = ids.folders[*uid];
            self.conn.execute(
                "UPDATE folders SET parent_id = ?2, name = ?3 WHERE id = ?1",
                params![id, parent_of(item, &ids), name.trim()],
            )?;
            let current = self.folder(id)?.profile_id;
            self.set_folder_profile(id, folder_profile(current, profile.as_ref(), &ids))?;
            match logo {
                Some(png) => self.put_folder_logo(id, png)?,
                None => self.remove_folder_logo(id)?,
            }
            self.set_changed_at("folder", id, item.modified)?;
            match before.contains_key(*uid) {
                true => report.updated.push(name.clone()),
                false => report.added.push(name.clone()),
            }
        }

        // Sessions: everything but the jump host, which may be a session not yet written.
        let mut jumps = Vec::new();
        for (uid, item) in &changed {
            let Content::Session {
                name,
                protocol,
                host,
                port,
                tags,
                notes,
                jump,
                forwards,
                profile,
            } = &item.content
            else {
                continue;
            };
            let existing = ids.sessions.get(*uid).copied();
            let mut data = match existing {
                Some(id) => self.session(id)?.data,
                None => SessionData::new(name.clone(), *protocol, host.clone()),
            };
            let mut review = existing.is_some()
                && (data.host != *host || data.port != *port || data.protocol != *protocol)
                || data.forwards != *forwards;
            // A jump host outside the shared folder is a local choice: keep it.
            let private = data
                .jump_id
                .filter(|j| !ids.sessions.values().any(|id| id == j));
            // Compared by shared id: a new hop has no local one until it is written.
            let jumped = match before.get(*uid).map(|old| &old.content) {
                Some(Content::Session { jump, .. }) => jump.as_ref(),
                _ => None,
            };
            review |= existing.is_some() && private.is_none() && jumped != jump.as_ref();
            data.folder_id = Some(parent_of(item, &ids));
            data.name = name.clone();
            data.protocol = *protocol;
            data.host = host.clone();
            data.port = *port;
            data.tags = tags.clone();
            data.notes = notes.clone();
            data.forwards = forwards.clone();
            data.jump_id = private;
            let wanted = profile.as_ref().and_then(|p| ids.profiles.get(p).copied());
            data.credentials = match (existing, &data.credentials, wanted) {
                (None, _, wanted) => wanted.map_or(Credentials::Inherit, Credentials::Profile),
                (_, Credentials::Inherit, Some(id)) => Credentials::Profile(id),
                (_, Credentials::Profile(old), wanted) if shared.contains(old) => {
                    wanted.map_or(Credentials::Inherit, Credentials::Profile)
                }
                (_, own, _) => own.clone(),
            };
            let id = self.put_session(existing, &data)?;
            if existing.is_none() {
                self.bind_uid(root, "session", id, uid)?;
                ids.sessions.insert((*uid).clone(), id);
                report.added.push(name.clone());
            } else {
                report.updated.push(name.clone());
            }
            if private.is_none() {
                jumps.push((id, jump.clone()));
            }
            if review {
                self.conn.execute(
                    "INSERT OR IGNORE INTO sync_review (session_id) VALUES (?1)",
                    [id],
                )?;
            }
            self.set_changed_at("session", id, item.modified)?;
        }
        for (id, jump) in jumps {
            let jump = jump.and_then(|j| ids.sessions.get(&j).copied());
            let at = self.changed_at("session", id)?;
            self.conn.execute(
                "UPDATE sessions SET jump_id = ?2 WHERE id = ?1",
                params![id, jump],
            )?;
            self.set_changed_at("session", id, at)?;
        }

        // Deletions: sessions, then folders from the deepest.
        for (uid, item) in before.iter().filter(|(uid, _)| !after.contains_key(*uid)) {
            if let Content::Session { name, .. } = &item.content
                && let Some(&id) = ids.sessions.get(uid)
            {
                self.conn.execute(
                    "UPDATE sessions SET jump_id = NULL WHERE jump_id = ?1",
                    [id],
                )?;
                self.remove_session_rows(id)?;
                report.removed.push(name.clone());
            }
        }
        let mut gone: Vec<(usize, Id, String)> = before
            .iter()
            .filter(|(uid, _)| !after.contains_key(*uid))
            .filter_map(|(uid, item)| {
                let id = *ids.folders.get(uid)?;
                let depth = self.ancestors(Some(id)).map_or(0, |a| a.len());
                Some((depth, id, item.content.name().to_owned()))
            })
            .collect();
        gone.sort_by_key(|g| std::cmp::Reverse(g.0));
        for (_, id, name) in gone {
            self.conn
                .execute("DELETE FROM folders WHERE id = ?1", [id])?;
            report.removed.push(name);
        }
        for (uid, item) in before.iter().filter(|(uid, _)| !after.contains_key(*uid)) {
            if let Content::Profile { name, .. } = &item.content
                && let Some(&id) = ids.profiles.get(uid)
            {
                self.conn.execute(
                    "UPDATE folders SET profile_id = NULL WHERE profile_id = ?1",
                    [id],
                )?;
                self.conn.execute(
                    "UPDATE sessions SET cred_mode = 'inherit', profile_id = NULL
                     WHERE profile_id = ?1",
                    [id],
                )?;
                self.delete_profile(id)?;
                report.removed.push(name.clone());
            }
        }
        Ok(report)
    }

    fn set_changed_at(&self, kind: &str, id: Id, at: u64) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO sync_times (kind, local_id, at) VALUES (?1, ?2, ?3)",
            params![kind, id, i64::try_from(at).unwrap_or(i64::MAX)],
        )?;
        Ok(())
    }

    /// The page a web session opens; `None` while a change brought by sync waits to be looked at.
    pub fn web_address_to_open(&self, session: Id) -> Result<Option<String>> {
        let data = self.session(session)?.data;
        if data.protocol != crate::Protocol::Web {
            return Err(invalid("not a web session"));
        }
        Ok((!self.needs_review(session)?).then_some(data.host))
    }

    /// Whether a synchronisation changed where this session leads since the user last agreed.
    pub fn needs_review(&self, session: Id) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM sync_review WHERE session_id = ?1",
                [session],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    pub fn reviewed(&mut self, session: Id) -> Result<()> {
        self.conn
            .execute("DELETE FROM sync_review WHERE session_id = ?1", [session])?;
        Ok(())
    }
}

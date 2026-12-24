//! Three-way merge of a shared folder: what was synchronised last, what is here, what is on
//! the server. It works on values only and knows nothing of the database.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde::{Deserialize, Serialize};

use crate::{AuthMethod, Forward, Protocol};

/// What is shared of a folder or session. No user names, keys or passwords, by construction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Content {
    Folder {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        logo: Option<Vec<u8>>,
        /// Shared profile used by what is inside.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<String>,
    },
    Session {
        name: String,
        protocol: Protocol,
        host: String,
        port: u16,
        tags: Vec<String>,
        notes: String,
        jump: Option<String>,
        forwards: Vec<Forward>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<String>,
    },
    /// A profile the owner chose to share. Its secrets are encrypted with the group key.
    Profile {
        name: String,
        username: String,
        domain: String,
        auth: AuthMethod,
        secrets: BTreeMap<String, Vec<u8>>,
    },
    /// The shared folder itself: only its profile travels, its name is a local choice.
    Root {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<String>,
    },
}

impl Content {
    pub fn name(&self) -> &str {
        match self {
            Self::Folder { name, .. } | Self::Session { name, .. } | Self::Profile { name, .. } => {
                name
            }
            Self::Root { .. } => "",
        }
    }

    /// The shared profile this entry uses.
    pub(crate) fn profile_mut(&mut self) -> Option<&mut Option<String>> {
        match self {
            Self::Folder { profile, .. }
            | Self::Session { profile, .. }
            | Self::Root { profile } => Some(profile),
            Self::Profile { .. } => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    /// Folder it is in; `None` for the shared folder itself.
    pub parent: Option<String>,
    /// Seconds since 1970 of the last change, to settle conflicts.
    pub modified: u64,
    pub content: Content,
}

impl Item {
    pub(crate) fn same(&self, other: &Item) -> bool {
        self.parent == other.parent && self.content == other.content
    }
}

pub type Snapshot = BTreeMap<String, Item>;

fn same(a: Option<&Item>, b: Option<&Item>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.same(b),
        (None, None) => true,
        _ => false,
    }
}

/// Two people who created the same thing independently (or a first synchronisation of two
/// similar trees) must not get duplicates: the local entry takes the identifier of the remote one.
/// Returns the pairs `(local, remote)`.
pub(crate) fn twins(base: &Snapshot, local: &Snapshot, remote: &Snapshot) -> Vec<(String, String)> {
    let mut renamed: BTreeMap<String, String> = BTreeMap::new();
    let mut taken: HashSet<&String> = HashSet::new();
    // Folders first and from the top, so that parents are matched before their content.
    loop {
        let before = renamed.len();
        for (uid, item) in local {
            if base.contains_key(uid) || remote.contains_key(uid) || renamed.contains_key(uid) {
                continue;
            }
            let parent = item.parent.as_ref().map(|p| renamed.get(p).unwrap_or(p));
            let twin = remote.iter().find(|(other, candidate)| {
                !base.contains_key(*other)
                    && !local.contains_key(*other)
                    && !taken.contains(other)
                    && candidate.parent.as_ref() == parent
                    && match (&item.content, &candidate.content) {
                        (Content::Folder { name: a, .. }, Content::Folder { name: b, .. }) => {
                            a.to_lowercase() == b.to_lowercase()
                        }
                        (
                            Content::Session {
                                name: a,
                                protocol: ap,
                                host: ah,
                                port: an,
                                ..
                            },
                            Content::Session {
                                name: b,
                                protocol: bp,
                                host: bh,
                                port: bn,
                                ..
                            },
                        ) => a == b && ap == bp && ah == bh && an == bn,
                        (
                            Content::Profile {
                                name: a,
                                username: au,
                                ..
                            },
                            Content::Profile {
                                name: b,
                                username: bu,
                                ..
                            },
                        ) => a.to_lowercase() == b.to_lowercase() && au == bu,
                        _ => false,
                    }
            });
            if let Some((other, _)) = twin {
                taken.insert(other);
                renamed.insert(uid.clone(), other.clone());
            }
        }
        if renamed.len() == before {
            break;
        }
    }
    renamed.into_iter().collect()
}

/// Merges changes. Returns the result and the names of the entries changed on both sides.
pub(crate) fn merge(
    base: &Snapshot,
    local: &Snapshot,
    remote: &Snapshot,
) -> (Snapshot, Vec<String>) {
    let mut result = Snapshot::new();
    let mut conflicts = Vec::new();
    let all: BTreeSet<&String> = base
        .keys()
        .chain(local.keys())
        .chain(remote.keys())
        .collect();
    for uid in all {
        let (b, l, r) = (base.get(uid), local.get(uid), remote.get(uid));
        let chosen = if same(l, r) || same(l, b) {
            r
        } else if same(r, b) {
            l
        } else {
            let chosen = match (l, r) {
                (Some(l), Some(r)) => Some(if l.modified > r.modified { l } else { r }),
                // Changed on one side, deleted on the other: nothing is lost by keeping it.
                (kept, None) | (None, kept) => kept,
            };
            if let Some(item) = chosen {
                conflicts.push(match item.content.name() {
                    "" => "the shared folder".to_owned(),
                    name => name.to_owned(),
                });
            }
            chosen
        };
        if let Some(item) = chosen {
            result.insert(uid.clone(), item.clone());
        }
    }
    repair(&mut result, [remote, local, base]);
    (result, conflicts)
}

/// Makes sure the result is still a tree the application accepts.
fn repair(result: &mut Snapshot, sources: [&Snapshot; 3]) {
    // Something added inside a folder that someone else deleted brings the folder back.
    loop {
        let missing: Vec<String> = result
            .values()
            .filter_map(|i| i.parent.clone())
            .filter(|p| !result.contains_key(p))
            .collect();
        let mut restored = false;
        for uid in &missing {
            if let Some(folder) = sources.iter().find_map(|s| s.get(uid)) {
                restored |= result.insert(uid.clone(), folder.clone()).is_none();
            }
        }
        if !restored {
            break;
        }
    }
    let folders: HashSet<String> = result
        .iter()
        .filter(|(_, i)| matches!(i.content, Content::Folder { .. }))
        .map(|(uid, _)| uid.clone())
        .collect();
    let known: Vec<String> = result.keys().cloned().collect();
    for uid in &known {
        // Unknown parents and cycles (two folders moved into each other) end at the top.
        let mut seen = HashSet::from([uid.clone()]);
        let mut next = result[uid].parent.clone();
        while let Some(parent) = next {
            if !folders.contains(&parent) || !seen.insert(parent.clone()) {
                if let Some(item) = result.get_mut(uid) {
                    item.parent = None;
                }
                break;
            }
            next = result[&parent].parent.clone();
        }
    }
    let sessions: HashSet<String> = result
        .iter()
        .filter(|(_, i)| {
            matches!(
                i.content,
                Content::Session {
                    protocol: Protocol::Ssh,
                    ..
                }
            )
        })
        .map(|(uid, _)| uid.clone())
        .collect();
    for item in result.values_mut() {
        if let Content::Session { jump, .. } = &mut item.content
            && jump.as_ref().is_some_and(|j| !sessions.contains(j))
        {
            *jump = None;
        }
    }
    let profiles: HashSet<String> = result
        .iter()
        .filter(|(_, i)| matches!(i.content, Content::Profile { .. }))
        .map(|(uid, _)| uid.clone())
        .collect();
    for item in result.values_mut() {
        if let Some(profile) = item.content.profile_mut()
            && profile.as_ref().is_some_and(|p| !profiles.contains(p))
        {
            *profile = None;
        }
    }
    // Sibling folders cannot share a name.
    let mut names = HashSet::new();
    for item in result.values_mut() {
        let parent = item.parent.clone();
        if let Content::Folder { name, .. } = &mut item.content {
            let original = name.clone();
            let mut n = 2;
            while !names.insert((parent.clone(), name.to_lowercase())) {
                *name = format!("{original} ({n})");
                n += 1;
            }
        }
    }
}

//! Folders: a tree of unlimited depth.

use std::collections::{HashMap, HashSet};

use rusqlite::{OptionalExtension, Row, params};

use crate::{Database, Error, Folder, Id, Result, error::invalid};

const SELECT: &str = "SELECT id, parent_id, name, profile_id FROM folders";

fn row(r: &Row<'_>) -> rusqlite::Result<Folder> {
    Ok(Folder {
        id: r.get(0)?,
        parent_id: r.get(1)?,
        name: r.get(2)?,
        profile_id: r.get(3)?,
    })
}

impl Database {
    pub fn folders(&self) -> Result<Vec<Folder>> {
        let mut stmt = self.conn.prepare(SELECT)?;
        let mut out = stmt
            .query_map([], row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        out.sort_by_key(|f| f.name.to_lowercase());
        Ok(out)
    }

    pub fn folder(&self, id: Id) -> Result<Folder> {
        self.conn
            .query_row(&format!("{SELECT} WHERE id = ?1"), [id], row)
            .optional()?
            .ok_or(Error::NotFound("folder"))
    }

    /// The folder and its ancestors, nearest first.
    pub(crate) fn ancestors(&self, id: Option<Id>) -> Result<Vec<Folder>> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        let mut next = id;
        while let Some(id) = next {
            if !seen.insert(id) {
                return Err(Error::Corrupted);
            }
            let folder = self.folder(id)?;
            next = folder.parent_id;
            out.push(folder);
        }
        Ok(out)
    }

    /// Folder names from the root down.
    pub fn folder_path(&self, id: Option<Id>) -> Result<Vec<String>> {
        Ok(self
            .ancestors(id)?
            .into_iter()
            .rev()
            .map(|f| f.name)
            .collect())
    }

    pub(crate) fn child_folder(&self, parent: Option<Id>, name: &str) -> Result<Option<Folder>> {
        let lower = name.trim().to_lowercase();
        let mut stmt = self
            .conn
            .prepare(&format!("{SELECT} WHERE parent_id IS ?1"))?;
        for folder in stmt.query_map([parent], row)? {
            let folder = folder?;
            if folder.name.to_lowercase() == lower {
                return Ok(Some(folder));
            }
        }
        Ok(None)
    }

    /// Sibling names are unique (ignoring case), so that paths identify folders.
    fn check_folder_name(&self, parent: Option<Id>, name: &str, except: Option<Id>) -> Result<()> {
        if name.trim().is_empty() {
            return Err(invalid("the folder name is required"));
        }
        if let Some(other) = self.child_folder(parent, name)?
            && Some(other.id) != except
        {
            return Err(invalid("a folder with this name already exists"));
        }
        Ok(())
    }

    pub fn create_folder(&mut self, parent: Option<Id>, name: &str) -> Result<Id> {
        if let Some(p) = parent {
            self.folder(p)?;
        }
        self.check_folder_name(parent, name, None)?;
        self.conn.execute(
            "INSERT INTO folders (parent_id, name) VALUES (?1, ?2)",
            params![parent, name.trim()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn rename_folder(&mut self, id: Id, name: &str) -> Result<()> {
        let folder = self.folder(id)?;
        self.check_folder_name(folder.parent_id, name, Some(id))?;
        self.conn.execute(
            "UPDATE folders SET name = ?2 WHERE id = ?1",
            params![id, name.trim()],
        )?;
        Ok(())
    }

    pub fn set_folder_profile(&mut self, id: Id, profile: Option<Id>) -> Result<()> {
        self.folder(id)?;
        if let Some(p) = profile {
            self.profile(p)?;
        }
        self.conn.execute(
            "UPDATE folders SET profile_id = ?2 WHERE id = ?1",
            params![id, profile],
        )?;
        Ok(())
    }

    pub fn move_folder(&mut self, id: Id, new_parent: Option<Id>) -> Result<()> {
        let folder = self.folder(id)?;
        if self.ancestors(new_parent)?.iter().any(|f| f.id == id) {
            return Err(invalid("a folder cannot be moved into itself"));
        }
        self.check_folder_name(new_parent, &folder.name, Some(id))?;
        self.conn.execute(
            "UPDATE folders SET parent_id = ?2 WHERE id = ?1",
            params![id, new_parent],
        )?;
        Ok(())
    }

    /// The folder and all its descendants, parents before children.
    fn subtree(&self, id: Id) -> Result<Vec<Folder>> {
        let mut children: HashMap<Option<Id>, Vec<Folder>> = HashMap::new();
        for folder in self.folders()? {
            children.entry(folder.parent_id).or_default().push(folder);
        }
        let mut out = vec![self.folder(id)?];
        let mut seen = HashSet::from([id]);
        let mut index = 0;
        while index < out.len() {
            for child in children.remove(&Some(out[index].id)).unwrap_or_default() {
                if seen.insert(child.id) {
                    out.push(child);
                }
            }
            index += 1;
        }
        Ok(out)
    }

    /// Deletes a folder with everything inside it.
    pub fn delete_folder(&mut self, id: Id) -> Result<()> {
        let folders = self.subtree(id)?;
        let inside: HashSet<Id> = folders.iter().map(|f| f.id).collect();
        let sessions = self.sessions()?;
        let doomed: HashSet<Id> = sessions
            .iter()
            .filter(|s| s.data.folder_id.is_some_and(|f| inside.contains(&f)))
            .map(|s| s.id)
            .collect();
        if sessions
            .iter()
            .any(|s| !doomed.contains(&s.id) && s.data.jump_id.is_some_and(|j| doomed.contains(&j)))
        {
            return Err(Error::InUse(
                "the folder holds a jump host used by sessions outside it".into(),
            ));
        }
        self.atomic(|db| {
            for session in &doomed {
                db.remove_session_rows(*session)?;
            }
            for folder in folders.iter().rev() {
                db.conn
                    .execute("DELETE FROM folders WHERE id = ?1", [folder.id])?;
            }
            Ok(())
        })
    }

    /// Deep copy of a folder under `new_parent`. Needs an unlocked vault if it holds secrets.
    pub fn duplicate_folder(&mut self, id: Id, new_parent: Option<Id>) -> Result<Id> {
        // Snapshot first: the destination may be inside the source.
        let folders = self.subtree(id)?;
        if let Some(p) = new_parent {
            self.folder(p)?;
        }
        let inside: HashSet<Id> = folders.iter().map(|f| f.id).collect();
        let sessions: Vec<_> = self
            .sessions()?
            .into_iter()
            .filter(|s| s.data.folder_id.is_some_and(|f| inside.contains(&f)))
            .collect();
        let mut name = folders[0].name.clone();
        let mut n = 1;
        while self.child_folder(new_parent, &name)?.is_some() {
            name = match n {
                1 => format!("{} (copia)", folders[0].name),
                _ => format!("{} (copia {n})", folders[0].name),
            };
            n += 1;
        }
        self.atomic(|db| {
            let mut folder_ids = HashMap::new();
            for (index, folder) in folders.iter().enumerate() {
                let (parent, name) = if index == 0 {
                    (new_parent, name.as_str())
                } else {
                    let old = folder.parent_id.ok_or(Error::Corrupted)?;
                    (Some(folder_ids[&old]), folder.name.as_str())
                };
                let new_id = db.create_folder(parent, name)?;
                db.set_folder_profile(new_id, folder.profile_id)?;
                db.copy_folder_logo(folder.id, new_id)?;
                folder_ids.insert(folder.id, new_id);
            }
            let mut session_ids = HashMap::new();
            for session in &sessions {
                let mut data = session.data.clone();
                data.folder_id = data.folder_id.map(|f| folder_ids[&f]);
                session_ids.insert(session.id, db.clone_session(session.id, data)?);
            }
            // Jumps between copied sessions must point at the copies.
            for session in &sessions {
                if let Some(copy) = session.data.jump_id.and_then(|j| session_ids.get(&j)) {
                    db.conn.execute(
                        "UPDATE sessions SET jump_id = ?2 WHERE id = ?1",
                        params![session_ids[&session.id], copy],
                    )?;
                }
            }
            Ok(folder_ids[&id])
        })
    }
}

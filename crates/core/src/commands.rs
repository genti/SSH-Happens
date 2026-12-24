//! Commands the user keeps to run on a host without opening a shell. They stay in this
//! database and are never synchronised: nobody else gets to choose what runs on a server.

use rusqlite::params;

use crate::{Database, Error, Id, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedCommand {
    pub id: Id,
    pub name: String,
    pub command: String,
    /// Ask before running it.
    pub confirm: bool,
}

impl Database {
    pub fn saved_commands(&self) -> Result<Vec<SavedCommand>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, command, confirm FROM saved_commands ORDER BY lower(name), id",
        )?;
        let found = stmt
            .query_map([], |row| {
                Ok(SavedCommand {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    command: row.get(2)?,
                    confirm: row.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(found)
    }

    pub fn saved_command(&self, id: Id) -> Result<SavedCommand> {
        self.saved_commands()?
            .into_iter()
            .find(|c| c.id == id)
            .ok_or_else(|| Error::Invalid("the command no longer exists".into()))
    }

    /// Creates a command, or replaces the one with `id`. An empty name takes the command.
    pub fn save_command(
        &mut self,
        id: Option<Id>,
        name: &str,
        command: &str,
        confirm: bool,
    ) -> Result<Id> {
        let command = command.trim();
        if command.is_empty() {
            return Err(Error::Invalid("write the command".into()));
        }
        if command.chars().any(char::is_control) {
            return Err(Error::Invalid("the command must fit on one line".into()));
        }
        let name = Some(name.trim())
            .filter(|n| !n.is_empty())
            .unwrap_or(command);
        match id {
            Some(id) => {
                let changed = self.conn.execute(
                    "UPDATE saved_commands SET name = ?2, command = ?3, confirm = ?4 WHERE id = ?1",
                    params![id, name, command, confirm],
                )?;
                if changed == 0 {
                    return Err(Error::Invalid("the command no longer exists".into()));
                }
                Ok(id)
            }
            None => {
                self.conn.execute(
                    "INSERT INTO saved_commands (name, command, confirm) VALUES (?1, ?2, ?3)",
                    params![name, command, confirm],
                )?;
                Ok(self.conn.last_insert_rowid())
            }
        }
    }

    pub fn delete_command(&mut self, id: Id) -> Result<()> {
        self.conn
            .execute("DELETE FROM saved_commands WHERE id = ?1", [id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_kept_validated_and_removed() {
        let mut db = Database::open_in_memory().unwrap();
        let id = db.save_command(None, "", " docker ps ", false).unwrap();
        db.save_command(None, "Stato", "docker status", true)
            .unwrap();
        assert_eq!(db.saved_command(id).unwrap().name, "docker ps");
        db.save_command(Some(id), "Contenitori", "docker ps -a", false)
            .unwrap();
        let names: Vec<_> = db
            .saved_commands()
            .unwrap()
            .into_iter()
            .map(|c| (c.name, c.command, c.confirm))
            .collect();
        assert_eq!(
            names,
            [
                ("Contenitori".into(), "docker ps -a".into(), false),
                ("Stato".into(), "docker status".into(), true)
            ]
        );
        for bad in ["", "  ", "ls\nrm x"] {
            assert!(db.save_command(None, "x", bad, false).is_err(), "{bad:?}");
        }
        db.delete_command(id).unwrap();
        assert!(db.saved_command(id).is_err());
    }
}

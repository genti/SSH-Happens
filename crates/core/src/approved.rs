//! Commands this computer has agreed to run. The list stays out of the database: a database
//! file, or a copy of it, can come from someone else and must not choose what runs here.

use std::{collections::BTreeSet, path::PathBuf};

use sha2::{Digest, Sha256};

use crate::{Error, Result, error::invalid};

pub struct Approvals {
    file: PathBuf,
}

fn digest(line: &str) -> String {
    let hash = Sha256::digest(line.as_bytes());
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

impl Approvals {
    pub fn of_user() -> Result<Self> {
        let config = dirs::config_dir().ok_or_else(|| invalid("user folders not found"))?;
        Ok(Self::new(
            config.join("ssh-happens").join("approved-commands.json"),
        ))
    }

    pub fn new(file: PathBuf) -> Self {
        Self { file }
    }

    fn load(&self) -> Result<BTreeSet<String>> {
        match std::fs::read(&self.file) {
            Ok(data) => serde_json::from_slice(&data).map_err(|_| Error::Corrupted),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeSet::new()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn contains(&self, line: &str) -> Result<bool> {
        Ok(self.load()?.contains(&digest(line)))
    }

    pub fn add(&self, line: &str) -> Result<()> {
        let mut list = self.load()?;
        list.insert(digest(line));
        if let Some(dir) = self.file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let data = serde_json::to_vec(&list).map_err(|_| Error::Corrupted)?;
        std::fs::write(&self.file, data)?;
        Ok(())
    }
}

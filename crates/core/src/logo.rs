//! A small picture per folder, to tell them apart at a glance.

use std::{collections::HashMap, fs::File, io::Cursor, io::Read, path::Path};

use image::{ImageFormat, ImageReader, Limits};
use rusqlite::params;

use crate::{Database, Id, Result, error::invalid};

/// Side of the stored square: enough for a list row on a high density screen.
const SIDE: u32 = 64;
const MAX_FILE: u64 = 5 * 1024 * 1024;
const MAX_PIXELS_PER_SIDE: u32 = 4096;

/// Re-encodes the picture, so only pixels are kept, never the original file.
fn shrink(data: &[u8]) -> Result<Vec<u8>> {
    let mut reader = ImageReader::with_format(Cursor::new(data), ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_PIXELS_PER_SIDE);
    limits.max_image_height = Some(MAX_PIXELS_PER_SIDE);
    reader.limits(limits);
    let unreadable = || invalid("the logo must be a PNG image of at most 4096 × 4096 pixels");
    let mut picture = reader.decode().map_err(|_| unreadable())?;
    if picture.width() > SIDE || picture.height() > SIDE {
        picture = picture.thumbnail(SIDE, SIDE);
    }
    let mut out = Cursor::new(Vec::new());
    picture
        .write_to(&mut out, ImageFormat::Png)
        .map_err(|_| unreadable())?;
    Ok(out.into_inner())
}

impl Database {
    pub fn set_folder_logo(&mut self, folder: Id, path: &Path) -> Result<()> {
        self.folder(folder)?;
        let mut data = Vec::new();
        File::open(crate::expand_home(path))?
            .take(MAX_FILE + 1)
            .read_to_end(&mut data)?;
        if data.len() as u64 > MAX_FILE {
            return Err(invalid("the logo file is larger than 5 MB"));
        }
        self.conn.execute(
            "INSERT OR REPLACE INTO folder_logos (folder_id, png) VALUES (?1, ?2)",
            params![folder, shrink(&data)?],
        )?;
        Ok(())
    }

    /// A logo that arrived from elsewhere: re-encoded like one picked from disk.
    pub(crate) fn put_folder_logo(&mut self, folder: Id, data: &[u8]) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO folder_logos (folder_id, png) VALUES (?1, ?2)",
            params![folder, shrink(data)?],
        )?;
        Ok(())
    }

    pub fn remove_folder_logo(&mut self, folder: Id) -> Result<()> {
        self.conn
            .execute("DELETE FROM folder_logos WHERE folder_id = ?1", [folder])?;
        Ok(())
    }

    /// PNG data of every folder that has a logo.
    pub fn folder_logos(&self) -> Result<HashMap<Id, Vec<u8>>> {
        let mut stmt = self
            .conn
            .prepare("SELECT folder_id, png FROM folder_logos")?;
        let logos = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(logos)
    }

    pub(crate) fn copy_folder_logo(&mut self, from: Id, to: Id) -> Result<()> {
        self.conn.execute(
            "INSERT INTO folder_logos (folder_id, png) SELECT ?2, png FROM folder_logos WHERE folder_id = ?1",
            [from, to],
        )?;
        Ok(())
    }
}

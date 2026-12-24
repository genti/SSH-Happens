//! Synchronisation of a shared folder with a file on an SSH server, over SFTP.
//!
//! The server needs nothing installed. Writers take turns through a lock directory, the file is
//! replaced in one step and the previous versions are kept beside it (`.1` is the newest).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use russh_sftp::{
    client::{SftpSession, error::Error as SftpError},
    protocol::{OpenFlags, StatusCode},
};
use sshh_core::{
    Id,
    sync::{MAX_REMOTE_BYTES, Report},
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::{Context, Error, Plan, Result, files};

const VERSIONS: u32 = 5;
/// A lock older than this was left behind by a client that stopped half way.
const STALE_LOCK: Duration = Duration::from_secs(10 * 60);

fn failed(error: impl std::fmt::Display) -> Error {
    Error::Other(format!("sync: {error}"))
}

fn missing(error: &SftpError) -> bool {
    matches!(error, SftpError::Status(s) if s.status_code == StatusCode::NoSuchFile)
}

/// Brings a shared folder and its file on the server up to date with each other.
///
/// `limit` bounds the time to reach the server; once there, the work is completed.
pub async fn synchronise(folder: Id, context: Context, limit: Option<Duration>) -> Result<Report> {
    let db = context.db.clone();
    let (plan, path) = {
        let db = db.lock().unwrap_or_else(|e| e.into_inner());
        let root = db
            .sync_roots()?
            .into_iter()
            .find(|r| r.folder_id == folder)
            .ok_or_else(|| failed("this folder is not shared"))?;
        let path = root
            .path
            .to_str()
            .ok_or_else(|| failed("invalid path"))?
            .to_owned();
        (Plan::for_sync(&db, &root)?, path)
    };
    let name = plan.name.clone();
    let opening = files::open(plan, context);
    let files = match limit {
        Some(limit) => tokio::time::timeout(limit, opening)
            .await
            .map_err(|_| Error::Timeout(name))??,
        None => opening.await?,
    };
    let lock = format!("{path}.lock");
    acquire(&files.sftp, &lock).await?;
    let result = async {
        let remote = read(&files.sftp, &path).await?;
        let merged = db
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .sync_merge(folder, remote.as_deref())?;
        if let Some(data) = &merged.upload {
            replace(&files.sftp, &path, remote.as_deref(), data).await?;
        }
        db.lock()
            .unwrap_or_else(|e| e.into_inner())
            .sync_commit(&merged)?;
        Ok(merged.report)
    }
    .await;
    let _ = files.sftp.remove_dir(lock).await;
    files.close().await;
    result
}

async fn acquire(sftp: &SftpSession, lock: &str) -> Result<()> {
    let Err(refused) = sftp.create_dir(lock).await else {
        return Ok(());
    };
    // Either someone holds it, or the folder cannot be written.
    let held = sftp.metadata(lock).await.map_err(|_| failed(&refused))?;
    let age = held.mtime.and_then(|at| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH + Duration::from_secs(at.into()))
            .ok()
    });
    if age.is_some_and(|age| age > STALE_LOCK) {
        sftp.remove_dir(lock).await.map_err(failed)?;
        return sftp.create_dir(lock).await.map_err(failed);
    }
    Err(failed("another computer is syncing: try again shortly"))
}

/// `None` only when the server says the file is not there.
async fn read(sftp: &SftpSession, path: &str) -> Result<Option<Vec<u8>>> {
    match sftp.metadata(path).await {
        Ok(found) if found.len() > MAX_REMOTE_BYTES => {
            return Err(failed("the file on the server is too large"));
        }
        Ok(_) => {}
        Err(e) if missing(&e) => return Ok(None),
        Err(e) => return Err(failed(e)),
    }
    let mut data = Vec::new();
    sftp.open(path)
        .await
        .map_err(failed)?
        .take(MAX_REMOTE_BYTES)
        .read_to_end(&mut data)
        .await
        .map_err(failed)?;
    Ok(Some(data))
}

async fn write(sftp: &SftpSession, path: &str, data: &[u8]) -> Result<()> {
    // Created anew: a link left there by another user of the folder is not written through.
    if let Err(e) = sftp.remove_file(path).await
        && !missing(&e)
    {
        return Err(failed(e));
    }
    let flags = OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE;
    let mut file = sftp.open_with_flags(path, flags).await.map_err(failed)?;
    file.write_all(data).await.map_err(failed)?;
    file.shutdown().await.map_err(failed)
}

/// Renames over an existing file.
async fn rename(sftp: &SftpSession, from: &str, to: &str) -> Result<()> {
    if sftp.posix_rename(from, to).await.map_err(failed)? {
        return Ok(());
    }
    // Plain SFTP rename refuses to replace a file.
    if let Err(e) = sftp.remove_file(to).await
        && !missing(&e)
    {
        return Err(failed(e));
    }
    sftp.rename(from, to).await.map_err(failed)
}

async fn replace(sftp: &SftpSession, path: &str, old: Option<&[u8]>, new: &[u8]) -> Result<()> {
    let temp = format!("{path}.tmp");
    write(sftp, &temp, new).await?;
    if let Some(old) = old {
        for n in (1..VERSIONS).rev() {
            // Missing versions are expected the first few times.
            let _ = rename(sftp, &format!("{path}.{n}"), &format!("{path}.{}", n + 1)).await;
        }
        write(sftp, &format!("{path}.1"), old).await?;
    }
    rename(sftp, &temp, path).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_are_announced_in_english() {
        assert_eq!(failed("invalid path").to_string(), "sync: invalid path");
    }
}

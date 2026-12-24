//! File transfer over SSH with SFTP, the protocol current `scp` uses too.

use std::{
    io,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use russh::ChannelMsg;
use russh_sftp::{
    client::SftpSession,
    protocol::{FileAttributes, OpenFlags},
};
use sshh_core::{Protocol, expand_home};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::{
    Context, Error, Plan, Result,
    ssh::{self, Chain, RemoteTargets},
};

const BLOCK: usize = 128 * 1024;
/// Directory trees deeper than this are not followed.
const MAX_DEPTH: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    pub size: u64,
}

/// Called while copying with the file name, the bytes done and the file size.
/// Returning `false` stops the transfer, leaving no partial file behind.
pub type Progress = Arc<dyn Fn(&str, u64, u64) -> bool + Send + Sync>;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Transfer {
    pub files: usize,
    pub bytes: u64,
    /// Links, devices and names that cannot be used here.
    pub skipped: Vec<String>,
}

pub struct Files {
    chain: Chain,
    pub(crate) sftp: SftpSession,
}

fn failed(error: impl std::fmt::Display) -> Error {
    Error::Other(format!("file transfer: {error}"))
}

/// An error about a local file, not about the connection.
fn on_disk(path: &Path, error: io::Error) -> Error {
    Error::Other(format!("{}: {error}", path.display()))
}

/// Joins a remote directory and a name; remote paths always use `/`.
pub fn join(dir: &str, name: &str) -> String {
    if name.starts_with('/') {
        name.to_owned()
    } else if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

/// The last part of a remote path.
fn file_name(path: &str) -> &str {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
}

/// Names sent by the server must not choose where files are written.
fn safe_name(name: &str) -> Option<&str> {
    let mut parts = Path::new(name).components();
    let single = matches!(parts.next(), Some(Component::Normal(n)) if n == name);
    (single && parts.next().is_none() && !name.chars().any(char::is_control)).then_some(name)
}

async fn copy(
    mut from: impl AsyncRead + Unpin,
    mut to: impl AsyncWrite + Unpin,
    name: &str,
    size: u64,
    progress: &Progress,
) -> io::Result<u64> {
    let mut buffer = vec![0; BLOCK];
    let mut done = 0;
    loop {
        let read = from.read(&mut buffer).await?;
        if read == 0 {
            to.flush().await?;
            return Ok(done);
        }
        to.write_all(&buffer[..read]).await?;
        done += read as u64;
        if !progress(name, done, size) {
            return Err(io::Error::other("transfer cancelled"));
        }
    }
}

pub async fn open(plan: Plan, context: Context) -> Result<Files> {
    if plan.protocol != Protocol::Ssh {
        return Err(Error::Other("file transfer needs an SSH session".into()));
    }
    let chain = ssh::open_chain(
        &plan.hops,
        &context.db,
        &context.ui,
        RemoteTargets::default(),
    )
    .await?;
    let start = async {
        let mut channel = chain.target().channel_open_session().await?;
        channel.request_subsystem(true, "sftp").await?;
        loop {
            match channel.wait().await {
                Some(ChannelMsg::Success) => break,
                Some(ChannelMsg::WindowAdjusted { .. }) => {}
                _ => return Err(failed("the server does not offer SFTP")),
            }
        }
        SftpSession::new(channel.into_stream())
            .await
            .map_err(failed)
    };
    let sftp = tokio::time::timeout(ssh::HANDSHAKE_TIMEOUT, start)
        .await
        .map_err(|_| Error::Timeout(plan.name.clone()))??;
    Ok(Files { chain, sftp })
}

impl Files {
    /// The directory the server starts in.
    pub async fn home(&self) -> Result<String> {
        self.resolve(".").await
    }

    /// Absolute form of a remote path.
    pub async fn resolve(&self, path: &str) -> Result<String> {
        let path = self.sftp.canonicalize(path).await.map_err(failed)?;
        Ok(path)
    }

    /// Directories first, then by name.
    pub async fn list(&self, path: &str) -> Result<Vec<Entry>> {
        let mut entries = Vec::new();
        for found in self.sftp.read_dir(path).await.map_err(failed)? {
            let name = found.file_name();
            let mut metadata = found.metadata();
            if metadata.is_symlink()
                && let Ok(target) = self.sftp.metadata(join(path, &name)).await
            {
                metadata = target;
            }
            entries.push(Entry {
                name,
                dir: metadata.is_dir(),
                size: metadata.len(),
            });
        }
        entries.sort_by_key(|e| (!e.dir, e.name.to_lowercase()));
        Ok(entries)
    }

    pub async fn mkdir(&self, path: &str) -> Result<()> {
        self.sftp.create_dir(path).await.map_err(failed)
    }

    /// Copies a remote file or directory into the local directory `into`.
    /// Existing files are replaced only with `overwrite`.
    pub async fn download(
        &self,
        remote: &str,
        into: &Path,
        overwrite: bool,
        progress: &Progress,
    ) -> Result<Transfer> {
        let into = expand_home(into);
        let name = safe_name(file_name(remote))
            .ok_or_else(|| failed("name not usable on this computer"))?;
        let metadata = self.sftp.metadata(remote).await.map_err(failed)?;
        let mut done = Transfer::default();
        let target = into.join(name);
        if !metadata.is_dir() {
            self.fetch(remote, &target, metadata.len(), overwrite, progress)
                .await?;
            done.files = 1;
            done.bytes = metadata.len();
            return Ok(done);
        }
        let mut pending = vec![(remote.to_owned(), target, 0)];
        while let Some((from, to, depth)) = pending.pop() {
            if depth > MAX_DEPTH {
                done.skipped.push(from);
                continue;
            }
            std::fs::create_dir_all(&to).map_err(|e| on_disk(&to, e))?;
            for found in self.sftp.read_dir(from.as_str()).await.map_err(failed)? {
                let name = found.file_name();
                let path = join(&from, &name);
                let metadata = found.metadata();
                match safe_name(&name) {
                    Some(name) if metadata.is_dir() => {
                        pending.push((path, to.join(name), depth + 1));
                    }
                    Some(name) if metadata.is_regular() => {
                        self.fetch(&path, &to.join(name), metadata.len(), overwrite, progress)
                            .await?;
                        done.files += 1;
                        done.bytes += metadata.len();
                    }
                    // Links are not followed: they could lead anywhere, or in circles.
                    _ => done.skipped.push(path),
                }
            }
        }
        Ok(done)
    }

    /// One file, visible under its name only when complete.
    async fn fetch(
        &self,
        remote: &str,
        local: &Path,
        size: u64,
        overwrite: bool,
        progress: &Progress,
    ) -> Result<()> {
        if !overwrite && local.symlink_metadata().is_ok() {
            return Err(Error::Exists(local.display().to_string()));
        }
        let parent = local.parent().unwrap_or(Path::new("."));
        // Removed on drop if the copy fails or is cancelled.
        let mut builder = tempfile::Builder::new();
        builder.prefix(".sshh-").suffix(".part");
        // The same permissions any new file would get.
        #[cfg(unix)]
        builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666));
        let part = builder
            .tempfile_in(parent)
            .map_err(|e| on_disk(parent, e))?;
        let from = self.sftp.open(remote).await.map_err(failed)?;
        let to = tokio::fs::File::from_std(part.reopen()?);
        copy(from, to, file_name(remote), size, progress).await?;
        // A replaced file keeps its permissions.
        if let Ok(old) = std::fs::metadata(local) {
            std::fs::set_permissions(part.path(), old.permissions())?;
        }
        let persisted = if overwrite {
            part.persist(local).map(drop)
        } else {
            part.persist_noclobber(local).map(drop)
        };
        persisted.map_err(|e| on_disk(local, e.error))
    }

    /// Copies a local file or directory into the remote directory `into`.
    /// Existing files are replaced only with `overwrite`.
    pub async fn upload(
        &self,
        local: &Path,
        into: &str,
        overwrite: bool,
        progress: &Progress,
    ) -> Result<Transfer> {
        let local: PathBuf = expand_home(local);
        let utf8 = |p: &Path| p.file_name().and_then(|n| n.to_str()).map(str::to_owned);
        let name = utf8(&local).ok_or_else(|| failed("name not usable"))?;
        let mut done = Transfer::default();
        let metadata = std::fs::metadata(&local).map_err(|e| on_disk(&local, e))?;
        if metadata.is_file() {
            done.bytes = self
                .store(&local, &join(into, &name), overwrite, progress)
                .await?;
            done.files = 1;
            return Ok(done);
        }
        let mut pending = vec![(local, join(into, &name), 0)];
        while let Some((from, to, depth)) = pending.pop() {
            if depth > MAX_DEPTH {
                done.skipped.push(to);
                continue;
            }
            if !self.sftp.try_exists(to.as_str()).await.map_err(failed)? {
                self.mkdir(&to).await?;
            }
            for found in std::fs::read_dir(&from).map_err(|e| on_disk(&from, e))? {
                let found = found?;
                let path = found.path();
                let kind = found.file_type()?;
                let Some(name) = utf8(&path) else {
                    done.skipped.push(path.display().to_string());
                    continue;
                };
                if kind.is_dir() {
                    pending.push((path, join(&to, &name), depth + 1));
                } else if kind.is_file() {
                    done.bytes += self
                        .store(&path, &join(&to, &name), overwrite, progress)
                        .await?;
                    done.files += 1;
                } else {
                    done.skipped.push(path.display().to_string());
                }
            }
        }
        Ok(done)
    }

    async fn store(
        &self,
        local: &Path,
        remote: &str,
        overwrite: bool,
        progress: &Progress,
    ) -> Result<u64> {
        let from = tokio::fs::File::open(local)
            .await
            .map_err(|e| on_disk(local, e))?;
        let size = from.metadata().await?.len();
        let present = self.sftp.try_exists(remote).await.map_err(failed)?;
        if present && !overwrite {
            return Err(Error::Exists(remote.to_owned()));
        }
        // A replaced file keeps its permissions, from the first byte written.
        let mut attributes = FileAttributes::empty();
        if present {
            attributes.permissions = self
                .sftp
                .metadata(remote)
                .await
                .map_err(failed)?
                .permissions;
        }
        // The new content goes beside the file, so a failure leaves the old one intact.
        let part = format!("{remote}.sshh-part");
        let flags = OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::WRITE;
        let mut to = self
            .sftp
            .open_with_flags_and_attributes(part.as_str(), flags, attributes.clone())
            .await
            .map_err(failed)?;
        let copied = async {
            let copied = copy(from, &mut to, file_name(remote), size, progress).await?;
            to.shutdown().await?;
            Ok::<_, io::Error>(copied)
        }
        .await;
        let bytes = match copied {
            Ok(bytes) => bytes,
            Err(e) => {
                let _ = self.sftp.remove_file(part.as_str()).await;
                return Err(failed(e));
            }
        };
        if present {
            // The server's umask may have narrowed them.
            let _ = self.sftp.set_metadata(part.as_str(), attributes).await;
            if self
                .sftp
                .posix_rename(part.as_str(), remote)
                .await
                .map_err(failed)?
            {
                return Ok(bytes);
            }
            // Plain SFTP rename refuses to replace a file.
            self.sftp.remove_file(remote).await.map_err(failed)?;
        }
        // If this fails the new content stays in the `.sshh-part` file.
        self.sftp
            .rename(part.as_str(), remote)
            .await
            .map_err(failed)?;
        Ok(bytes)
    }

    pub async fn close(self) {
        let _ = self.sftp.close().await;
        self.chain.close().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_the_server_stay_in_the_chosen_folder() {
        for bad in ["", ".", "..", "a/b", "/etc", "a\nb"] {
            assert_eq!(safe_name(bad), None, "{bad:?}");
        }
        assert_eq!(safe_name(".profile"), Some(".profile"));
        assert_eq!(join("/", "a"), "/a");
        assert_eq!(join("/x", "a"), "/x/a");
        assert_eq!(join("/x", "/y"), "/y");
    }
}

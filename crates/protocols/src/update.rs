//! `--update`: installs the last published package. Uses the system `curl`, `sudo` and `apt`,
//! so that only `sudo` ever sees a password.

use std::{fs, io, path::Path, process::Command};

use sha2::{Digest, Sha256};

use crate::{Error, Result};

const RELEASES: &str = "https://github.com/genti/SSH-Happens/releases";
const PACKAGE: &str = "ssh-happens";

#[derive(Debug, PartialEq, Eq)]
struct Release {
    version: (u64, u64, u64),
    file: String,
    sha256: String,
}

impl Release {
    fn name(&self) -> String {
        let (major, minor, patch) = self.version;
        format!("{major}.{minor}.{patch}")
    }
}

fn version(text: &str) -> Option<(u64, u64, u64)> {
    let mut parts = text.split('.').map(|p| p.parse().ok());
    let found = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(found)
}

/// The Debian package listed in a `SHA256SUMS` file.
fn latest(list: &str) -> Option<Release> {
    list.lines().find_map(|line| {
        let (sha256, file) = line.split_once("  ")?;
        if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        // It comes from the network and becomes part of an address and of a file name: only
        // the exact form of our packages is accepted.
        let number = file
            .strip_prefix(PACKAGE)?
            .strip_prefix('_')?
            .strip_suffix("_amd64.deb")?;
        Some(Release {
            version: version(number)?,
            file: file.to_owned(),
            sha256: sha256.to_ascii_lowercase(),
        })
    })
}

fn fetch(address: &str, to: &Path) -> Result<()> {
    let status = Command::new("curl")
        .args(["--fail", "--location", "--silent", "--show-error"])
        .args(["--proto", "=https", "--connect-timeout", "10", "--output"])
        .arg(to)
        .arg(address)
        .status()
        .map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => Error::Other("the curl program is required".into()),
            _ => Error::Io(e),
        })?;
    if status.success() {
        Ok(())
    } else {
        Err(Error::Other(format!("download failed: {address}")))
    }
}

/// Downloads the checksum list of the last release and, if it is newer than `current`, the
/// package, checked against it. `None` when up to date.
fn download(current: &str, dir: &Path) -> Result<Option<(String, std::path::PathBuf)>> {
    let list = dir.join("SHA256SUMS");
    fetch(&format!("{RELEASES}/latest/download/SHA256SUMS"), &list)?;
    let release = latest(&fs::read_to_string(&list)?)
        .ok_or_else(|| Error::Other("no published package".into()))?;
    if version(current).is_some_and(|current| release.version <= current) {
        return Ok(None);
    }
    println!("Downloading version {}…", release.name());
    let package = dir.join(&release.file);
    fetch(
        &format!("{RELEASES}/download/v{}/{}", release.name(), release.file),
        &package,
    )?;
    let found: String = Sha256::digest(fs::read(&package)?)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if found != release.sha256 {
        return Err(Error::Other(
            "the downloaded file does not match the published checksum: not installing".into(),
        ));
    }
    Ok(Some((release.name(), package)))
}

/// Run from a terminal: `sudo` asks there for the password.
pub fn update(current: &str) -> Result<()> {
    if !cfg!(all(target_os = "linux", target_arch = "x86_64"))
        || !Path::new("/usr/bin/apt").exists()
    {
        return Err(Error::Other(
            "--update works only on 64-bit (amd64) Debian, Ubuntu and derivatives".into(),
        ));
    }
    let dir = tempfile::tempdir()?;
    // Readable by the unprivileged user apt reads packages with; writable only by us.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755))?;
    }
    let Some((name, package)) = download(current, dir.path())? else {
        println!("You already have the latest published version ({current}).");
        return Ok(());
    };
    println!("Installing version {name} (you have {current})…");
    #[cfg(unix)]
    let root = std::os::unix::fs::MetadataExt::uid(&fs::metadata("/proc/self")?) == 0;
    #[cfg(not(unix))]
    let root = false;
    let mut install = Command::new(if root { "apt" } else { "sudo" });
    if !root {
        install.arg("apt");
    }
    if !install.arg("install").arg(&package).status()?.success() {
        return Err(Error::Other("installation failed".into()));
    }
    println!("Done. If the app is open, close and reopen it.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(name: &str) -> String {
        format!("{}  {name}\n", "AB".repeat(32))
    }

    #[test]
    fn the_package_is_read_from_the_checksum_list() {
        let list = [
            line("ssh-happens_0.17.0_x64-setup.exe"),
            line("ssh-happens_0.17.0_amd64.deb"),
            line("sshh-linux-amd64"),
        ]
        .concat();
        let found = latest(&list).unwrap();
        assert_eq!(found.name(), "0.17.0");
        assert_eq!(found.file, "ssh-happens_0.17.0_amd64.deb");
        assert_eq!(found.sha256, "ab".repeat(32));
    }

    #[test]
    fn entries_that_cannot_be_trusted_are_skipped() {
        for name in [
            "ssh-happens_../1.0.0_amd64.deb",
            "http://elsewhere/ssh-happens_1.0.0_amd64.deb",
            "ssh-happens_1.0_amd64.deb",
            "other_1.0.0_amd64.deb",
        ] {
            assert_eq!(latest(&line(name)), None, "{name}");
        }
        assert_eq!(latest("abcd  ssh-happens_1.0.0_amd64.deb"), None, "short");
        assert_eq!(latest("<html>error</html>"), None);
    }

    #[test]
    #[ignore = "downloads from the published releases"]
    fn downloads_a_newer_package_and_nothing_when_up_to_date() {
        let dir = tempfile::tempdir().unwrap();
        let (_, package) = download("0.0.1", dir.path()).unwrap().unwrap();
        assert!(fs::metadata(package).unwrap().len() > 1_000_000);
        assert!(download("999.0.0", dir.path()).unwrap().is_none());
    }
}

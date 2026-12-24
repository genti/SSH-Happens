//! Looking for a newer release, and `--update`, which installs it. Uses the system `curl`,
//! `sudo` and `apt`, so that only `sudo` ever sees a password.

use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

use sha2::{Digest, Sha256};

use crate::{Error, Result};

const RELEASES: &str = "https://github.com/genti/SSH-Happens/releases";
const PACKAGE: &str = "ssh-happens";
const DEB: &str = "_amd64.deb";
const WINDOWS_SETUP: &str = "_x64-setup.exe";

/// How this copy of the application can be replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// Installed from the `.deb`: `apt`, after the system has asked for the password.
    Apt,
    /// The Windows installer, which takes over once the application has closed.
    Installer,
    /// Anything else (AppImage, macOS, a build from sources): downloaded by hand.
    ByHand,
}

pub fn way() -> Way {
    let exe = std::env::current_exe().unwrap_or_default();
    if cfg!(all(windows, target_arch = "x86_64")) {
        Way::Installer
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64"))
        && exe.starts_with("/usr/bin")
        && Path::new("/usr/bin/apt").exists()
        && Path::new("/usr/bin/pkexec").exists()
    {
        Way::Apt
    } else {
        Way::ByHand
    }
}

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

/// The package ending with `suffix` listed in a `SHA256SUMS` file.
fn latest(list: &str, suffix: &str) -> Option<Release> {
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
            .strip_suffix(suffix)?;
        Some(Release {
            version: version(number)?,
            file: file.to_owned(),
            sha256: sha256.to_ascii_lowercase(),
        })
    })
}

/// The version a checksum list offers, if it is later than `current`.
fn announced(list: &str, current: &str) -> Option<String> {
    let release = latest(list, DEB)?;
    (release.version > version(current)?).then(|| release.name())
}

/// Asks GitHub for the last release: only its list of files is downloaded. `None` when up to
/// date; nothing about this computer is sent.
pub fn newer(current: &str) -> Result<Option<String>> {
    let dir = tempfile::tempdir()?;
    let list = dir.path().join("SHA256SUMS");
    fetch(&format!("{RELEASES}/latest/download/SHA256SUMS"), &list)?;
    Ok(announced(&fs::read_to_string(&list)?, current))
}

/// Shows the page of the last release, where the packages are, in the user's browser.
pub fn open_download_page() -> Result<()> {
    browse(&format!("{RELEASES}/latest"))
}

/// Opens an address we built ourselves in the user's browser.
pub(crate) fn browse(address: &str) -> Result<()> {
    let opener = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let mut child = Command::new(opener).arg(address).spawn()?;
    // Collected when it ends, so that it does not stay as a zombie.
    std::thread::spawn(move || child.wait());
    Ok(())
}

pub(crate) fn fetch(address: &str, to: &Path) -> Result<()> {
    let mut curl = Command::new("curl");
    // Without this, a window of the console flashes beside the application.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut curl, 0x0800_0000);
    let status = curl
        .args(["--fail", "--location", "--silent", "--show-error"])
        .args(["--proto", "=https", "--connect-timeout", "10"])
        .args(["--max-time", "600", "--output"])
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
fn download(current: &str, suffix: &str, dir: &Path) -> Result<Option<(String, PathBuf)>> {
    let list = dir.join("SHA256SUMS");
    fetch(&format!("{RELEASES}/latest/download/SHA256SUMS"), &list)?;
    let release = latest(&fs::read_to_string(&list)?, suffix)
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

/// A folder for the downloaded package, readable by the unprivileged user `apt` reads
/// packages with and writable only by us.
fn workspace() -> Result<tempfile::TempDir> {
    let dir = tempfile::tempdir()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755))?;
    }
    Ok(dir)
}

/// Downloads the later version for the application with a window and installs it, or starts
/// its installer. Returns the version, `None` when up to date. After [`Way::Installer`] the
/// application must close.
pub fn install(current: &str) -> Result<Option<String>> {
    let way = way();
    let suffix = match way {
        Way::Apt => DEB,
        Way::Installer => WINDOWS_SETUP,
        Way::ByHand => {
            return Err(Error::Other(
                "this copy is updated by hand: use the download page".into(),
            ));
        }
    };
    let dir = workspace()?;
    let Some((name, package)) = download(current, suffix, dir.path())? else {
        return Ok(None);
    };
    if way == Way::Installer {
        // It runs after we are gone: the folder has to outlive us.
        let _ = dir.keep();
        Command::new(&package).spawn()?;
    } else if !Command::new("pkexec")
        .args(["/usr/bin/apt", "install", "--yes"])
        .arg(&package)
        .status()?
        .success()
    {
        return Err(Error::Other("installation not completed".into()));
    }
    Ok(Some(name))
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
    let dir = workspace()?;
    let Some((name, package)) = download(current, DEB, dir.path())? else {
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
        let found = latest(&list, DEB).unwrap();
        assert_eq!(found.name(), "0.17.0");
        assert_eq!(found.file, "ssh-happens_0.17.0_amd64.deb");
        assert_eq!(found.sha256, "ab".repeat(32));
        let setup = latest(&list, WINDOWS_SETUP).unwrap();
        assert_eq!(setup.file, "ssh-happens_0.17.0_x64-setup.exe");
    }

    #[test]
    fn entries_that_cannot_be_trusted_are_skipped() {
        for name in [
            "ssh-happens_../1.0.0_amd64.deb",
            "http://elsewhere/ssh-happens_1.0.0_amd64.deb",
            "ssh-happens_1.0_amd64.deb",
            "other_1.0.0_amd64.deb",
        ] {
            assert_eq!(latest(&line(name), DEB), None, "{name}");
        }
        assert_eq!(
            latest("abcd  ssh-happens_1.0.0_amd64.deb", DEB),
            None,
            "short"
        );
        assert_eq!(latest("<html>error</html>", DEB), None);
    }

    #[test]
    fn only_a_later_version_is_announced() {
        let list = line("ssh-happens_0.18.0_amd64.deb");
        assert_eq!(announced(&list, "0.17.9"), Some("0.18.0".into()));
        assert_eq!(announced(&list, "0.18.0"), None);
        assert_eq!(announced(&list, "0.19.0"), None);
        assert_eq!(announced("<html>error</html>", "0.17.0"), None);
    }

    #[test]
    #[ignore = "downloads from the published releases"]
    fn downloads_a_newer_package_and_nothing_when_up_to_date() {
        let dir = tempfile::tempdir().unwrap();
        let (_, package) = download("0.0.1", DEB, dir.path()).unwrap().unwrap();
        assert!(fs::metadata(package).unwrap().len() > 1_000_000);
        assert!(download("999.0.0", DEB, dir.path()).unwrap().is_none());
    }
}

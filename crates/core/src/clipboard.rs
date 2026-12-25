//! Clears copied secrets from the clipboard after a delay. The front end supplies the clipboard.

use std::time::{Duration, Instant};

use crate::Secret;

pub trait Clipboard {
    type Error;
    fn get(&mut self) -> Result<String, Self::Error>;
    fn set(&mut self, text: &str) -> Result<(), Self::Error>;
}

/// The desktop clipboard.
#[cfg(feature = "system-clipboard")]
#[derive(Default)]
pub struct SystemClipboard(Option<arboard::Clipboard>);

#[cfg(feature = "system-clipboard")]
impl SystemClipboard {
    fn open(&mut self) -> Result<&mut arboard::Clipboard, arboard::Error> {
        // Kept alive: on X11 the owner serves the content.
        if self.0.is_none() {
            self.0 = Some(arboard::Clipboard::new()?);
        }
        self.0.as_mut().ok_or(arboard::Error::ClipboardNotSupported)
    }
}

#[cfg(feature = "system-clipboard")]
impl SystemClipboard {
    /// Offers text selected on screen to the middle button, as Linux applications do.
    /// Elsewhere there is no such selection and nothing happens.
    pub fn set_primary(&mut self, text: &str) -> Result<(), arboard::Error> {
        #[cfg(target_os = "linux")]
        {
            use arboard::{LinuxClipboardKind, SetExtLinux};
            self.open()?
                .set()
                .clipboard(LinuxClipboardKind::Primary)
                .text(text)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = text;
            Ok(())
        }
    }

    /// What is selected, here or in another application; `None` where there is no such thing.
    pub fn primary(&mut self) -> Option<String> {
        #[cfg(target_os = "linux")]
        {
            use arboard::{GetExtLinux, LinuxClipboardKind};
            let board = self.open().ok()?;
            board
                .get()
                .clipboard(LinuxClipboardKind::Primary)
                .text()
                .ok()
        }
        #[cfg(not(target_os = "linux"))]
        None
    }
}

/// What a remote desktop shares besides text.
#[cfg(feature = "system-clipboard")]
impl SystemClipboard {
    /// Width, height and RGBA pixels.
    pub fn image(&mut self) -> Result<(usize, usize, Vec<u8>), arboard::Error> {
        let image = self.open()?.get_image()?;
        Ok((image.width, image.height, image.bytes.into_owned()))
    }

    pub fn set_image(
        &mut self,
        width: usize,
        height: usize,
        rgba: Vec<u8>,
    ) -> Result<(), arboard::Error> {
        self.open()?.set_image(arboard::ImageData {
            width,
            height,
            bytes: rgba.into(),
        })
    }

    pub fn files(&mut self) -> Result<Vec<std::path::PathBuf>, arboard::Error> {
        self.open()?.get().file_list()
    }

    pub fn set_files(&mut self, files: &[std::path::PathBuf]) -> Result<(), arboard::Error> {
        self.open()?.set().file_list(files)
    }
}

#[cfg(feature = "system-clipboard")]
impl Clipboard for SystemClipboard {
    type Error = arboard::Error;
    fn get(&mut self) -> Result<String, Self::Error> {
        self.open()?.get_text()
    }
    fn set(&mut self, text: &str) -> Result<(), Self::Error> {
        let board = self.open()?;
        // Clipboard managers are asked not to remember it.
        #[cfg(target_os = "linux")]
        {
            use arboard::SetExtLinux;
            board.set().exclude_from_history().text(text)
        }
        #[cfg(not(target_os = "linux"))]
        board.set_text(text)
    }
}

#[derive(Debug, Default)]
pub struct ClipboardCleaner {
    pending: Option<(Secret, Option<Instant>)>,
    /// The last password copied without the web view seeing it: it is not read back.
    guarded: Option<Secret>,
}

/// What "Paste" may hand to the web view.
#[derive(Debug, PartialEq)]
pub enum Readable {
    Text(String),
    /// The clipboard holds a password the application copied itself.
    Guarded,
}

impl ClipboardCleaner {
    /// Copies a secret; a zero delay means it is never cleared automatically.
    pub fn copy<C: Clipboard>(
        &mut self,
        clipboard: &mut C,
        secret: Secret,
        delay: Duration,
        now: Instant,
    ) -> Result<(), C::Error> {
        clipboard.set(secret.expose())?;
        let deadline = (!delay.is_zero()).then(|| now + delay);
        self.pending = Some((secret, deadline));
        Ok(())
    }

    /// Like [`copy`](Self::copy), for a secret that [`readable`](Self::readable) must refuse.
    pub fn copy_guarded<C: Clipboard>(
        &mut self,
        clipboard: &mut C,
        secret: Secret,
        delay: Duration,
        now: Instant,
    ) -> Result<(), C::Error> {
        self.guarded = Some(Secret::new(secret.expose()));
        self.copy(clipboard, secret, delay, now)
    }

    /// The text on the clipboard, unless it is a guarded secret.
    pub fn readable<C: Clipboard>(&self, clipboard: &mut C) -> Result<Readable, C::Error> {
        let text = clipboard.get()?;
        Ok(match &self.guarded {
            Some(secret) if secret.expose() == text => Readable::Guarded,
            _ => Readable::Text(text),
        })
    }

    /// Call periodically. Returns `true` when it cleared the clipboard.
    pub fn tick<C: Clipboard>(
        &mut self,
        clipboard: &mut C,
        now: Instant,
    ) -> Result<bool, C::Error> {
        match &self.pending {
            Some((_, Some(deadline))) if now >= *deadline => self.flush(clipboard),
            _ => Ok(false),
        }
    }

    /// Clears now (on lock or exit), unless the user copied something else meanwhile.
    pub fn flush<C: Clipboard>(&mut self, clipboard: &mut C) -> Result<bool, C::Error> {
        let Some((secret, _)) = &self.pending else {
            return Ok(false);
        };
        let ours = Secret::new(clipboard.get()?) == *secret;
        if ours {
            clipboard.set("")?;
        }
        self.pending = None;
        Ok(ours)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(String);

    impl Clipboard for Fake {
        type Error = ();
        fn get(&mut self) -> Result<String, ()> {
            Ok(self.0.clone())
        }
        fn set(&mut self, text: &str) -> Result<(), ()> {
            self.0 = text.into();
            Ok(())
        }
    }

    #[test]
    fn a_guarded_secret_is_not_read_back() {
        let (mut board, mut cleaner, now) = (
            Fake(String::new()),
            ClipboardCleaner::default(),
            Instant::now(),
        );
        cleaner
            .copy_guarded(&mut board, Secret::new("pw"), Duration::ZERO, now)
            .unwrap();
        assert_eq!(cleaner.readable(&mut board), Ok(Readable::Guarded));
        // Still refused after copying something else and then the password again by hand.
        cleaner
            .copy(&mut board, Secret::new("user"), Duration::ZERO, now)
            .unwrap();
        assert_eq!(
            cleaner.readable(&mut board),
            Ok(Readable::Text("user".into()))
        );
        board.0 = "pw".into();
        assert_eq!(cleaner.readable(&mut board), Ok(Readable::Guarded));
    }

    #[test]
    fn clears_after_delay_only_its_own_content() {
        let (mut board, mut cleaner, now) = (
            Fake(String::new()),
            ClipboardCleaner::default(),
            Instant::now(),
        );
        let delay = Duration::from_secs(30);
        cleaner
            .copy(&mut board, Secret::new("pw"), delay, now)
            .unwrap();
        assert!(!cleaner.tick(&mut board, now).unwrap());
        assert!(cleaner.tick(&mut board, now + delay).unwrap());
        assert_eq!(board.0, "");

        cleaner
            .copy(&mut board, Secret::new("pw"), delay, now)
            .unwrap();
        board.0 = "altro".into();
        assert!(!cleaner.tick(&mut board, now + delay).unwrap());
        assert_eq!(board.0, "altro");
    }
}

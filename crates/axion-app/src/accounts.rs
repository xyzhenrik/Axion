//! Accounts in the browser: the tr("Add Account") sheet, and switching by relaunching.
//!
//! Chromium allows one root cache path per process, so switching accounts (for now) saves the
//! session, shuts Chromium down and starts Axion again with `--account=ID` in the same place.
//! [`crate::browser::Browser::switch_account`] is the one entry point, so switching in-process
//! can replace this later.

use std::path::PathBuf;

use anyhow::{Context, Result};
use axion_i18n::tr;

/// A click in the sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetAction {
    Create,
    Cancel,
    ChoosePhoto,
    RemovePhoto,
}

/// The sheet asking for the new account's name (a password can be set later): its state. The
/// kit draws it (`browser/screens/account.rs`).
#[derive(Default)]
pub struct AddAccountSheet {
    open: bool,
    /// What the name field holds (the kit edits it).
    name: String,
    /// Why the last try failed (an empty name, a refused picture).
    error: Option<String>,
    /// The chosen profile picture.
    photo: Option<crate::home::Image>,
}

impl AddAccountSheet {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens with an empty name.
    pub fn open(&mut self) {
        self.open = true;
        self.name.clear();
        self.error = None;
        self.photo = None;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.photo = None;
    }

    /// The name typed, trimmed; asks for one while it is empty.
    pub fn name(&mut self) -> Option<String> {
        let name = self.name.trim().to_owned();
        self.error = name.is_empty().then(|| tr("Enter a name.").to_owned());
        (!name.is_empty()).then_some(name)
    }

    pub fn raw_name(&self) -> &str {
        &self.name
    }

    /// What the field holds (from the kit; a capture aid types one).
    pub fn set_name(&mut self, name: &str) {
        if name != self.name {
            name.clone_into(&mut self.name);
        }
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Says why the chosen picture was refused.
    pub fn show_error(&mut self, text: &str) {
        self.error = Some(text.to_owned());
    }

    /// The chosen profile picture (or none).
    pub fn set_photo(&mut self, photo: Option<&crate::home::Image>) {
        self.photo = photo.cloned();
    }

    pub fn photo(&self) -> Option<&crate::home::Image> {
        self.photo.as_ref()
    }
}

/// Starting Axion again in another account, where this window was.
#[derive(Clone, Debug, PartialEq)]
pub struct Relaunch {
    pub account: String,
    /// The window's inner size (logical px).
    pub size: (f64, f64),
    /// The window's outer position (physical px), where the platform tells it (X11).
    pub position: Option<(i32, i32)>,
    pub maximized: bool,
    /// Capture aid: the relaunched window takes this screenshot.
    pub capture: Option<PathBuf>,
    /// The program to start; none: this executable again. An update points it at the new
    /// AppImage or the rebuilt binary (the running one may be gone by then).
    pub exe: Option<PathBuf>,
    /// A tarball update that was unpacked next to the installation: swapped in right before the
    /// new process starts (Chromium has shut down, so nothing reads the old files any more).
    pub swap: Option<axion_update::Staged>,
    /// Links other apps handed to this window while it was quitting: the new process opens them.
    pub urls: Vec<String>,
}

impl Relaunch {
    pub fn args(&self) -> Vec<String> {
        let mut args = vec![
            format!("--account={}", self.account),
            format!("--size={:.0}x{:.0}", self.size.0, self.size.1),
        ];
        if let Some((x, y)) = self.position {
            args.push(format!("--position={x},{y}"));
        }
        if self.maximized {
            args.push("--maximized".to_owned());
        }
        if let Some(path) = &self.capture {
            args.push(format!("--capture={}", path.display()));
        }
        args.extend(self.urls.iter().filter(|u| crate::external_links::is_openable(u)).cloned());
        args
    }

    /// Starts the new process (call once this one's Chromium has shut down). The environment
    /// (`AXION_MONITOR`, `AXION_PROFILE_DIR` …) carries over.
    pub fn spawn(&self) -> Result<()> {
        let exe = match &self.exe {
            Some(exe) => exe.clone(),
            None => axion_update::install::current_exe().context("finding Axion's executable")?,
        };
        if let Some(staged) = &self.swap {
            match axion_update::tarball::apply_staged(staged) {
                Ok(backup) => {
                    tracing::info!(version = %staged.version, backup = %backup.display(), "installed the update");
                }
                // The old installation is still in place (the swap rolls itself back).
                Err(e) => tracing::error!("installing the update failed, starting the current version: {e}"),
            }
        }
        tracing::info!(account = %self.account, "starting Axion");
        std::process::Command::new(&exe)
            .args(self.args())
            .spawn()
            .with_context(|| format!("starting {}", exe.display()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relaunch_arguments() {
        let relaunch = Relaunch {
            account: "1a2b3c4d".into(),
            size: (1440.0, 900.0),
            position: Some((10, -20)),
            maximized: true,
            capture: Some(PathBuf::from("/tmp/x.png")),
            exe: None,
            swap: None,
            urls: vec!["https://a.example/".into(), "--evil".into()],
        };
        assert_eq!(
            relaunch.args(),
            [
                "--account=1a2b3c4d",
                "--size=1440x900",
                "--position=10,-20",
                "--maximized",
                "--capture=/tmp/x.png",
                "https://a.example/"
            ]
        );
        let plain =
            Relaunch { position: None, maximized: false, capture: None, urls: Vec::new(), ..relaunch };
        assert_eq!(plain.args(), ["--account=1a2b3c4d", "--size=1440x900"]);
    }
}

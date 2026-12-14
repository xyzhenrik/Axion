//! Axion's per-user Windows installer, and the registration it shares with the app.
//!
//! `axion-setup.exe` is this crate's binary with the app appended to it ([`payload`]): a
//! gzip-compressed tar of the release folder (`tools/package-windows.sh` builds it). Run, it
//! unpacks into `%LOCALAPPDATA%\Programs\Axion` (no administrator rights), writes a Start-menu
//! shortcut, registers Axion's URL and file handlers and its default-browser capabilities in
//! `HKCU` ([`entries`]) and an uninstall entry, whose command is the setup again
//! (`uninstall.exe`, the setup without the payload).
//!
//! Windows does not let applications make themselves the default browser: the app registers
//! (if no installer did) and opens the Default apps page of Windows Settings for Axion
//! ([`system::open_default_apps`]).
//!
//! The pure parts (payload trailer, registry entries, icon file) are platform-neutral and
//! tested on every platform; [`system`] does the Windows calls.

pub mod entries;
pub mod ico;
pub mod payload;
#[cfg(windows)]
pub mod system;

/// What can go wrong while installing or uninstalling.
#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("the setup carries no Axion (payload missing or damaged)")]
    NoPayload,
    #[error("{what} failed (Windows error {code})")]
    Win32 { what: &'static str, code: u32 },
    #[error("Axion is still running from {0}: close it and try again")]
    InUse(String),
    #[error("{0} is not set")]
    NoEnv(&'static str),
}

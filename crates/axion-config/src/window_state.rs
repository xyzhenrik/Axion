//! What is remembered of the window between runs: where it was, how big, whether it was
//! maximized or fullscreen, and which sidebar panels were open (`window.toml` in the
//! profile directory; whether and how it is used is `[window]` in the settings).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::ConfigError;

/// File name inside the account's profile directory.
pub const WINDOW_STATE_FILE: &str = "window.toml";

/// The remembered window. Every field is optional/defaulted: a missing or damaged file just
/// means the window opens as it would the first time.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowState {
    /// Inner size in logical pixels (the restored size when maximized).
    pub width: f64,
    pub height: f64,
    /// Outer position in physical pixels, where the platform reports one (not on Wayland).
    pub x: Option<i32>,
    pub y: Option<i32>,
    /// Name of the monitor the window was on.
    pub monitor: Option<String>,
    pub maximized: bool,
    pub fullscreen: bool,
    /// The docked sidebar was open (`None`: no opinion, use `layout.sidebar_visible`).
    pub sidebar_open: Option<bool>,
    pub tabs_section_open: Option<bool>,
    pub saved_section_open: Option<bool>,
    pub private_section_open: Option<bool>,
    /// The Picture in Picture window's size (logical px) as the user last made it: its area is
    /// kept for the next video, whatever its shape.
    pub pip_width: Option<f64>,
    pub pip_height: Option<f64>,
    /// The file exists but could not be read (not "missing", not "damaged"): the defaults are
    /// in use and the file is never written over.
    #[serde(skip)]
    unreadable: bool,
}

impl WindowState {
    pub fn path(profile: &Path) -> PathBuf {
        profile.join(WINDOW_STATE_FILE)
    }

    /// The file of the window in place `slot` of an account's windows (several windows in
    /// one process): `window.toml` for the first, `window-2.toml`, `window-3.toml` ... after.
    pub fn path_of_slot(profile: &Path, slot: u32) -> PathBuf {
        match slot {
            0 => Self::path(profile),
            n => profile.join(format!("window-{}.toml", n + 1)),
        }
    }

    /// Reads the file; a missing or unreadable one gives the defaults (logged if damaged).
    pub fn load(profile: &Path) -> Self {
        Self::load_slot(profile, 0)
    }

    /// Reads the file of window `slot` (see [`WindowState::path_of_slot`]).
    pub fn load_slot(profile: &Path, slot: u32) -> Self {
        let path = Self::path_of_slot(profile, slot);
        match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|e| {
                // Kept aside, so the next save (which replaces the file) loses nothing.
                let bad = path.with_extension("toml.bad");
                tracing::warn!(
                    "{} is not valid ({e}); ignoring it (kept as {})",
                    path.display(),
                    bad.display()
                );
                if let Err(e) = std::fs::rename(&path, &bad) {
                    tracing::warn!("keeping the damaged window state failed: {e}");
                }
                Self::default()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => {
                tracing::warn!(
                    "{} could not be read ({e}); using the defaults, the file is left alone",
                    path.display()
                );
                Self { unreadable: true, ..Self::default() }
            }
        }
    }

    /// Writes the file atomically (temp file, then rename).
    pub fn save(&self, profile: &Path) -> Result<(), ConfigError> {
        self.save_slot(profile, 0)
    }

    /// Writes the file of window `slot` (see [`WindowState::path_of_slot`]).
    pub fn save_slot(&self, profile: &Path, slot: u32) -> Result<(), ConfigError> {
        if self.unreadable {
            return Ok(());
        }
        let path = Self::path_of_slot(profile, slot);
        let write_err = |source| ConfigError::Write { path: path.clone(), source };
        let text = toml::to_string_pretty(self)?;
        std::fs::create_dir_all(profile).map_err(write_err)?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text).map_err(write_err)?;
        std::fs::rename(&tmp, &path).map_err(write_err)
    }

    /// Whether a size was ever remembered.
    pub fn has_size(&self) -> bool {
        self.width >= 1.0 && self.height >= 1.0
    }
}

/// A monitor's rectangle in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonitorRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Whether a window whose outer rectangle is `(x, y, width, height)` (physical px) shows at
/// least `min_visible` pixels both ways on one of `monitors`. With no monitor known the
/// position is trusted.
pub fn is_visible(
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    min_visible: u32,
    monitors: &[MonitorRect],
) -> bool {
    if monitors.is_empty() {
        return true;
    }
    let need = i64::from(min_visible).min(i64::from(width)).min(i64::from(height));
    monitors.iter().any(|m| {
        let left = i64::from(x).max(i64::from(m.x));
        let right = (i64::from(x) + i64::from(width)).min(i64::from(m.x) + i64::from(m.width));
        let top = i64::from(y).max(i64::from(m.y));
        let bottom = (i64::from(y) + i64::from(height)).min(i64::from(m.y) + i64::from(m.height));
        right - left >= need && bottom - top >= need
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_window_slot_has_its_file() {
        let d = dir("slots");
        assert_eq!(WindowState::path_of_slot(&d, 0), d.join("window.toml"));
        assert_eq!(WindowState::path_of_slot(&d, 1), d.join("window-2.toml"));
        let first = WindowState { width: 800.0, height: 600.0, ..Default::default() };
        let second = WindowState { width: 1000.0, height: 700.0, maximized: true, ..Default::default() };
        first.save_slot(&d, 0).unwrap();
        second.save_slot(&d, 1).unwrap();
        assert_eq!(WindowState::load(&d), first);
        assert_eq!(WindowState::load_slot(&d, 1), second);
        assert_eq!(WindowState::load_slot(&d, 2), WindowState::default(), "missing: defaults");
        let _ = std::fs::remove_dir_all(&d);
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("axion-window-state-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    /// A damaged file is kept aside before a save replaces it; an unreadable one is not
    /// written over at all.
    #[test]
    fn a_damaged_file_is_kept_and_an_unreadable_one_is_never_overwritten() {
        let d = dir("bad");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(WindowState::path(&d), "width = [oops").unwrap();
        let loaded = WindowState::load(&d);
        assert_eq!(loaded, WindowState::default());
        assert!(!WindowState::path(&d).exists());
        assert_eq!(std::fs::read_to_string(d.join("window.toml.bad")).unwrap(), "width = [oops");
        // A directory where the file should be: reading fails with something but NotFound.
        let d2 = dir("unreadable");
        std::fs::create_dir_all(WindowState::path(&d2)).unwrap();
        let loaded = WindowState::load(&d2);
        assert!(loaded.unreadable);
        loaded.save(&d2).unwrap();
        assert!(WindowState::path(&d2).is_dir(), "still the directory: nothing was written over it");
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&d2);
    }

    #[test]
    fn round_trips() {
        let d = dir("rt");
        let state = WindowState {
            width: 1200.0,
            height: 800.0,
            x: Some(-30),
            y: Some(40),
            monitor: Some("HDMI-A-1".into()),
            maximized: true,
            sidebar_open: Some(false),
            pip_width: Some(640.0),
            pip_height: Some(360.0),
            ..WindowState::default()
        };
        assert!(state.save(&d).is_ok());
        assert_eq!(WindowState::load(&d), state);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn missing_or_damaged_file_is_default() {
        let d = dir("bad");
        assert_eq!(WindowState::load(&d), WindowState::default());
        assert!(std::fs::create_dir_all(&d).is_ok());
        assert!(std::fs::write(WindowState::path(&d), "width = [").is_ok());
        assert!(!WindowState::load(&d).has_size());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn visibility_needs_overlap_with_a_monitor() {
        let m = [MonitorRect { x: 0, y: 0, width: 1920, height: 1080 }];
        assert!(is_visible(100, 100, 800, 600, 120, &m));
        assert!(is_visible(1800, 900, 800, 600, 120, &m));
        assert!(!is_visible(1850, 100, 800, 600, 120, &m));
        // Second monitor unplugged.
        assert!(!is_visible(2500, 0, 800, 600, 120, &m));
        assert!(is_visible(2500, 0, 800, 600, 120, &[]));
        assert!(!is_visible(-790, 0, 800, 600, 120, &m));
    }
}

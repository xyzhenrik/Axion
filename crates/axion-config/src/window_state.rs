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

/// A connected monitor as the restored window sees it: all of it, the part windows may use
/// (without the taskbar or panels; the whole monitor where the platform does not say), and its
/// scale factor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonitorArea {
    pub bounds: MonitorRect,
    pub work: MonitorRect,
    pub scale: f64,
}

/// How [`fit_placement`] treats a remembered window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FitRules {
    /// The smallest inner size (logical px); wins over the monitor's size.
    pub min_size: (f64, f64),
    /// A remembered position counts only while this much of the window (logical px each way)
    /// is on a monitor.
    pub min_visible_px: u32,
    /// What the window adds around its inner size (logical px: outer minus inner, scaled with
    /// the monitor like the frame Windows draws).
    pub frame: (f64, f64),
    /// The window must lie inside its monitor's work area: a window reaching past it is moved
    /// in, and a position on no monitor becomes a centred place on the first monitor. Without
    /// it a position that is still visible is kept as it was, and one on no monitor is dropped
    /// (the platform places the window), as Linux window managers expect.
    pub contain: bool,
}

/// Where a remembered window opens, fitted to the monitors connected now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FittedPlacement {
    /// Inner size, logical px.
    pub size: (f64, f64),
    /// Outer position, physical px (`None`: the platform decides).
    pub position: Option<(i32, i32)>,
    /// The position was changed (moved into the work area or given a new place).
    pub moved: bool,
}

/// Fits a remembered window (logical inner `size`, physical outer `position`) to `monitors`
/// (the primary one first). The window's monitor is the one holding the most of it (else the
/// one holding its top-left corner, else the first). Its size is cut down to that monitor's
/// work area at that monitor's scale (a size saved at 100 % can be too big at 150 %); with no
/// usable position it is cut to the largest monitor instead (the platform picks the monitor).
/// See [`FitRules::contain`] for the position. A placement that already fits its monitor's work
/// area comes back unchanged.
pub fn fit_placement(
    size: (f64, f64),
    position: Option<(i32, i32)>,
    monitors: &[MonitorArea],
    rules: &FitRules,
) -> FittedPlacement {
    let floor = |s: (f64, f64)| (s.0.max(rules.min_size.0), s.1.max(rules.min_size.1));
    let Some(first) = monitors.first() else {
        return FittedPlacement { size: floor(size), position, moved: false };
    };
    let scale_of = |m: &MonitorArea| if m.scale.is_finite() && m.scale > 0.0 { m.scale } else { 1.0 };
    // The inner size (logical px) that fills the work area of `m`.
    let room = |m: &MonitorArea| {
        let scale = scale_of(m);
        (
            (f64::from(m.work.width) / scale - rules.frame.0).max(0.0),
            (f64::from(m.work.height) / scale - rules.frame.1).max(0.0),
        )
    };
    // The window's outer size on `m`, physical px.
    let outer = |s: (f64, f64), m: &MonitorArea| {
        let scale = scale_of(m);
        (((s.0 + rules.frame.0) * scale).round() as u32, ((s.1 + rules.frame.1) * scale).round() as u32)
    };
    let rects: Vec<MonitorRect> = monitors.iter().map(|m| m.bounds).collect();
    // The saved position's monitor, and whether the window is still visible from there.
    let placed = position.and_then(|(x, y)| {
        // Shared area in logical px: each monitor sees the window at its own scale.
        let share = |m: &MonitorArea| {
            let (w, h) = outer(size, m);
            overlap((x, y, w, h), &m.bounds) as f64 / (scale_of(m) * scale_of(m))
        };
        let holder = monitors
            .iter()
            .max_by(|a, b| share(a).total_cmp(&share(b)))
            .filter(|m| share(m) > 0.0)
            .or_else(|| monitors.iter().find(|m| contains(&m.bounds, x, y)))
            .unwrap_or(first);
        let scale = scale_of(holder);
        let (w, h) = outer(size, holder);
        let need = (f64::from(rules.min_visible_px) * scale) as u32;
        is_visible(x, y, w, h, need, &rects).then_some(((x, y), holder))
    });
    match placed {
        Some(((x, y), monitor)) => {
            let (max_w, max_h) = room(monitor);
            let size = floor((size.0.min(max_w), size.1.min(max_h)));
            if !rules.contain {
                return FittedPlacement { size, position: Some((x, y)), moved: false };
            }
            let (w, h) = outer(size, monitor);
            let fitted = (
                clamp_into(x, w, monitor.work.x, monitor.work.width),
                clamp_into(y, h, monitor.work.y, monitor.work.height),
            );
            FittedPlacement { size, position: Some(fitted), moved: fitted != (x, y) }
        }
        None if rules.contain && position.is_some() => {
            // Lost (its monitor is gone): centred on the first monitor's work area.
            let (max_w, max_h) = room(first);
            let size = floor((size.0.min(max_w), size.1.min(max_h)));
            let (w, h) = outer(size, first);
            let x = first.work.x + (first.work.width.saturating_sub(w) / 2) as i32;
            let y = first.work.y + (first.work.height.saturating_sub(h) / 2) as i32;
            FittedPlacement { size, position: Some((x, y)), moved: true }
        }
        None => {
            // The platform places the window, on a monitor of its choice: the largest bounds it.
            let (max_w, max_h) =
                monitors.iter().map(room).fold((0.0_f64, 0.0_f64), |(w, h), (mw, mh)| (w.max(mw), h.max(mh)));
            let size = if max_w > 0.0 && max_h > 0.0 { (size.0.min(max_w), size.1.min(max_h)) } else { size };
            FittedPlacement { size: floor(size), position: None, moved: position.is_some() }
        }
    }
}

/// The pixels a rectangle `(x, y, w, h)` shares with `m`.
fn overlap((x, y, w, h): (i32, i32, u32, u32), m: &MonitorRect) -> i64 {
    let left = i64::from(x).max(i64::from(m.x));
    let right = (i64::from(x) + i64::from(w)).min(i64::from(m.x) + i64::from(m.width));
    let top = i64::from(y).max(i64::from(m.y));
    let bottom = (i64::from(y) + i64::from(h)).min(i64::from(m.y) + i64::from(m.height));
    (right - left).max(0) * (bottom - top).max(0)
}

fn contains(m: &MonitorRect, x: i32, y: i32) -> bool {
    i64::from(x) >= i64::from(m.x)
        && i64::from(y) >= i64::from(m.y)
        && i64::from(x) < i64::from(m.x) + i64::from(m.width)
        && i64::from(y) < i64::from(m.y) + i64::from(m.height)
}

/// `pos` moved so that `len` pixels from it lie in `start..start + room` (at `start` when they
/// do not fit).
fn clamp_into(pos: i32, len: u32, start: i32, room: u32) -> i32 {
    let last = i64::from(start) + i64::from(room) - i64::from(len);
    i64::from(pos).min(last).max(i64::from(start)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(x: i32, y: i32, width: u32, height: u32, taskbar: u32, scale: f64) -> MonitorArea {
        let bounds = MonitorRect { x, y, width, height };
        MonitorArea { bounds, work: MonitorRect { height: height - taskbar, ..bounds }, scale }
    }

    fn rules(contain: bool) -> FitRules {
        FitRules { min_size: (320.0, 240.0), min_visible_px: 120, frame: (0.0, 0.0), contain }
    }

    #[test]
    fn a_placement_that_fits_is_unchanged() {
        let monitors = [monitor(0, 0, 1920, 1080, 48, 1.0), monitor(1920, 0, 2560, 1440, 0, 1.0)];
        for contain in [false, true] {
            let fit = fit_placement((1200.0, 800.0), Some((100, 50)), &monitors, &rules(contain));
            assert_eq!(
                fit,
                FittedPlacement { size: (1200.0, 800.0), position: Some((100, 50)), moved: false }
            );
            let fit = fit_placement((1200.0, 800.0), Some((2000, 100)), &monitors, &rules(contain));
            assert_eq!(fit.position, Some((2000, 100)));
            assert_eq!(fit.size, (1200.0, 800.0));
        }
    }

    /// 1440 x 900 saved at 100 %, the monitor now runs at 150 %: the window is cut to the work
    /// area (1920 x 1032 physical = 1280 x 688 logical) and moved into it.
    #[test]
    fn a_size_from_another_scale_is_cut_to_the_work_area() {
        let monitors = [monitor(0, 0, 1920, 1080, 48, 1.5)];
        let fit = fit_placement((1440.0, 900.0), Some((240, 90)), &monitors, &rules(true));
        assert_eq!(fit.size, (1280.0, 688.0));
        assert_eq!(fit.position, Some((0, 0)));
        assert!(fit.moved);
        // Without `contain` (Linux) the visible position stays; the size is still cut.
        let fit = fit_placement((1440.0, 900.0), Some((240, 90)), &monitors, &rules(false));
        assert_eq!(fit, FittedPlacement { size: (1280.0, 688.0), position: Some((240, 90)), moved: false });
    }

    #[test]
    fn a_window_reaching_under_the_taskbar_is_moved_up() {
        let monitors = [monitor(0, 0, 1920, 1080, 48, 1.0)];
        let fit = fit_placement((800.0, 600.0), Some((1500, 700)), &monitors, &rules(true));
        assert_eq!(fit.position, Some((1120, 432)));
        assert_eq!(fit.size, (800.0, 600.0));
    }

    #[test]
    fn the_frame_counts_against_the_work_area() {
        let monitors = [monitor(0, 0, 1920, 1080, 40, 1.0)];
        let r = FitRules { frame: (16.0, 39.0), ..rules(true) };
        let fit = fit_placement((2000.0, 2000.0), Some((0, 0)), &monitors, &r);
        assert_eq!(fit.size, (1904.0, 1001.0));
        assert_eq!(fit.position, Some((0, 0)));
    }

    #[test]
    fn a_position_on_an_unplugged_monitor() {
        // The second monitor (right of the first) is gone.
        let monitors = [monitor(0, 0, 1920, 1080, 40, 1.0)];
        let fit = fit_placement((1000.0, 700.0), Some((2600, 100)), &monitors, &rules(true));
        assert_eq!(fit, FittedPlacement { size: (1000.0, 700.0), position: Some((460, 170)), moved: true });
        let fit = fit_placement((1000.0, 700.0), Some((2600, 100)), &monitors, &rules(false));
        assert_eq!(fit, FittedPlacement { size: (1000.0, 700.0), position: None, moved: true });
    }

    #[test]
    fn a_minimized_windows_parking_place_is_off_screen() {
        // Windows reports -32000, -32000 for a minimized window.
        let monitors = [monitor(0, 0, 1920, 1080, 40, 1.25)];
        let fit = fit_placement((1200.0, 800.0), Some((-32000, -32000)), &monitors, &rules(true));
        assert!(fit.moved);
        let (x, y) = fit.position.unwrap();
        assert!(x >= 0 && y >= 0 && x + 1500 <= 1920 && y + 1000 <= 1040, "{x},{y}");
    }

    #[test]
    fn the_window_belongs_to_the_monitor_holding_most_of_it() {
        // Left 1080p at 100 %, right 4K at 200 % (work area without its taskbar).
        let monitors = [monitor(0, 0, 1920, 1080, 40, 1.0), monitor(1920, 0, 3840, 2160, 80, 2.0)];
        // Mostly on the 4K one: its scale and work area apply (3840 / 2 = 1920 logical wide).
        let fit = fit_placement((1800.0, 1000.0), Some((1900, 50)), &monitors, &rules(true));
        assert_eq!(fit.size, (1800.0, 1000.0));
        assert_eq!(fit.position, Some((1920, 50)));
        // Mostly on the 1080p one: cut to it.
        let fit = fit_placement((2400.0, 1400.0), Some((10, 10)), &monitors, &rules(true));
        assert_eq!(fit.size, (1920.0, 1040.0));
        assert_eq!(fit.position, Some((0, 0)));
    }

    #[test]
    fn without_a_position_the_largest_monitor_bounds_the_size() {
        let monitors = [monitor(0, 0, 1920, 1080, 0, 1.0), monitor(1920, 0, 2560, 1440, 0, 1.0)];
        let fit = fit_placement((3000.0, 1200.0), None, &monitors, &rules(true));
        assert_eq!(fit, FittedPlacement { size: (2560.0, 1200.0), position: None, moved: false });
        assert_eq!(fit_placement((100.0, 100.0), None, &[], &rules(true)).size, (320.0, 240.0));
    }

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

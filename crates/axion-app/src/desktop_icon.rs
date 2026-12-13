//! The dock / task bar icon follows the dark / light chrome (Linux).
//!
//! On Wayland the compositor takes an application's icon only from the installed `axion.desktop`
//! entry and the icon theme (see `desktop_integration`), and winit has no per-window icon there.
//! So when the chrome's effective scheme changes (`appearance.app_icon`, see `app_icon.rs`),
//! Axion rewrites its own per-user icon files under `$XDG_DATA_HOME/icons/hicolor` with the
//! matching tile and sends KDE's "icons changed" signal (GNOME re-reads on a file change).
//!
//! Rules:
//! - Only when the per-user entry is installed (never creates an integration, never touches a
//!   system directory) and not inside a Flatpak or Snap sandbox.
//! - Never before the first frame, and at most one write per `appearance.app_icon_debounce_ms`
//!   (a flip inside the window is coalesced into one write of the newest tile).
//! - Only files that differ are written, each through a temporary file and a rename.
//! - One writer at a time across windows and processes (a lock file in the runtime directory).

use crate::desktop_integration::{self, Target, Tile};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How often the worker checks whether the first frame is out.
const FIRST_FRAME_POLL: Duration = Duration::from_millis(200);

#[derive(Default)]
struct Shared {
    /// The tile the newest request wants, until the worker takes it.
    wanted: Option<Tile>,
    debounce: Duration,
    /// Set by the first presented frame; also the start of the first quiet period.
    first_frame: Option<Instant>,
    /// The last write (or, before any, the first frame).
    last_activity: Option<Instant>,
    worker_running: bool,
}

static SHARED: Mutex<Shared> = Mutex::new(Shared {
    wanted: None,
    debounce: Duration::ZERO,
    first_frame: None,
    last_activity: None,
    worker_running: false,
});

/// The first frame was presented: icon writes may start (after one debounce period).
pub fn mark_first_frame() {
    let Ok(mut s) = SHARED.lock() else { return };
    if s.first_frame.is_none() {
        let now = Instant::now();
        s.first_frame = Some(now);
        s.last_activity = Some(now);
    }
}

/// Asks for the installed icon to show `tile`. Cheap; the write happens on a thread of its own,
/// later. Does nothing where the integration cannot or must not be touched.
pub fn want(tile: Tile, debounce_ms: u32) {
    if !cfg!(target_os = "linux")
        || !desktop_integration::allowed_for_this_run()
        || sandboxed(|k| std::env::var_os(k).is_some(), Path::new("/.flatpak-info").exists())
    {
        return;
    }
    let Ok(mut s) = SHARED.lock() else { return };
    s.wanted = Some(tile);
    s.debounce = Duration::from_millis(u64::from(debounce_ms));
    if s.worker_running {
        return;
    }
    s.worker_running = true;
    drop(s);
    if let Err(e) = std::thread::Builder::new().name("desktop-icon".into()).spawn(worker) {
        tracing::debug!("desktop icon: no thread: {e}");
        if let Ok(mut s) = SHARED.lock() {
            s.worker_running = false;
        }
    }
}

/// Inside a Flatpak or Snap sandbox the host's icon theme is out of reach (`env` tells whether a
/// variable is set, `flatpak_info` whether `/.flatpak-info` exists).
pub fn sandboxed(env: impl Fn(&str) -> bool, flatpak_info: bool) -> bool {
    flatpak_info || env("FLATPAK_ID") || env("SNAP")
}

/// How long to wait before the next write: the rest of the debounce period after `last`.
pub fn wait_needed(last: Option<Instant>, now: Instant, debounce: Duration) -> Duration {
    last.map_or(Duration::ZERO, |l| (l + debounce).saturating_duration_since(now))
}

fn worker() {
    loop {
        // Nothing before the first frame.
        let (first, last, debounce) = match SHARED.lock() {
            Ok(s) => (s.first_frame, s.last_activity, s.debounce),
            Err(_) => return,
        };
        if first.is_none() {
            std::thread::sleep(FIRST_FRAME_POLL);
            continue;
        }
        let wait = wait_needed(last, Instant::now(), debounce);
        if !wait.is_zero() {
            std::thread::sleep(wait);
        }
        let tile = {
            let Ok(mut s) = SHARED.lock() else { return };
            match s.wanted.take() {
                Some(t) => t,
                None => {
                    s.worker_running = false;
                    return;
                }
            }
        };
        let wrote = switch(tile);
        // A request that came in meanwhile loops again; none ends the worker above.
        if wrote && let Ok(mut s) = SHARED.lock() {
            s.last_activity = Some(Instant::now());
        }
    }
}

/// Writes `tile` into the real per-user icons under the lock. Returns whether anything changed.
fn switch(tile: Tile) -> bool {
    let Some(target) = Target::current() else { return false };
    if !desktop_integration::is_installed(&target) {
        return false;
    }
    let Some(_lock) = WriterLock::acquire(&lock_path()) else {
        tracing::debug!("desktop icon: another Axion is writing the icon");
        return false;
    };
    match apply(&target, tile) {
        Ok(true) => {
            tracing::info!(?tile, "dock icon switched: rewrote the installed icon files");
            refresh(&target);
            true
        }
        Ok(false) => false,
        Err(e) => {
            tracing::warn!("desktop icon: {e}");
            false
        }
    }
}

/// Makes the installed icon files hold `tile`: nothing when the per-user entry is not installed
/// (never creates one), otherwise every file that differs is replaced atomically. Returns
/// whether anything was written.
pub fn apply(target: &Target, tile: Tile) -> std::io::Result<bool> {
    if !desktop_integration::is_installed(target) {
        return Ok(false);
    }
    let mut changed = false;
    for (path, bytes) in target.icon_files(tile) {
        changed |= desktop_integration::write_if_changed(&path, bytes)?;
    }
    Ok(changed)
}

/// Cache signals after a flip: KDE's "icons changed" broadcast (the dock reloads the icon from
/// the files), and GTK's icon cache when one exists there (a stale cache would hide the files).
/// No `kbuildsycoca`: the entry itself did not change.
fn refresh(target: &Target) {
    let hicolor = target.hicolor();
    if hicolor.join("icon-theme.cache").exists() {
        desktop_integration::run(
            "gtk-update-icon-cache",
            &["-f".as_ref(), "-t".as_ref(), "-q".as_ref(), hicolor.as_os_str()],
        );
    }
    desktop_integration::notify_icons_changed();
}

/// Where the writer lock lives: the runtime directory (per user, gone at logout).
fn lock_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_dir())
        .unwrap_or_else(std::env::temp_dir)
        .join("axion-icon.lock")
}

/// An exclusive advisory lock on a file, released when dropped (or when the process dies).
pub struct WriterLock {
    /// Held open: the lock goes with the file handle.
    _file: std::fs::File,
}

impl WriterLock {
    /// `None` when another holder has it (or the file cannot be opened).
    pub fn acquire(path: &Path) -> Option<Self> {
        let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path).ok()?;
        file.try_lock().ok()?;
        Some(Self { _file: file })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("axion-desktop-icon-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch dir");
        dir
    }

    fn target(data_home: &Path) -> Target {
        Target {
            data_home: data_home.to_path_buf(),
            exe: PathBuf::from("/usr/bin/axion"),
            version: "1.0.0".into(),
        }
    }

    #[test]
    fn nothing_is_created_without_an_installed_entry() {
        let dir = scratch("none");
        let t = target(&dir);
        assert!(!apply(&t, Tile::Dark).expect("apply"));
        assert_eq!(std::fs::read_dir(&dir).expect("dir").count(), 0, "no files, no folders");
        // An entry that Axion did not write does not count either.
        std::fs::create_dir_all(dir.join("applications")).expect("dir");
        std::fs::write(dir.join("applications/axion.desktop"), "[Desktop Entry]\nName=Axion\n")
            .expect("write");
        assert!(!apply(&t, Tile::Dark).expect("apply"));
        assert!(!dir.join("icons").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_flip_rewrites_the_icons_once_and_back() {
        let dir = scratch("flip");
        let t = target(&dir);
        assert!(desktop_integration::install(&t).expect("install"));
        assert_eq!(t.installed_tile(), Tile::Light);
        assert!(desktop_integration::is_up_to_date(&t));
        // Already light: nothing to write.
        assert!(!apply(&t, Tile::Light).expect("light"));
        assert!(apply(&t, Tile::Dark).expect("dark"));
        assert_eq!(t.installed_tile(), Tile::Dark);
        // Only files that differ are written: the second call changes nothing.
        assert!(!apply(&t, Tile::Dark).expect("dark again"));
        // A restart must not flip the dark set back to light, nor count as stale.
        assert!(desktop_integration::is_up_to_date(&t));
        assert!(!desktop_integration::install(&t).expect("reinstall"));
        assert_eq!(t.installed_tile(), Tile::Dark);
        assert!(apply(&t, Tile::Light).expect("light"));
        assert_eq!(t.installed_tile(), Tile::Light);
        // The whole set switched, no temporary files are left.
        for (path, bytes) in t.icon_files(Tile::Light) {
            assert_eq!(std::fs::read(&path).expect("file"), bytes, "{}", path.display());
            assert!(!path.with_extension("axion-tmp").exists());
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_one_writer_at_a_time() {
        let dir = scratch("lock");
        let path = dir.join("axion-icon.lock");
        let first = WriterLock::acquire(&path).expect("first");
        assert!(WriterLock::acquire(&path).is_none(), "second writer waits");
        drop(first);
        assert!(WriterLock::acquire(&path).is_some());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn debounce_waits_out_the_rest_of_the_period() {
        let now = Instant::now();
        let d = Duration::from_secs(3);
        assert_eq!(wait_needed(None, now, d), Duration::ZERO);
        assert_eq!(wait_needed(Some(now), now, d), d);
        assert_eq!(wait_needed(Some(now), now + Duration::from_secs(1), d), Duration::from_secs(2));
        assert_eq!(wait_needed(Some(now), now + Duration::from_secs(5), d), Duration::ZERO);
    }

    #[test]
    fn sandboxes_are_skipped() {
        assert!(sandboxed(|k| k == "FLATPAK_ID", false));
        assert!(sandboxed(|k| k == "SNAP", false));
        assert!(sandboxed(|_| false, true));
        assert!(!sandboxed(|_| false, false));
    }

    #[test]
    fn the_dark_set_differs_from_the_light_set() {
        let dir = scratch("sets");
        let t = target(&dir);
        let (light, dark) = (t.icon_files(Tile::Light), t.icon_files(Tile::Dark));
        assert_eq!(light.len(), dark.len());
        for ((lp, lb), (dp, db)) in light.iter().zip(&dark) {
            assert_eq!(lp, dp);
            assert_ne!(lb, db, "{}", lp.display());
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}

//! Crash reports of the browser process. When Axion panics, the panic hook writes
//! `crashes/crash-<unix time>.txt` into the profile: the version, the thread, what panicked and
//! where, and the backtrace. Nothing is uploaded, ever. The next start offers to show the report
//! (`Browser::offer_crash_report`), after which it is marked seen (`crash-<time>.seen.txt`).
//! `data.crash_reports` turns it off, `data.crash_reports_keep` bounds how many stay.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

const DIR: &str = "crashes";
const PREFIX: &str = "crash-";
const SEEN: &str = ".seen";
const SUFFIX: &str = ".txt";

/// Where and whether the panic hook writes (set once the profile and settings are known).
struct Target {
    profile: PathBuf,
    keep: usize,
}

static TARGET: Mutex<Option<Target>> = Mutex::new(None);

/// Tells the panic hook where the profile is. `enabled` off: no report is written.
pub fn configure(profile: &Path, enabled: bool, keep: u32) {
    let mut target = TARGET.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    *target = enabled.then(|| Target { profile: profile.to_owned(), keep: keep.max(1) as usize });
}

/// Writes the report of a panic (called from the panic hook, so it never panics and only
/// takes the lock with `try_lock`). Returns the file written.
pub fn write_panic(panic: &str) -> Option<PathBuf> {
    let guard = TARGET.try_lock().ok()?;
    let target = guard.as_ref()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    write_report(&target.profile, now, &header(), panic, target.keep).ok()
}

fn header() -> String {
    format!(
        "Axion crash report\nversion: {}\nsystem: {} {}\n\nThis file stays on this computer; Axion never sends it anywhere.\n\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
}

/// Writes `crashes/crash-<now>.txt` in `profile` and removes all but the newest `keep`.
pub fn write_report(
    profile: &Path,
    now: u64,
    header: &str,
    body: &str,
    keep: usize,
) -> std::io::Result<PathBuf> {
    let dir = profile.join(DIR);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{PREFIX}{now}{SUFFIX}"));
    std::fs::write(&path, format!("{header}{body}\n"))?;
    prune(&dir, keep.max(1));
    Ok(path)
}

/// The reports not yet shown, oldest first.
pub fn pending(profile: &Path) -> Vec<PathBuf> {
    reports(&profile.join(DIR)).into_iter().filter(|(_, seen, _)| !seen).map(|(_, _, p)| p).collect()
}

/// Marks a report as seen (it stays on disk until pruned).
pub fn mark_seen(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    let stem = name.strip_suffix(SUFFIX)?;
    if stem.ends_with(SEEN) {
        return Some(path.to_owned());
    }
    let to = path.with_file_name(format!("{stem}{SEEN}{SUFFIX}"));
    std::fs::rename(path, &to).ok()?;
    Some(to)
}

/// `(time, seen, path)` of every report in `dir`, oldest first.
fn reports(dir: &Path) -> Vec<(u64, bool, PathBuf)> {
    let mut found: Vec<(u64, bool, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let stem = name.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?;
            let (time, seen) = match stem.strip_suffix(SEEN) {
                Some(t) => (t, true),
                None => (stem, false),
            };
            Some((time.parse().ok()?, seen, e.path()))
        })
        .collect();
    found.sort();
    found
}

fn prune(dir: &Path, keep: usize) {
    let all = reports(dir);
    for (_, _, old) in all.iter().take(all.len().saturating_sub(keep)) {
        let _ = std::fs::remove_file(old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("axion-crash-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        dir
    }

    #[test]
    fn a_report_is_pending_until_seen() {
        let dir = scratch("seen");
        let path = write_report(&dir, 100, "h\n", "boom", 5).expect("write");
        assert!(path.ends_with("crashes/crash-100.txt"));
        assert_eq!(pending(&dir), vec![path.clone()]);
        let seen = mark_seen(&path).expect("seen");
        assert!(seen.exists() && !path.exists());
        assert!(pending(&dir).is_empty());
        assert_eq!(mark_seen(&seen), Some(seen));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_newest_reports_stay() {
        let dir = scratch("prune");
        for t in 1..=4 {
            write_report(&dir, t, "", "x", 2).expect("write");
        }
        let kept: Vec<u64> = reports(&dir.join(DIR)).into_iter().map(|r| r.0).collect();
        assert_eq!(kept, vec![3, 4]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_hook_writes_nothing_when_disabled() {
        let dir = scratch("off");
        configure(&dir, false, 5);
        assert_eq!(write_panic("boom"), None);
        assert!(!dir.join(DIR).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

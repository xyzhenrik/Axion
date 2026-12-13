//! Optional encrypted sync through a folder (Settings › Account › Sync), the app's side.
//! `axion-sync` does the work (format, merge, folder); this module runs it on a thread every
//! `sync.interval_seconds` (and on "Sync Now"), keeps the passphrase in memory only, and turns
//! the result into the status line.
//!
//! A round reads the local data (bookmarks, history, site settings from the account's store
//! through a connection of its own; the settings from a copy of the configuration made on the
//! main thread), merges the other devices' files and writes this device's file. What came in
//! is written to the store by the thread; the settings it brings are applied by the browser on
//! the main thread (`Done::settings`).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axion_config::Config;
use axion_i18n::{tr, tr_fmt, tr_mark};
use axion_store::Store;
use axion_sync::{Change, Kdf, KeyCache, Kinds, Options, Passphrase, Replica, SyncError};

use crate::downloads::{Choose, choose_portal, spawn};
use crate::import::counted;
use crate::settings::SyncView;

/// The state file of this device's replica, in the account's profile directory.
pub const STATE_FILE: &str = "sync-state.json";

/// What a finished round hands back.
pub struct Done {
    pub result: Result<Summary, SyncError>,
    /// Settings, search engine and toolbar changes for the main thread to apply.
    pub settings: Vec<Change>,
    /// Unix seconds of the round.
    pub at: i64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Summary {
    /// Changes written to the store.
    pub stored: usize,
    pub wrote: bool,
    pub files: usize,
    /// Other devices' files that could not be used (damaged, too large).
    pub unusable: usize,
}

struct Core {
    replica: Replica,
    cache: KeyCache,
    /// The files of the folder already merged (see `axion_sync::Seen`).
    seen: axion_sync::Seen,
}

pub struct SyncRunner {
    core: Arc<Mutex<Core>>,
    state_path: PathBuf,
    store_path: Option<PathBuf>,
    passphrase: Option<Passphrase>,
    done: Arc<Mutex<Option<Done>>>,
    folder_choice: Arc<Mutex<Option<PathBuf>>>,
    running: bool,
    last_start: Option<Instant>,
    /// The last round's state, for the status line.
    last: Last,
    last_ok_at: Option<i64>,
    /// How many files of other devices the last round could not use.
    unusable: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Last {
    Never,
    Syncing,
    Ok,
    WrongPassphrase,
    Unavailable,
    Failed(String),
}

impl SyncRunner {
    pub fn new(profile: &std::path::Path, store_path: Option<PathBuf>) -> Self {
        let state_path = profile.join(STATE_FILE);
        let replica = Replica::load_or_new(&state_path);
        Self {
            core: Arc::new(Mutex::new(Core {
                replica,
                cache: KeyCache::default(),
                seen: axion_sync::Seen::new(),
            })),
            state_path,
            store_path,
            passphrase: None,
            done: Arc::default(),
            folder_choice: Arc::default(),
            running: false,
            last_start: None,
            last: Last::Never,
            last_ok_at: None,
            unusable: 0,
        }
    }

    pub fn set_passphrase(&mut self, text: &str) {
        self.passphrase = Some(Passphrase::new(text));
        // Files merged under another passphrase are read again, so a wrong one is noticed.
        if let Ok(mut core) = self.core.lock() {
            core.seen.clear();
        }
        self.last = Last::Never;
        self.last_start = None;
    }

    /// Forgets the passphrase and the state of this device; the files in the folder stay.
    pub fn stop(&mut self) {
        self.passphrase = None;
        self.last = Last::Never;
        self.last_ok_at = None;
        self.last_start = None;
        if let Ok(mut core) = self.core.lock() {
            *core =
                Core { replica: Replica::new(), cache: KeyCache::default(), seen: axion_sync::Seen::new() };
        }
        let _ = std::fs::remove_file(&self.state_path);
    }

    /// Opens the folder chooser on a thread; the choice arrives through [`Self::take_folder`].
    pub fn choose_folder(&self) {
        let slot = Arc::clone(&self.folder_choice);
        spawn("choose-sync-folder", move || match choose_portal(tr("Sync Folder"), Choose::Folder) {
            Ok(Some(path)) => {
                if let Ok(mut s) = slot.lock() {
                    *s = Some(path);
                }
            }
            Ok(None) => {}
            Err(e) => tracing::warn!("file chooser unavailable: {e}"),
        });
    }

    pub fn take_folder(&self) -> Option<PathBuf> {
        self.folder_choice.lock().ok().and_then(|mut s| s.take())
    }

    /// Whether a round should start now: sync is on, there is a folder and a passphrase, none
    /// is running and the interval has passed.
    pub fn due(&self, config: &Config) -> bool {
        let c = &config.sync;
        c.enabled
            && !c.folder.is_empty()
            && self.passphrase.is_some()
            && !self.running
            && self.store_path.is_some()
            && self
                .last_start
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(u64::from(c.interval_seconds.max(5))))
    }

    /// Starts a round on a thread (`force`: also writes this device's file even inside the
    /// write interval). `settings` is the local settings view (`axion_sync::local::settings_view`).
    pub fn start(
        &mut self,
        config: &Config,
        settings: std::collections::BTreeMap<String, serde_json::Value>,
        force: bool,
    ) {
        let (Some(pass), Some(store_path)) = (self.passphrase.clone(), self.store_path.clone()) else {
            return;
        };
        if self.running {
            return;
        }
        self.running = true;
        self.last = Last::Syncing;
        self.last_start = Some(Instant::now());
        let c = config.sync.clone();
        let core = Arc::clone(&self.core);
        let done = Arc::clone(&self.done);
        let state_path = self.state_path.clone();
        spawn("sync", move || {
            let result = round(&core, &state_path, &store_path, &c, &pass, settings, force);
            if let Ok(mut d) = done.lock() {
                *d = Some(result);
            }
        });
    }

    /// The finished round, if there is one; it also updates the status.
    pub fn poll(&mut self) -> Option<Done> {
        let done = self.done.lock().ok().and_then(|mut d| d.take())?;
        self.running = false;
        match &done.result {
            Ok(summary) => {
                self.unusable = summary.unusable;
                self.last = Last::Ok;
                self.last_ok_at = Some(done.at);
            }
            Err(SyncError::WrongPassphrase) => {
                self.last = Last::WrongPassphrase;
                // Ask again.
                self.passphrase = None;
            }
            Err(SyncError::FolderUnavailable(_)) => self.last = Last::Unavailable,
            Err(e) => self.last = Last::Failed(e.to_string()),
        }
        Some(done)
    }

    /// Drops settings this device refused (see `axion_sync::Applied::rejected`).
    pub fn forget(&self, keys: &[String]) {
        if let Ok(mut core) = self.core.lock() {
            core.replica.forget(keys);
            let _ = core.replica.save(&self.state_path);
        }
    }

    /// Whether this device has never written its file (the passphrase is asked twice then).
    fn first_time(&self) -> bool {
        self.core.try_lock().is_ok_and(|c| c.replica.last_write_ms() == 0)
    }

    /// What the Sync section shows.
    pub fn view(&self, config: &Config, now: i64) -> SyncView {
        let (text, error) =
            status_text(&self.last, self.last_ok_at, now, self.passphrase.is_some(), self.unusable);
        SyncView {
            text: if config.sync.folder.is_empty() { String::new() } else { text },
            error,
            passphrase_set: self.passphrase.is_some(),
            first_time: self.first_time(),
        }
    }
}

fn status_text(
    last: &Last,
    ok_at: Option<i64>,
    now: i64,
    has_passphrase: bool,
    unusable: usize,
) -> (String, bool) {
    match last {
        Last::Syncing => (tr("Syncing…").to_owned(), false),
        Last::WrongPassphrase => (tr("Wrong passphrase").to_owned(), true),
        Last::Unavailable => (tr("Folder not available").to_owned(), true),
        Last::Failed(e) => (tr_fmt!("Sync failed: {error}", error = e.as_str()), true),
        Last::Ok | Last::Never if !has_passphrase => {
            (tr("Enter the passphrase to start syncing").to_owned(), false)
        }
        Last::Ok if unusable > 0 => (
            counted(
                tr_mark("{n} file in the folder could not be read"),
                tr_mark("{n} files in the folder could not be read"),
                unusable,
            ),
            true,
        ),
        Last::Ok => (last_synced(ok_at.map_or(0, |at| now.saturating_sub(at))), false),
        Last::Never => (tr("Waiting to sync").to_owned(), false),
    }
}

/// "Last synced just now" / "3 minutes ago" / "2 hours ago" / "5 days ago".
pub fn last_synced(seconds: i64) -> String {
    let (n, one, other) = match seconds {
        s if s < 45 => return tr("Last synced just now").to_owned(),
        s if s < 90 * 60 => {
            ((s + 30) / 60, tr_mark("Last synced {n} minute ago"), tr_mark("Last synced {n} minutes ago"))
        }
        s if s < 36 * 3600 => {
            ((s + 1800) / 3600, tr_mark("Last synced {n} hour ago"), tr_mark("Last synced {n} hours ago"))
        }
        s => ((s + 43_200) / 86_400, tr_mark("Last synced {n} day ago"), tr_mark("Last synced {n} days ago")),
    };
    counted(one, other, n.max(1) as usize)
}

/// One round on the worker thread.
fn round(
    core: &Arc<Mutex<Core>>,
    state_path: &std::path::Path,
    store_path: &std::path::Path,
    c: &axion_config::SyncSettings,
    pass: &Passphrase,
    settings: std::collections::BTreeMap<String, serde_json::Value>,
    force: bool,
) -> Done {
    let now_ms = axion_sync::now_ms();
    let at = (now_ms / 1000) as i64;
    let result = (|| {
        let store = Store::open(store_path).map_err(|e| SyncError::Write(e.to_string()))?;
        let kinds = Kinds::from_config(c);
        let (mut local, complete) =
            axion_sync::local::store_view(&store, kinds, c.max_history_items as usize)
                .map_err(|e| SyncError::Write(e.to_string()))?;
        if kinds.settings {
            local.extend(settings);
        }
        let scope = kinds.scope(complete);
        let mut guard = core.lock().map_err(|_| SyncError::Write("sync state locked".into()))?;
        let Core { replica, cache, seen } = &mut *guard;
        let caps = [("hi", c.max_history_items as usize)];
        let options = Options {
            dir: std::path::Path::new(&c.folder),
            passphrase: pass,
            kdf: Kdf {
                memory_kib: c.kdf_memory_mb.max(1) * 1024,
                iterations: c.kdf_iterations.max(1),
                parallelism: 1,
            },
            max_file_bytes: u64::from(c.max_file_mb) * 1024 * 1024,
            tombstone_ms: u64::from(c.tombstone_days) * 86_400_000,
            now_ms,
            min_write_gap_ms: u64::from(c.interval_seconds) * 1000,
            force,
            caps: &caps,
        };
        let outcome = axion_sync::sync(replica, cache, seen, &local, &scope, &options);
        // Keep what was learned even when the write failed.
        if let Err(e) = replica.save(state_path) {
            tracing::warn!("saving the sync state failed: {e}");
        }
        let outcome = outcome?;
        let stored = axion_sync::local::apply_to_store(&store, &outcome.changes, at)
            .map_err(|e| SyncError::Write(e.to_string()))?;
        let settings: Vec<Change> = outcome
            .changes
            .iter()
            .filter(|c| matches!(c.key().split(':').next(), Some("set" | "tb" | "se")))
            .cloned()
            .collect();
        let summary = Summary {
            stored,
            wrote: outcome.wrote,
            files: outcome.files_read,
            unusable: outcome.problems.len(),
        };
        Ok((summary, settings))
    })();
    match result {
        Ok((summary, settings)) => Done { result: Ok(summary), settings, at },
        Err(e) => Done { result: Err(e), settings: Vec::new(), at },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_synced_reads_naturally() {
        assert_eq!(last_synced(5), "Last synced just now");
        assert_eq!(last_synced(60), "Last synced 1 minute ago");
        assert_eq!(last_synced(3 * 60 + 10), "Last synced 3 minutes ago");
        assert_eq!(last_synced(2 * 3600), "Last synced 2 hours ago");
        assert_eq!(last_synced(3 * 86_400), "Last synced 3 days ago");
    }

    #[test]
    fn the_status_names_the_trouble() {
        let text = |last: &Last, pass| status_text(last, Some(0), 200, pass, 0).0;
        assert_eq!(text(&Last::WrongPassphrase, false), "Wrong passphrase");
        assert_eq!(text(&Last::Unavailable, true), "Folder not available");
        assert_eq!(text(&Last::Syncing, true), "Syncing…");
        assert_eq!(text(&Last::Never, false), "Enter the passphrase to start syncing");
        assert_eq!(text(&Last::Ok, true), "Last synced 3 minutes ago");
        assert_eq!(
            status_text(&Last::Ok, Some(0), 0, true, 2),
            ("2 files in the folder could not be read".to_owned(), true)
        );
    }
}

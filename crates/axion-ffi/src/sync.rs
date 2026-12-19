//! Encrypted folder sync (`axion-sync`) for the Apple apps: a [`SyncEngine`] that keeps this
//! device's replica and the passphrase (in memory only), and runs one round on demand.
//!
//! The Mac and the desktop browser sync the same way and can share a folder: a round reads the
//! other devices' files, merges, writes this device's file and applies what came in. Bookmarks,
//! history and site settings go into the profile's database; settings, search engines and the
//! toolbar layout go into `config.toml` (the callers read the settings again afterwards).
//! Passwords never take part (the core does not read the vault; `sync.include_passwords` has no
//! effect). The folder, the kinds and the intervals are the `sync.*` keys of the configuration;
//! scheduling (every `sync.interval_seconds`) is the app's job, a round itself blocks: call it
//! off the main thread.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, TryLockError};

use axion_config::{Config, ConfigPaths};
use axion_store::Store;
use axion_sync::{Change, Kdf, KeyCache, Kinds, Options, Passphrase, Replica, Seen, SyncError};

use crate::{DATABASE_FILE, FfiError, Profile, lock, now};

/// The state file of this device's replica, in the profile directory (the desktop's name).
pub const SYNC_STATE_FILE: &str = "sync-state.json";

/// How a round ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SyncResultKind {
    Ok,
    /// Sync is off, or has no folder, or no passphrase was given yet.
    NotSetUp,
    /// The passphrase does not open the files of the folder (or this device's own earlier file).
    WrongPassphrase,
    /// The folder is missing (an unplugged drive, a cloud folder that is not there).
    FolderUnavailable,
    /// Another round is running.
    Busy,
    Failed,
}

/// What a round did.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SyncReport {
    pub kind: SyncResultKind,
    /// The failure's text for `Failed`; empty otherwise.
    pub message: String,
    /// Bookmarks, history entries and site settings written to the database.
    pub stored: u32,
    /// Settings, search engines and toolbar changes written to `config.toml`.
    pub settings_applied: u32,
    /// This device's file was written.
    pub wrote: bool,
    /// Other devices' files that were read.
    pub files: u32,
    /// Other devices' files that could not be used (damaged, too large).
    pub unusable: u32,
    /// Unix seconds of the round.
    pub at: i64,
}

impl SyncReport {
    fn of(kind: SyncResultKind) -> Self {
        Self {
            kind,
            message: String::new(),
            stored: 0,
            settings_applied: 0,
            wrote: false,
            files: 0,
            unusable: 0,
            at: now(),
        }
    }

    fn failed(message: String) -> Self {
        Self { message, ..Self::of(SyncResultKind::Failed) }
    }
}

struct Core {
    replica: Replica,
    cache: KeyCache,
    /// The files of the folder already merged.
    seen: Seen,
}

/// This device's sync state for one profile.
#[derive(uniffi::Object)]
pub struct SyncEngine {
    profile: Arc<Profile>,
    state_path: PathBuf,
    db_path: PathBuf,
    core: Mutex<Core>,
    passphrase: Mutex<Option<Passphrase>>,
}

fn io_failed(e: impl std::fmt::Display) -> SyncReport {
    SyncReport::failed(e.to_string())
}

#[uniffi::export]
impl SyncEngine {
    /// The sync state of `profile` (its replica is loaded from `sync-state.json` in the profile
    /// directory, or made new).
    #[uniffi::constructor]
    pub fn new(profile: Arc<Profile>) -> Arc<Self> {
        let state_path = profile.profile_dir.join(SYNC_STATE_FILE);
        let db_path = profile.profile_dir.join(DATABASE_FILE);
        let replica = Replica::load_or_new(&state_path);
        Arc::new(Self {
            profile,
            state_path,
            db_path,
            core: Mutex::new(Core { replica, cache: KeyCache::default(), seen: Seen::new() }),
            passphrase: Mutex::new(None),
        })
    }

    /// Keeps the passphrase in memory (never on disk). Files merged under another passphrase are
    /// read again, so a wrong one is noticed. An empty one is refused.
    pub fn set_passphrase(&self, text: String) -> Result<(), FfiError> {
        if text.is_empty() {
            return Err(FfiError::InvalidInput { message: "the passphrase is empty".into() });
        }
        *lock(&self.passphrase) = Some(Passphrase::new(&text));
        lock(&self.core).seen.clear();
        Ok(())
    }

    /// Whether a passphrase is set for this run.
    pub fn has_passphrase(&self) -> bool {
        lock(&self.passphrase).is_some()
    }

    /// Whether this device never wrote its file: the first passphrase is then asked twice (a
    /// typo would start a second, unreadable sync group).
    pub fn is_first_time(&self) -> bool {
        lock(&self.core).replica.last_write_ms() == 0
    }

    /// Forgets the passphrase and this device's state (the files in the folder stay). The caller
    /// turns `sync.enabled` off and clears `sync.folder`.
    pub fn stop(&self) {
        *lock(&self.passphrase) = None;
        *lock(&self.core) = Core { replica: Replica::new(), cache: KeyCache::default(), seen: Seen::new() };
        let _ = std::fs::remove_file(&self.state_path);
    }

    /// Runs one round: reads the other devices' files from `sync.folder`, merges, writes this
    /// device's file and applies what came in. `force` also writes the file inside
    /// `sync.interval_seconds` ("Sync Now"). Blocks (the key derivation alone takes a moment):
    /// call it off the main thread.
    pub fn sync_now(&self, force: bool) -> SyncReport {
        let paths = &self.profile.config_paths;
        let config = match axion_config::load_config(paths) {
            Ok(config) => config,
            Err(e) => return io_failed(e),
        };
        let c = &config.sync;
        let Some(pass) = lock(&self.passphrase).clone() else {
            return SyncReport::of(SyncResultKind::NotSetUp);
        };
        if !c.enabled || c.folder.is_empty() {
            return SyncReport::of(SyncResultKind::NotSetUp);
        }
        let mut guard = match self.core.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::WouldBlock) => return SyncReport::of(SyncResultKind::Busy),
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
        };
        let report = round(&mut guard, &self.state_path, &self.db_path, paths, &config, &pass, force);
        if report.settings_applied > 0 {
            // The profile's own copy of the configuration follows the file.
            if let Ok(next) = axion_config::load_config(paths) {
                *lock(&self.profile.config) = next;
            }
        }
        report
    }
}

/// One round on the calling thread.
fn round(
    core: &mut Core,
    state_path: &Path,
    db_path: &Path,
    paths: &ConfigPaths,
    config: &Config,
    pass: &Passphrase,
    force: bool,
) -> SyncReport {
    let c = &config.sync;
    let now_ms = axion_sync::now_ms();
    let at = i64::try_from(now_ms / 1000).unwrap_or(0);
    let store = match Store::open(db_path) {
        Ok(store) => store,
        Err(e) => return io_failed(e),
    };
    let kinds = Kinds { passwords: false, ..Kinds::from_config(c) };
    let (mut local, complete) =
        match axion_sync::local::store_view(&store, kinds, c.max_history_items as usize) {
            Ok(view) => view,
            Err(e) => return io_failed(e),
        };
    if kinds.settings {
        local.extend(axion_sync::local::settings_view(config));
    }
    let scope = kinds.scope(complete);
    let caps = [("hi", c.max_history_items as usize)];
    let options = Options {
        dir: Path::new(&c.folder),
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
    let Core { replica, cache, seen } = core;
    let outcome = axion_sync::sync(replica, cache, seen, &local, &scope, &options);
    // Keep what was learned even when the write failed.
    if let Err(e) = replica.save(state_path) {
        tracing::warn!("saving the sync state failed: {e}");
    }
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(SyncError::WrongPassphrase) => return SyncReport::of(SyncResultKind::WrongPassphrase),
        Err(SyncError::FolderUnavailable(_)) => return SyncReport::of(SyncResultKind::FolderUnavailable),
        Err(e) => return SyncReport::failed(e.to_string()),
    };
    let stored = match axion_sync::local::apply_to_store(&store, &outcome.changes, at) {
        Ok(n) => n,
        Err(e) => return io_failed(e),
    };
    let settings: Vec<Change> = outcome
        .changes
        .iter()
        .filter(|change| matches!(change.key().split(':').next(), Some("set" | "tb" | "se")))
        .cloned()
        .collect();
    let settings_applied =
        if settings.is_empty() { 0 } else { apply_settings(replica, state_path, paths, &settings) };
    SyncReport {
        stored: u32::try_from(stored).unwrap_or(u32::MAX),
        settings_applied,
        wrote: outcome.wrote,
        files: u32::try_from(outcome.files_read).unwrap_or(u32::MAX),
        unusable: u32::try_from(outcome.problems.len()).unwrap_or(u32::MAX),
        at,
        ..SyncReport::of(SyncResultKind::Ok)
    }
}

/// Writes incoming settings changes onto what `config.toml` holds now; what this device refuses
/// is forgotten by the replica (or its absence would look like a deletion).
fn apply_settings(replica: &mut Replica, state_path: &Path, paths: &ConfigPaths, changes: &[Change]) -> u32 {
    let Ok(mut config) = axion_config::load_config(paths) else { return 0 };
    let applied = axion_sync::local::apply_settings(&mut config, changes);
    if !applied.rejected.is_empty() {
        replica.forget(&applied.rejected);
        if let Err(e) = replica.save(state_path) {
            tracing::warn!("saving the sync state failed: {e}");
        }
    }
    if applied.applied > 0
        && let Err(e) = axion_config::save_config(paths, &config)
    {
        tracing::warn!("writing the synced settings failed: {e}");
        return 0;
    }
    u32::try_from(applied.applied).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{profile, temp};

    /// A profile whose `config.toml` has sync on for `folder` with cheap key derivation.
    fn synced_profile(dir: &Path, folder: &Path, history: bool) -> Arc<Profile> {
        let mut config = Config::default();
        config.sync.enabled = true;
        config.sync.folder = folder.to_string_lossy().into_owned();
        config.sync.history = history;
        config.sync.interval_seconds = 0;
        config.sync.kdf_memory_mb = 1;
        config.sync.kdf_iterations = 1;
        axion_config::save_config(&ConfigPaths::in_dir(dir.to_path_buf()), &config).unwrap();
        profile(dir)
    }

    #[test]
    fn two_profiles_converge_through_a_folder_and_settings_follow() {
        let (folder, dir_a, dir_b) = (temp(), temp(), temp());
        let a = synced_profile(&dir_a, &folder, false);
        let b = synced_profile(&dir_b, &folder, false);
        let (ea, eb) = (SyncEngine::new(a.clone()), SyncEngine::new(b.clone()));
        // Nothing happens before the passphrase is set.
        assert_eq!(ea.sync_now(true).kind, SyncResultKind::NotSetUp);
        assert!(ea.set_passphrase(String::new()).is_err());
        ea.set_passphrase("correct horse".into()).unwrap();
        eb.set_passphrase("correct horse".into()).unwrap();
        assert!(ea.is_first_time());

        a.add_bookmark_in_folder("https://a.example/".into(), "A".into(), "Dev".into()).unwrap();
        // A's settings change on disk before its round.
        let paths = ConfigPaths::in_dir(dir_a.clone());
        let mut config = axion_config::load_config(&paths).unwrap();
        config.general.homepage = "https://start.example/".into();
        axion_config::save_config(&paths, &config).unwrap();
        let first = ea.sync_now(true);
        assert_eq!(first.kind, SyncResultKind::Ok, "{}", first.message);
        assert!(first.wrote);
        assert!(!ea.is_first_time());

        let got = eb.sync_now(true);
        assert_eq!(got.kind, SyncResultKind::Ok, "{}", got.message);
        assert_eq!((got.files, got.stored), (1, 1));
        assert!(got.settings_applied >= 1);
        let marks = b.bookmarks().unwrap();
        assert_eq!((marks[0].url.as_str(), marks[0].folder_path.as_str()), ("https://a.example/", "Dev"));
        let b_config = axion_config::load_config(&ConfigPaths::in_dir(dir_b.clone())).unwrap();
        assert_eq!(b_config.general.homepage, "https://start.example/");
        // The sync keys of this device stay its own (never synced).
        assert_eq!(b_config.sync.folder, folder.to_string_lossy());

        // A second round without news changes nothing.
        let again = eb.sync_now(false);
        assert_eq!((again.stored, again.settings_applied, again.files), (0, 0, 0));
        for d in [folder, dir_a, dir_b] {
            std::fs::remove_dir_all(d).ok();
        }
    }

    #[test]
    fn a_wrong_passphrase_and_a_missing_folder_are_named() {
        let (folder, dir_a, dir_b) = (temp(), temp(), temp());
        let a = synced_profile(&dir_a, &folder, false);
        let b = synced_profile(&dir_b, &folder, false);
        let (ea, eb) = (SyncEngine::new(a), SyncEngine::new(b));
        a_bookmark(&ea);
        ea.set_passphrase("right".into()).unwrap();
        assert_eq!(ea.sync_now(true).kind, SyncResultKind::Ok);
        eb.set_passphrase("wrong".into()).unwrap();
        let denied = eb.sync_now(true);
        assert_eq!(denied.kind, SyncResultKind::WrongPassphrase);
        assert_eq!(denied.stored, 0);
        // The folder goes away.
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(ea.sync_now(true).kind, SyncResultKind::FolderUnavailable);
        for d in [dir_a, dir_b] {
            std::fs::remove_dir_all(d).ok();
        }
    }

    fn a_bookmark(engine: &SyncEngine) {
        engine.profile.add_bookmark("https://x.example/".into(), "X".into()).unwrap();
    }

    #[test]
    fn stopping_forgets_the_passphrase_and_the_state_file() {
        let (folder, dir) = (temp(), temp());
        let p = synced_profile(&dir, &folder, false);
        let engine = SyncEngine::new(p);
        engine.set_passphrase("pw".into()).unwrap();
        assert_eq!(engine.sync_now(true).kind, SyncResultKind::Ok);
        assert!(dir.join(SYNC_STATE_FILE).exists());
        engine.stop();
        assert!(!engine.has_passphrase());
        assert!(!dir.join(SYNC_STATE_FILE).exists());
        assert_eq!(engine.sync_now(true).kind, SyncResultKind::NotSetUp);
        // Starting again is a new device.
        assert!(engine.is_first_time());
        for d in [folder, dir] {
            std::fs::remove_dir_all(d).ok();
        }
    }
}

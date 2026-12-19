//! UniFFI bindings of Axion's UI-free core, for the native SwiftUI apps (macOS, iOS, iPadOS).
//!
//! Exported so far: a [`Profile`] (the bookmarks, history, downloads list and Playlist database
//! plus the search index over it, and the saved session: [`Profile::load_session`]), [`Settings`] (reading and writing `config.toml`), the settings schema with its panes and
//! labels as JSON, the keyboard shortcuts, the interface translations, and the password vault
//! ([`PasswordVault`], unlocked by a Keychain secret behind Touch ID, Face ID or the passcode).
//! [`ShieldsEngine`] is Shields (WebKit content blocker lists, matcher, levels, counters).
//! More of the core (sync, tabs planner) follows the same pattern: a thin wrapper type with
//! plain records, errors through [`FfiError`], no UI or windowing types in the signatures.
//!
//! The crate depends on core crates only (`tools/check-core-deps.sh` enforces it).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use axion_config::{Config, ConfigPaths};
use axion_i18n::Language;
use axion_store::Store;
use axion_store::search::{Params, SearchIndex, Source, Sources, Syncer};

mod autofill;
mod bookmarks;
mod import;
mod library;
mod mediadl;
mod passwords;
mod reader;
mod session;
mod settings;
mod shields;
mod sites;
mod sync;
mod translate;

pub use autofill::{
    AutofillAction, AutofillSettings, AutofillStep, LoginAutofill, SaveOutcome, default_autofill_settings,
};
pub use bookmarks::BookmarkImportCounts;
pub use import::{ImportFamily, ImportResultRecord, ImportSourceRecord, import_scan_sources};
pub use library::{DownloadRecord, PlaylistRecord, ReadingListRecord};
pub use mediadl::{
    DownloadError, DownloadJob, DownloadOutput, DownloadProgress, FetchError, FetchHead, HeaderPair,
    MediaCookie, MediaDownload, MediaFetcher, PlaylistDownloadPlan,
};
pub use passwords::{
    AddressFields, CardFields, NoteFields, PasswordEntryRecord, PasswordInput, PasswordIssueRecord,
    PasswordSecretRecord, PasswordVault, PasswordsError, VAULT_FILE, VaultItemKind, VaultItemRecord,
    default_related_domains, delete_passwords_vault, generate_password, passwords_vault_exists,
};
pub use reader::{
    ReaderLookRecord, ReaderMessageRecord, reader_exit_script, reader_parse_message, reader_probe_script,
};
pub use session::{SessionEntryRecord, SessionGroupRecord, SessionTabRecord, SessionWindowRecord};
pub use sites::{SitePermissionRecord, SiteValueRecord, TopSiteOverrideRecord};
pub use sync::{SYNC_STATE_FILE, SyncEngine, SyncReport, SyncResultKind};
pub use translate::{
    TranslateMessageRecord, translate_apply_script, translate_fail_script, translate_normalize_language,
    translate_parse_message, translate_report_script, translate_stop_script,
};

pub use shields::{
    BYTES_PER_BLOCKED_REQUEST, BlockedRequest, ListDownloadRecord, ReportedRequest, RuleFamily,
    RuleListRecord, SECONDS_PER_BLOCKED_REQUEST, ShieldsConfigRecord, ShieldsEngine, ShieldsLevel,
    ShieldsTotals, SiteLevelRecord,
};

pub use settings::{
    LoadIssues, MacChordRecord, SearchEngineCheck, SearchEngineRecord, SettingPair, SettingValue, Settings,
    ShortcutCapture, ShortcutRecord, builtin_search_engines, capture_shortcut, check_search_engine,
    config_categories_json, default_shortcuts,
};

uniffi::setup_scaffolding!();

/// The file of the bookmarks and history database inside a profile directory (the same name the
/// desktop browser uses, so one profile can be opened by both).
pub const DATABASE_FILE: &str = "axion.sqlite";

/// What the API reports when a call fails. Swift sees it as an `Error` enum.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiError {
    /// The database could not be opened or a query failed.
    #[error("store: {message}")]
    Store { message: String },
    /// `config.toml` could not be read or parsed.
    #[error("config: {message}")]
    Config { message: String },
    /// An argument was not usable (an empty address, an unknown id, a value a setting refuses).
    #[error("invalid input: {message}")]
    InvalidInput { message: String },
    /// `config.toml` has settings Axion does not know (dotted paths).
    #[error("unknown settings: {}", keys.join(", "))]
    UnknownSettings { keys: Vec<String> },
}

impl From<axion_store::StoreError> for FfiError {
    fn from(e: axion_store::StoreError) -> Self {
        Self::Store { message: e.to_string() }
    }
}

impl From<axion_config::ConfigError> for FfiError {
    fn from(e: axion_config::ConfigError) -> Self {
        Self::Config { message: e.to_string() }
    }
}

/// A bookmark.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct BookmarkRecord {
    pub id: i64,
    pub url: String,
    pub title: String,
    /// "Dev / Rust"; empty for the top level.
    pub folder_path: String,
}

/// A visited page.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct HistoryRecord {
    pub url: String,
    pub title: String,
    pub visit_count: u32,
    /// Unix seconds.
    pub last_visit: i64,
}

/// Where a search hit comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum HitSource {
    Tab,
    Bookmark,
    History,
    ReadingList,
    Download,
    Playlist,
    Setting,
    Command,
}

impl From<Source> for HitSource {
    fn from(source: Source) -> Self {
        match source {
            Source::Tab => Self::Tab,
            Source::Bookmark => Self::Bookmark,
            Source::History => Self::History,
            Source::ReadingList => Self::ReadingList,
            Source::Download => Self::Download,
            Source::Playlist => Self::Playlist,
            Source::Setting => Self::Setting,
            Source::Command => Self::Command,
        }
    }
}

/// A match of "search everything".
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SearchHit {
    pub source: HitSource,
    pub title: String,
    pub url: String,
    /// More text to show (a bookmark's folder).
    pub detail: String,
    pub score: f32,
}

/// A language the interface is translated into.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LanguageRecord {
    /// The tag (`de`, `pt-BR`).
    pub code: String,
    pub native_name: String,
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The search side: its own connection to the file (the index notices commits of the other one
/// through SQLite's data version) and the index.
struct SearchState {
    store: Store,
    syncer: Syncer,
    index: SearchIndex,
}

/// An opened profile: its bookmarks and history, searchable.
#[derive(uniffi::Object)]
pub struct Profile {
    store: Mutex<Store>,
    search: Mutex<SearchState>,
    config_paths: ConfigPaths,
    config: Mutex<Config>,
    /// The profile directory (session recovery files go next to the database).
    profile_dir: PathBuf,
    /// The session's write guard (see the `session` module).
    session: Mutex<session::SessionKeeping>,
}

#[uniffi::export]
impl Profile {
    /// Opens (creating it if needed) the database of `profile_dir`, and reads the settings from
    /// `config_dir/config.toml` (missing file: the defaults).
    #[uniffi::constructor]
    pub fn open(profile_dir: String, config_dir: String) -> Result<Arc<Self>, FfiError> {
        let config_paths = ConfigPaths::in_dir(config_dir.into());
        let config = axion_config::load_config(&config_paths)?;
        let timeout = std::time::Duration::from_millis(u64::from(config.data.db_busy_timeout_ms));
        let path = Path::new(&profile_dir).join(DATABASE_FILE);
        let store = Store::open_with_busy_timeout(&path, timeout)?;
        let search_store = Store::open_with_busy_timeout(&path, timeout)?;
        Ok(Arc::new(Self {
            store: Mutex::new(store),
            search: Mutex::new(SearchState {
                store: search_store,
                syncer: Syncer::new(),
                index: SearchIndex::new(),
            }),
            config_paths,
            config: Mutex::new(config),
            profile_dir: PathBuf::from(profile_dir),
            session: Mutex::new(session::SessionKeeping::default()),
        }))
    }

    /// Reads `config.toml` again, after [`Settings`] saved a change (the search limits and the
    /// ranking come from it).
    pub fn reload_config(&self) -> Result<(), FfiError> {
        let config = axion_config::load_config(&self.config_paths)?;
        *lock(&self.config) = config;
        Ok(())
    }

    /// All bookmarks, in their order.
    pub fn bookmarks(&self) -> Result<Vec<BookmarkRecord>, FfiError> {
        Ok(lock(&self.store)
            .bookmarks()?
            .into_iter()
            .map(|b| BookmarkRecord { id: b.id, url: b.url, title: b.title, folder_path: b.folder_path })
            .collect())
    }

    /// Adds a bookmark and returns its id.
    pub fn add_bookmark(&self, url: String, title: String) -> Result<i64, FfiError> {
        let url = url.trim();
        if url.is_empty() {
            return Err(FfiError::InvalidInput { message: "the address is empty".into() });
        }
        Ok(lock(&self.store).add_bookmark(url, title.trim(), now())?)
    }

    /// Removes a bookmark by id (an unknown id is not an error).
    pub fn remove_bookmark(&self, id: i64) -> Result<(), FfiError> {
        Ok(lock(&self.store).remove_bookmark(id)?)
    }

    /// Records a visit (internal pages are ignored by the store).
    pub fn record_visit(&self, url: String, title: String) -> Result<(), FfiError> {
        Ok(lock(&self.store).record_visit(&url, &title, now())?)
    }

    /// The most recently visited pages, newest first.
    pub fn recent_history(&self, limit: u32) -> Result<Vec<HistoryRecord>, FfiError> {
        Ok(history_records(lock(&self.store).recent_history(limit as usize)?))
    }

    /// History matching `query` (title or address), best first.
    pub fn search_history(&self, query: String, limit: u32) -> Result<Vec<HistoryRecord>, FfiError> {
        let found = lock(&self.store).search_history(&query, limit as usize, now())?;
        Ok(history_records(found))
    }

    /// "Search everything" over bookmarks and history (what the desktop panel lists from the
    /// same index), ranked; at most `search_everything.max_results` hits, each section at most
    /// `search_everything.per_section`.
    pub fn search_everything(&self, query: String) -> Result<Vec<SearchHit>, FfiError> {
        let config = lock(&self.config).clone();
        let settings = &config.search_everything;
        let mut state = lock(&self.search);
        let SearchState { store, syncer, index } = &mut *state;
        syncer.sync(store, index)?;
        let sources = Sources::NONE.with(Source::Bookmark, true).with(Source::History, true);
        let params = Params {
            now: now(),
            half_life_days: config.address.suggest_half_life_days,
            per_source: settings.per_section as usize,
            sources,
        };
        let mut hits = index.search(&query, &params);
        hits.truncate(settings.max_results as usize);
        Ok(hits
            .into_iter()
            .map(|h| SearchHit {
                source: h.entry.source.into(),
                title: h.entry.title,
                url: h.entry.url,
                detail: h.entry.detail,
                score: h.score,
            })
            .collect())
    }
}

fn history_records(entries: Vec<axion_store::HistoryEntry>) -> Vec<HistoryRecord> {
    entries
        .into_iter()
        .map(|e| HistoryRecord {
            url: e.url,
            title: e.title,
            visit_count: e.visit_count,
            last_visit: e.last_visit,
        })
        .collect()
}

/// The settings schema as a JSON array, one object per key: `key`, `section`, `kind` (`bool`,
/// `int`, `float`, `string`, `list`, `map` or `optional`), `default`, `label` (English, a catalog
/// key when `labeled`), `labeled`, `category` (a pane of [`config_categories_json`]; empty: not
/// a form setting), `group` (English box title), `choices` (`[{value, label}]` for pickers),
/// `range` (`{min, max, step}` or null), `desktop_only` and `mobile_only` (the iPhone and iPad apps only). Every frontend renders the same keys
/// from this.
#[uniffi::export]
pub fn config_schema_json() -> String {
    axion_config::schema_json()
}

/// The translation of the English text `key` into the language `language` (a tag such as `de`);
/// `key` itself when the language is unknown, English, or has no translation for it.
#[uniffi::export]
pub fn tr(language: String, key: String) -> String {
    match Language::from_code(&language).and_then(|l| axion_i18n::translation(l, &key)) {
        Some(text) => text.to_owned(),
        None => key,
    }
}

/// The languages the interface is translated into.
#[uniffi::export]
pub fn languages() -> Vec<LanguageRecord> {
    Language::all()
        .map(|l| {
            let info = l.info();
            LanguageRecord { code: info.code.to_owned(), native_name: info.native_name.to_owned() }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn profile(dir: &Path) -> Arc<Profile> {
        let path = dir.to_string_lossy().into_owned();
        Profile::open(path.clone(), path).expect("open")
    }

    /// A directory no other test (or run) uses: pid, nanoseconds and a counter.
    pub(crate) fn temp() -> std::path::PathBuf {
        static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("axion-ffi-{}-{nanos}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn bookmarks_roundtrip() {
        let dir = temp();
        let p = profile(&dir);
        let id = p.add_bookmark("https://example.org/".into(), "Example".into()).unwrap();
        let all = p.bookmarks().unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, id);
        assert_eq!(all[0].title, "Example");
        assert!(matches!(p.add_bookmark("  ".into(), String::new()), Err(FfiError::InvalidInput { .. })));
        p.remove_bookmark(id).unwrap();
        assert!(p.bookmarks().unwrap().is_empty());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn history_and_search_everything() {
        let dir = temp();
        let p = profile(&dir);
        p.record_visit("https://rust-lang.org/".into(), "Rust Programming Language".into()).unwrap();
        p.record_visit("https://example.org/".into(), "Example".into()).unwrap();
        p.add_bookmark("https://docs.rs/".into(), "Rust docs".into()).unwrap();
        assert_eq!(p.recent_history(10).unwrap().len(), 2);
        assert_eq!(p.search_history("rust".into(), 10).unwrap().len(), 1);
        let hits = p.search_everything("rust".into()).unwrap();
        assert!(hits.iter().any(|h| h.source == HitSource::Bookmark && h.url == "https://docs.rs/"));
        assert!(hits.iter().any(|h| h.source == HitSource::History && h.url == "https://rust-lang.org/"));
        // A later write is seen by the next search.
        p.add_bookmark("https://rustup.rs/".into(), "rustup".into()).unwrap();
        assert!(p.search_everything("rustup".into()).unwrap().iter().any(|h| h.url == "https://rustup.rs/"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn downloads_list_add_remove_clear() {
        let dir = temp();
        let p = profile(&dir);
        assert!(p.downloads(10).unwrap().is_empty());
        let a = p
            .add_download(
                "https://e.org/a.zip".into(),
                "/tmp/a.zip".into(),
                "a.zip".into(),
                "application/zip".into(),
                2048,
                "complete".into(),
            )
            .unwrap();
        let b = p
            .add_download(
                "https://e.org/b.pdf".into(),
                String::new(),
                "b.pdf".into(),
                String::new(),
                0,
                "failed".into(),
            )
            .unwrap();
        let add = |url: &str, state: &str| {
            p.add_download(url.into(), String::new(), String::new(), String::new(), 0, state.into())
        };
        assert!(matches!(add(" ", "complete"), Err(FfiError::InvalidInput { .. })));
        assert!(matches!(add("https://e.org/", "running"), Err(FfiError::InvalidInput { .. })));
        lock(&p.store).set_download_note(b, "Blocked").unwrap();
        let list = p.downloads(10).unwrap();
        assert_eq!(list.len(), 2);
        let first = list.iter().find(|d| d.id == a).unwrap();
        assert_eq!((first.file_name.as_str(), first.size, first.state.as_str()), ("a.zip", 2048, "complete"));
        assert!(first.finished > 0);
        assert_eq!(first.note, "");
        assert_eq!(list.iter().find(|d| d.id == b).unwrap().note, "Blocked");
        assert_eq!(p.downloads(1).unwrap().len(), 1);
        p.remove_download(a).unwrap();
        p.remove_download(9_999).unwrap();
        assert_eq!(p.downloads(10).unwrap().len(), 1);
        p.clear_downloads().unwrap();
        assert!(p.downloads(10).unwrap().is_empty());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn clear_downloads_since_a_time() {
        let dir = temp();
        let p = profile(&dir);
        p.add_download(
            "https://e.org/f.zip".into(),
            "/tmp/f.zip".into(),
            "f.zip".into(),
            String::new(),
            1,
            "complete".into(),
        )
        .unwrap();
        // Everything so far happened before "the future": nothing goes.
        let future = now() + 3600;
        p.clear_downloads_since(future).unwrap();
        assert_eq!(p.downloads(10).unwrap().len(), 1);
        // 0 clears all ended ones.
        p.clear_downloads_since(0).unwrap();
        assert!(p.downloads(10).unwrap().is_empty());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn downloads_run_pause_finish_and_survive_clear() {
        let dir = temp();
        let p = profile(&dir);
        let done = p
            .add_download(
                "https://e.org/old.zip".into(),
                "/tmp/old.zip".into(),
                "old.zip".into(),
                String::new(),
                5,
                "complete".into(),
            )
            .unwrap();
        let id = p
            .begin_download(
                "https://e.org/big.iso".into(),
                "/tmp/big.iso".into(),
                "big.iso".into(),
                "application/x-iso9660-image".into(),
                1000,
            )
            .unwrap();
        let update = |state: &str, received: i64, resume: &str, note: &str| {
            p.update_download(
                id,
                "/tmp/big.iso".into(),
                "big.iso".into(),
                String::new(),
                1000,
                received,
                state.into(),
                resume.into(),
                note.into(),
            )
        };
        update("running", 250, "", "").unwrap();
        let list = p.downloads(10).unwrap();
        let row = list.iter().find(|d| d.id == id).unwrap();
        assert_eq!((row.state.as_str(), row.received, row.size), ("running", 250, 1000));
        assert!(row.started > 0 && row.finished == row.started);
        // Paused keeps the resume file; unknown states are refused.
        update("paused", 500, "/tmp/r/1.resume", "").unwrap();
        let row = p.downloads(10).unwrap().into_iter().find(|d| d.id == id).unwrap();
        assert_eq!(
            (row.state.as_str(), row.received, row.resume_path.as_str()),
            ("paused", 500, "/tmp/r/1.resume")
        );
        assert!(matches!(update("bogus", 0, "", ""), Err(FfiError::InvalidInput { .. })));
        // Clearing the list keeps the unfinished download and drops the ended one.
        p.clear_downloads().unwrap();
        let left = p.downloads(10).unwrap();
        assert_eq!(left.iter().map(|d| d.id).collect::<Vec<_>>(), vec![id]);
        assert!(left.iter().all(|d| d.id != done));
        // The desktop's list of ended downloads does not show it.
        assert!(lock(&p.store).downloads(10).unwrap().is_empty());
        update("failed", 600, "", "Network connection lost").unwrap();
        let row = p.downloads(10).unwrap().into_iter().find(|d| d.id == id).unwrap();
        assert_eq!((row.state.as_str(), row.note.as_str()), ("failed", "Network connection lost"));
        assert!(row.finished >= row.started);
        p.update_download(
            9_999,
            String::new(),
            String::new(),
            String::new(),
            0,
            0,
            "failed".into(),
            String::new(),
            String::new(),
        )
        .unwrap();
        p.clear_downloads().unwrap();
        assert!(p.downloads(10).unwrap().is_empty());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn playlist_add_progress_remove() {
        let dir = temp();
        let p = profile(&dir);
        assert!(p.playlist_items(10).unwrap().is_empty());
        let a = p
            .add_playlist_item("A".into(), "https://e.org/a".into(), Some("https://e.org/a.mp4".into()), 61.5)
            .unwrap();
        let b = p.add_playlist_item(" B ".into(), "https://e.org/b".into(), Some(" ".into()), 0.0).unwrap();
        let again = p
            .add_playlist_item(
                "A again".into(),
                "https://e.org/x".into(),
                Some("https://e.org/a.mp4".into()),
                0.0,
            )
            .unwrap();
        assert_eq!(again, a);
        assert!(matches!(
            p.add_playlist_item(String::new(), "  ".into(), None, 0.0),
            Err(FfiError::InvalidInput { .. })
        ));
        let items = p.playlist_items(10).unwrap();
        assert_eq!(items.iter().map(|i| i.id).collect::<Vec<_>>(), [b, a]);
        assert_eq!(items[0].title, "B");
        assert_eq!(items[0].media_url, None);
        assert_eq!(items[1].media_url.as_deref(), Some("https://e.org/a.mp4"));
        assert_eq!(items[1].duration, 61.5);
        assert_eq!(items[1].download_state, "none");
        assert_eq!(p.playlist_items(1).unwrap().len(), 1);
        p.set_playlist_progress(a, 30.0, true).unwrap();
        let all = p.playlist_items(10).unwrap();
        let item = all.iter().find(|i| i.id == a).unwrap();
        assert!(item.watched);
        assert_eq!(item.position, 30.0);
        p.mark_playlist_played(a).unwrap();
        assert!(p.playlist_items(10).unwrap().iter().any(|i| i.id == a && i.played_at > 0));
        p.set_playlist_order(vec![a, b]).unwrap();
        assert_eq!(p.playlist_items(10).unwrap()[0].id, a);
        p.set_playlist_order(vec![b, a]).unwrap();
        assert_eq!(p.playlist_items(10).unwrap()[0].id, b);
        p.remove_playlist_item(b).unwrap();
        p.remove_playlist_item(9_999).unwrap();
        assert_eq!(p.playlist_items(10).unwrap().len(), 1);
        std::fs::remove_dir_all(dir).ok();
    }

    /// A solid-colour PNG of `w` x `h` pixels.
    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        image::RgbaImage::from_pixel(w, h, image::Rgba([200, 30, 30, 255]))
            .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
            .expect("encode");
        bytes
    }

    #[test]
    fn playlist_thumbnail_is_scaled_stored_and_listed() {
        let dir = temp();
        let p = profile(&dir);
        let a = p.add_playlist_item("A".into(), "https://e.org/a".into(), None, 10.0).unwrap();
        assert_eq!(p.playlist_items(10).unwrap()[0].thumbnail, "");
        // Wider than `playlist.thumbnail_max_px` (480 by default): scaled to it, same shape.
        p.set_playlist_thumbnail(a, png(960, 540)).unwrap();
        let item = &p.playlist_items(10).unwrap()[0];
        let path = std::path::Path::new(&item.thumbnail);
        assert_eq!(path, dir.join("playlist").join("thumbs").join(format!("{a}.png")));
        let stored = image::open(path).unwrap();
        assert_eq!((stored.width(), stored.height()), (480, 270));
        // A small one stays as it is, and a new picture replaces the old.
        p.set_playlist_thumbnail(a, png(64, 36)).unwrap();
        assert_eq!(image::open(path).unwrap().width(), 64);
        // Nothing usable: an error and the old thumbnail stays.
        assert!(matches!(
            p.set_playlist_thumbnail(a, b"<html>".to_vec()),
            Err(FfiError::InvalidInput { .. })
        ));
        assert!(matches!(p.set_playlist_thumbnail(9_999, png(8, 8)), Err(FfiError::InvalidInput { .. })));
        assert_eq!(image::open(path).unwrap().width(), 64);
        assert!(!dir.join("playlist").join("thumbs").join("9999.png").exists());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn reading_list_add_mark_remove_clear() {
        let dir = temp();
        let p = profile(&dir);
        assert!(p.reading_list(10, false).unwrap().is_empty());
        let a = p.add_reading_list_item("https://e.org/a".into(), " A ".into()).unwrap();
        let b = p.add_reading_list_item("https://e.org/b".into(), String::new()).unwrap();
        // The same page again (spelled differently) keeps its entry.
        assert_eq!(p.add_reading_list_item("HTTPS://E.org/a#intro".into(), String::new()).unwrap(), a);
        for bad in ["", "  ", "about:blank", "axion:settings", "file:///x.html"] {
            assert!(
                matches!(
                    p.add_reading_list_item(bad.into(), String::new()),
                    Err(FfiError::InvalidInput { .. })
                ),
                "{bad:?}"
            );
        }
        let all = p.reading_list(10, false).unwrap();
        assert_eq!(all.iter().map(|i| i.id).collect::<Vec<_>>(), [a, b], "newest first");
        assert_eq!((all[0].title.as_str(), all[0].read, all[0].read_at), ("A", false, None));
        assert_eq!(all[1].url, "https://e.org/b");
        assert_eq!(p.reading_list(1, false).unwrap().len(), 1);

        p.mark_reading_read(a, true).unwrap();
        p.mark_reading_read(9_999, true).unwrap();
        let read = p.reading_list(10, false).unwrap();
        let first = read.iter().find(|i| i.id == a).unwrap();
        assert!(first.read && first.read_at.is_some());
        assert_eq!(p.reading_list(10, true).unwrap().iter().map(|i| i.id).collect::<Vec<_>>(), [b]);
        p.mark_reading_read(a, false).unwrap();
        assert_eq!(p.reading_list(10, true).unwrap().len(), 2);

        p.mark_reading_read(b, true).unwrap();
        assert_eq!(p.clear_read_reading_list().unwrap(), 1);
        assert_eq!(p.reading_list(10, false).unwrap().iter().map(|i| i.id).collect::<Vec<_>>(), [a]);
        p.remove_reading_list_item(a).unwrap();
        p.remove_reading_list_item(9_999).unwrap();
        assert!(p.reading_list(10, false).unwrap().is_empty());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn schema_is_json_with_keys() {
        let json = config_schema_json();
        assert!(json.starts_with('['));
        assert!(json.contains("\"key\":\"tabs."));
        assert!(json.contains("\"kind\":\"bool\""));
    }

    #[test]
    fn translations_fall_back_to_the_key() {
        let lookup = |lang: &str| super::tr(lang.to_string(), "Bookmarks".to_string());
        assert_eq!(lookup("xx"), "Bookmarks");
        assert_eq!(lookup("en"), "Bookmarks");
        assert_ne!(lookup("de"), "");
        assert!(languages().iter().any(|l| l.code == "de"));
    }
}

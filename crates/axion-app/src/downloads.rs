//! Downloads (Safari's Downloads list): running downloads from the engine, finished ones from
//! the store, as [`Entry`]s for the toolbar's popover and the Downloads sheet (both drawn in
//! `browser/screens/downloads.rs`); the toolbar's progress indicator; opening files, their
//! folder, moving them to the trash; the download folder; and clearing browsing data.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axion_config::{ClearRange, Config, RemoveDownloads};
use axion_engine::{ClearData, DownloadInfo, DownloadOptions, DownloadState, Engine};
use axion_store::{Store, StoredDownload};
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
#[cfg(not(windows))]
use zbus::blocking::{Connection, MessageIterator};
#[cfg(not(windows))]
use zbus::zvariant::{OwnedValue, Value};

use axion_i18n::{tr, tr_fmt};

use crate::file_icons::FileIcon;
use crate::history::{day_label, local_date};
use crate::url::display_host;

const DAY_SECONDS: i64 = 24 * 60 * 60;
#[cfg_attr(windows, allow(dead_code))]
const PORTAL: &str = "org.freedesktop.portal.Desktop";
#[cfg_attr(windows, allow(dead_code))]
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
#[cfg(all(not(test), target_os = "linux"))]
const FILE_MANAGER: &str = "org.freedesktop.FileManager1";
#[cfg(all(not(test), target_os = "linux"))]
const FILE_MANAGER_PATH: &str = "/org/freedesktop/FileManager1";
/// Chromium's HTTP cache ("cached images and files": what clearing the cache removes).
const CACHE_DIRS: [&str; 2] = ["Default/Cache", "Cache"];
/// Extensions of files that are "safe" to open after downloading (Safari: pictures, movies,
/// sounds, PDF and text). Not executables, scripts, archives, HTML or SVG.
const SAFE_EXTENSIONS: [&str; 22] = [
    "png", "jpg", "jpeg", "gif", "webp", "avif", "bmp", "heic", "mp4", "webm", "mkv", "mov", "m4v", "mp3",
    "m4a", "ogg", "opus", "flac", "wav", "pdf", "txt", "md",
];

/// Starts the note of a download that was refused before it began: the note then is the
/// whole status line ("Blocked: known malware source"), not the reason after "Failed:".
pub const BLOCKED_MARK: &str = "\u{1}blocked\u{1}";

/// Which download an entry is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EntryId {
    /// Running or paused, by engine id.
    Running(u32),
    /// Ended (finished, failed or cancelled), by store id.
    Stored(i64),
}

/// Where a download stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Running,
    Paused,
    /// Finished, and the file is still where it was saved.
    Done,
    /// Finished, but the file was moved or deleted since.
    Missing,
    Failed,
    Cancelled,
}

/// One download as the popover and the Downloads sheet list it.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: EntryId,
    pub name: String,
    /// Where it came from.
    pub url: String,
    pub host: String,
    /// Where it is (or goes); empty until decided.
    pub path: PathBuf,
    /// The file-type icon its row shows.
    pub kind: FileIcon,
    pub status: Status,
    /// The status line: "7.9 of 40.0 MB - 2 s left", "Done, 12.3 MB", "Failed".
    pub detail: String,
    /// 0-1 while running with a known size.
    pub progress: Option<f32>,
    /// The day it ended ("Today"), on the first entry of each day (running ones count as today).
    pub day: Option<String>,
}

impl Entry {
    /// Running or paused.
    pub fn active(&self) -> bool {
        matches!(self.status, Status::Running | Status::Paused)
    }

    /// The file is there to open, show, drag out or delete.
    pub fn has_file(&self) -> bool {
        self.status == Status::Done
    }
}

/// Results of background work (folder chooser, cache measurement, trash), picked up by `poll`.
#[derive(Default)]
struct Jobs {
    cache_size: Option<u64>,
    folder: Option<PathBuf>,
    playlist_folder: Option<PathBuf>,
    /// Store ids of files sent to the trash, and whether that worked.
    trashed: Vec<(i64, bool)>,
}

/// What background work finished.
pub enum Event {
    CacheSize(u64),
    FolderChosen(PathBuf),
    /// The folder chosen for the Playlist's downloads.
    PlaylistFolderChosen(PathBuf),
    /// A finished download's file went to the trash (`ok`), or could not.
    Trashed {
        id: i64,
        ok: bool,
    },
}

pub struct Downloads {
    /// Downloads that haven't finished, in start order.
    running: Vec<DownloadInfo>,
    /// A download started in this session (the toolbar button shows from then on).
    any_this_session: bool,
    /// Bumped whenever the list may have changed.
    generation: u64,
    jobs: Arc<Mutex<Jobs>>,
    profile: PathBuf,
    /// A status line to show instead of the byte count, by running entry (the Playlist's
    /// stream downloads: "Merging…", "Downloading 40 % - 12 MB").
    status: HashMap<u32, String>,
    /// How many downloads finished or failed in this session, and what screen readers say
    /// about the last one (see [`Downloads::finished_count`]).
    finished: (u64, Option<String>),
    /// When each running download last reported (the watchdog's clock).
    seen: HashMap<u32, Instant>,
    /// Downloads the watchdog or a cancel ended by itself: late reports of the engine for
    /// them are ignored (they would be listed twice).
    ended: HashSet<u32>,
}

/// How a running download that stopped reporting is settled (see [`judge_stall`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stall {
    /// All bytes arrived and the file is on disk at its full size: it is done.
    Saved,
    /// All bytes arrived but nothing ever decided where the file goes (or it never appeared).
    Abandoned,
}

/// Whether a running download that reported complete bytes, then went quiet for `quiet`
/// (at least the watchdog's limit), is stuck. `file_len` is the size of the file at its path
/// (`None`: no such file); `chooser_open` that a save dialog may still be waiting for the
/// user (a long dialog is no stall). Pure, so it can be tested.
pub fn judge_stall(
    d: &DownloadInfo,
    file_len: Option<u64>,
    chooser_open: bool,
    quiet: Duration,
    limit: Duration,
) -> Option<Stall> {
    if d.state != DownloadState::InProgress || d.total_bytes <= 0 || d.received_bytes < d.total_bytes {
        return None;
    }
    if quiet < limit {
        return None;
    }
    if !d.path.as_os_str().is_empty() && file_len == Some(d.total_bytes as u64) {
        return Some(Stall::Saved);
    }
    if chooser_open {
        return None;
    }
    // No file yet: Chromium may still be renaming. Give it a good while before giving up.
    if d.path.as_os_str().is_empty() || quiet >= limit * 6 { Some(Stall::Abandoned) } else { None }
}

impl Downloads {
    pub fn new(profile: PathBuf) -> Self {
        Self {
            running: Vec::new(),
            any_this_session: false,
            generation: 0,
            jobs: Arc::default(),
            profile,
            status: HashMap::new(),
            finished: (0, None),
            seen: HashMap::new(),
            ended: HashSet::new(),
        }
    }

    /// The number of downloads that ended (finished or failed) in this session: each window's
    /// screen reader support announces [`Downloads::last_finished_text`] once per change.
    pub fn finished_count(&self) -> u64 {
        self.finished.0
    }

    /// What screen readers say about the last download that ended.
    pub fn last_finished_text(&self) -> Option<String> {
        self.finished.1.clone()
    }

    /// Where the engine saves downloads.
    pub fn options(config: &Config) -> DownloadOptions {
        DownloadOptions { directory: download_dir(config), ask: config.downloads.ask_where_to_save }
    }

    /// A download changed. Finished ones go to the store (and open, if they're safe and the
    /// setting says so).
    /// `open_when_done` is false for downloads someone else keeps (the Playlist's).
    pub fn update(
        &mut self,
        info: DownloadInfo,
        store: Option<&Store>,
        config: &Config,
        now: i64,
        open_when_done: bool,
    ) {
        self.update_noted(info, "", store, config, now, open_when_done);
    }

    /// Shows `text` as the running entry's status line (empty: the usual byte count).
    pub fn set_status(&mut self, entry: u32, text: String) {
        if text.is_empty() {
            self.status.remove(&entry);
        } else {
            self.status.insert(entry, text);
        }
        self.generation += 1;
    }

    pub fn clear_status(&mut self, entry: u32) {
        self.status.remove(&entry);
    }

    /// [`Downloads::update`] with a note that is kept with the finished entry (why it failed,
    /// "saved without sound").
    pub fn update_noted(
        &mut self,
        mut info: DownloadInfo,
        note: &str,
        store: Option<&Store>,
        config: &Config,
        now: i64,
        open_when_done: bool,
    ) {
        // The first update comes before the name is decided.
        if info.file_name.is_empty() {
            let path = info.url.split(['?', '#']).next().unwrap_or_default();
            info.file_name = path.rsplit('/').find(|s| !s.is_empty()).unwrap_or("download").to_owned();
        }
        if self.ended.contains(&info.id) {
            // Ended by us already (the watchdog, a cancel): the engine's late report is moot.
            if info.state.is_finished() {
                self.ended.remove(&info.id);
            }
            return;
        }
        self.generation += 1;
        let known = self.running.iter().position(|d| d.id == info.id);
        if info.state.is_finished() {
            self.seen.remove(&info.id);
        } else {
            self.seen.insert(info.id, Instant::now());
        }
        if !info.state.is_finished() {
            match known {
                Some(i) => self.running[i] = info,
                None => {
                    tracing::info!(file = %info.file_name, "download started");
                    self.any_this_session = true;
                    self.running.push(info);
                }
            }
            return;
        }
        // An item CEF finishes before reporting it (e.g. a dialog cancelled) still counts.
        if let Some(i) = known {
            self.running.remove(i);
        }
        tracing::info!(file = %info.file_name, state = ?info.state, "download finished");
        let state = match info.state {
            DownloadState::Complete => "complete",
            DownloadState::Cancelled => "cancelled",
            _ => "failed",
        };
        // The save dialog was cancelled: nothing to list.
        if info.state == DownloadState::Cancelled && info.path.as_os_str().is_empty() {
            return;
        }
        let said = match info.state {
            DownloadState::Complete => Some(tr_fmt!("Download finished: {file}", file = info.file_name)),
            DownloadState::Cancelled => None,
            _ => Some(tr_fmt!("Download failed: {file}", file = info.file_name)),
        };
        if said.is_some() {
            self.finished = (self.finished.0 + 1, said);
        }
        if let Some(store) = store {
            let record = StoredDownload {
                id: 0,
                url: info.url.clone(),
                path: info.path.to_string_lossy().into_owned(),
                file_name: info.file_name.clone(),
                mime_type: info.mime_type.clone(),
                size: info.total_bytes.max(info.received_bytes),
                state: state.into(),
                finished: now,
            };
            match store.add_download(&record) {
                Ok(id) if !note.is_empty() => {
                    if let Err(e) = store.set_download_note(id, note) {
                        tracing::error!("saving a download's note failed: {e}");
                    }
                }
                Ok(_) => {}
                Err(e) => tracing::error!("saving a download failed: {e}"),
            }
        }
        if open_when_done
            && info.state == DownloadState::Complete
            && config.downloads.open_safe_files
            && is_safe(&info.path)
        {
            open_path(&info.path);
        }
    }

    /// Running downloads that stopped reporting after all their bytes arrived, and how to settle
    /// them (the watchdog; `chooser_open`: a save dialog is open). Reads the files' sizes.
    pub fn stalled(&self, now: Instant, limit: Duration, chooser_open: bool) -> Vec<(DownloadInfo, Stall)> {
        if limit.is_zero() {
            return Vec::new();
        }
        self.running
            .iter()
            .filter_map(|d| {
                let quiet = now.saturating_duration_since(*self.seen.get(&d.id)?);
                let len = (!d.path.as_os_str().is_empty())
                    .then(|| std::fs::metadata(&d.path).ok().filter(|m| m.is_file()).map(|m| m.len()))
                    .flatten();
                judge_stall(d, len, chooser_open, quiet, limit).map(|s| (d.clone(), s))
            })
            .collect()
    }

    /// Something that lets downloads go on happened (a save dialog was answered): every running
    /// download gets a fresh quiet period before the watchdog looks at it.
    pub fn touch_seen(&mut self) {
        let now = Instant::now();
        for seen in self.seen.values_mut() {
            *seen = now;
        }
    }

    /// Ends the running download `id` on our own (the watchdog, or a cancel the engine cannot
    /// carry out): complete when its file is there at the full size, else cancelled with the
    /// partial file removed, or failed (`failed`: the engine never saved it). Later reports
    /// of the engine for it are ignored.
    pub fn end_running(
        &mut self,
        id: u32,
        failed: bool,
        store: Option<&Store>,
        config: &Config,
        now: i64,
    ) -> bool {
        let Some(i) = self.running.iter().position(|d| d.id == id) else { return false };
        let mut info = self.running[i].clone();
        let len = std::fs::metadata(&info.path).ok().filter(|m| m.is_file()).map(|m| m.len());
        let whole =
            !info.path.as_os_str().is_empty() && info.total_bytes > 0 && len == Some(info.total_bytes as u64);
        let note: &str = if whole {
            info.state = DownloadState::Complete;
            ""
        } else {
            // A partial file the engine left behind goes; a missing one needs nothing.
            if !info.path.as_os_str().is_empty() && len.is_some() {
                let _ = std::fs::remove_file(&info.path);
            }
            if failed {
                info.state = DownloadState::Failed;
                tr("Not saved")
            } else {
                info.state = DownloadState::Cancelled;
                ""
            }
        };
        tracing::warn!(id, state = ?info.state, path = %info.path.display(), "download ended without the engine's report");
        // `update_noted` forgets the entry (and takes the "ended" mark for the late report).
        self.update_noted(info, note, store, config, now, false);
        self.ended.insert(id);
        true
    }

    /// The toolbar button: shown once something was downloaded in this session; its bar
    /// shows the running downloads' combined progress (`None`: nothing running, or sizes
    /// unknown).
    pub fn indicator(&self) -> (bool, Option<f32>) {
        if self.running.is_empty() {
            return (self.any_this_session, None);
        }
        let known: Vec<&DownloadInfo> = self.running.iter().filter(|d| d.total_bytes > 0).collect();
        if known.is_empty() {
            return (true, None);
        }
        let received: i64 = known.iter().map(|d| d.received_bytes).sum();
        let total: i64 = known.iter().map(|d| d.total_bytes).sum();
        (true, Some(received as f32 / total.max(1) as f32))
    }

    /// Changes whenever a download did (the lists read the store again then).
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Something else changed the list (an entry removed): the lists read it again.
    pub fn touch(&mut self) {
        self.generation += 1;
    }

    /// Test aid: the toolbar button shows as if something was downloaded in this session.
    pub fn mark_seen(&mut self) {
        self.any_this_session = true;
        self.touch();
    }

    /// The list: running downloads first, then ended ones, newest first, the first of each day
    /// with its heading; at most `limit` (and `downloads.list_limit` ended ones).
    pub fn entries(&self, store: Option<&Store>, config: &Config, now: i64, limit: usize) -> Vec<Entry> {
        let tz = TimeZone::system();
        let today = local_date(now, &tz);
        let stored_limit =
            (config.downloads.list_limit as usize).min(limit.saturating_sub(self.running.len()));
        let stored = store.and_then(|s| s.downloads(stored_limit).ok()).unwrap_or_default();
        let notes = store.and_then(|s| s.download_notes().ok()).unwrap_or_default();
        let mut entries = Vec::new();
        let mut current: Option<Option<Date>> = None;
        let mut section = |day: Option<Date>| {
            let heading = (current != Some(day))
                .then(|| day.map_or_else(|| tr("Earlier").to_owned(), |d| day_label(d, today)));
            current = Some(day);
            heading
        };
        for d in self.running.iter().rev().take(limit) {
            entries.push(Entry {
                id: EntryId::Running(d.id),
                name: d.file_name.clone(),
                url: d.url.clone(),
                host: display_host(&d.url),
                path: d.path.clone(),
                kind: FileIcon::of(&d.file_name, &d.mime_type),
                status: if d.state == DownloadState::Paused { Status::Paused } else { Status::Running },
                detail: self.status.get(&d.id).cloned().unwrap_or_else(|| running_detail(d)),
                progress: (d.total_bytes > 0).then(|| d.received_bytes as f32 / d.total_bytes as f32),
                day: section(today),
            });
        }
        for d in stored {
            let path = PathBuf::from(&d.path);
            let status = match d.state.as_str() {
                "complete" if path.exists() => Status::Done,
                "complete" => Status::Missing,
                "cancelled" => Status::Cancelled,
                _ => Status::Failed,
            };
            let note = notes.get(&d.id).map(String::as_str).unwrap_or_default();
            let detail = match status {
                Status::Done if !note.is_empty() => {
                    format!("{} - {note}", tr_fmt!("Done, {size}", size = human_size(d.size)))
                }
                Status::Done => tr_fmt!("Done, {size}", size = human_size(d.size)),
                Status::Missing => tr("Moved or deleted").to_owned(),
                Status::Cancelled => tr("Cancelled").to_owned(),
                // Why it failed, when the download knows (DRM, an expired address, a 403 …).
                _ if note.starts_with(BLOCKED_MARK) => note[BLOCKED_MARK.len()..].to_owned(),
                _ if !note.is_empty() => tr_fmt!("Failed: {reason}", reason = note),
                _ => tr("Failed").to_owned(),
            };
            entries.push(Entry {
                id: EntryId::Stored(d.id),
                host: display_host(&d.url),
                kind: FileIcon::of(&d.file_name, &d.mime_type),
                name: d.file_name,
                url: d.url,
                path,
                status,
                detail,
                progress: None,
                day: section(local_date(d.finished, &tz)),
            });
        }
        entries
    }

    /// Takes an ended download off the list (the file stays).
    pub fn remove(&mut self, id: i64, store: Option<&Store>) {
        if let Some(store) = store
            && let Err(e) = store.remove_download(id)
        {
            tracing::error!("removing a download from the list failed: {e}");
        }
        self.touch();
    }

    /// Moves a finished download's file to the desktop's trash on a background thread; the
    /// outcome arrives as [`Event::Trashed`] (the entry leaves the list once it is gone).
    pub fn trash(&self, id: i64, path: PathBuf) {
        let jobs = Arc::clone(&self.jobs);
        spawn("trash-download", move || {
            let result = move_to_trash(&path);
            match &result {
                Ok(()) => tracing::info!(path = %path.display(), "download moved to the trash"),
                Err(e) => {
                    tracing::warn!(path = %path.display(), "moving a download to the trash failed: {e}")
                }
            }
            if let Ok(mut jobs) = jobs.lock() {
                jobs.trashed.push((id, result.is_ok()));
            }
        });
    }
    /// "Clear List": every finished download (running ones stay).
    pub fn clear_list(store: Option<&Store>) {
        if let Some(store) = store
            && let Err(e) = store.clear_downloads_since(0)
        {
            tracing::error!("clearing the downloads list failed: {e}");
        }
    }

    /// Drops list entries older than a day when the setting says so. Call now and then.
    pub fn prune(store: Option<&Store>, config: &Config, now: i64) {
        if config.downloads.remove_list_items == RemoveDownloads::AfterOneDay
            && let Some(store) = store
            && let Err(e) = store.clear_downloads_before(now - DAY_SECONDS)
        {
            tracing::error!("pruning the downloads list failed: {e}");
        }
    }

    /// Axion is quitting (or starting): what the settings remove then.
    pub fn on_quit(store: Option<&Store>, config: &Config, engine: &mut impl Engine) {
        if config.downloads.remove_list_items == RemoveDownloads::OnQuit {
            Self::clear_list(store);
        }
        if config.data.clear_cookies_on_quit {
            tracing::info!("clearing cookies and site data (clear on quit)");
            engine.clear_data(&ClearData { all_site_data: true, ..ClearData::default() });
        }
    }

    /// Measures the cache on a background thread; the size arrives as [`Event::CacheSize`].
    pub fn measure_cache(&self) {
        let jobs = Arc::clone(&self.jobs);
        let profile = self.profile.clone();
        spawn("cache-size", move || {
            let size = CACHE_DIRS.iter().map(|d| dir_size(&profile.join(d))).sum();
            if let Ok(mut jobs) = jobs.lock() {
                jobs.cache_size = Some(size);
            }
        });
    }

    /// Asks for a download folder (the desktop portal's folder chooser); the choice arrives
    /// as [`Event::FolderChosen`].
    pub fn choose_folder(&self) {
        let jobs = Arc::clone(&self.jobs);
        spawn("choose-folder", move || match choose_portal(tr("Download Folder"), Choose::Folder) {
            Ok(Some(folder)) => {
                if let Ok(mut jobs) = jobs.lock() {
                    jobs.folder = Some(folder);
                }
            }
            Ok(None) => {}
            Err(e) => tracing::warn!("folder chooser unavailable: {e}"),
        });
    }

    /// Like [`Self::choose_folder`], for the Playlist's downloads.
    pub fn choose_playlist_folder(&self) {
        let jobs = Arc::clone(&self.jobs);
        spawn("choose-playlist-folder", move || match choose_portal(tr("Playlist Folder"), Choose::Folder) {
            Ok(Some(folder)) => {
                if let Ok(mut jobs) = jobs.lock() {
                    jobs.playlist_folder = Some(folder);
                }
            }
            Ok(None) => {}
            Err(e) => tracing::warn!("folder chooser unavailable: {e}"),
        });
    }

    /// Results of background work since the last call.
    pub fn poll(&mut self) -> Vec<Event> {
        let Ok(mut jobs) = self.jobs.lock() else { return Vec::new() };
        let mut events = Vec::new();
        if let Some(size) = jobs.cache_size.take() {
            events.push(Event::CacheSize(size));
        }
        if let Some(folder) = jobs.folder.take() {
            events.push(Event::FolderChosen(folder));
        }
        if let Some(folder) = jobs.playlist_folder.take() {
            events.push(Event::PlaylistFolderChosen(folder));
        }
        events.extend(jobs.trashed.drain(..).map(|(id, ok)| Event::Trashed { id, ok }));
        events
    }
}

/// "Clear Browsing Data" with the choices in `config.data`.
pub fn clear_browsing_data(config: &Config, store: Option<&Store>, engine: &mut impl Engine, now: i64) {
    let data = &config.data;
    let since = range_start(data.clear_range, now);
    // Without a time range all site data goes; otherwise that of the sites visited since
    // (Chromium can't clear cookies by time). Read before the history is cleared.
    let sites = if data.clear_cookies && since > 0 {
        store.and_then(|s| s.hosts_visited_since(since).ok()).unwrap_or_default()
    } else {
        Vec::new()
    };
    if let Some(store) = store {
        if data.clear_history
            && let Err(e) = store.clear_history_since(since)
        {
            tracing::error!("clearing history failed: {e}");
        }
        if data.clear_downloads
            && let Err(e) = store.clear_downloads_since(since)
        {
            tracing::error!("clearing the downloads list failed: {e}");
        }
    }
    tracing::info!(since, sites = sites.len(), "clearing browsing data");
    engine.clear_data(&ClearData {
        cache: data.clear_cache,
        all_site_data: data.clear_cookies && since == 0,
        sites,
    });
}

/// The first second a time range covers (0: all time).
pub fn range_start(range: ClearRange, now: i64) -> i64 {
    match range {
        ClearRange::LastHour => now - 60 * 60,
        ClearRange::LastDay => now - DAY_SECONDS,
        ClearRange::Today => {
            let tz = TimeZone::system();
            Timestamp::from_second(now)
                .ok()
                .and_then(|t| t.to_zoned(tz).start_of_day().ok())
                .map_or(now - DAY_SECONDS, |z| z.timestamp().as_second())
        }
        ClearRange::LastWeek => now - 7 * DAY_SECONDS,
        ClearRange::AllTime => 0,
    }
}

/// The configured download folder, or the desktop's Downloads folder.
pub fn download_dir(config: &Config) -> PathBuf {
    let home = directories::BaseDirs::new().map(|d| d.home_dir().to_path_buf());
    let configured = config.downloads.directory.trim();
    if !configured.is_empty() {
        return match (configured.strip_prefix("~/"), &home) {
            (Some(rest), Some(home)) => home.join(rest),
            _ => PathBuf::from(configured),
        };
    }
    directories::UserDirs::new()
        .and_then(|d| d.download_dir().map(Path::to_path_buf))
        .or_else(|| home.map(|h| h.join("Downloads")))
        .unwrap_or_else(|| PathBuf::from("Downloads"))
}

/// `path` with the home folder written as `~` (for Settings).
pub fn short_path(path: &Path) -> String {
    let home = directories::BaseDirs::new().map(|d| d.home_dir().to_path_buf());
    match home.and_then(|h| path.strip_prefix(h).ok().map(Path::to_path_buf)) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// `short_path`, cut to its last two folders when long ("…/Shared/Downloads").
#[allow(dead_code)] // The Settings panes E6b–d bring it back into use.
pub fn display_path(path: &Path) -> String {
    const MAX_CHARS: usize = 36;
    let short = short_path(path);
    if short.chars().count() <= MAX_CHARS {
        return short;
    }
    let tail: Vec<&str> = short.rsplit('/').filter(|s| !s.is_empty()).take(2).collect();
    format!("…/{}", tail.into_iter().rev().collect::<Vec<_>>().join("/"))
}

/// "7.9 of 40.0 MB - 2 s left" (the unit once where both share it); "3.1 MB · 1.0 MB/s" while
/// the size is unknown.
fn running_detail(d: &DownloadInfo) -> String {
    let amount = if d.total_bytes > 0 {
        let (received, total) = (human_size(d.received_bytes), human_size(d.total_bytes));
        match (received.split_once(' '), total.split_once(' ')) {
            (Some((r, unit)), Some((_, total_unit))) if unit == total_unit => {
                tr_fmt!("{received} of {total}", received = r, total = total)
            }
            _ => tr_fmt!("{received} of {total}", received = received, total = total),
        }
    } else {
        human_size(d.received_bytes)
    };
    match d.state {
        DownloadState::Paused => tr_fmt!("Paused - {amount}", amount = amount),
        _ if d.speed > 0 && d.total_bytes > 0 => {
            let left = (d.total_bytes - d.received_bytes).max(0) / d.speed;
            format!("{amount} - {}", time_left(left))
        }
        _ if d.speed > 0 => format!("{amount} · {}/s", human_size(d.speed)),
        _ => amount,
    }
}

/// "2 s left", "4 min left", "2 h left" (rounded up, so it never says 0 while running).
fn time_left(seconds: i64) -> String {
    let s = seconds.max(1);
    match s {
        s if s < 60 => tr_fmt!("{n} s left", n = s),
        s if s < 3600 => tr_fmt!("{n} min left", n = (s + 59) / 60),
        s => tr_fmt!("{n} h left", n = (s + 3599) / 3600),
    }
}

/// Moves `path` to the desktop's trash: the trash portal (it lets the file manager do it, on
/// any file system), else the user's own trash folder (XDG trash spec) when it is on the same
/// file system. Never deletes the file outright. With `AXION_OPENER_LOG` set (test runs) the
/// request is only logged there.
fn move_to_trash(path: &Path) -> Result<(), String> {
    if !path.is_file() {
        return Err("the file is gone".into());
    }
    #[cfg(test)]
    {
        TRASHED.with_borrow_mut(|t| t.push(path.to_path_buf()));
        Ok(())
    }
    #[cfg(not(test))]
    {
        if let Some(log) = std::env::var_os("AXION_OPENER_LOG") {
            use std::io::Write;
            return std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&log)
                .and_then(|mut f| f.write_all(format!("trash {}\n", path.display()).as_bytes()))
                .map_err(|e| e.to_string());
        }
        trash_platform(path)
    }
}

/// Linux: the trash portal, else the XDG trash folder.
#[cfg(all(not(test), target_os = "linux"))]
fn trash_platform(path: &Path) -> Result<(), String> {
    match trash_portal(path) {
        Ok(()) => Ok(()),
        Err(e) => {
            tracing::debug!("trash portal unavailable ({e}); using the trash folder");
            trash_folder(path)
        }
    }
}

/// Windows: the Recycle Bin (`SHFileOperationW` with `FOF_ALLOWUNDO`).
#[cfg(all(not(test), windows))]
fn trash_platform(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt as _;
    use windows_sys::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW,
        SHFileOperationW,
    };
    let absolute = std::path::absolute(path).map_err(|e| e.to_string())?;
    // `pFrom` is a list of paths, each ended by a NUL, the list by another.
    let from: Vec<u16> = absolute.as_os_str().encode_wide().chain([0, 0]).collect();
    let mut op = SHFILEOPSTRUCTW {
        hwnd: std::ptr::null_mut(),
        wFunc: FO_DELETE,
        pFrom: from.as_ptr(),
        pTo: std::ptr::null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16,
        fAnyOperationsAborted: 0,
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: std::ptr::null(),
    };
    // SAFETY: `op` is fully initialised and `from` (double-NUL ended) outlives the call.
    let code = unsafe { SHFileOperationW(&mut op) };
    if code == 0 && op.fAnyOperationsAborted == 0 {
        Ok(())
    } else {
        Err(format!("the Recycle Bin refused it ({code})"))
    }
}

#[cfg(test)]
thread_local! {
    /// What tests sent to the trash.
    pub(crate) static TRASHED: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// `org.freedesktop.portal.Trash.TrashFile`: 1 when the file went to the trash.
#[cfg(all(not(test), target_os = "linux"))]
fn trash_portal(path: &Path) -> Result<(), String> {
    use std::os::fd::AsFd;
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let connection = Connection::session().map_err(|e| e.to_string())?;
    let reply = connection
        .call_method(
            Some(PORTAL),
            PORTAL_PATH,
            Some("org.freedesktop.portal.Trash"),
            "TrashFile",
            &(zbus::zvariant::Fd::from(file.as_fd()),),
        )
        .map_err(|e| e.to_string())?;
    match reply.body().deserialize::<u32>() {
        Ok(1) => Ok(()),
        Ok(n) => Err(format!("the portal answered {n}")),
        Err(e) => Err(e.to_string()),
    }
}

/// The XDG trash in `$XDG_DATA_HOME/Trash`: the file moves into `files/` (renamed if the name is
/// taken) and `info/` records where it came from. A rename only: a file on another file system
/// stays where it is.
#[cfg(all(not(test), target_os = "linux"))]
fn trash_folder(path: &Path) -> Result<(), String> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .ok_or("no home folder")?;
    let trash = data.join("Trash");
    let (files, info) = (trash.join("files"), trash.join("info"));
    std::fs::create_dir_all(&files)
        .and_then(|()| std::fs::create_dir_all(&info))
        .map_err(|e| e.to_string())?;
    let name = path.file_name().ok_or("no file name")?.to_string_lossy().into_owned();
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_owned(), format!(".{e}")),
        _ => (name.clone(), String::new()),
    };
    let absolute = std::path::absolute(path).map_err(|e| e.to_string())?;
    let date = jiff::Zoned::now().strftime("%Y-%m-%dT%H:%M:%S").to_string();
    let record =
        format!("[Trash Info]\nPath={}\nDeletionDate={date}\n", &file_uri(&absolute)["file://".len()..]);
    for n in 0..1000 {
        let candidate = if n == 0 { name.clone() } else { format!("{stem} {n}{ext}") };
        let info_path = info.join(format!("{candidate}.trashinfo"));
        // Claiming the info file first is how the spec avoids two trashers taking one name.
        let claimed = std::fs::OpenOptions::new().write(true).create_new(true).open(&info_path);
        let mut claimed = match claimed {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        };
        use std::io::Write;
        claimed.write_all(record.as_bytes()).map_err(|e| e.to_string())?;
        return match std::fs::rename(path, files.join(&candidate)) {
            Ok(()) => Ok(()),
            Err(e) => {
                let _ = std::fs::remove_file(&info_path);
                Err(e.to_string())
            }
        };
    }
    Err("the trash has no free name".into())
}

/// 1536 → "1.5 KB", 3 145 728 → "3.0 MB".
pub fn human_size(bytes: i64) -> String {
    let b = bytes.max(0) as f64;
    match b {
        b if b < 1000.0 => tr_fmt!("{n} bytes", n = format!("{b:.0}")),
        b if b < 1000.0 * 1024.0 => format!("{:.1} KB", b / 1024.0),
        b if b < 1000.0 * 1024.0 * 1024.0 => format!("{:.1} MB", b / (1024.0 * 1024.0)),
        b => format!("{:.2} GB", b / (1024.0 * 1024.0 * 1024.0)),
    }
}

fn is_safe(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| SAFE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

pub fn spawn(name: &str, work: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(work) {
        tracing::warn!("could not start {name}: {e}");
    }
}

/// What the desktop is asked to do for a download (the one place that talks to it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Launch {
    /// Open a file or folder in its default application.
    Open(PathBuf),
    /// Show the file selected in the file manager (its folder when that can't select).
    Show(PathBuf),
    /// Open an address (`mailto:` ...).
    Uri(String),
}

#[cfg(test)]
thread_local! {
    /// What tests record instead of starting anything.
    pub(crate) static LAUNCHED: std::cell::RefCell<Vec<Launch>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Hands `request` to the desktop. Tests record it; with `AXION_OPENER_LOG=FILE` set (test runs of
/// the whole browser) a line per request is appended to FILE and nothing is started, so no test
/// opens a real folder.
#[cfg(test)]
pub(crate) fn launch(request: Launch) {
    LAUNCHED.with_borrow_mut(|launched| launched.push(request));
}

#[cfg(not(test))]
pub(crate) fn launch(request: Launch) {
    if let Some(log) = std::env::var_os("AXION_OPENER_LOG") {
        use std::io::Write;
        let line = match &request {
            Launch::Open(p) => format!("open {}\n", p.display()),
            Launch::Show(p) => format!("show {}\n", p.display()),
            Launch::Uri(u) => format!("uri {u}\n"),
        };
        let written = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log)
            .and_then(|mut f| f.write_all(line.as_bytes()));
        if let Err(e) = written {
            tracing::warn!("opener log unavailable: {e}");
        }
        return;
    }
    match request {
        Launch::Open(path) => run_xdg_open(path.into_os_string()),
        Launch::Uri(uri) => run_xdg_open(uri.into()),
        Launch::Show(path) => spawn("show-in-folder", move || show_item(&path)),
    }
}

/// Windows: `ShellExecuteW` with the default verb (the same as a double click in Explorer).
#[cfg(all(not(test), windows))]
fn run_xdg_open(target: std::ffi::OsString) {
    use std::os::windows::ffi::OsStrExt as _;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    spawn("shell-execute", move || {
        let wide: Vec<u16> = target.encode_wide().chain([0]).collect();
        // SAFETY: `wide` is NUL-terminated and outlives the call; the other pointers may be null.
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                std::ptr::null(),
                wide.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        // Values above 32 mean success.
        if (result as usize) <= 32 {
            tracing::warn!(target = ?target, code = result as usize, "ShellExecute failed");
        }
    });
}

#[cfg(all(not(test), unix))]
fn run_xdg_open(target: std::ffi::OsString) {
    spawn("xdg-open", move || match std::process::Command::new("xdg-open").arg(&target).status() {
        Ok(status) if !status.success() => tracing::warn!(target = ?target, "xdg-open failed: {status}"),
        Ok(_) => {}
        Err(e) => tracing::warn!("xdg-open unavailable: {e}"),
    });
}

/// Opens a file or folder in its default application.
pub(crate) fn open_path(path: &Path) {
    launch(Launch::Open(path.to_path_buf()));
}

/// Opens an address (`mailto:` ...) in its default application.
pub(crate) fn open_uri(uri: &str) {
    launch(Launch::Uri(uri.to_owned()));
}

/// Shows the file selected in the file manager, or at least opens its folder.
pub(crate) fn show_in_folder(path: &Path) {
    launch(Launch::Show(path.to_path_buf()));
}

/// The three ways to show a file, best first: the file manager's own `ShowItems` (selects it),
/// the desktop portal's `OpenDirectory` (the sandbox-safe route, also selects it) and `xdg-open`
/// on the folder. The first that works wins.
#[cfg(all(not(test), target_os = "linux"))]
fn show_item(path: &Path) {
    let by_file_manager = Connection::session().and_then(|c| {
        c.call_method(
            Some(FILE_MANAGER),
            FILE_MANAGER_PATH,
            Some(FILE_MANAGER),
            "ShowItems",
            &(vec![file_uri(path)], ""),
        )
        .map(|_| ())
    });
    let Err(e) = by_file_manager else { return };
    tracing::debug!("FileManager1 unavailable ({e}); trying the portal");
    match open_directory_portal(path) {
        Ok(()) => return,
        Err(e) => tracing::debug!("portal OpenDirectory unavailable ({e}); opening the folder"),
    }
    let folder = if path.is_dir() { Some(path) } else { path.parent() };
    if let Some(folder) = folder {
        run_xdg_open(folder.as_os_str().to_owned());
    }
}

/// Windows: Explorer with the file selected.
#[cfg(all(not(test), windows))]
fn show_item(path: &Path) {
    let mut arg = std::ffi::OsString::from("/select,");
    arg.push(path);
    if let Err(e) = std::process::Command::new("explorer.exe").arg(arg).spawn() {
        tracing::warn!("explorer unavailable: {e}");
    }
}

/// `org.freedesktop.portal.OpenURI.OpenDirectory`: the file manager opens the folder of the file
/// behind the descriptor, with the file selected.
#[cfg(all(not(test), target_os = "linux"))]
fn open_directory_portal(path: &Path) -> zbus::Result<()> {
    use std::os::fd::AsFd;
    let file = std::fs::File::open(path).map_err(|e| zbus::Error::Failure(e.to_string()))?;
    let connection = Connection::session()?;
    let options: HashMap<&str, Value<'_>> = HashMap::new();
    connection
        .call_method(
            Some(PORTAL),
            PORTAL_PATH,
            Some("org.freedesktop.portal.OpenURI"),
            "OpenDirectory",
            &("", zbus::zvariant::Fd::from(file.as_fd()), options),
        )
        .map(|_| ())
}

/// `file://` URI of an absolute path.
pub(crate) fn file_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for &b in path.as_os_str().as_encoded_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            uri.push(b as char);
        } else {
            uri.push_str(&format!("%{b:02X}"));
        }
    }
    uri
}

/// The path of a `file://` URI.
#[cfg_attr(windows, allow(dead_code))]
fn uri_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = rest.get(i + 1..i + 3)
            && let Ok(b) = u8::from_str_radix(hex, 16)
        {
            out.push(b);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Some(PathBuf::from(String::from_utf8_lossy(&out).into_owned()))
}

/// What [`choose_portal`] asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choose {
    Folder,
    Image,
    /// Pictures only (profile photos).
    Photo,
    /// Bookmark files to import (HTML or JSON).
    Bookmarks,
    /// A history file to import (JSON or CSV).
    History,
    /// An extension package (`.crx` or `.zip`).
    ExtensionPackage,
    /// A WireGuard config (`.conf`).
    WireGuardConfig,
    /// Passwords to import: another browser's CSV export or an Axion export (`.json`).
    PasswordFile,
}

/// The XDG desktop portal's file chooser (`FileChooser.OpenFile`, for a folder with
/// `directory`). Blocks until the user picks one (`Some`) or cancels (`None`).
#[cfg(not(windows))]
pub fn choose_portal(title: &str, what: Choose) -> zbus::Result<Option<PathBuf>> {
    let connection = Connection::session()?;
    let token = format!("axion_choose_{}", std::process::id());
    let sender =
        connection.unique_name().map(|n| n.trim_start_matches(':').replace('.', "_")).unwrap_or_default();
    let handle = format!("{PORTAL_PATH}/request/{sender}/{token}");
    // Subscribe before asking, so the answer can't be missed.
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.portal.Request")?
        .member("Response")?
        .path(handle.as_str())?
        .build();
    let mut responses = MessageIterator::for_match_rule(rule, &connection, Some(1))?;
    let mut options: HashMap<&str, Value<'_>> = HashMap::new();
    options.insert("handle_token", Value::from(token.as_str()));
    match what {
        Choose::Folder => {
            options.insert("directory", Value::from(true));
        }
        Choose::Photo => {
            let filters = vec![(tr("Images").to_owned(), vec![(1u32, "image/*".to_owned())])];
            options.insert("filters", Value::from(filters));
        }
        Choose::Bookmarks => {
            // (name, [(0 = glob pattern / 1 = MIME type, pattern)])
            let filters = vec![(
                tr("Bookmark files").to_owned(),
                vec![
                    (1u32, "text/html".to_owned()),
                    (1, "application/json".to_owned()),
                    (0, "*.html".to_owned()),
                    (0, "*.htm".to_owned()),
                    (0, "*.json".to_owned()),
                    (0, "Bookmarks".to_owned()),
                ],
            )];
            options.insert("filters", Value::from(filters));
        }
        Choose::History => {
            let filters = vec![(
                tr("History files").to_owned(),
                vec![
                    (0u32, "*.json".to_owned()),
                    (0, "*.csv".to_owned()),
                    (1, "application/json".to_owned()),
                    (1, "text/csv".to_owned()),
                ],
            )];
            options.insert("filters", Value::from(filters));
        }
        Choose::PasswordFile => {
            let filters = vec![(
                tr("Password exports").to_owned(),
                vec![
                    (0u32, "*.csv".to_owned()),
                    (0, "*.json".to_owned()),
                    (1, "text/csv".to_owned()),
                    (1, "application/json".to_owned()),
                ],
            )];
            options.insert("filters", Value::from(filters));
        }
        Choose::ExtensionPackage => {
            let filters = vec![(
                tr("Extension packages").to_owned(),
                vec![
                    (0u32, "*.crx".to_owned()),
                    (0, "*.zip".to_owned()),
                    (1, "application/x-chrome-extension".to_owned()),
                    (1, "application/zip".to_owned()),
                ],
            )];
            options.insert("filters", Value::from(filters));
        }
        Choose::WireGuardConfig => {
            let filters = vec![(
                tr("WireGuard configs").to_owned(),
                vec![(0u32, "*.conf".to_owned()), (0, "*.txt".to_owned())],
            )];
            options.insert("filters", Value::from(filters));
        }
        Choose::Image => {
            // (name, [(1 = MIME type, pattern)])
            let filters = vec![(
                tr("Images and videos").to_owned(),
                vec![(1u32, "image/*".to_owned()), (1, "video/mp4".to_owned()), (1, "video/webm".to_owned())],
            )];
            options.insert("filters", Value::from(filters));
        }
    }
    options.insert("modal", Value::from(true));
    connection.call_method(
        Some(PORTAL),
        PORTAL_PATH,
        Some("org.freedesktop.portal.FileChooser"),
        "OpenFile",
        &("", title, options),
    )?;
    // The first (only) answer: 0 = chosen, otherwise cancelled.
    let Some(message) = responses.next() else { return Ok(None) };
    let (code, results): (u32, HashMap<String, OwnedValue>) = message?.body().deserialize()?;
    if code != 0 {
        return Ok(None);
    }
    let Some(uris) = results.get("uris") else { return Ok(None) };
    let Value::Array(uris) = &**uris else { return Ok(None) };
    Ok(uris.iter().find_map(|uri| match uri {
        Value::Str(uri) => uri_path(uri.as_str()),
        _ => None,
    }))
}

/// The XDG desktop portal's save dialog (`FileChooser.SaveFile`) for a file called `name`,
/// starting in `folder`. Blocks until the user picks a path (`Some`) or cancels (`None`).
#[cfg(not(windows))]
pub fn choose_save_portal(title: &str, name: &str, folder: &Path) -> zbus::Result<Option<PathBuf>> {
    let connection = Connection::session()?;
    let token = format!("axion_save_{}", std::process::id());
    let sender =
        connection.unique_name().map(|n| n.trim_start_matches(':').replace('.', "_")).unwrap_or_default();
    let handle = format!("{PORTAL_PATH}/request/{sender}/{token}");
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.portal.Request")?
        .member("Response")?
        .path(handle.as_str())?
        .build();
    let mut responses = MessageIterator::for_match_rule(rule, &connection, Some(1))?;
    let mut options: HashMap<&str, Value<'_>> = HashMap::new();
    options.insert("handle_token", Value::from(token.as_str()));
    options.insert("modal", Value::from(true));
    options.insert("current_name", Value::from(name));
    // `current_folder` is a NUL-terminated byte string.
    let mut folder_bytes = folder.as_os_str().as_encoded_bytes().to_vec();
    folder_bytes.push(0);
    options.insert("current_folder", Value::from(folder_bytes));
    connection.call_method(
        Some(PORTAL),
        PORTAL_PATH,
        Some("org.freedesktop.portal.FileChooser"),
        "SaveFile",
        &("", title, options),
    )?;
    let Some(message) = responses.next() else { return Ok(None) };
    let (code, results): (u32, HashMap<String, OwnedValue>) = message?.body().deserialize()?;
    if code != 0 {
        return Ok(None);
    }
    let Some(uris) = results.get("uris") else { return Ok(None) };
    let Value::Array(uris) = &**uris else { return Ok(None) };
    Ok(uris.iter().find_map(|uri| match uri {
        Value::Str(uri) => uri_path(uri.as_str()),
        _ => None,
    }))
}

/// Windows: the same pickers as the native Common Item Dialog (`platform::filedialog`).
#[cfg(windows)]
pub fn choose_portal(title: &str, what: Choose) -> zbus::Result<Option<PathBuf>> {
    use crate::platform::filedialog::{Filter, Kind, Spec, run};
    let (kind, filters): (Kind, Vec<(&str, &[&str])>) = match what {
        Choose::Folder => (Kind::Folder, Vec::new()),
        Choose::Image => (
            Kind::Open,
            vec![(
                tr("Images and videos"),
                &["*.png", "*.jpg", "*.jpeg", "*.gif", "*.webp", "*.avif", "*.bmp", "*.mp4", "*.webm"][..],
            )],
        ),
        Choose::Photo => (
            Kind::Open,
            vec![(tr("Images"), &["*.png", "*.jpg", "*.jpeg", "*.gif", "*.webp", "*.avif", "*.bmp"][..])],
        ),
        Choose::Bookmarks => (Kind::Open, vec![(tr("Bookmark files"), &["*.html", "*.htm", "*.json"][..])]),
        Choose::History => (Kind::Open, vec![(tr("History files"), &["*.json", "*.csv"][..])]),
        Choose::PasswordFile => (Kind::Open, vec![(tr("Password exports"), &["*.csv", "*.json"][..])]),
        Choose::ExtensionPackage => (Kind::Open, vec![(tr("Extension packages"), &["*.crx", "*.zip"][..])]),
        Choose::WireGuardConfig => (Kind::Open, vec![(tr("WireGuard configs"), &["*.conf", "*.txt"][..])]),
    };
    let spec = Spec {
        kind,
        title: title.to_owned(),
        name: String::new(),
        folder: None,
        filters: filters
            .into_iter()
            .map(|(label, globs)| Filter {
                label: label.to_owned(),
                globs: globs.iter().map(|g| (*g).to_owned()).collect(),
            })
            .collect(),
        all_files: if kind == Kind::Folder { String::new() } else { tr("All files").to_owned() },
    };
    run(&spec).map(|paths| paths.into_iter().next()).map_err(zbus::Error::Failure)
}

/// Windows: the native save dialog for a file called `name`, starting in `folder`.
#[cfg(windows)]
pub fn choose_save_portal(title: &str, name: &str, folder: &Path) -> zbus::Result<Option<PathBuf>> {
    use crate::platform::filedialog::{Filter, Kind, Spec, extension_of, run};
    let filters = extension_of(name)
        .map(|ext| {
            vec![Filter {
                label: tr_fmt!("{ext} file", ext = ext.to_ascii_uppercase()),
                globs: vec![format!("*.{ext}")],
            }]
        })
        .unwrap_or_default();
    let spec = Spec {
        kind: Kind::Save,
        title: title.to_owned(),
        name: name.to_owned(),
        folder: folder.is_dir().then(|| folder.to_path_buf()),
        filters,
        all_files: tr("All files").to_owned(),
    };
    run(&spec).map(|paths| paths.into_iter().next()).map_err(zbus::Error::Failure)
}

/// Total size of the files under `dir` (0 if it doesn't exist).
fn dir_size(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries
        .flatten()
        .map(|entry| match entry.file_type() {
            Ok(t) if t.is_dir() => dir_size(&entry.path()),
            Ok(t) if t.is_file() => entry.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(human_size(512), "512 bytes");
        assert_eq!(human_size(1536), "1.5 KB");
        assert_eq!(human_size(3 * 1024 * 1024), "3.0 MB");
    }

    #[test]
    fn uris_round_trip() {
        let path = Path::new("/home/a b/Ünï%.txt");
        let uri = file_uri(path);
        assert_eq!(uri, "file:///home/a%20b/%C3%9Cn%C3%AF%25.txt");
        assert_eq!(uri_path(&uri).as_deref(), Some(path));
    }

    #[test]
    fn safe_files() {
        assert!(is_safe(Path::new("/x/photo.JPG")));
        assert!(is_safe(Path::new("/x/doc.pdf")));
        assert!(!is_safe(Path::new("/x/setup.sh")));
        assert!(!is_safe(Path::new("/x/page.html")));
        assert!(!is_safe(Path::new("/x/README")));
    }

    #[test]
    fn ranges() {
        let now = 1_800_000_000;
        assert_eq!(range_start(ClearRange::AllTime, now), 0);
        assert_eq!(range_start(ClearRange::LastHour, now), now - 3600);
        assert_eq!(range_start(ClearRange::LastDay, now), now - 24 * 3600, "1 day is the last 24 hours");
        assert_eq!(range_start(ClearRange::LastWeek, now), now - 7 * 24 * 3600, "7 days");
        let today = range_start(ClearRange::Today, now);
        assert!(today <= now && now - today < DAY_SECONDS + 3600);
    }

    #[test]
    fn groups_downloads_by_day() {
        let store = Store::in_memory().unwrap();
        let now = 1_800_000_000;
        for (name, at) in [("a.zip", now - 10), ("b.zip", now - 20), ("c.zip", now - 3 * DAY_SECONDS)] {
            let d = StoredDownload {
                id: 0,
                url: format!("https://example.com/{name}"),
                path: format!("/nonexistent/{name}"),
                file_name: name.into(),
                mime_type: String::new(),
                size: 10,
                state: "complete".into(),
                finished: at,
            };
            store.add_download(&d).unwrap();
        }
        let downloads = Downloads::new(PathBuf::new());
        let entries = downloads.entries(Some(&store), &Config::default(), now, usize::MAX);
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["a.zip", "b.zip", "c.zip"]);
        assert!(entries[0].day.is_some() && entries[1].day.is_none() && entries[2].day.is_some());
        assert_eq!(entries[0].status, Status::Missing);
        assert_eq!(entries[0].detail, "Moved or deleted");
        assert_eq!(entries[0].kind, FileIcon::ArchiveZip);
        // At most `limit`.
        assert_eq!(downloads.entries(Some(&store), &Config::default(), now, 2).len(), 2);
    }

    #[test]
    fn running_downloads_come_first_with_their_progress() {
        let store = Store::in_memory().unwrap();
        let mut downloads = Downloads::new(PathBuf::new());
        let config = Config::default();
        let info = |id, state| DownloadInfo {
            id,
            url: "https://example.com/film.mp4".into(),
            original_url: String::new(),
            path: PathBuf::from("/tmp/film.mp4"),
            file_name: "film.mp4".into(),
            mime_type: "video/mp4".into(),
            received_bytes: 25 * 1024 * 1024,
            total_bytes: 100 * 1024 * 1024,
            speed: 5 * 1024 * 1024,
            state,
        };
        let before = downloads.generation();
        downloads.update(info(7, DownloadState::InProgress), Some(&store), &config, 1_000, false);
        assert!(downloads.generation() > before, "a change is seen by the lists");
        let entries = downloads.entries(Some(&store), &config, 1_000, 6);
        assert_eq!(entries[0].id, EntryId::Running(7));
        assert_eq!(entries[0].status, Status::Running);
        assert_eq!(entries[0].kind, FileIcon::Video);
        assert_eq!(entries[0].progress, Some(0.25));
        assert_eq!(entries[0].detail, "25.0 of 100.0 MB - 15 s left");
        downloads.update(info(7, DownloadState::Paused), Some(&store), &config, 1_000, false);
        let entries = downloads.entries(Some(&store), &config, 1_000, 6);
        assert_eq!(entries[0].status, Status::Paused);
        assert!(entries[0].detail.starts_with("Paused"));
    }

    fn stuck(path: &str, received: i64, total: i64) -> DownloadInfo {
        DownloadInfo {
            id: 3,
            url: "https://cdn.example.com/a/Valorant_2026.mp4".into(),
            original_url: String::new(),
            path: PathBuf::from(path),
            file_name: "Valorant_2026.mp4".into(),
            mime_type: "video/mp4".into(),
            received_bytes: received,
            total_bytes: total,
            speed: 0,
            state: DownloadState::InProgress,
        }
    }

    #[test]
    fn stall_needs_all_bytes_and_a_quiet_period() {
        let (s, l) = (Duration::from_secs(1), Duration::from_secs(5));
        let d = stuck("/x/a.mp4", 10, 10);
        assert_eq!(judge_stall(&d, Some(10), false, s, l), None, "not quiet long enough");
        assert_eq!(judge_stall(&stuck("/x/a.mp4", 9, 10), Some(10), false, l, l), None, "bytes missing");
        assert_eq!(judge_stall(&stuck("/x/a.mp4", 10, -1), Some(10), false, l, l), None, "size unknown");
        let mut paused = d.clone();
        paused.state = DownloadState::Paused;
        assert_eq!(judge_stall(&paused, Some(10), false, l, l), None);
        assert_eq!(judge_stall(&d, Some(10), false, l, l), Some(Stall::Saved));
        // A file of the wrong size is no proof, and no path yet means nobody decided.
        assert_eq!(judge_stall(&d, Some(4), false, l, l), None);
        assert_eq!(judge_stall(&d, Some(4), false, l * 6, l), Some(Stall::Abandoned));
        assert_eq!(judge_stall(&stuck("", 10, 10), None, false, l, l), Some(Stall::Abandoned));
        // A save dialog the user is still answering is no stall.
        assert_eq!(judge_stall(&stuck("", 10, 10), None, true, l * 60, l), None);
    }

    #[test]
    fn a_finished_file_ends_the_row_even_without_the_engine() {
        let dir = std::env::temp_dir().join(format!("axion-dl-stall-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Valorant 2026.mp4");
        std::fs::write(&file, b"0123456789").unwrap();
        let store = Store::in_memory().unwrap();
        let config = Config::default();
        let mut downloads = Downloads::new(PathBuf::new());
        downloads.update(stuck(&file.to_string_lossy(), 10, 10), Some(&store), &config, 1_000, false);
        let later = Instant::now() + Duration::from_secs(6);
        let stalled = downloads.stalled(later, Duration::from_secs(5), false);
        assert_eq!(stalled.len(), 1);
        assert_eq!(stalled[0].1, Stall::Saved);
        assert!(downloads.stalled(later, Duration::ZERO, false).is_empty(), "0 turns the watchdog off");
        assert!(downloads.end_running(3, false, Some(&store), &config, 2_000));
        let entries = downloads.entries(Some(&store), &config, 2_000, 6);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].status, Status::Done);
        assert!(file.exists(), "the user's file stays");
        // The engine's late report of the same item does not list it twice.
        let mut late = stuck(&file.to_string_lossy(), 10, 10);
        late.state = DownloadState::Complete;
        downloads.update(late, Some(&store), &config, 2_001, false);
        assert_eq!(downloads.entries(Some(&store), &config, 2_002, 6).len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn cancel_without_a_control_ends_the_row_and_removes_the_partial_file() {
        let dir = std::env::temp_dir().join(format!("axion-dl-cancel-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let partial = dir.join("half.mp4");
        std::fs::write(&partial, b"01234").unwrap();
        let store = Store::in_memory().unwrap();
        let config = Config::default();
        let mut downloads = Downloads::new(PathBuf::new());
        downloads.update(stuck(&partial.to_string_lossy(), 5, 10), Some(&store), &config, 1_000, false);
        assert!(downloads.end_running(3, false, Some(&store), &config, 2_000));
        assert!(!partial.exists());
        let entries = downloads.entries(Some(&store), &config, 2_000, 6);
        assert_eq!(entries[0].status, Status::Cancelled);
        assert!(!downloads.end_running(3, false, Some(&store), &config, 2_000), "gone already");
        // Never decided where it goes (the save dialog never came back): not listed at all.
        let mut undecided = stuck("", 10, 10);
        undecided.id = 4;
        downloads.update(undecided, Some(&store), &config, 1_000, false);
        assert!(downloads.end_running(4, false, Some(&store), &config, 2_000));
        assert_eq!(downloads.entries(Some(&store), &config, 2_000, 6).len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn time_left_rounds_up() {
        assert_eq!(time_left(0), "1 s left");
        assert_eq!(time_left(59), "59 s left");
        assert_eq!(time_left(61), "2 min left");
        assert_eq!(time_left(3601), "2 h left");
    }

    #[test]
    fn trashing_reports_back_and_never_touches_a_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("report.pdf");
        std::fs::write(&file, b"x").unwrap();
        let mut downloads = Downloads::new(PathBuf::new());
        assert!(move_to_trash(&dir.path().join("gone.pdf")).is_err());
        TRASHED.with_borrow_mut(Vec::clear);
        // The worker thread records in its own thread-local; the outcome comes back by `poll`.
        downloads.trash(4, file.clone());
        let mut events = Vec::new();
        for _ in 0..200 {
            events = downloads.poll();
            if !events.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(matches!(events.as_slice(), [Event::Trashed { id: 4, ok: true }]));
    }
}

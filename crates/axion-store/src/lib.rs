//! Axion's local data in one SQLite file: browsing history (with "frecency" ranking for the
//! address bar) and bookmarks.
//!
//! All calls are synchronous and quick (indexed, WAL mode); the browser calls them on the main
//! thread.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};

/// Schema migrations, applied in order; `PRAGMA user_version` records how many ran.
const MIGRATIONS: &[&str] = &[
    // 1: history and bookmarks
    "CREATE TABLE urls (
        id INTEGER PRIMARY KEY,
        url TEXT NOT NULL UNIQUE,
        title TEXT NOT NULL DEFAULT '',
        visit_count INTEGER NOT NULL DEFAULT 0,
        last_visit INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE visits (
        id INTEGER PRIMARY KEY,
        url_id INTEGER NOT NULL REFERENCES urls(id) ON DELETE CASCADE,
        at INTEGER NOT NULL
    );
    CREATE INDEX visits_by_time ON visits(at);
    CREATE INDEX urls_by_last_visit ON urls(last_visit);
    CREATE TABLE bookmarks (
        id INTEGER PRIMARY KEY,
        url TEXT NOT NULL,
        title TEXT NOT NULL DEFAULT '',
        folder INTEGER REFERENCES bookmarks(id) ON DELETE CASCADE,
        position INTEGER NOT NULL DEFAULT 0,
        created INTEGER NOT NULL
    );
    CREATE INDEX bookmarks_by_url ON bookmarks(url);",
    // 2: small key/value settings that don't belong in config.toml (e.g. secrets' hashes)
    "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
    // 3: per-site settings (Shields level, …), keyed by host
    "CREATE TABLE site_settings (host TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL,
        PRIMARY KEY (host, key));",
    // 4: the open tabs, for session restore
    "CREATE TABLE session_tabs (position INTEGER PRIMARY KEY, url TEXT NOT NULL,
        title TEXT NOT NULL DEFAULT '', active INTEGER NOT NULL DEFAULT 0);",
    // 5: when each open tab was last looked at (for closing unused tabs)
    "ALTER TABLE session_tabs ADD COLUMN last_viewed INTEGER NOT NULL DEFAULT 0;",
    // 6: finished downloads (the download list)
    "CREATE TABLE downloads (
        id INTEGER PRIMARY KEY,
        url TEXT NOT NULL,
        path TEXT NOT NULL,
        file_name TEXT NOT NULL,
        mime_type TEXT NOT NULL DEFAULT '',
        size INTEGER NOT NULL DEFAULT 0,
        state TEXT NOT NULL,
        finished INTEGER NOT NULL
    );
    CREATE INDEX downloads_by_time ON downloads(finished);",
    // 7: the start page's top sites: pinned (or edited) and removed sites, by host
    "CREATE TABLE top_sites (
        host TEXT PRIMARY KEY,
        url TEXT NOT NULL DEFAULT '',
        title TEXT NOT NULL DEFAULT '',
        position INTEGER NOT NULL DEFAULT 0,
        hidden INTEGER NOT NULL DEFAULT 0
    );",
    // 8: the Playlist (videos saved for later, optionally downloaded)
    "CREATE TABLE playlist (
        id INTEGER PRIMARY KEY,
        list TEXT NOT NULL DEFAULT '',
        sort INTEGER NOT NULL DEFAULT 0,
        title TEXT NOT NULL DEFAULT '',
        page_url TEXT NOT NULL,
        media_url TEXT,
        thumbnail TEXT NOT NULL DEFAULT '',
        duration REAL NOT NULL DEFAULT 0,
        added_at INTEGER NOT NULL,
        position REAL NOT NULL DEFAULT 0,
        watched INTEGER NOT NULL DEFAULT 0,
        dl_state TEXT NOT NULL DEFAULT 'none',
        dl_path TEXT NOT NULL DEFAULT '',
        dl_size INTEGER NOT NULL DEFAULT 0,
        dl_note TEXT NOT NULL DEFAULT ''
    );
    CREATE INDEX playlist_by_list ON playlist(list, sort);",
    // 9: the media source captured for a Playlist item (JSON; empty until captured)
    "ALTER TABLE playlist ADD COLUMN source TEXT NOT NULL DEFAULT '';",
    // 10: when an item was last played (unix seconds, 0 = never), for "continue watching"
    "ALTER TABLE playlist ADD COLUMN played_at INTEGER NOT NULL DEFAULT 0;",
    // 11: where an imported bookmark lived in its old browser ("Dev / Rust"); empty = top level
    "ALTER TABLE bookmarks ADD COLUMN folder_path TEXT NOT NULL DEFAULT '';",
    // 12: remembered permission decisions (microphone, notifications, …), by origin and kind
    "CREATE TABLE site_permissions (
        origin TEXT NOT NULL,
        kind TEXT NOT NULL,
        allowed INTEGER NOT NULL,
        decided INTEGER NOT NULL,
        PRIMARY KEY (origin, kind)
    );",
    // 13: installed Chrome extensions (their files live in the profile's extensions folder)
    "CREATE TABLE extensions (
        id TEXT PRIMARY KEY,
        dir TEXT NOT NULL,
        enabled INTEGER NOT NULL DEFAULT 1,
        source TEXT NOT NULL DEFAULT '',
        installed INTEGER NOT NULL DEFAULT 0
    );",
    // 14: tab groups: the group of each open tab, and the groups themselves
    "ALTER TABLE session_tabs ADD COLUMN group_id INTEGER;
    CREATE TABLE session_groups (
        id INTEGER PRIMARY KEY,
        name TEXT NOT NULL DEFAULT '',
        color TEXT NOT NULL DEFAULT 'blue',
        collapsed INTEGER NOT NULL DEFAULT 0
    );",
    // 15: whether an extension's icon sits in the address field (pinned); the feature is gone
    "ALTER TABLE extensions ADD COLUMN pinned INTEGER NOT NULL DEFAULT 1;",
    // 16: … and so is the column
    "ALTER TABLE extensions DROP COLUMN pinned;",
    // 17: tab groups become tab sets of their own (Safari): each set remembers its selected
    // tab, groups get a place in the sidebar's list, and pinned tabs are marked per tab (they
    // were the first `session_pinned_tabs` tabs, a count the app kept in `meta`). Nothing is
    // dropped: tabs keep their group, the active tab stays the active one.
    "ALTER TABLE session_tabs ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE session_tabs ADD COLUMN set_active INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE session_groups ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
    UPDATE session_groups SET position = id;
    UPDATE session_tabs SET pinned = 1 WHERE position <
        COALESCE((SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'session_pinned_tabs'), 0);
    UPDATE session_tabs SET set_active = active;
    DELETE FROM meta WHERE key = 'session_pinned_tabs';",
    // 18: each tab group's icon (its stable key; empty = the default two pages)
    "ALTER TABLE session_groups ADD COLUMN icon TEXT NOT NULL DEFAULT '';",
    // 19: what a download wants to tell (why it failed, "saved without sound")
    "ALTER TABLE downloads ADD COLUMN note TEXT NOT NULL DEFAULT '';",
    // 20: quick notes (the start page's Notes card keeps one, id 1)
    "CREATE TABLE notes (
        id INTEGER PRIMARY KEY,
        title TEXT NOT NULL DEFAULT '',
        body TEXT NOT NULL DEFAULT '',
        updated INTEGER NOT NULL DEFAULT 0
    );",
    // 21: the session's other windows (one process, several windows): each window's tabs,
    // groups, fold flag and place as one JSON document; the first window stays in
    // `session_tabs`/`session_groups`, so an older build still restores that one
    "CREATE TABLE session_windows (position INTEGER PRIMARY KEY, state TEXT NOT NULL);",
    // 22: each saved tab's back/forward list (JSON, see `SessionHistory`; empty: none). Older
    // builds name their columns and leave this one empty
    "ALTER TABLE session_tabs ADD COLUMN history TEXT NOT NULL DEFAULT '';",
    // 23: the reading list (pages saved for later; `url` is normalised, see
    // `normalize_reading_url`; `read_at` NULL: unread). A new table only, so an older
    // build opens the file as before and simply does not see it
    "CREATE TABLE reading_list (
        id INTEGER PRIMARY KEY,
        url TEXT NOT NULL UNIQUE,
        title TEXT NOT NULL DEFAULT '',
        added_at INTEGER NOT NULL DEFAULT 0,
        read_at INTEGER,
        preview TEXT,
        position INTEGER NOT NULL DEFAULT 0
    );
    CREATE INDEX reading_list_by_added ON reading_list(added_at);",
    // 24: downloads that are not over yet (the Apple apps list running and paused ones next to
    // the ended ones): bytes received so far, when it started, and the file with the resume data
    // of a paused one. Ended downloads keep the defaults, so the desktop's reads are unchanged
    "ALTER TABLE downloads ADD COLUMN received INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE downloads ADD COLUMN started INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE downloads ADD COLUMN resume_path TEXT NOT NULL DEFAULT '';",
];

/// A quick note (the start page's Notes card).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Note {
    pub title: String,
    pub body: String,
    /// Unix seconds of the last save.
    pub updated: i64,
}

/// An installed Chrome extension (its manifest is read from `dir`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionRow {
    /// Chromium's extension id.
    pub id: String,
    /// The unpacked extension's folder.
    pub dir: String,
    pub enabled: bool,
    /// Where it was installed from (the folder or package the user picked).
    pub source: String,
    /// Unix seconds.
    pub installed: i64,
}

/// A remembered permission decision of a site.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SitePermission {
    /// `https://discord.com`.
    pub origin: String,
    /// The kind's stable key (`microphone`, `notifications`, …).
    pub kind: String,
    pub allowed: bool,
    /// Unix seconds.
    pub decided: i64,
}

/// Download states of a playlist item (`PlaylistItem::dl_state`).
pub mod dl {
    pub const NONE: &str = "none";
    pub const QUEUED: &str = "queued";
    pub const DOWNLOADING: &str = "downloading";
    /// The parts of a stream are being joined into one file.
    pub const MERGING: &str = "merging";
    /// Recorded while the video plays (a stream the page assembles with nothing to fetch).
    pub const RECORDING: &str = "recording";
    pub const DONE: &str = "done";
    pub const FAILED: &str = "failed";
    /// A stream (HLS, blob) that can only be watched online.
    pub const STREAMING: &str = "streaming";
}

/// A video saved in the Playlist.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaylistItem {
    pub id: i64,
    pub list: String,
    pub sort: i64,
    pub title: String,
    pub page_url: String,
    /// A plain file's address when the page showed one.
    pub media_url: Option<String>,
    /// Path of the thumbnail file, empty for none.
    pub thumbnail: String,
    /// Seconds, 0 while unknown.
    pub duration: f64,
    /// Unix seconds.
    pub added_at: i64,
    /// Where playback stopped (seconds).
    pub position: f64,
    pub watched: bool,
    /// One of the [`dl`] states.
    pub dl_state: String,
    pub dl_path: String,
    pub dl_size: i64,
    /// Why a download failed or isn't possible, for people.
    pub dl_note: String,
    /// The captured media source as JSON (see `axion_media::MediaSource`); empty until captured.
    pub source: String,
    /// Unix seconds when playback of it last started, 0 if never.
    pub played_at: i64,
}

/// A video about to be added to the Playlist.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NewPlaylistItem {
    pub list: String,
    pub title: String,
    pub page_url: String,
    pub media_url: Option<String>,
    pub thumbnail: String,
    pub duration: f64,
    pub position: f64,
    pub dl_state: String,
    pub dl_path: String,
    pub dl_size: i64,
    pub dl_note: String,
    pub source: String,
}

const PLAYLIST_COLUMNS: &str = "id, list, sort, title, page_url, media_url, thumbnail, duration, added_at, \
     position, watched, dl_state, dl_path, dl_size, dl_note, source, played_at";

fn playlist_item(r: &rusqlite::Row<'_>) -> rusqlite::Result<PlaylistItem> {
    Ok(PlaylistItem {
        id: r.get(0)?,
        list: r.get(1)?,
        sort: r.get(2)?,
        title: r.get(3)?,
        page_url: r.get(4)?,
        media_url: r.get(5)?,
        thumbnail: r.get(6)?,
        duration: r.get(7)?,
        added_at: r.get(8)?,
        position: r.get(9)?,
        watched: r.get::<_, i64>(10)? != 0,
        dl_state: r.get(11)?,
        dl_path: r.get(12)?,
        dl_size: r.get(13)?,
        dl_note: r.get(14)?,
        source: r.get(15)?,
        played_at: r.get(16)?,
    })
}

/// A site the user pinned to (or removed from) the start page's top sites.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopSiteOverride {
    /// Lowercase, without `www.`.
    pub host: String,
    pub url: String,
    pub title: String,
    /// Order among the pinned sites.
    pub position: i64,
    /// Removed: never listed from history again (until restored).
    pub hidden: bool,
}

/// A domain among the most visited: every host and page of it counts as one site.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopSite {
    /// The registrable domain (`github.com` for `gist.github.com/x`), lowercase, no `www.`.
    pub host: String,
    /// The domain's root page, in the scheme of its most visited variant.
    pub url: String,
    /// The domain name again (page titles make poor tile names).
    pub title: String,
    /// Visits within the window, across all of the domain's pages.
    pub visits: i64,
}

/// A finished download in the download list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredDownload {
    pub id: i64,
    pub url: String,
    pub path: String,
    pub file_name: String,
    pub mime_type: String,
    /// Bytes.
    pub size: i64,
    /// "complete", "cancelled" or "failed" (the Apple apps also list "running" and "paused").
    pub state: String,
    /// Unix seconds (for a download that is not over: when it started).
    pub finished: i64,
}

/// What the Apple apps know of a download besides [`StoredDownload`]'s fields.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DownloadProgress {
    /// Bytes received so far.
    pub received: i64,
    /// Unix seconds when it started (0: unknown, an entry of the desktop).
    pub started: i64,
    /// The file holding the resume data of a paused download (empty: none).
    pub resume_path: String,
}

/// States of a download that is not over (the desktop lists only ended ones).
pub const DOWNLOAD_ACTIVE_STATES: [&str; 2] = ["running", "paused"];

/// A saved tab of the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionTab {
    pub url: String,
    pub title: String,
    /// Unix seconds.
    pub last_viewed: i64,
    /// The tab group (a tab set of its own) it belongs to (`SessionGroup::id`); `None`: the
    /// tabs outside every group.
    pub group: Option<u32>,
    pub pinned: bool,
    /// The selected tab of its set (each set remembers one; the window shows the set of the
    /// session's active tab).
    pub set_active: bool,
    /// Its back/forward list (`None`: only `url`).
    pub history: Option<SessionHistory>,
}

/// A saved tab's back/forward list: oldest first, `current` indexes the page shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionHistory {
    pub entries: Vec<SessionEntry>,
    pub current: usize,
}

/// One entry of a [`SessionHistory`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionEntry {
    pub url: String,
    pub title: String,
}

/// Everything the saved session holds, read in one go (see [`Store::read_session_state`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionState {
    pub tabs: Vec<SessionTab>,
    /// Index into `tabs` of the active one.
    pub active: usize,
    pub groups: Vec<SessionGroup>,
    /// The asked-for meta values, in the order of the keys given.
    pub meta: Vec<Option<String>>,
    /// The other windows of the session (the tabs above are the first window's), in the
    /// order they opened.
    pub windows: Vec<SessionWindow>,
}

impl SessionState {
    /// Nothing was saved (a fresh profile).
    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty() && self.groups.is_empty() && self.windows.is_empty()
    }
}

/// A saved tab group of the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionGroup {
    pub id: u32,
    pub name: String,
    /// The colour's stable key (`blue`, `green`, …).
    pub color: String,
    /// Folded in the old tab lists (kept so it reads back unchanged).
    pub collapsed: bool,
    /// Its place in the sidebar's list of groups (ascending).
    pub position: i64,
    /// The icon's stable key (`star`, `briefcase`, …); empty for the default two pages.
    pub icon: String,
}

/// Seconds per day, for the recency buckets.
const DAY: i64 = 86_400;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("creating {path}: {source}")]
    Io { path: std::path::PathBuf, source: std::io::Error },
}

pub type Result<T> = std::result::Result<T, StoreError>;

mod bookmark_folders;
mod bookmarks_edit;
mod export;
mod reading_list;
mod session_recovery;
mod session_windows;
pub use session_recovery::{recovery_dumps, write_recovery_dump};
pub use session_windows::{SessionWindow, WindowBounds};
pub mod search;
pub use bookmark_folders::{FOLDER_SEPARATOR, clean_folder_name, clean_folder_path, is_inside};
pub use export::ExportBookmark;
pub use reading_list::{ReadingFilter, ReadingItem, normalize_reading_url};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEntry {
    pub url: String,
    pub title: String,
    pub visit_count: u32,
    /// Unix seconds.
    pub last_visit: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bookmark {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub folder: Option<i64>,
    pub position: i64,
    /// The folders an imported bookmark was in ("Dev / Rust"), empty for top-level bookmarks
    /// (those show in the bookmarks bar).
    pub folder_path: String,
}

/// A bookmark to add from another browser (see [`Store::import_bookmarks`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewBookmark {
    pub url: String,
    pub title: String,
    /// "Dev / Rust"; empty for the top level.
    pub folder_path: String,
    /// Unix seconds; 0 when unknown.
    pub created: i64,
}

/// A history entry to add from another browser (see [`Store::import_history`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewHistory {
    pub url: String,
    pub title: String,
    pub visit_count: u32,
    /// Unix seconds.
    pub last_visit: i64,
}

/// What an import did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImportCounts {
    pub added: usize,
    /// Already in the store (by URL).
    pub existing: usize,
    /// Not worth keeping (internal pages, no usable time).
    pub skipped: usize,
}

pub struct Store {
    conn: Connection,
}

/// URLs not worth remembering (Axion's own `axion:` pages included).
fn is_recordable(url: &str) -> bool {
    !url.is_empty()
        && !["about:", "data:", "blob:", "chrome:", "devtools:", "view-source:", "axion:"]
            .iter()
            .any(|p| url.starts_with(p))
}

/// Escapes `%`, `_` and `\` for a `LIKE … ESCAPE '\'` pattern.
fn like_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|source| StoreError::Io { path: dir.to_owned(), source })?;
        }
        Self::init(Connection::open(path)?)
    }

    /// Like [`Self::open`], with the busy timeout already set while the file is prepared
    /// (journal mode, migrations), so a file another process holds is waited for only that long.
    pub fn open_with_busy_timeout(path: &Path, timeout: std::time::Duration) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|source| StoreError::Io { path: dir.to_owned(), source })?;
        }
        let conn = Connection::open(path)?;
        conn.busy_timeout(timeout)?;
        Self::init(conn)
    }

    /// How long a call waits for a lock held by another connection before it fails.
    pub fn set_busy_timeout(&self, timeout: std::time::Duration) -> Result<()> {
        Ok(self.conn.busy_timeout(timeout)?)
    }

    pub fn in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // With WAL, NORMAL syncs at checkpoints instead of at every commit: no corruption, at
        // worst the last moments are lost on power failure. Commits run on the UI thread.
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > MIGRATIONS.len() as i64 {
            // Another build (a newer version, a branch) migrated this file further: its
            // tables may not be what this build reads and writes.
            tracing::warn!(
                version,
                known = MIGRATIONS.len(),
                "the database was written by a newer or different Axion build"
            );
        } else {
            tracing::info!(version, "database opened");
        }
        for (i, migration) in MIGRATIONS.iter().enumerate().skip(version.max(0) as usize) {
            conn.execute_batch(migration)?;
            conn.pragma_update(None, "user_version", i as i64 + 1)?;
            tracing::info!(version = i + 1, "store migrated");
        }
        let store = Self { conn };
        store.migrate_top_sites_to_domains()?;
        Ok(store)
    }

    /// Older versions kept pins and removals per host; they belong to the host's domain now.
    fn migrate_top_sites_to_domains(&self) -> Result<()> {
        for o in self.top_site_overrides()? {
            let key = top_site_key(&o.host);
            if key == o.host {
                continue;
            }
            self.conn.execute("DELETE FROM top_sites WHERE host = ?1", [&o.host])?;
            let taken: Option<bool> = self
                .conn
                .query_row("SELECT hidden FROM top_sites WHERE host = ?1", [&key], |r| r.get(0))
                .optional()?;
            match taken {
                // Removed wins over pinned; an existing pin is kept.
                Some(false) if o.hidden => {
                    self.conn.execute(
                        "UPDATE top_sites SET hidden = 1, url = '', title = '' WHERE host = ?1",
                        [&key],
                    )?;
                }
                Some(_) => {}
                None => {
                    self.conn.execute(
                        "INSERT INTO top_sites (host, url, title, position, hidden) VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![key, o.url, o.title, o.position, o.hidden],
                    )?;
                }
            }
        }
        Ok(())
    }

    // ---- history ----

    /// Records a visit to `url` at `at` (unix seconds).
    pub fn record_visit(&self, url: &str, title: &str, at: i64) -> Result<()> {
        if !is_recordable(url) {
            return Ok(());
        }
        self.conn.execute(
            "INSERT INTO urls (url, title, visit_count, last_visit) VALUES (?1, ?2, 1, ?3)
             ON CONFLICT(url) DO UPDATE SET
                visit_count = visit_count + 1,
                last_visit = excluded.last_visit,
                title = CASE WHEN excluded.title = '' THEN title ELSE excluded.title END",
            params![url, title, at],
        )?;
        self.conn.execute(
            "INSERT INTO visits (url_id, at) SELECT id, ?2 FROM urls WHERE url = ?1",
            params![url, at],
        )?;
        Ok(())
    }

    pub fn set_title(&self, url: &str, title: &str) -> Result<()> {
        if !title.is_empty() {
            self.conn.execute("UPDATE urls SET title = ?2 WHERE url = ?1", params![url, title])?;
        }
        Ok(())
    }

    /// History matching every word of `query` (in URL or title), best first: pages whose host
    /// starts with the query, then by frecency (visits weighted by how recent they are).
    pub fn search_history(&self, query: &str, limit: usize, now: i64) -> Result<Vec<HistoryEntry>> {
        let words: Vec<String> = query.split_whitespace().map(|w| format!("%{}%", like_escape(w))).collect();
        if words.is_empty() {
            return self.recent_history(limit);
        }
        let mut sql = String::from("SELECT url, title, visit_count, last_visit FROM urls WHERE 1");
        for i in 0..words.len() {
            let n = i + 4;
            sql.push_str(&format!(" AND (url LIKE ?{n} ESCAPE '\\' OR title LIKE ?{n} ESCAPE '\\')"));
        }
        sql.push_str(
            " ORDER BY
                (url LIKE 'http://' || ?1 || '%' ESCAPE '\\' OR url LIKE 'https://' || ?1 || '%' ESCAPE '\\'
                 OR url LIKE 'https://www.' || ?1 || '%' ESCAPE '\\' OR url LIKE 'http://www.' || ?1 || '%' ESCAPE '\\') DESC,
                visit_count * CASE
                    WHEN ?2 - last_visit < 4 * ?3 THEN 100
                    WHEN ?2 - last_visit < 14 * ?3 THEN 70
                    WHEN ?2 - last_visit < 31 * ?3 THEN 50
                    WHEN ?2 - last_visit < 90 * ?3 THEN 30
                    ELSE 10 END DESC,
                last_visit DESC",
        );
        sql.push_str(&format!(" LIMIT {limit}"));
        let prefix = like_escape(query.trim());
        let mut values: Vec<&dyn rusqlite::ToSql> = vec![&prefix, &now, &DAY];
        for w in &words {
            values.push(w);
        }
        let mut stmt = self.conn.prepare_cached(&sql)?;
        let rows = stmt.query_map(values.as_slice(), entry)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The inline completion for what was typed in the address bar: the most visited history
    /// page whose address (without scheme and `www.`) starts with `typed`, case-insensitively.
    /// Without a `/` in `typed` it completes to the host only (as Safari does), otherwise to
    /// the whole address. The result starts with `typed` as typed.
    pub fn autocomplete(&self, typed: &str) -> Result<Option<String>> {
        let typed = typed.trim();
        if typed.is_empty() || typed.contains(char::is_whitespace) {
            return Ok(None);
        }
        let pattern = format!("{}%", like_escape(&typed.to_lowercase()));
        let mut stmt = self.conn.prepare_cached(
            "SELECT url FROM urls
             WHERE lower(url) LIKE 'http://' || ?1 ESCAPE '\\' OR lower(url) LIKE 'https://' || ?1 ESCAPE '\\'
                OR lower(url) LIKE 'http://www.' || ?1 ESCAPE '\\' OR lower(url) LIKE 'https://www.' || ?1 ESCAPE '\\'
             ORDER BY visit_count DESC, last_visit DESC LIMIT 20",
        )?;
        let urls: Vec<String> = stmt.query_map([&pattern], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        let host_only = !typed.contains('/');
        for url in urls {
            let bare = strip_scheme(&url);
            let candidate = if host_only { bare.split('/').next().unwrap_or(bare) } else { bare };
            let candidate = candidate.trim_end_matches('/');
            if candidate.len() > typed.len()
                && candidate.is_char_boundary(typed.len())
                && candidate[..typed.len()].eq_ignore_ascii_case(typed)
            {
                return Ok(Some(format!("{typed}{}", &candidate[typed.len()..])));
            }
        }
        Ok(None)
    }

    pub fn recent_history(&self, limit: usize) -> Result<Vec<HistoryEntry>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT url, title, visit_count, last_visit FROM urls ORDER BY last_visit DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit as i64], entry)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// History matching every word of `query` (in the address or the title), the most recently
    /// visited first, at most `limit` entries. Unlike [`Self::search_history`] this is ordered
    /// by time, which is how the History sheet lists it; the index on `last_visit` lets it stop
    /// after `limit` matches.
    pub fn search_history_recent(&self, query: &str, limit: usize) -> Result<Vec<HistoryEntry>> {
        let words: Vec<String> = query.split_whitespace().map(|w| format!("%{}%", like_escape(w))).collect();
        if words.is_empty() {
            return self.recent_history(limit);
        }
        let mut sql = String::from("SELECT url, title, visit_count, last_visit FROM urls WHERE 1");
        for i in 0..words.len() {
            let n = i + 2;
            sql.push_str(&format!(" AND (url LIKE ?{n} ESCAPE '\\' OR title LIKE ?{n} ESCAPE '\\')"));
        }
        sql.push_str(" ORDER BY last_visit DESC LIMIT ?1");
        let mut stmt = self.conn.prepare(&sql)?;
        let limit = limit as i64;
        let mut args: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(words.len() + 1);
        args.push(&limit);
        args.extend(words.iter().map(|w| w as &dyn rusqlite::ToSql));
        let rows = stmt.query_map(args.as_slice(), entry)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The History sheet's list: one entry per address and day, newest first, at most `limit`
    /// entries, matching every word of `query` (all when empty). A page visited on several days
    /// shows under each of them (an entry per address alone would leave out the days whose pages
    /// were visited again later). `day_of` maps a visit time to its day (any number that is equal
    /// for the instants of one day); the entry's `last_visit` is the day's latest visit.
    pub fn history_by_day(
        &self,
        query: &str,
        limit: usize,
        day_of: &dyn Fn(i64) -> i64,
    ) -> Result<Vec<HistoryEntry>> {
        let (filter, words) = Self::history_filter(query);
        let sql = format!(
            "SELECT u.id, u.url, u.title, u.visit_count, v.at FROM visits v JOIN urls u ON u.id = v.url_id \
             WHERE {} ORDER BY v.at DESC, u.id DESC",
            filter.replace("url LIKE", "u.url LIKE").replace("title LIKE", "u.title LIKE")
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let args: Vec<&dyn rusqlite::ToSql> = words.iter().map(|w| w as &dyn rusqlite::ToSql).collect();
        let mut rows = stmt.query(args.as_slice())?;
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        while out.len() < limit
            && let Some(r) = rows.next()?
        {
            let (id, at): (i64, i64) = (r.get(0)?, r.get(4)?);
            if seen.insert((day_of(at), id)) {
                out.push(HistoryEntry {
                    url: r.get(1)?,
                    title: r.get(2)?,
                    visit_count: r.get(3)?,
                    last_visit: at,
                });
            }
        }
        Ok(out)
    }

    /// Deletes the history entries of these addresses in one transaction (their visits go
    /// with them). Returns how many entries existed.
    pub fn delete_history_urls(&self, urls: &[String]) -> Result<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let mut deleted = 0;
        {
            let mut stmt = tx.prepare("DELETE FROM urls WHERE url = ?1")?;
            for url in urls {
                deleted += stmt.execute([url])?;
            }
        }
        tx.commit()?;
        Ok(deleted)
    }

    /// The WHERE clause (and its `?2…` arguments) of a history search: every word of `query`
    /// in the address or the title.
    fn history_filter(query: &str) -> (String, Vec<String>) {
        let words: Vec<String> = query.split_whitespace().map(|w| format!("%{}%", like_escape(w))).collect();
        let mut sql = String::from("1");
        for i in 0..words.len() {
            let n = i + 1;
            sql.push_str(&format!(" AND (url LIKE ?{n} ESCAPE '\\' OR title LIKE ?{n} ESCAPE '\\')"));
        }
        (sql, words)
    }

    /// How many history entries match `query` (all when it is empty).
    pub fn count_history_matching(&self, query: &str) -> Result<usize> {
        let (filter, words) = Self::history_filter(query);
        let mut stmt = self.conn.prepare(&format!("SELECT COUNT(*) FROM urls WHERE {filter}"))?;
        let args: Vec<&dyn rusqlite::ToSql> = words.iter().map(|w| w as &dyn rusqlite::ToSql).collect();
        let n: i64 = stmt.query_row(args.as_slice(), |r| r.get(0))?;
        Ok(n.max(0) as usize)
    }

    /// Deletes every history entry matching `query` (all when empty) except the addresses in
    /// `keep`, in one transaction (their visits go with them). Returns how many were deleted.
    pub fn delete_history_matching(&self, query: &str, keep: &[String]) -> Result<usize> {
        let (filter, words) = Self::history_filter(query);
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("CREATE TEMP TABLE IF NOT EXISTS keep_urls (url TEXT PRIMARY KEY)", [])?;
        tx.execute("DELETE FROM keep_urls", [])?;
        {
            let mut stmt = tx.prepare("INSERT OR IGNORE INTO keep_urls (url) VALUES (?1)")?;
            for url in keep {
                stmt.execute([url])?;
            }
        }
        let args: Vec<&dyn rusqlite::ToSql> = words.iter().map(|w| w as &dyn rusqlite::ToSql).collect();
        let deleted = tx.execute(
            &format!("DELETE FROM urls WHERE {filter} AND url NOT IN (SELECT url FROM keep_urls)"),
            args.as_slice(),
        )?;
        tx.execute("DELETE FROM keep_urls", [])?;
        tx.commit()?;
        Ok(deleted)
    }

    /// Removes these entries from the downloads list in one transaction (not their files).
    pub fn remove_downloads(&self, ids: &[i64]) -> Result<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let mut removed = 0;
        {
            let mut stmt = tx.prepare("DELETE FROM downloads WHERE id = ?1")?;
            for id in ids {
                removed += stmt.execute([id])?;
            }
        }
        tx.commit()?;
        Ok(removed)
    }

    pub fn delete_history_url(&self, url: &str) -> Result<()> {
        self.conn.execute("DELETE FROM urls WHERE url = ?1", [url])?;
        Ok(())
    }

    /// Deletes history visited at or after `since` (unix seconds; 0 clears everything).
    pub fn clear_history_since(&self, since: i64) -> Result<()> {
        self.conn.execute("DELETE FROM visits WHERE at >= ?1", [since])?;
        self.conn.execute("DELETE FROM urls WHERE id NOT IN (SELECT DISTINCT url_id FROM visits)", [])?;
        // A page that was visited before `since` too is last visited then, not at a deleted visit.
        self.conn.execute(
            "UPDATE urls SET last_visit = (SELECT MAX(at) FROM visits WHERE url_id = urls.id)
             WHERE last_visit >= ?1",
            [since],
        )?;
        Ok(())
    }

    // ---- meta ----

    pub fn meta(&self, key: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional()?)
    }

    /// Sets (or with `None`, removes) a meta value.
    pub fn set_meta(&self, key: &str, value: Option<&str>) -> Result<()> {
        match value {
            Some(v) => self.conn.execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, v],
            )?,
            None => self.conn.execute("DELETE FROM meta WHERE key = ?1", [key])?,
        };
        Ok(())
    }

    // ---- notes ----

    /// The note `id` (`None` before it was ever saved).
    pub fn note(&self, id: i64) -> Result<Option<Note>> {
        Ok(self
            .conn
            .query_row("SELECT title, body, updated FROM notes WHERE id = ?1", [id], |r| {
                Ok(Note { title: r.get(0)?, body: r.get(1)?, updated: r.get(2)? })
            })
            .optional()?)
    }

    /// Saves the note `id`; an empty note (no title, no text) is removed instead.
    pub fn set_note(&self, id: i64, title: &str, body: &str, now: i64) -> Result<()> {
        if title.trim().is_empty() && body.trim().is_empty() {
            self.conn.execute("DELETE FROM notes WHERE id = ?1", [id])?;
            return Ok(());
        }
        self.conn.execute(
            "INSERT INTO notes (id, title, body, updated) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET title = excluded.title, body = excluded.body, updated = excluded.updated",
            params![id, title, body, now],
        )?;
        Ok(())
    }

    // ---- playlist ----

    /// Adds a video to the Playlist, at the top. A video already in the list (same file, or
    /// for streams the same page) isn't added twice: returns its id and `false`.
    pub fn add_playlist_item(&self, new: &NewPlaylistItem, now: i64) -> Result<(i64, bool)> {
        let existing: Option<i64> = match &new.media_url {
            Some(media) => self
                .conn
                .query_row(
                    "SELECT id FROM playlist WHERE list = ?1 AND media_url = ?2",
                    params![new.list, media],
                    |r| r.get(0),
                )
                .optional()?,
            None if !new.source.is_empty() => self
                .conn
                .query_row(
                    "SELECT id FROM playlist WHERE list = ?1 AND media_url IS NULL AND source = ?2",
                    params![new.list, new.source],
                    |r| r.get(0),
                )
                .optional()?,
            None => self
                .conn
                .query_row(
                    "SELECT id FROM playlist WHERE list = ?1 AND media_url IS NULL AND page_url = ?2",
                    params![new.list, new.page_url],
                    |r| r.get(0),
                )
                .optional()?,
        };
        if let Some(id) = existing {
            return Ok((id, false));
        }
        let top: i64 = self.conn.query_row(
            "SELECT COALESCE(MIN(sort), 0) - 1 FROM playlist WHERE list = ?1",
            [&new.list],
            |r| r.get(0),
        )?;
        self.conn.execute(
            "INSERT INTO playlist (list, sort, title, page_url, media_url, thumbnail, duration, added_at,
                position, dl_state, dl_path, dl_size, dl_note, source)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                new.list,
                top,
                new.title,
                new.page_url,
                new.media_url,
                new.thumbnail,
                new.duration,
                now,
                new.position,
                new.dl_state,
                new.dl_path,
                new.dl_size,
                new.dl_note,
                new.source
            ],
        )?;
        Ok((self.conn.last_insert_rowid(), true))
    }

    /// The items of a list in their order (newest added first, unless reordered).
    pub fn playlist_items(&self, list: &str) -> Result<Vec<PlaylistItem>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {PLAYLIST_COLUMNS} FROM playlist WHERE list = ?1 ORDER BY sort, id DESC"
        ))?;
        let rows = stmt.query_map([list], playlist_item)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Renames a list: its items move to `to` (merging with one of that name).
    pub fn rename_playlist(&self, from: &str, to: &str) -> Result<()> {
        self.conn.execute("UPDATE playlist SET list = ?2 WHERE list = ?1", rusqlite::params![from, to])?;
        Ok(())
    }

    /// The names of the lists that have items.
    pub fn playlist_lists(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare_cached("SELECT DISTINCT list FROM playlist ORDER BY list")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn playlist_item(&self, id: i64) -> Result<Option<PlaylistItem>> {
        Ok(self
            .conn
            .query_row(&format!("SELECT {PLAYLIST_COLUMNS} FROM playlist WHERE id = ?1"), [id], playlist_item)
            .optional()?)
    }

    pub fn playlist_len(&self) -> Result<usize> {
        let n: i64 = self.conn.query_row("SELECT COUNT(*) FROM playlist", [], |r| r.get(0))?;
        Ok(n as usize)
    }

    /// Saves where playback stopped, and whether the video counts as watched now.
    pub fn set_playlist_progress(&self, id: i64, position: f64, watched: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE playlist SET position = ?2, watched = ?3 WHERE id = ?1",
            params![id, position, watched],
        )?;
        Ok(())
    }

    /// Records that playback of an item started at `now` (unix seconds): it is the one to
    /// continue watching.
    pub fn mark_playlist_played(&self, id: i64, now: i64) -> Result<()> {
        self.conn.execute("UPDATE playlist SET played_at = ?2 WHERE id = ?1", params![id, now])?;
        Ok(())
    }

    /// Makes `ids` the manual order of their items (the first gets the lowest `sort`).
    pub fn set_playlist_order(&self, ids: &[i64]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for (n, id) in ids.iter().enumerate() {
            tx.execute("UPDATE playlist SET sort = ?2 WHERE id = ?1", params![id, n as i64])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Keeps the media source captured for an item (JSON).
    pub fn set_playlist_source(&self, id: i64, source: &str) -> Result<()> {
        self.conn.execute("UPDATE playlist SET source = ?2 WHERE id = ?1", params![id, source])?;
        Ok(())
    }

    pub fn set_playlist_duration(&self, id: i64, duration: f64) -> Result<()> {
        self.conn.execute("UPDATE playlist SET duration = ?2 WHERE id = ?1", params![id, duration])?;
        Ok(())
    }

    pub fn set_playlist_thumbnail(&self, id: i64, path: &str) -> Result<()> {
        self.conn.execute("UPDATE playlist SET thumbnail = ?2 WHERE id = ?1", params![id, path])?;
        Ok(())
    }

    /// Records a download's state (one of [`dl`]), file and size, and a note for people.
    pub fn set_playlist_download(
        &self,
        id: i64,
        state: &str,
        path: &str,
        size: i64,
        note: &str,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE playlist SET dl_state = ?2, dl_path = ?3, dl_size = ?4, dl_note = ?5 WHERE id = ?1",
            params![id, state, path, size, note],
        )?;
        Ok(())
    }

    pub fn remove_playlist_item(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM playlist WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Swaps an item's place with its neighbour in `list` (`up`: towards the top).
    pub fn move_playlist_item(&self, id: i64, up: bool) -> Result<()> {
        let items = self.playlist_items(&self.playlist_item(id)?.map(|i| i.list).unwrap_or_default())?;
        let Some(at) = items.iter().position(|i| i.id == id) else { return Ok(()) };
        let other = if up { at.checked_sub(1) } else { Some(at + 1).filter(|&n| n < items.len()) };
        let Some(other) = other else { return Ok(()) };
        // Renumber the whole list, so equal `sort` values never leave a swap without effect.
        let mut order: Vec<i64> = items.iter().map(|i| i.id).collect();
        order.swap(at, other);
        let tx = self.conn.unchecked_transaction()?;
        for (n, id) in order.iter().enumerate() {
            tx.execute("UPDATE playlist SET sort = ?2 WHERE id = ?1", params![id, n as i64])?;
        }
        tx.commit()?;
        Ok(())
    }

    // ---- downloads ----

    /// Adds a finished download to the list; returns its id.
    pub fn add_download(&self, d: &StoredDownload) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO downloads (url, path, file_name, mime_type, size, state, finished)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![d.url, d.path, d.file_name, d.mime_type, d.size, d.state, d.finished],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Sets what a list entry tells besides its state (why it failed, a remark on the result).
    pub fn set_download_note(&self, id: i64, note: &str) -> Result<()> {
        self.conn.execute("UPDATE downloads SET note = ?2 WHERE id = ?1", params![id, note])?;
        Ok(())
    }

    /// The notes of the list entries that have one, by entry id.
    pub fn download_notes(&self) -> Result<std::collections::HashMap<i64, String>> {
        let mut stmt = self.conn.prepare("SELECT id, note FROM downloads WHERE note != ''")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The list of ended downloads, newest first (running and paused ones are not in it).
    pub fn downloads(&self, limit: usize) -> Result<Vec<StoredDownload>> {
        self.downloads_where(limit, "WHERE state NOT IN ('running', 'paused')")
    }

    /// Every entry, running and paused ones too, newest first.
    pub fn all_downloads(&self, limit: usize) -> Result<Vec<StoredDownload>> {
        self.downloads_where(limit, "")
    }

    fn downloads_where(&self, limit: usize, filter: &str) -> Result<Vec<StoredDownload>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT id, url, path, file_name, mime_type, size, state, finished FROM downloads {filter}
             ORDER BY finished DESC, id DESC LIMIT ?1"
        ))?;
        let rows = stmt.query_map([limit as i64], |r| {
            Ok(StoredDownload {
                id: r.get(0)?,
                url: r.get(1)?,
                path: r.get(2)?,
                file_name: r.get(3)?,
                mime_type: r.get(4)?,
                size: r.get(5)?,
                state: r.get(6)?,
                finished: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Starts a download that is not over: the entry is listed from `started` on.
    pub fn begin_download(&self, d: &StoredDownload, started: i64) -> Result<i64> {
        let id = self.add_download(&StoredDownload { finished: started, ..d.clone() })?;
        self.conn.execute("UPDATE downloads SET started = ?2 WHERE id = ?1", params![id, started])?;
        Ok(id)
    }

    /// Changes an entry: its file, size, state, progress and note. An entry that ends (any state
    /// but running and paused) is finished at `now`; one that goes on keeps its place in the list.
    /// An unknown id is not an error.
    pub fn update_download(
        &self,
        id: i64,
        d: &StoredDownload,
        progress: &DownloadProgress,
        note: &str,
        now: i64,
    ) -> Result<()> {
        let ended = !DOWNLOAD_ACTIVE_STATES.contains(&d.state.as_str());
        self.conn.execute(
            "UPDATE downloads SET path = ?2, file_name = ?3, mime_type = ?4, size = ?5, state = ?6,
                 received = ?7, resume_path = ?8, note = ?9, finished = CASE WHEN ?10 THEN ?11 ELSE finished END
             WHERE id = ?1",
            params![
                id,
                d.path,
                d.file_name,
                d.mime_type,
                d.size,
                d.state,
                progress.received,
                progress.resume_path,
                note,
                ended,
                now
            ],
        )?;
        Ok(())
    }

    /// The progress columns of the entries, by entry id.
    pub fn download_progress(&self) -> Result<std::collections::HashMap<i64, DownloadProgress>> {
        let mut stmt = self.conn.prepare("SELECT id, received, started, resume_path FROM downloads")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                DownloadProgress { received: r.get(1)?, started: r.get(2)?, resume_path: r.get(3)? },
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Removes the ended entries (not running or paused downloads, not their files).
    pub fn clear_ended_downloads(&self) -> Result<()> {
        self.conn.execute("DELETE FROM downloads WHERE state NOT IN ('running', 'paused')", [])?;
        Ok(())
    }

    pub fn remove_download(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM downloads WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Removes list entries finished before `before` (unix seconds; `i64::MAX`: all).
    pub fn clear_downloads_before(&self, before: i64) -> Result<()> {
        self.conn.execute("DELETE FROM downloads WHERE finished < ?1", [before])?;
        Ok(())
    }

    /// Removes list entries finished at or after `since`.
    pub fn clear_downloads_since(&self, since: i64) -> Result<()> {
        self.conn.execute("DELETE FROM downloads WHERE finished >= ?1", [since])?;
        Ok(())
    }

    /// The hosts visited at or after `since` (for clearing their site data).
    pub fn hosts_visited_since(&self, since: i64) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT u.url FROM urls u JOIN visits v ON v.url_id = u.id WHERE v.at >= ?1")?;
        let urls = stmt.query_map([since], |r| r.get::<_, String>(0))?;
        let mut hosts: Vec<String> = urls
            .filter_map(|u| u.ok())
            .filter_map(|u| {
                let rest = u.split_once("://")?.1;
                let host = rest.split(['/', '?', '#']).next()?.split(':').next()?;
                (!host.is_empty()).then(|| host.trim_start_matches("www.").to_ascii_lowercase())
            })
            .collect();
        hosts.sort();
        hosts.dedup();
        Ok(hosts)
    }

    // ---- session ----

    /// Replaces the saved session with these tabs; `active` is an index into them.
    pub fn save_session(&self, tabs: &[SessionTab], active: usize) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        Self::write_session_tabs(&tx, tabs, active)?;
        tx.commit()?;
        Ok(())
    }

    fn write_session_tabs(tx: &rusqlite::Transaction<'_>, tabs: &[SessionTab], active: usize) -> Result<()> {
        tx.execute("DELETE FROM session_tabs", [])?;
        let mut insert = tx.prepare(
            "INSERT INTO session_tabs
             (position, url, title, active, last_viewed, group_id, pinned, set_active, history)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )?;
        for (i, tab) in tabs.iter().enumerate() {
            let history = tab.history.as_ref().map(|h| h.to_json().to_string()).unwrap_or_default();
            insert.execute(params![
                i as i64,
                tab.url,
                tab.title,
                i == active,
                tab.last_viewed,
                tab.group,
                tab.pinned,
                tab.set_active,
                history
            ])?;
        }
        Ok(())
    }

    fn write_session_groups(tx: &rusqlite::Transaction<'_>, groups: &[SessionGroup]) -> Result<()> {
        tx.execute("DELETE FROM session_groups", [])?;
        let mut insert = tx.prepare(
            "INSERT INTO session_groups (id, name, color, collapsed, position, icon)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        for g in groups {
            insert.execute(params![g.id, g.name, g.color, g.collapsed, g.position, g.icon])?;
        }
        Ok(())
    }

    /// Replaces the whole saved session (tabs, groups and the given `meta` entries) in ONE
    /// transaction: a crash never leaves tabs that name groups which were not written.
    pub fn save_session_state(
        &self,
        tabs: &[SessionTab],
        active: usize,
        groups: &[SessionGroup],
        meta: &[(&str, Option<&str>)],
    ) -> Result<()> {
        self.save_session_windows(tabs, active, groups, meta, &[])
    }

    /// [`Self::save_session_state`] with the session's other windows (`windows`; the tabs and
    /// groups given first are the first window's), all in ONE transaction.
    pub fn save_session_windows(
        &self,
        tabs: &[SessionTab],
        active: usize,
        groups: &[SessionGroup],
        meta: &[(&str, Option<&str>)],
        windows: &[SessionWindow],
    ) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        Self::write_session_groups(&tx, groups)?;
        Self::write_session_tabs(&tx, tabs, active)?;
        Self::write_session_windows(&tx, windows)?;
        for (key, value) in meta {
            match value {
                Some(v) => tx.execute(
                    "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![key, v],
                )?,
                None => tx.execute("DELETE FROM meta WHERE key = ?1", [key])?,
            };
        }
        tx.commit()?;
        Ok(())
    }

    /// The saved session's tabs and the active one's index.
    pub fn session(&self) -> Result<(Vec<SessionTab>, usize)> {
        let mut stmt = self.conn.prepare(
            "SELECT url, title, active, last_viewed, group_id, pinned, set_active, history
             FROM session_tabs ORDER BY position",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                SessionTab {
                    url: r.get(0)?,
                    title: r.get(1)?,
                    last_viewed: r.get(3)?,
                    group: r.get(4)?,
                    pinned: r.get(5)?,
                    set_active: r.get(6)?,
                    // A list that does not read is left out: the tab still opens its address.
                    history: SessionHistory::parse(&r.get::<_, String>(7)?),
                },
                r.get::<_, bool>(2)?,
            ))
        })?;
        let mut tabs = Vec::new();
        let mut active = 0;
        for row in rows {
            let (tab, is_active) = row?;
            if is_active {
                active = tabs.len();
            }
            tabs.push(tab);
        }
        Ok((tabs, active))
    }

    /// The saved session as a whole (tabs, groups and the `meta_keys`' values) in ONE read
    /// transaction, so the parts belong together. An error means the session could NOT be
    /// read (busy or locked database, damaged row, other schema): never take it for an
    /// empty session, and never write a session over it.
    pub fn read_session_state(&self, meta_keys: &[&str]) -> Result<SessionState> {
        let tx = self.conn.unchecked_transaction()?;
        let (tabs, active) = self.session()?;
        let groups = self.session_groups()?;
        let meta = meta_keys.iter().map(|k| self.meta(k)).collect::<Result<Vec<_>>>()?;
        let windows = self.session_windows()?;
        tx.finish()?;
        Ok(SessionState { tabs, active, groups, meta, windows })
    }

    /// Copies the saved session's raw rows into `session_tabs_backup` / `session_groups_backup`
    /// (an older copy is replaced, but only by rows that exist: an empty session never wipes a
    /// backup). Returns how many tab rows were copied. Needs the database writable.
    pub fn backup_session_rows(&self) -> Result<usize> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS session_tabs_backup AS SELECT * FROM session_tabs WHERE 0;
             CREATE TABLE IF NOT EXISTS session_groups_backup AS SELECT * FROM session_groups WHERE 0;
             CREATE TABLE IF NOT EXISTS session_windows_backup AS SELECT * FROM session_windows WHERE 0;",
        )?;
        let tabs: i64 = tx.query_row("SELECT COUNT(*) FROM session_tabs", [], |r| r.get(0))?;
        if tabs > 0 {
            tx.execute("DELETE FROM session_tabs_backup", [])?;
            tx.execute("INSERT INTO session_tabs_backup SELECT * FROM session_tabs", [])?;
            tx.execute("DELETE FROM session_groups_backup", [])?;
            tx.execute("INSERT INTO session_groups_backup SELECT * FROM session_groups", [])?;
            tx.execute("DELETE FROM session_windows_backup", [])?;
            tx.execute("INSERT INTO session_windows_backup SELECT * FROM session_windows", [])?;
        }
        tx.commit()?;
        Ok(tabs as usize)
    }

    /// Replaces the saved tab groups.
    pub fn save_session_groups(&self, groups: &[SessionGroup]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        Self::write_session_groups(&tx, groups)?;
        tx.commit()?;
        Ok(())
    }

    /// The saved tab groups, in their sidebar order.
    pub fn session_groups(&self) -> Result<Vec<SessionGroup>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, color, collapsed, position, icon FROM session_groups ORDER BY position, id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(SessionGroup {
                id: r.get(0)?,
                name: r.get(1)?,
                color: r.get(2)?,
                collapsed: r.get(3)?,
                position: r.get(4)?,
                icon: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    // ---- top sites ----

    /// The most visited domains, best first: visits within the last `window_days` days summed
    /// over every page and host of the registrable domain, newer visits weighing a little more.
    /// Only http(s) pages count.
    pub fn top_sites(&self, limit: usize, now: i64, window_days: u32) -> Result<Vec<TopSite>> {
        let since = now - i64::from(window_days.max(1)) * DAY;
        let mut stmt = self.conn.prepare_cached(
            "SELECT u.url, COUNT(*), SUM(CASE WHEN ?2 - v.at < 7 * ?3 THEN 100
                                              WHEN ?2 - v.at < 30 * ?3 THEN 85 ELSE 70 END)
             FROM visits v JOIN urls u ON u.id = v.url_id
             WHERE v.at >= ?1 AND u.url LIKE 'http%' GROUP BY u.id",
        )?;
        let rows = stmt.query_map(params![since, now, DAY], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
        })?;
        #[derive(Default)]
        struct Domain {
            visits: i64,
            score: i64,
            /// "scheme://authority" of each variant, with its visits.
            variants: Vec<(String, i64)>,
        }
        let mut domains: std::collections::HashMap<String, Domain> = std::collections::HashMap::new();
        for row in rows {
            let (url, visits, score) = row?;
            let Some(domain) = registrable_domain(&url) else { continue };
            let Some((scheme, rest)) = url.split_once("://") else { continue };
            let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
            let authority = authority.rsplit('@').next().unwrap_or_default();
            let variant = format!("{}://{}", scheme.to_ascii_lowercase(), authority.to_ascii_lowercase());
            let d = domains.entry(domain).or_default();
            d.visits += visits;
            d.score += score;
            match d.variants.iter_mut().find(|(v, _)| *v == variant) {
                Some((_, n)) => *n += visits,
                None => d.variants.push((variant, visits)),
            }
        }
        let mut sites: Vec<(i64, TopSite)> = domains
            .into_iter()
            .filter_map(|(host, d)| {
                let (best, _) = d.variants.iter().max_by_key(|(v, n)| (*n, std::cmp::Reverse(v.clone())))?;
                let url = root_url(best, &host);
                Some((d.score, TopSite { title: host.clone(), host, url, visits: d.visits }))
            })
            .collect();
        sites.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.visits.cmp(&a.1.visits)).then(a.1.host.cmp(&b.1.host)));
        Ok(sites.into_iter().take(limit).map(|(_, s)| s).collect())
    }

    /// The pinned and removed top sites, pinned ones in their order.
    pub fn top_site_overrides(&self) -> Result<Vec<TopSiteOverride>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT host, url, title, position, hidden FROM top_sites ORDER BY position, host",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(TopSiteOverride {
                host: r.get(0)?,
                url: r.get(1)?,
                title: r.get(2)?,
                position: r.get(3)?,
                hidden: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Pins a site (or updates a pinned one) with this address and title; new pins go last.
    pub fn pin_top_site(&self, host: &str, url: &str, title: &str) -> Result<()> {
        let host = &top_site_key(host);
        let position: i64 = self.conn.query_row(
            "SELECT COALESCE((SELECT position FROM top_sites WHERE host = ?1 AND hidden = 0),
                             (SELECT COALESCE(MAX(position) + 1, 0) FROM top_sites))",
            [host],
            |r| r.get(0),
        )?;
        self.conn.execute(
            "INSERT INTO top_sites (host, url, title, position, hidden) VALUES (?1, ?2, ?3, ?4, 0)
             ON CONFLICT(host) DO UPDATE SET url = excluded.url, title = excluded.title,
                position = excluded.position, hidden = 0",
            params![host, url, title, position],
        )?;
        Ok(())
    }

    /// Removes a site from the top sites (also unpins it).
    pub fn hide_top_site(&self, host: &str) -> Result<()> {
        let host = &top_site_key(host);
        self.conn.execute(
            "INSERT INTO top_sites (host, hidden) VALUES (?1, 1)
             ON CONFLICT(host) DO UPDATE SET hidden = 1, url = '', title = ''",
            [host],
        )?;
        Ok(())
    }

    /// Unpins a site (it may still show from history).
    pub fn unpin_top_site(&self, host: &str) -> Result<()> {
        let host = &top_site_key(host);
        self.conn.execute("DELETE FROM top_sites WHERE host = ?1 AND hidden = 0", [host])?;
        Ok(())
    }

    /// Brings back every removed site.
    pub fn restore_hidden_top_sites(&self) -> Result<()> {
        self.conn.execute("DELETE FROM top_sites WHERE hidden = 1", [])?;
        Ok(())
    }

    // ---- per-site settings ----

    /// Every site's value for `key`, as (host, value).
    pub fn site_settings(&self, key: &str) -> Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare("SELECT host, value FROM site_settings WHERE key = ?1")?;
        let rows = stmt.query_map([key], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Sets (or with `None`, removes) a site's value for `key`.
    pub fn set_site_setting(&self, host: &str, key: &str, value: Option<&str>) -> Result<()> {
        match value {
            Some(v) => self.conn.execute(
                "INSERT INTO site_settings (host, key, value) VALUES (?1, ?2, ?3)
                 ON CONFLICT(host, key) DO UPDATE SET value = excluded.value",
                params![host, key, v],
            )?,
            None => {
                self.conn.execute("DELETE FROM site_settings WHERE host = ?1 AND key = ?2", [host, key])?
            }
        };
        Ok(())
    }

    /// Every site's values for the keys that start with `prefix`, as (host, key, value), by
    /// host (the per-site content settings list, Settings › Site Settings).
    pub fn site_settings_prefixed(&self, prefix: &str) -> Result<Vec<(String, String, String)>> {
        let mut stmt = self.conn.prepare(
            "SELECT host, key, value FROM site_settings WHERE substr(key, 1, ?2) = ?1 ORDER BY host, key",
        )?;
        let rows = stmt.query_map(params![prefix, prefix.chars().count() as i64], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Removes every one of a site's values for the given keys.
    pub fn clear_site_settings(&self, host: &str, keys: &[&str]) -> Result<()> {
        for key in keys {
            self.conn.execute("DELETE FROM site_settings WHERE host = ?1 AND key = ?2", [host, key])?;
        }
        Ok(())
    }

    // ---- permissions ----

    /// Every remembered permission decision, by origin and kind.
    pub fn site_permissions(&self) -> Result<Vec<SitePermission>> {
        let mut stmt = self
            .conn
            .prepare("SELECT origin, kind, allowed, decided FROM site_permissions ORDER BY origin, kind")?;
        let rows = stmt.query_map([], |r| {
            Ok(SitePermission {
                origin: r.get(0)?,
                kind: r.get(1)?,
                allowed: r.get::<_, i64>(2)? != 0,
                decided: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Remembers (or with `None`, forgets) a site's decision for a kind.
    pub fn set_site_permission(
        &self,
        origin: &str,
        kind: &str,
        allowed: Option<bool>,
        now: i64,
    ) -> Result<()> {
        match allowed {
            Some(allowed) => self.conn.execute(
                "INSERT INTO site_permissions (origin, kind, allowed, decided) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(origin, kind) DO UPDATE SET allowed = excluded.allowed, decided = excluded.decided",
                params![origin, kind, allowed as i64, now],
            )?,
            None => self
                .conn
                .execute("DELETE FROM site_permissions WHERE origin = ?1 AND kind = ?2", [origin, kind])?,
        };
        Ok(())
    }

    /// Forgets every remembered permission decision.
    pub fn clear_site_permissions(&self) -> Result<()> {
        self.conn.execute("DELETE FROM site_permissions", [])?;
        Ok(())
    }

    // ---- extensions ----

    /// Installed extensions, oldest first.
    pub fn extensions(&self) -> Result<Vec<ExtensionRow>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, dir, enabled, source, installed FROM extensions ORDER BY installed, id")?;
        let rows = stmt.query_map([], |r| {
            Ok(ExtensionRow {
                id: r.get(0)?,
                dir: r.get(1)?,
                enabled: r.get::<_, i64>(2)? != 0,
                source: r.get(3)?,
                installed: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Adds an extension, or replaces the one with the same id (keeping it switched on or off).
    pub fn upsert_extension(&self, row: &ExtensionRow) -> Result<()> {
        self.conn.execute(
            "INSERT INTO extensions (id, dir, enabled, source, installed) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET dir = excluded.dir, source = excluded.source, installed = excluded.installed",
            params![row.id, row.dir, row.enabled as i64, row.source, row.installed],
        )?;
        Ok(())
    }

    pub fn set_extension_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        self.conn.execute("UPDATE extensions SET enabled = ?2 WHERE id = ?1", params![id, enabled as i64])?;
        Ok(())
    }

    pub fn remove_extension(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM extensions WHERE id = ?1", [id])?;
        Ok(())
    }

    // ---- bookmarks ----

    pub fn add_bookmark(&self, url: &str, title: &str, now: i64) -> Result<i64> {
        let position: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(position) + 1, 0) FROM bookmarks WHERE folder IS NULL",
            [],
            |r| r.get(0),
        )?;
        self.conn.execute(
            "INSERT INTO bookmarks (url, title, position, created) VALUES (?1, ?2, ?3, ?4)",
            params![url, title, position, now],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Adds bookmarks from another browser in one transaction. A URL that is already
    /// bookmarked (or comes twice) is left alone and counted as existing; `created` of 0 means
    /// `now`. Bookmarks with an empty `folder_path` go to the top level (the bookmarks bar).
    pub fn import_bookmarks(&self, items: &[NewBookmark], now: i64) -> Result<ImportCounts> {
        let tx = self.conn.unchecked_transaction()?;
        let mut position: i64 =
            tx.query_row("SELECT COALESCE(MAX(position) + 1, 0) FROM bookmarks", [], |r| r.get(0))?;
        let mut counts = ImportCounts::default();
        {
            let mut exists = tx.prepare("SELECT 1 FROM bookmarks WHERE url = ?1 LIMIT 1")?;
            let mut insert = tx.prepare(
                "INSERT INTO bookmarks (url, title, position, created, folder_path)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for item in items {
                if item.url.is_empty() {
                    counts.skipped += 1;
                } else if exists.exists([&item.url])? {
                    counts.existing += 1;
                } else {
                    let created = if item.created > 0 { item.created } else { now };
                    insert.execute(params![item.url, item.title, position, created, item.folder_path])?;
                    position += 1;
                    counts.added += 1;
                }
            }
        }
        tx.commit()?;
        Ok(counts)
    }

    /// Adds history from another browser in one transaction. A URL Axion already knows keeps
    /// its own entry (counted as existing); a new one gets its visit count, last visit and one
    /// visit at that time (which is what the top sites count).
    pub fn import_history(&self, items: &[NewHistory]) -> Result<ImportCounts> {
        let tx = self.conn.unchecked_transaction()?;
        let mut counts = ImportCounts::default();
        {
            let mut exists = tx.prepare("SELECT 1 FROM urls WHERE url = ?1 LIMIT 1")?;
            let mut insert =
                tx.prepare("INSERT INTO urls (url, title, visit_count, last_visit) VALUES (?1, ?2, ?3, ?4)")?;
            let mut visit = tx.prepare("INSERT INTO visits (url_id, at) VALUES (?1, ?2)")?;
            for item in items {
                if !is_recordable(&item.url) || item.last_visit <= 0 {
                    counts.skipped += 1;
                } else if exists.exists([&item.url])? {
                    counts.existing += 1;
                } else {
                    insert.execute(params![
                        item.url,
                        item.title,
                        item.visit_count.max(1),
                        item.last_visit
                    ])?;
                    visit.execute(params![tx.last_insert_rowid(), item.last_visit])?;
                    counts.added += 1;
                }
            }
        }
        tx.commit()?;
        Ok(counts)
    }

    pub fn remove_bookmark(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM bookmarks WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn bookmark_for(&self, url: &str) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row("SELECT id FROM bookmarks WHERE url = ?1 LIMIT 1", [url], |r| r.get(0))
            .optional()?)
    }

    pub fn bookmarks(&self) -> Result<Vec<Bookmark>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, url, title, folder, position, folder_path FROM bookmarks ORDER BY folder IS NOT NULL, folder, position",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Bookmark {
                id: r.get(0)?,
                url: r.get(1)?,
                title: r.get(2)?,
                folder: r.get(3)?,
                position: r.get(4)?,
                folder_path: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The bookmarks for the start page, `limit` at most: the most visited first (the visit
    /// counts of their addresses in the history), then bookmarks on the bookmarks bar before
    /// others, then the most recently added; so bookmarks never visited fill up the rest. Only
    /// http(s) addresses.
    pub fn top_bookmarks(&self, limit: usize) -> Result<Vec<Bookmark>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT b.id, b.url, b.title, b.folder, b.position, b.folder_path
             FROM bookmarks b LEFT JOIN urls u ON u.url = b.url
             WHERE b.url LIKE 'http%'
             ORDER BY COALESCE(u.visit_count, 0) DESC,
                      (b.folder IS NULL AND b.folder_path = '') DESC,
                      b.created DESC, b.id DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |r| {
            Ok(Bookmark {
                id: r.get(0)?,
                url: r.get(1)?,
                title: r.get(2)?,
                folder: r.get(3)?,
                position: r.get(4)?,
                folder_path: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn search_bookmarks(&self, query: &str, limit: usize) -> Result<Vec<Bookmark>> {
        let pattern = format!("%{}%", like_escape(query.trim()));
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, url, title, folder, position, folder_path FROM bookmarks
             WHERE url LIKE ?1 ESCAPE '\\' OR title LIKE ?1 ESCAPE '\\' ORDER BY position LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![pattern, limit as i64], |r| {
            Ok(Bookmark {
                id: r.get(0)?,
                url: r.get(1)?,
                title: r.get(2)?,
                folder: r.get(3)?,
                position: r.get(4)?,
                folder_path: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

/// `https://www.Example.com:8080/x` → `example.com:8080` (http and https only).
pub fn site_host(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_owned();
    (!host.is_empty()).then_some(host)
}

/// The registrable domain of an http(s) address: `https://gist.github.com/x/y` is `github.com`,
/// `a.b.co.uk` is `b.co.uk`. Ports and `www.` are dropped; IPs and unknown suffixes
/// (`localhost`) stay as they are.
pub fn registrable_domain(url: &str) -> Option<String> {
    let host = site_host(url)?;
    if host.starts_with('[') {
        return Some(host.split_once(']').map_or(host.clone(), |(h, _)| format!("{h}]")));
    }
    let host = host.split(':').next().unwrap_or_default().to_owned();
    if host.is_empty() {
        return None;
    }
    if host.parse::<std::net::IpAddr>().is_ok() {
        return Some(host);
    }
    let root = addr::parse_domain_name(&host).ok().and_then(|d| d.root().map(str::to_owned));
    Some(root.unwrap_or(host))
}

/// The key of a pinned or removed site: the host's registrable domain.
/// The key a top site is pinned or removed under: the registrable domain of its host.
pub fn top_site_key(host: &str) -> String {
    registrable_domain(&format!("https://{host}")).unwrap_or_else(|| host.to_owned())
}

/// The root page of `domain` for the most visited variant: that variant's scheme and host
/// when it is the domain or its `www.` form, else the bare domain.
fn root_url(variant: &str, domain: &str) -> String {
    let (scheme, authority) = variant.split_once("://").unwrap_or(("https", variant));
    let host = authority.split(':').next().unwrap_or_default();
    let authority =
        if host == domain || host.strip_prefix("www.") == Some(domain) { authority } else { domain };
    format!("{scheme}://{authority}/")
}

/// `https://www.example.com/x` → `example.com/x`.
fn strip_scheme(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.strip_prefix("www.").unwrap_or(rest)
}

fn entry(r: &rusqlite::Row<'_>) -> rusqlite::Result<HistoryEntry> {
    Ok(HistoryEntry { url: r.get(0)?, title: r.get(1)?, visit_count: r.get(2)?, last_visit: r.get(3)? })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;

    fn store() -> Store {
        Store::in_memory().unwrap()
    }

    #[test]
    fn records_and_counts_visits() {
        let s = store();
        s.record_visit("https://example.com/", "Example", NOW - 10).unwrap();
        s.record_visit("https://example.com/", "", NOW).unwrap();
        let recent = s.recent_history(10).unwrap();
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].visit_count, 2);
        assert_eq!(recent[0].title, "Example", "an empty title must not overwrite a known one");
        assert_eq!(recent[0].last_visit, NOW);
    }

    #[test]
    fn counts_and_deletes_all_history_matching_a_query_except_some() {
        let s = store();
        for i in 0..10 {
            s.record_visit(&format!("https://rust.example/{i}"), "Rust", NOW + i).unwrap();
        }
        for i in 0..4 {
            s.record_visit(&format!("https://other.example/{i}"), "Other", NOW + i).unwrap();
        }
        assert_eq!(s.count_history_matching("").unwrap(), 14);
        assert_eq!(s.count_history_matching("rust").unwrap(), 10);
        assert_eq!(s.count_history_matching("rust 3").unwrap(), 1);
        let keep = vec!["https://rust.example/1".to_owned(), "https://other.example/0".to_owned()];
        // Matching "rust" except one kept address: the other site is untouched.
        assert_eq!(s.delete_history_matching("rust", &keep).unwrap(), 9);
        assert_eq!(s.count_history_matching("").unwrap(), 5);
        assert_eq!(s.delete_history_matching("", &keep).unwrap(), 3);
        let left: Vec<String> = s.recent_history(10).unwrap().into_iter().map(|e| e.url).collect();
        assert_eq!(left.len(), 2);
        assert!(keep.iter().all(|k| left.contains(k)));
    }

    #[test]
    fn skips_internal_urls() {
        let s = store();
        s.record_visit("about:blank", "", NOW).unwrap();
        s.record_visit("data:text/html,hi", "", NOW).unwrap();
        assert!(s.recent_history(10).unwrap().is_empty());
    }

    #[test]
    fn search_prefers_host_prefix_then_frecency() {
        let s = store();
        // Often visited long ago, matches only in the title.
        for _ in 0..5 {
            s.record_visit("https://docs.example.org/rust", "Rust notes", NOW - 200 * DAY).unwrap();
        }
        s.record_visit("https://www.rust-lang.org/", "Rust Programming Language", NOW - DAY).unwrap();
        s.record_visit("https://blog.example.com/", "Unrelated", NOW).unwrap();
        let found = s.search_history("rust", 10, NOW).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].url, "https://www.rust-lang.org/");
        // Every word must match.
        assert_eq!(s.search_history("rust notes", 10, NOW).unwrap().len(), 1);
        // LIKE wildcards in the query are literal.
        assert!(s.search_history("%", 10, NOW).unwrap().is_empty());
    }

    #[test]
    fn autocompletes_hosts_then_paths() {
        let s = store();
        s.record_visit("https://www.example.com/rust-lang/rust", "Rust", NOW).unwrap();
        s.record_visit("https://www.example.com/rust-lang/rust", "Rust", NOW).unwrap();
        s.record_visit("https://exhibit.org/", "Exhibit", NOW).unwrap();
        assert_eq!(s.autocomplete("ex").unwrap().as_deref(), Some("example.com"));
        assert_eq!(s.autocomplete("ExH").unwrap().as_deref(), Some("ExHibit.org"));
        assert_eq!(s.autocomplete("example.com/r").unwrap().as_deref(), Some("example.com/rust-lang/rust"));
        assert_eq!(s.autocomplete("example.com").unwrap(), None, "nothing left to complete");
        assert_eq!(s.autocomplete("nothing").unwrap(), None);
        assert_eq!(s.autocomplete("two words").unwrap(), None);
    }

    #[test]
    fn deleting_one_page_keeps_the_rest() {
        let s = store();
        s.record_visit("https://a.example/", "A", NOW).unwrap();
        s.record_visit("https://b.example/", "B", NOW).unwrap();
        s.delete_history_url("https://a.example/").unwrap();
        let left: Vec<String> = s.recent_history(10).unwrap().into_iter().map(|h| h.url).collect();
        assert_eq!(left, ["https://b.example/"]);
    }

    #[test]
    fn clearing_history() {
        let s = store();
        s.record_visit("https://old.example/", "", NOW - 2 * DAY).unwrap();
        s.record_visit("https://new.example/", "", NOW).unwrap();
        s.clear_history_since(NOW - DAY).unwrap();
        let left: Vec<String> = s.recent_history(10).unwrap().into_iter().map(|e| e.url).collect();
        assert_eq!(left, vec!["https://old.example/"]);
    }

    /// Days (UTC, for the test) as the list groups them.
    fn utc_day(at: i64) -> i64 {
        at.div_euclid(DAY)
    }

    #[test]
    fn the_day_list_shows_every_day_a_page_was_visited() {
        let s = store();
        // A visited on days 0 and 2 (ago), B on day 1, C only on day 5: A's later visit must
        // not take its earlier day away.
        let noon = NOW.div_euclid(DAY) * DAY + DAY / 2;
        s.record_visit("https://a.example/", "A", noon - 2 * DAY).unwrap();
        s.record_visit("https://b.example/", "B", noon - DAY).unwrap();
        s.record_visit("https://a.example/", "A", noon - 60).unwrap();
        s.record_visit("https://a.example/", "A", noon - 120).unwrap();
        s.record_visit("https://c.example/", "C", noon - 5 * DAY).unwrap();
        let list = s.history_by_day("", 100, &utc_day).unwrap();
        let shown: Vec<(&str, i64)> =
            list.iter().map(|e| (e.url.as_str(), (noon - e.last_visit).div_euclid(DAY))).collect();
        assert_eq!(
            shown,
            [
                ("https://a.example/", 0),
                ("https://b.example/", 1),
                ("https://a.example/", 2),
                ("https://c.example/", 5)
            ],
            "one entry per address and day, newest first"
        );
        assert_eq!(list[0].last_visit, noon - 60, "the day's latest visit");
        // The limit cuts after whole entries, never repeats one, and a query narrows the list.
        let first_two = s.history_by_day("", 2, &utc_day).unwrap();
        assert_eq!(first_two, list[..2]);
        let only_a = s.history_by_day("a.example", 100, &utc_day).unwrap();
        assert_eq!(only_a.len(), 2);
        assert!(only_a.iter().all(|e| e.url == "https://a.example/"));
    }

    /// The 1-day and 7-day cutoffs against a clock the test sets: only visits at or after the
    /// cutoff go, older ones, bookmarks and downloads stay.
    #[test]
    fn clearing_a_range_leaves_older_history_bookmarks_and_downloads() {
        let s = store();
        let now = 1_900_000_000;
        s.record_visit("https://today.example/", "", now - 3_600).unwrap();
        s.record_visit("https://three.example/", "", now - 3 * DAY).unwrap();
        s.record_visit("https://old.example/", "", now - 30 * DAY).unwrap();
        s.add_bookmark("https://today.example/", "Today", now).unwrap();
        let urls = |s: &Store| -> Vec<String> {
            let mut v: Vec<String> = s.recent_history(10).unwrap().into_iter().map(|e| e.url).collect();
            v.sort();
            v
        };
        s.clear_history_since(now - DAY).unwrap();
        assert_eq!(urls(&s), ["https://old.example/", "https://three.example/"], "1 day");
        s.clear_history_since(now - 7 * DAY).unwrap();
        assert_eq!(urls(&s), ["https://old.example/"], "7 days");
        assert_eq!(s.bookmarks().unwrap().len(), 1, "bookmarks stay");
        s.clear_history_since(0).unwrap();
        assert!(urls(&s).is_empty(), "everything");
    }

    #[test]
    fn top_bookmarks_rank_by_visits_then_bar_then_newest() {
        let s = Store::in_memory().unwrap();
        let add = |url: &str, created: i64| s.add_bookmark(url, url, created).unwrap();
        let old = add("https://old.example/", 10);
        let new = add("https://new.example/", 30);
        let mid = add("https://mid.example/", 20);
        let loved = add("https://loved.example/", 5);
        let filed = add("https://filed.example/", 40);
        s.update_bookmark(filed, "filed", "https://filed.example/", "Dev").unwrap();
        for _ in 0..3 {
            s.record_visit("https://loved.example/", "L", NOW).unwrap();
        }
        s.record_visit("https://old.example/", "O", NOW).unwrap();
        let ids = |n| s.top_bookmarks(n).unwrap().into_iter().map(|b| b.id).collect::<Vec<_>>();
        // Visits first; unvisited ones: bar before folders, then newest first.
        assert_eq!(ids(10), [loved, old, new, mid, filed]);
        assert_eq!(ids(2), [loved, old], "limit");
        assert_eq!(ids(0), Vec::<i64>::new());
    }

    #[test]
    fn top_bookmarks_empty_and_non_web() {
        let s = Store::in_memory().unwrap();
        assert!(s.top_bookmarks(5).unwrap().is_empty());
        s.add_bookmark("javascript:alert(1)", "bad", 1).unwrap();
        assert!(s.top_bookmarks(5).unwrap().is_empty());
    }

    #[test]
    fn bookmarks_round_trip() {
        let s = store();
        let a = s.add_bookmark("https://a.example/", "A", NOW).unwrap();
        s.add_bookmark("https://b.example/", "B", NOW).unwrap();
        assert_eq!(s.bookmark_for("https://a.example/").unwrap(), Some(a));
        let all = s.bookmarks().unwrap();
        assert_eq!(all.iter().map(|b| b.position).collect::<Vec<_>>(), vec![0, 1]);
        assert_eq!(s.search_bookmarks("b.ex", 5).unwrap().len(), 1);
        s.remove_bookmark(a).unwrap();
        assert_eq!(s.bookmark_for("https://a.example/").unwrap(), None);
    }

    #[test]
    fn meta_values() {
        let s = store();
        assert_eq!(s.meta("k").unwrap(), None);
        s.set_meta("k", Some("v1")).unwrap();
        s.set_meta("k", Some("v2")).unwrap();
        assert_eq!(s.meta("k").unwrap().as_deref(), Some("v2"));
        s.set_meta("k", None).unwrap();
        assert_eq!(s.meta("k").unwrap(), None);
    }

    #[test]
    fn session_round_trip() {
        let s = store();
        assert_eq!(s.session().unwrap(), (vec![], 0));
        let tab = |url: &str, title: &str| SessionTab {
            url: url.into(),
            title: title.into(),
            last_viewed: 7,
            group: None,
            pinned: url.ends_with("a/"),
            set_active: url.ends_with("b/"),
            history: url.ends_with("b/").then(|| SessionHistory {
                entries: vec![
                    SessionEntry { url: "https://b/1".into(), title: "One \"1\"".into() },
                    SessionEntry { url: url.into(), title: title.into() },
                    SessionEntry { url: "https://b/3".into(), title: String::new() },
                ],
                current: 1,
            }),
        };
        let tabs = vec![tab("https://a/", "A"), tab("https://b/", "B")];
        s.save_session(&tabs, 1).unwrap();
        assert_eq!(s.session().unwrap(), (tabs.clone(), 1));
        s.save_session(&tabs[..1], 0).unwrap();
        assert_eq!(s.session().unwrap().0.len(), 1);
    }

    #[test]
    fn a_damaged_tab_history_is_left_out() {
        assert_eq!(SessionHistory::parse(""), None);
        assert_eq!(SessionHistory::parse("not json"), None);
        assert_eq!(SessionHistory::parse(r#"{"current": 3, "entries": [["https://a/", "A"]]}"#), None);
        let h = SessionHistory::parse(r#"{"current": 0, "entries": [["https://a/"]]}"#).unwrap();
        assert_eq!(h.entries[0].title, "");
    }

    #[test]
    fn session_groups_round_trip() {
        let s = store();
        assert!(s.session_groups().unwrap().is_empty());
        let groups = vec![
            SessionGroup {
                id: 5,
                name: String::new(),
                color: "pink".into(),
                collapsed: false,
                position: 0,
                icon: String::new(),
            },
            SessionGroup {
                id: 2,
                name: "Work".into(),
                color: "green".into(),
                collapsed: true,
                position: 1,
                icon: "briefcase".into(),
            },
        ];
        s.save_session_groups(&groups).unwrap();
        // In their sidebar order, not by id.
        assert_eq!(s.session_groups().unwrap(), groups);
        let mut tab = SessionTab {
            url: "https://a/".into(),
            title: "A".into(),
            last_viewed: 1,
            group: Some(2),
            pinned: false,
            set_active: true,
            history: None,
        };
        s.save_session(std::slice::from_ref(&tab), 0).unwrap();
        assert_eq!(s.session().unwrap().0[0].group, Some(2));
        tab.group = None;
        s.save_session(&[tab], 0).unwrap();
        assert_eq!(s.session().unwrap().0[0].group, None);
        s.save_session_groups(&[]).unwrap();
        assert!(s.session_groups().unwrap().is_empty());
    }

    fn group(id: u32, name: &str, color: &str, collapsed: bool, position: i64, icon: &str) -> SessionGroup {
        SessionGroup { id, name: name.into(), color: color.into(), collapsed, position, icon: icon.into() }
    }

    fn tab(url: &str, group: Option<u32>, set_active: bool) -> SessionTab {
        SessionTab {
            url: url.into(),
            title: url.into(),
            last_viewed: 7,
            group,
            pinned: false,
            set_active,
            history: None,
        }
    }

    /// Groups, their tabs, the order, collapsed state, icons, an empty group and the meta
    /// flags come back from one atomic save, also after reopening the file.
    #[test]
    fn the_whole_session_round_trips_in_one_save() {
        let dir = std::env::temp_dir().join(format!("axion-session-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("axion.sqlite");
        let groups = vec![
            group(3, "Schule", "green", true, 0, "star"),
            group(1, "Arbeit", "orange", false, 1, "briefcase"),
            group(9, "Empty", "pink", false, 2, ""),
        ];
        let mut pinned = tab("axion://start", None, false);
        pinned.pinned = true;
        let tabs = vec![
            pinned,
            tab("axion://start", None, true),
            tab("axion://start", Some(3), true),
            tab("https://a.example/", Some(1), false),
            tab("https://b.example/", Some(1), true),
        ];
        {
            let s = Store::open(&path).unwrap();
            s.save_session_state(&tabs, 2, &groups, &[("folded", Some("1")), ("other", None)]).unwrap();
        }
        let s = Store::open(&path).unwrap();
        assert_eq!(s.session().unwrap(), (tabs, 2));
        assert_eq!(s.session_groups().unwrap(), groups);
        assert_eq!(s.meta("folded").unwrap().as_deref(), Some("1"));
        assert_eq!(s.meta("other").unwrap(), None);
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A second connection holding the file exclusively makes the session unreadable (an
    /// error, not an empty session); once it lets go, the same call returns everything.
    #[test]
    fn a_locked_database_fails_the_session_read_instead_of_looking_empty() {
        use std::time::Duration;
        let dir = std::env::temp_dir().join(format!("axion-session-busy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("axion.sqlite");
        let tabs = vec![tab("https://a.example/", None, true), tab("https://b.example/", Some(1), true)];
        let groups = vec![group(1, "Work", "green", false, 0, "")];
        Store::open(&path).unwrap().save_session_state(&tabs, 1, &groups, &[("folded", Some("1"))]).unwrap();
        // A connection in exclusive locking mode blocks every other one, readers too.
        let blocker = Connection::open(&path).unwrap();
        blocker
            .execute_batch(
                "PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE; SELECT COUNT(*) FROM session_tabs;",
            )
            .unwrap();
        let reader = Store::open_with_busy_timeout(&path, Duration::from_millis(20));
        match reader {
            Err(_) => {} // not even opening works: just as much "could not read"
            Ok(reader) => {
                reader.set_busy_timeout(Duration::from_millis(20)).unwrap();
                assert!(reader.read_session_state(&["folded"]).is_err());
            }
        }
        blocker.execute_batch("ROLLBACK; PRAGMA locking_mode = NORMAL;").unwrap();
        drop(blocker);
        let reader = Store::open_with_busy_timeout(&path, Duration::from_millis(20)).unwrap();
        let state = reader.read_session_state(&["folded", "nope"]).unwrap();
        assert_eq!(state.tabs, tabs);
        assert_eq!(state.active, 1);
        assert_eq!(state.groups, groups);
        assert_eq!(state.meta, [Some("1".to_owned()), None]);
        drop(reader);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A fresh profile reads as an empty session (a successful read), and the raw-row backup
    /// copies what exists but never replaces a backup with nothing.
    #[test]
    fn an_empty_session_reads_fine_and_the_backup_keeps_the_last_real_rows() {
        let s = store();
        assert!(s.read_session_state(&["folded"]).unwrap().is_empty());
        assert_eq!(s.backup_session_rows().unwrap(), 0);
        let tabs = vec![tab("https://a.example/", None, true)];
        s.save_session_state(&tabs, 0, &[group(1, "G", "blue", false, 0, "")], &[]).unwrap();
        assert_eq!(s.backup_session_rows().unwrap(), 1);
        s.save_session_state(&[], 0, &[], &[]).unwrap();
        assert_eq!(s.backup_session_rows().unwrap(), 0);
        let kept: i64 =
            s.conn.query_row("SELECT COUNT(*) FROM session_tabs_backup", [], |r| r.get(0)).unwrap();
        let kept_groups: i64 =
            s.conn.query_row("SELECT COUNT(*) FROM session_groups_backup", [], |r| r.get(0)).unwrap();
        assert_eq!((kept, kept_groups), (1, 1));
    }

    /// Groups without any tab (what a kill right after creating them leaves) are listed; a
    /// later save with no groups clears them.
    #[test]
    fn groups_without_tabs_are_kept() {
        let s = store();
        let groups = vec![group(1, "A", "blue", false, 0, ""), group(2, "B", "red", true, 1, "star")];
        s.save_session_state(&[], 0, &groups, &[]).unwrap();
        assert!(s.session().unwrap().0.is_empty());
        assert_eq!(s.session_groups().unwrap(), groups);
        s.save_session_state(&[], 0, &[], &[]).unwrap();
        assert!(s.session_groups().unwrap().is_empty());
    }

    /// The combined save is atomic: a failing write rolls back groups and tabs together.
    #[test]
    fn a_failed_session_save_changes_nothing() {
        let s = store();
        let groups = vec![group(1, "A", "blue", false, 0, "")];
        let tabs = vec![tab("https://old/", Some(1), true)];
        s.save_session_state(&tabs, 0, &groups, &[]).unwrap();
        // Two groups with one id: the second insert fails after other rows were written.
        let bad = vec![group(5, "X", "blue", false, 0, ""), group(5, "Y", "blue", false, 1, "")];
        assert!(s.save_session_state(&[tab("https://new/", Some(5), true)], 0, &bad, &[]).is_err());
        assert_eq!(s.session().unwrap(), (tabs, 0));
        assert_eq!(s.session_groups().unwrap(), groups);
    }

    #[test]
    fn notes_save_update_and_vanish_when_emptied() {
        let s = store();
        assert_eq!(s.note(1).unwrap(), None);
        s.set_note(1, "Shopping", "milk\neggs", NOW).unwrap();
        let n = s.note(1).unwrap().unwrap();
        assert_eq!((n.title.as_str(), n.body.as_str(), n.updated), ("Shopping", "milk\neggs", NOW));
        s.set_note(1, "Shopping", "milk\neggs\nbread", NOW + 5).unwrap();
        let n = s.note(1).unwrap().unwrap();
        assert_eq!((n.body.as_str(), n.updated), ("milk\neggs\nbread", NOW + 5));
        assert_eq!(s.note(2).unwrap(), None, "notes are kept by id");
        s.set_note(1, " ", "\n", NOW + 9).unwrap();
        assert_eq!(s.note(1).unwrap(), None);
    }

    /// A profile from before notes (schema 19) opens, gains the table and loses nothing.
    #[test]
    fn notes_migrate_onto_an_older_profile() {
        let conn = Connection::open_in_memory().unwrap();
        for migration in &MIGRATIONS[..19] {
            conn.execute_batch(migration).unwrap();
        }
        conn.pragma_update(None, "user_version", 19).unwrap();
        conn.execute_batch("INSERT INTO meta (key, value) VALUES ('keep', 'me');").unwrap();
        let s = Store::init(conn).unwrap();
        assert_eq!(s.meta("keep").unwrap().as_deref(), Some("me"));
        s.set_note(1, "", "hello", NOW).unwrap();
        assert_eq!(s.note(1).unwrap().unwrap().body, "hello");
    }

    /// Groups saved before they had icons (schema 17) keep everything and get the default icon.
    #[test]
    fn group_icons_migrate_without_loss() {
        let conn = Connection::open_in_memory().unwrap();
        for migration in &MIGRATIONS[..17] {
            conn.execute_batch(migration).unwrap();
        }
        conn.pragma_update(None, "user_version", 17).unwrap();
        conn.execute_batch(
            "INSERT INTO session_groups (id, name, color, collapsed, position) VALUES
                (4, 'Uni', 'purple', 0, 0), (2, 'Work', 'green', 1, 1);",
        )
        .unwrap();
        let s = Store::init(conn).unwrap();
        let groups = s.session_groups().unwrap();
        let names: Vec<&str> = groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["Uni", "Work"]);
        assert_eq!((groups[0].id, groups[0].color.as_str(), groups[1].collapsed), (4, "purple", true));
        assert!(groups.iter().all(|g| g.icon.is_empty()));
        let mut changed = groups.clone();
        changed[0].icon = "graduation-cap".into();
        s.save_session_groups(&changed).unwrap();
        assert_eq!(s.session_groups().unwrap(), changed);
    }

    /// A profile from before tab sets (schema 16: groups were runs of tabs, pinned tabs a count
    /// in `meta`) keeps every tab, group and pin when it is opened.
    #[test]
    fn tab_groups_migrate_to_tab_sets_without_loss() {
        let conn = Connection::open_in_memory().unwrap();
        for migration in &MIGRATIONS[..16] {
            conn.execute_batch(migration).unwrap();
        }
        conn.pragma_update(None, "user_version", 16).unwrap();
        conn.execute_batch(
            "INSERT INTO meta (key, value) VALUES ('session_pinned_tabs', '1');
             INSERT INTO session_groups (id, name, color, collapsed) VALUES
                (3, 'Trip', 'orange', 1), (1, 'Work', 'green', 0);
             INSERT INTO session_tabs (position, url, title, active, last_viewed, group_id) VALUES
                (0, 'https://pinned/', 'Pinned', 0, 10, NULL),
                (1, 'https://loose/', 'Loose', 0, 11, NULL),
                (2, 'https://work-a/', 'Work A', 0, 12, 1),
                (3, 'https://work-b/', 'Work B', 1, 13, 1),
                (4, 'https://trip/', 'Trip', 0, 14, 3);",
        )
        .unwrap();
        let s = Store::init(conn).unwrap();
        let (tabs, active) = s.session().unwrap();
        let urls: Vec<&str> = tabs.iter().map(|t| t.url.as_str()).collect();
        assert_eq!(
            urls,
            ["https://pinned/", "https://loose/", "https://work-a/", "https://work-b/", "https://trip/"]
        );
        assert_eq!(active, 3);
        let groups: Vec<Option<u32>> = tabs.iter().map(|t| t.group).collect();
        assert_eq!(groups, [None, None, Some(1), Some(1), Some(3)]);
        let pinned: Vec<bool> = tabs.iter().map(|t| t.pinned).collect();
        assert_eq!(pinned, [true, false, false, false, false]);
        // The active tab is its set's selected one; the other sets have none saved yet.
        let set_active: Vec<bool> = tabs.iter().map(|t| t.set_active).collect();
        assert_eq!(set_active, [false, false, false, true, false]);
        assert_eq!(tabs[4].title, "Trip");
        assert_eq!(tabs[2].last_viewed, 12);
        let groups = s.session_groups().unwrap();
        assert_eq!(
            groups,
            [
                SessionGroup {
                    id: 1,
                    name: "Work".into(),
                    color: "green".into(),
                    collapsed: false,
                    position: 1,
                    icon: String::new(),
                },
                SessionGroup {
                    id: 3,
                    name: "Trip".into(),
                    color: "orange".into(),
                    collapsed: true,
                    position: 3,
                    icon: String::new(),
                },
            ]
        );
        // The count moved into the tabs.
        assert_eq!(s.meta("session_pinned_tabs").unwrap(), None);
    }

    #[test]
    fn download_notes_are_kept_per_entry() {
        let s = store();
        let d = StoredDownload {
            id: 0,
            url: "https://a.example/v".into(),
            path: String::new(),
            file_name: "v".into(),
            mime_type: String::new(),
            size: 0,
            state: "failed".into(),
            finished: 1,
        };
        let a = s.add_download(&d).unwrap();
        let b = s.add_download(&d).unwrap();
        s.set_download_note(a, "Protected content").unwrap();
        let notes = s.download_notes().unwrap();
        assert_eq!(notes.get(&a).map(String::as_str), Some("Protected content"));
        assert!(!notes.contains_key(&b));
        s.remove_download(a).unwrap();
        assert!(s.download_notes().unwrap().is_empty());
    }

    #[test]
    fn downloads_list() {
        let s = store();
        let d = |name: &str, finished: i64| StoredDownload {
            id: 0,
            url: format!("https://a.example/{name}"),
            path: format!("/tmp/{name}"),
            file_name: name.into(),
            mime_type: "application/zip".into(),
            size: 10,
            state: "complete".into(),
            finished,
        };
        let a = s.add_download(&d("a.zip", 100)).unwrap();
        s.add_download(&d("b.zip", 200)).unwrap();
        let list = s.downloads(10).unwrap();
        assert_eq!(list.iter().map(|x| x.file_name.as_str()).collect::<Vec<_>>(), ["b.zip", "a.zip"]);
        s.remove_download(a).unwrap();
        assert_eq!(s.downloads(10).unwrap().len(), 1);
        s.clear_downloads_before(i64::MAX).unwrap();
        assert!(s.downloads(10).unwrap().is_empty());
    }

    #[test]
    fn selected_history_is_deleted_in_one_go() {
        let s = store();
        for i in 0..6 {
            s.record_visit(&format!("https://site{i}.example/"), "T", NOW - i).unwrap();
        }
        let gone = ["https://site1.example/".to_owned(), "https://site4.example/".to_owned()];
        assert_eq!(s.delete_history_urls(&gone).unwrap(), 2);
        // An unknown address is no error; the visits left with their entries.
        assert_eq!(s.delete_history_urls(&["https://nope.example/".to_owned()]).unwrap(), 0);
        let left: Vec<String> = s.recent_history(10).unwrap().into_iter().map(|e| e.url).collect();
        assert_eq!(left.len(), 4);
        assert!(!left.iter().any(|u| gone.contains(u)));
        let visits: i64 = s.conn.query_row("SELECT COUNT(*) FROM visits", [], |r| r.get(0)).unwrap();
        assert_eq!(visits, 4);
    }

    #[test]
    fn history_search_lists_matches_newest_first_up_to_the_limit() {
        let s = store();
        for i in 0..10 {
            s.record_visit(&format!("https://rust{i}.example/"), "Rust page", NOW - i * 10).unwrap();
            s.record_visit(&format!("https://other{i}.example/"), "Else", NOW - i * 10 - 1).unwrap();
        }
        let found = s.search_history_recent("rust page", 4).unwrap();
        assert_eq!(found.len(), 4);
        assert!(found.windows(2).all(|w| w[0].last_visit > w[1].last_visit));
        assert!(found.iter().all(|e| e.url.contains("rust")));
        // Every word has to match, `%` is no wildcard, and an empty query is the recent list.
        assert!(s.search_history_recent("rust else", 10).unwrap().is_empty());
        assert!(s.search_history_recent("%", 10).unwrap().is_empty());
        assert_eq!(s.search_history_recent("  ", 5).unwrap().len(), 5);
    }

    #[test]
    fn selected_downloads_leave_the_list() {
        let s = store();
        let d = |name: &str| StoredDownload {
            id: 0,
            url: format!("https://a.example/{name}"),
            path: format!("/tmp/{name}"),
            file_name: name.into(),
            mime_type: String::new(),
            size: 1,
            state: "complete".into(),
            finished: 100,
        };
        let ids: Vec<i64> = ["a", "b", "c"].iter().map(|n| s.add_download(&d(n)).unwrap()).collect();
        assert_eq!(s.remove_downloads(&[ids[0], ids[2], 9_999]).unwrap(), 2);
        assert_eq!(s.downloads(10).unwrap().len(), 1);
    }

    #[test]
    fn hosts_since() {
        let s = store();
        s.record_visit("https://www.News.example/a?b", "", 100).unwrap();
        s.record_visit("http://other.org:8080/", "", 50).unwrap();
        assert_eq!(s.hosts_visited_since(60).unwrap(), ["news.example"]);
        assert_eq!(s.hosts_visited_since(0).unwrap().len(), 2);
    }

    #[test]
    fn site_settings() {
        let s = store();
        s.set_site_setting("a.com", "shields", Some("off")).unwrap();
        s.set_site_setting("b.com", "shields", Some("aggressive")).unwrap();
        s.set_site_setting("a.com", "shields", Some("standard")).unwrap();
        s.set_site_setting("a.com", "zoom", Some("1")).unwrap();
        let mut all = s.site_settings("shields").unwrap();
        all.sort();
        assert_eq!(all, [("a.com".into(), "standard".into()), ("b.com".into(), "aggressive".into())]);
        s.set_site_setting("b.com", "shields", None).unwrap();
        assert_eq!(s.site_settings("shields").unwrap().len(), 1);
    }

    #[test]
    fn site_settings_by_key_prefix_and_clearing() {
        let s = store();
        s.set_site_setting("a.com", "content.javascript", Some("block")).unwrap();
        s.set_site_setting("a.com", "content.images", Some("block")).unwrap();
        s.set_site_setting("b.com", "content.javascript", Some("allow")).unwrap();
        s.set_site_setting("b.com", "zoom", Some("1")).unwrap();
        let all = s.site_settings_prefixed("content.").unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0], ("a.com".into(), "content.images".into(), "block".into()));
        s.clear_site_settings("a.com", &["content.javascript", "content.images"]).unwrap();
        assert_eq!(s.site_settings_prefixed("content.").unwrap().len(), 1);
        assert_eq!(s.site_settings("zoom").unwrap().len(), 1);
    }

    #[test]
    fn extensions_are_listed_toggled_and_removed() {
        let s = Store::in_memory().unwrap();
        let row = |id: &str, installed| ExtensionRow {
            id: id.into(),
            dir: format!("/p/{id}"),
            enabled: true,
            source: "/src".into(),
            installed,
        };
        s.upsert_extension(&row("b", 2)).unwrap();
        s.upsert_extension(&row("a", 1)).unwrap();
        s.set_extension_enabled("a", false).unwrap();
        // Installing the same id again replaces the folder but keeps the switch.
        let mut again = row("a", 3);
        again.dir = "/new".into();
        s.upsert_extension(&again).unwrap();
        let all = s.extensions().unwrap();
        assert_eq!(all.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["b", "a"]);
        assert!(!all[1].enabled);
        assert_eq!(all[1].dir, "/new");
        s.remove_extension("b").unwrap();
        assert_eq!(s.extensions().unwrap().len(), 1);
    }

    #[test]
    fn site_permissions_are_remembered_per_origin_and_kind() {
        let s = store();
        s.set_site_permission("https://a.com", "microphone", Some(true), NOW).unwrap();
        s.set_site_permission("https://a.com", "camera", Some(false), NOW).unwrap();
        s.set_site_permission("https://b.com", "notifications", Some(true), NOW).unwrap();
        // A new decision replaces the old one.
        s.set_site_permission("https://a.com", "microphone", Some(false), NOW + 1).unwrap();
        let all = s.site_permissions().unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(
            all[1],
            SitePermission {
                origin: "https://a.com".into(),
                kind: "microphone".into(),
                allowed: false,
                decided: NOW + 1
            }
        );
        s.set_site_permission("https://a.com", "camera", None, NOW).unwrap();
        assert_eq!(s.site_permissions().unwrap().len(), 2);
        s.clear_site_permissions().unwrap();
        assert!(s.site_permissions().unwrap().is_empty());
    }

    #[test]
    fn registrable_domains() {
        let d = |u: &str| registrable_domain(u);
        assert_eq!(d("https://github.com/").as_deref(), Some("github.com"));
        assert_eq!(d("https://test.github.com/a").as_deref(), Some("github.com"));
        assert_eq!(d("https://gist.github.com/x/y?z#w").as_deref(), Some("github.com"));
        assert_eq!(d("http://WWW.GitHub.com:8080/").as_deref(), Some("github.com"));
        assert_eq!(d("https://news.bbc.co.uk/x").as_deref(), Some("bbc.co.uk"));
        assert_eq!(d("https://bbc.co.uk").as_deref(), Some("bbc.co.uk"));
        assert_eq!(d("https://user.github.io/").as_deref(), Some("user.github.io"));
        assert_eq!(d("http://192.168.0.1:3000/x").as_deref(), Some("192.168.0.1"));
        assert_eq!(d("http://[::1]:8080/x").as_deref(), Some("[::1]"));
        assert_eq!(d("http://localhost:3000/").as_deref(), Some("localhost"));
        assert_eq!(d("https://u:p@sub.example.org/").as_deref(), Some("example.org"));
        assert_eq!(d("axion://home/"), None);
        assert_eq!(d("about:blank"), None);
        assert_eq!(d("file:///tmp/x.html"), None);
    }

    #[test]
    fn top_sites_by_domain() {
        let s = store();
        for _ in 0..3 {
            s.record_visit("https://www.rust-lang.org/learn", "Learn", NOW).unwrap();
        }
        s.record_visit("https://rust-lang.org/", "Rust", NOW).unwrap();
        s.record_visit("https://docs.example/", "Docs", NOW - 100 * DAY).unwrap();
        s.record_visit("file:///tmp/x.html", "", NOW).unwrap();
        let top = s.top_sites(10, NOW, 90).unwrap();
        let hosts: Vec<&str> = top.iter().map(|t| t.host.as_str()).collect();
        assert_eq!(hosts, ["rust-lang.org"], "visits outside the window don't count");
        assert_eq!(top[0].url, "https://www.rust-lang.org/", "the root of the most visited variant");
        assert_eq!(top[0].title, "rust-lang.org");
        assert_eq!(top[0].visits, 4);
        assert_eq!(s.top_sites(10, NOW, 365).unwrap().len(), 2);
        assert_eq!(site_host("HTTP://user@WWW.A.example:80/x").as_deref(), Some("a.example:80"));
        assert_eq!(site_host("axion://home/"), None);
    }

    #[test]
    fn subdomains_add_up_and_rank_by_visits() {
        let s = store();
        // github.com: spread over hosts and pages, 6 visits in total.
        for url in ["https://github.com/a", "https://test.github.com/b", "https://gist.github.com/c/d"] {
            s.record_visit(url, "t", NOW).unwrap();
            s.record_visit(url, "t", NOW - DAY).unwrap();
        }
        // youtube.com: 4 visits on one page; docs.example: 5, but two months ago (weighs less).
        for _ in 0..4 {
            s.record_visit("https://www.youtube.com/watch?v=1", "V", NOW).unwrap();
        }
        for _ in 0..5 {
            s.record_visit("https://docs.example/", "D", NOW - 60 * DAY).unwrap();
        }
        // Not web pages, and a lone newest visit doesn't beat many.
        s.record_visit("about:blank", "", NOW).unwrap();
        s.record_visit("https://new.example/", "N", NOW).unwrap();
        let top = s.top_sites(5, NOW, 90).unwrap();
        let hosts: Vec<&str> = top.iter().map(|t| t.host.as_str()).collect();
        assert_eq!(hosts, ["github.com", "youtube.com", "docs.example", "new.example"]);
        assert_eq!(top[0].url, "https://github.com/", "the domain's root, never a subdomain page");
        assert_eq!(top[0].visits, 6);
        assert_eq!(s.top_sites(2, NOW, 90).unwrap().len(), 2);
    }

    #[test]
    fn pinned_and_hidden_top_sites() {
        let s = store();
        s.pin_top_site("b.example", "https://b.example/", "B").unwrap();
        s.pin_top_site("a.example", "https://a.example/", "A").unwrap();
        s.pin_top_site("b.example", "https://b.example/x", "B2").unwrap();
        s.hide_top_site("c.example").unwrap();
        let all = s.top_site_overrides().unwrap();
        let pinned: Vec<(&str, &str)> =
            all.iter().filter(|o| !o.hidden).map(|o| (o.host.as_str(), o.title.as_str())).collect();
        assert_eq!(pinned, [("b.example", "B2"), ("a.example", "A")], "editing keeps the place");
        s.hide_top_site("a.example").unwrap();
        assert_eq!(s.top_site_overrides().unwrap().iter().filter(|o| o.hidden).count(), 2);
        s.unpin_top_site("b.example").unwrap();
        s.restore_hidden_top_sites().unwrap();
        assert!(s.top_site_overrides().unwrap().is_empty());
        s.record_visit("axion://home/", "Start", NOW).unwrap();
        assert!(s.recent_history(5).unwrap().is_empty(), "Axion's own pages stay out of history");
    }

    #[test]
    fn top_site_overrides_work_per_domain() {
        let s = store();
        s.pin_top_site("gist.github.com", "https://github.com/", "GH").unwrap();
        s.hide_top_site("www.youtube.com").unwrap();
        s.hide_top_site("m.youtube.com").unwrap();
        let all = s.top_site_overrides().unwrap();
        assert_eq!(all.len(), 2);
        assert!(all.iter().any(|o| o.host == "github.com" && !o.hidden));
        s.unpin_top_site("test.github.com").unwrap();
        assert_eq!(s.top_site_overrides().unwrap().len(), 1);
    }

    #[test]
    fn old_per_host_overrides_move_to_their_domain() {
        let s = store();
        for (host, url, title, pos, hidden) in [
            ("gist.github.com", "https://gist.github.com/", "Gist", 0, 0),
            ("github.com", "https://github.com/", "GH", 1, 0),
            ("test.youtube.com", "", "", 0, 1),
            ("localhost:3000", "http://localhost:3000/", "Dev", 2, 0),
        ] {
            s.conn
                .execute(
                    "INSERT INTO top_sites (host, url, title, position, hidden) VALUES (?1,?2,?3,?4,?5)",
                    params![host, url, title, pos, hidden],
                )
                .unwrap();
        }
        s.migrate_top_sites_to_domains().unwrap();
        let all = s.top_site_overrides().unwrap();
        let rows: Vec<(&str, bool)> = all.iter().map(|o| (o.host.as_str(), o.hidden)).collect();
        assert_eq!(rows, [("youtube.com", true), ("github.com", false), ("localhost", false)]);
        assert_eq!(all[1].title, "GH", "an existing pin of the domain is kept");
    }

    fn new_item(url: &str, media: Option<&str>) -> NewPlaylistItem {
        NewPlaylistItem {
            list: "Play Later".into(),
            title: "A video".into(),
            page_url: url.into(),
            media_url: media.map(str::to_owned),
            dl_state: dl::NONE.into(),
            ..Default::default()
        }
    }

    #[test]
    fn playlist_adds_once_and_newest_first() {
        let s = store();
        let (a, created) = s.add_playlist_item(&new_item("https://a/", Some("https://a/v.mp4")), 10).unwrap();
        assert!(created);
        // The same file again, from another page: the same entry.
        let (again, created) =
            s.add_playlist_item(&new_item("https://b/", Some("https://a/v.mp4")), 11).unwrap();
        assert_eq!((again, created), (a, false));
        // A stream is told apart by its page.
        let (b, _) = s.add_playlist_item(&new_item("https://s/1", None), 12).unwrap();
        let (c, _) = s.add_playlist_item(&new_item("https://s/2", None), 13).unwrap();
        assert_eq!(s.add_playlist_item(&new_item("https://s/1", None), 14).unwrap(), (b, false));
        let ids: Vec<i64> = s.playlist_items("Play Later").unwrap().iter().map(|i| i.id).collect();
        assert_eq!(ids, [c, b, a]);
        assert_eq!(s.playlist_len().unwrap(), 3);
        assert_eq!(s.playlist_lists().unwrap(), ["Play Later"]);
        s.remove_playlist_item(b).unwrap();
        assert!(s.playlist_item(b).unwrap().is_none());
    }

    #[test]
    fn playlist_position_and_last_played_survive_reopening() {
        let dir = std::env::temp_dir().join(format!("axion-store-pos-{}", std::process::id()));
        let path = dir.join("axion.sqlite");
        let (a, b);
        {
            let s = Store::open(&path).unwrap();
            a = s.add_playlist_item(&new_item("https://a/", Some("https://a/1.mp4")), 1).unwrap().0;
            b = s.add_playlist_item(&new_item("https://b/", Some("https://b/2.mp4")), 2).unwrap().0;
            assert_eq!(s.playlist_item(a).unwrap().unwrap().played_at, 0);
            s.mark_playlist_played(a, 100).unwrap();
            s.set_playlist_progress(a, 61.25, false).unwrap();
            s.mark_playlist_played(b, 200).unwrap();
            s.set_playlist_progress(b, 0.0, true).unwrap();
            // The latest save wins.
            s.set_playlist_progress(a, 75.5, false).unwrap();
            s.set_playlist_order(&[a, b]).unwrap();
        }
        let s = Store::open(&path).unwrap();
        let item = s.playlist_item(a).unwrap().unwrap();
        assert_eq!((item.position, item.watched, item.played_at), (75.5, false, 100));
        let item = s.playlist_item(b).unwrap().unwrap();
        assert_eq!((item.position, item.watched, item.played_at), (0.0, true, 200));
        let ids: Vec<i64> = s.playlist_items("Play Later").unwrap().iter().map(|i| i.id).collect();
        assert_eq!(ids, [a, b], "the manual order is kept");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn playlist_progress_download_and_order() {
        let s = store();
        let (a, _) = s.add_playlist_item(&new_item("https://a/", Some("https://a/1.mp4")), 1).unwrap();
        let (b, _) = s.add_playlist_item(&new_item("https://b/", Some("https://b/2.mp4")), 2).unwrap();
        s.set_playlist_progress(a, 42.5, true).unwrap();
        s.set_playlist_download(a, dl::DONE, "/tmp/x.mp4", 1234, "").unwrap();
        s.set_playlist_thumbnail(a, "/tmp/x.png").unwrap();
        s.set_playlist_duration(a, 99.0).unwrap();
        let item = s.playlist_item(a).unwrap().unwrap();
        assert_eq!((item.position, item.watched, item.dl_size, item.duration), (42.5, true, 1234, 99.0));
        assert_eq!((item.dl_state.as_str(), item.dl_path.as_str()), ("done", "/tmp/x.mp4"));
        assert_eq!(item.thumbnail, "/tmp/x.png");
        assert_eq!(item.source, "");
        s.set_playlist_source(a, r#"{"url":"https://a/1.m3u8","kind":"hls"}"#).unwrap();
        assert!(s.playlist_item(a).unwrap().unwrap().source.contains("m3u8"));
        // A stream without a file is the same item when its captured source is the same.
        let mut stream = new_item("https://s/p1", None);
        stream.source = "S1".into();
        let (c, created) = s.add_playlist_item(&stream, 5).unwrap();
        assert!(created);
        stream.page_url = "https://s/p2".into();
        assert_eq!(s.add_playlist_item(&stream, 6).unwrap(), (c, false));
        s.remove_playlist_item(c).unwrap();
        // b is on top; moving it down puts a first.
        s.move_playlist_item(b, false).unwrap();
        let ids: Vec<i64> = s.playlist_items("Play Later").unwrap().iter().map(|i| i.id).collect();
        assert_eq!(ids, [a, b]);
        s.move_playlist_item(b, false).unwrap();
        s.move_playlist_item(a, true).unwrap();
        let ids: Vec<i64> = s.playlist_items("Play Later").unwrap().iter().map(|i| i.id).collect();
        assert_eq!(ids, [a, b]);
        s.rename_playlist("Play Later", "Weekend").unwrap();
        assert_eq!(s.playlist_items("Weekend").unwrap().len(), 2);
        assert!(s.playlist_items("Play Later").unwrap().is_empty());
    }

    #[test]
    fn imported_bookmarks_keep_their_folders_and_skip_known_urls() {
        let s = Store::in_memory().unwrap();
        s.add_bookmark("https://mine.example/", "Mine", NOW).unwrap();
        let item = |url: &str, folder: &str, created| NewBookmark {
            url: url.into(),
            title: "t".into(),
            folder_path: folder.into(),
            created,
        };
        let counts = s
            .import_bookmarks(
                &[
                    item("https://mine.example/", "", 5),
                    item("https://a.example/", "", 5),
                    item("https://b.example/", "Dev / Rust", 0),
                    item("https://b.example/", "Other", 0),
                    item("", "", 0),
                ],
                NOW,
            )
            .unwrap();
        assert_eq!(counts, ImportCounts { added: 2, existing: 2, skipped: 1 });
        let all = s.bookmarks().unwrap();
        assert_eq!(all.len(), 3);
        let b = all.iter().find(|b| b.url == "https://b.example/").unwrap();
        assert_eq!(b.folder_path, "Dev / Rust");
        assert!(b.position > all.iter().find(|b| b.url == "https://mine.example/").unwrap().position);
        assert!(all.iter().filter(|b| b.folder_path.is_empty()).count() == 2);
    }

    #[test]
    fn imported_history_is_kept_beside_own_visits() {
        let s = Store::in_memory().unwrap();
        s.record_visit("https://mine.example/", "Mine", NOW).unwrap();
        let item =
            |url: &str, at| NewHistory { url: url.into(), title: "t".into(), visit_count: 0, last_visit: at };
        let counts = s
            .import_history(&[
                item("https://mine.example/", NOW - 9),
                item("https://old.example/", NOW - 100),
                item("about:blank", NOW),
                item("https://no-time.example/", 0),
            ])
            .unwrap();
        assert_eq!(counts, ImportCounts { added: 1, existing: 1, skipped: 2 });
        let history = s.recent_history(10).unwrap();
        assert_eq!(history.len(), 2);
        let old = history.iter().find(|h| h.url == "https://old.example/").unwrap();
        // A zero visit count from a damaged source still counts as one visit.
        assert_eq!((old.visit_count, old.last_visit), (1, NOW - 100));
    }

    #[test]
    fn reopening_keeps_data() {
        let dir = std::env::temp_dir().join(format!("axion-store-test-{}", std::process::id()));
        let path = dir.join("axion.sqlite");
        {
            let s = Store::open(&path).unwrap();
            s.record_visit("https://keep.example/", "Keep", NOW).unwrap();
        }
        let s = Store::open(&path).unwrap();
        assert_eq!(s.recent_history(1).unwrap()[0].title, "Keep");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

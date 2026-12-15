//! Keeping a [`SearchIndex`] in step with the database file, from a connection of its own.
//!
//! SQLite counts commits of *other* connections (`PRAGMA data_version`): when the number did
//! not change since the last sync, nothing is read. When it did, history is brought up to
//! date by its `last_visit` index (new and re-visited pages, title changes of the latest
//! pages) and checked by count (deleted or imported old rows make the counts differ: history
//! is read again then); the small tables (bookmarks, downloads, playlist, reading list) are read again only
//! when their fingerprint (row count, newest id, text length) changed.

use rusqlite::params;

use super::{Entry, SearchIndex, Source};
use crate::{Result, Store};

/// Pages whose title may have been set after their last visit were seen this recently.
const TITLE_OVERLAP_SECONDS: i64 = 3600;
/// The download list kept in the index.
const MAX_DOWNLOADS: usize = 5000;
/// The reading list kept in the index.
const MAX_READING_ITEMS: usize = 5000;

/// What the index knows of the database.
#[derive(Default)]
pub struct Syncer {
    version: Option<i64>,
    history_mark: i64,
    fingerprints: [Option<(i64, i64, i64)>; 4],
}

fn history_entry(r: &rusqlite::Row<'_>) -> rusqlite::Result<Entry> {
    let url: String = r.get(0)?;
    let mut e = Entry::new(Source::History, url.clone(), r.get::<_, String>(1)?, url);
    e.visits = r.get::<_, i64>(2)?.clamp(0, i64::from(u32::MAX)) as u32;
    e.last_visit = r.get(3)?;
    Ok(e)
}

impl Store {
    /// A number that changes whenever another connection committed to the file.
    pub fn data_version(&self) -> Result<i64> {
        Ok(self.conn.pragma_query_value(None, "data_version", |r| r.get(0))?)
    }

    /// How many pages the history holds.
    pub fn history_count(&self) -> Result<usize> {
        let n: i64 = self.conn.query_row("SELECT count(*) FROM urls", [], |r| r.get(0))?;
        Ok(n.max(0) as usize)
    }

    fn fingerprint(&self, sql: &str) -> Result<(i64, i64, i64)> {
        Ok(self.conn.query_row(sql, [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?)
    }
}

impl Syncer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Brings `index` up to date; returns whether the database had changed.
    pub fn sync(&mut self, store: &Store, index: &mut SearchIndex) -> Result<bool> {
        let version = store.data_version()?;
        if self.version == Some(version) {
            return Ok(false);
        }
        let first = self.version.is_none();
        self.version = Some(version);
        self.sync_history(store, index, first)?;
        self.sync_small(store, index)?;
        Ok(true)
    }

    fn sync_history(&mut self, store: &Store, index: &mut SearchIndex, all: bool) -> Result<()> {
        let since = if all { i64::MIN } else { self.history_mark.saturating_sub(TITLE_OVERLAP_SECONDS) };
        self.load_history(store, index, since)?;
        if !all && store.history_count()? != index.len(Source::History) {
            // Deleted pages, or older pages that were imported: start over.
            index.clear(Source::History);
            self.load_history(store, index, i64::MIN)?;
        }
        Ok(())
    }

    fn load_history(&mut self, store: &Store, index: &mut SearchIndex, since: i64) -> Result<()> {
        let mut stmt = store
            .conn
            .prepare_cached("SELECT url, title, visit_count, last_visit FROM urls WHERE last_visit >= ?1")?;
        let rows = stmt.query_map(params![since], history_entry)?;
        for row in rows {
            let entry = row?;
            self.history_mark = self.history_mark.max(entry.last_visit);
            index.upsert(entry);
        }
        Ok(())
    }

    fn sync_small(&mut self, store: &Store, index: &mut SearchIndex) -> Result<()> {
        let bookmarks = store.fingerprint(
            "SELECT count(*), coalesce(max(id), 0), coalesce(sum(length(title) + length(url) + length(folder_path)), 0) FROM bookmarks",
        )?;
        if self.fingerprints[0] != Some(bookmarks) {
            self.fingerprints[0] = Some(bookmarks);
            let entries = store.bookmarks()?.into_iter().map(|b| {
                let title = if b.title.is_empty() { b.url.clone() } else { b.title };
                let mut e = Entry::new(Source::Bookmark, b.id.to_string(), title, b.url);
                e.detail = b.folder_path;
                e.tag = b.id;
                e
            });
            index.replace(Source::Bookmark, entries);
        }
        let downloads = store.fingerprint(
            "SELECT count(*), coalesce(max(id), 0), coalesce(sum(length(file_name) + length(url)), 0) FROM downloads",
        )?;
        if self.fingerprints[1] != Some(downloads) {
            self.fingerprints[1] = Some(downloads);
            let entries =
                store.downloads(MAX_DOWNLOADS)?.into_iter().filter(|d| d.state == "complete").map(|d| {
                    let mut e = Entry::new(
                        Source::Download,
                        d.id.to_string(),
                        d.file_name,
                        format!("file://{}", d.path),
                    );
                    e.detail = d.mime_type;
                    e.last_visit = d.finished;
                    e.tag = d.id;
                    e
                });
            index.replace(Source::Download, entries);
        }
        let playlist = store.fingerprint(
            "SELECT count(*), coalesce(max(id), 0), coalesce(sum(length(title) + length(page_url) + length(list)), 0) FROM playlist",
        )?;
        if self.fingerprints[2] != Some(playlist) {
            self.fingerprints[2] = Some(playlist);
            let mut entries = Vec::new();
            for list in store.playlist_lists()? {
                for item in store.playlist_items(&list)? {
                    let title = if item.title.is_empty() { item.page_url.clone() } else { item.title };
                    let mut e = Entry::new(Source::Playlist, item.id.to_string(), title, item.page_url);
                    e.detail = item.list;
                    e.last_visit = item.added_at;
                    e.tag = item.id;
                    entries.push(e);
                }
            }
            index.replace(Source::Playlist, entries);
        }
        let reading = store.fingerprint(
            "SELECT count(*), coalesce(max(id), 0), coalesce(sum(length(title) + length(url)), 0) FROM reading_list",
        )?;
        if self.fingerprints[3] != Some(reading) {
            self.fingerprints[3] = Some(reading);
            let entries = store
                .reading_list(crate::ReadingFilter::All, "", MAX_READING_ITEMS)?
                .into_iter()
                .map(|item| {
                    let title = if item.title.is_empty() { item.url.clone() } else { item.title };
                    let mut e = Entry::new(Source::ReadingList, item.id.to_string(), title, item.url);
                    e.last_visit = item.added_at;
                    e.tag = item.id;
                    e
                });
            index.replace(Source::ReadingList, entries);
        }
        Ok(())
    }
}

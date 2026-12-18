//! Bookmark folders, moving and editing bookmarks, the Netscape HTML import and export, and the
//! History panel's day list and deletions, for the Apple apps' Bookmarks and History screens.
//! The same tables and rules as the desktop browser's bookmark manager and History sheet
//! (`axion-store`, `axion-import`); the schema is not changed here.

use axion_import::{Imported, Limits};
use axion_store::{FOLDER_SEPARATOR, clean_folder_name, clean_folder_path};

use crate::{FfiError, HistoryRecord, Profile, history_records, lock, now};

/// What an import of a bookmarks file did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct BookmarkImportCounts {
    pub added: u32,
    /// Bookmarks whose address was bookmarked already (left as they are).
    pub existing: u32,
    /// Pages of the file's reading list that were added (only Axion's own JSON file has some).
    pub reading_added: u32,
}

fn invalid(message: &str) -> FfiError {
    FfiError::InvalidInput { message: message.to_owned() }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// `parent / name` (just the name for an empty parent), or an error for an unusable name.
fn child_path(parent: &str, name: &str) -> Result<String, FfiError> {
    let name = clean_folder_name(name);
    if name.is_empty() {
        return Err(invalid("the folder name is empty"));
    }
    let parent = clean_folder_path(parent);
    Ok(if parent.is_empty() { name } else { format!("{parent}{FOLDER_SEPARATOR}{name}") })
}

#[uniffi::export]
impl Profile {
    /// Every bookmark folder as a path ("Dev / Rust"), parents included, sorted. The top level
    /// (the bookmarks bar; "Favourites" on the Apple apps, the folder the start page shows) is
    /// not in the list.
    pub fn bookmark_folders(&self) -> Result<Vec<String>, FfiError> {
        Ok(lock(&self.store).bookmark_folders()?)
    }

    /// Makes the folder `name` inside `parent` (empty: the top level) and returns its path. A
    /// folder that exists already is returned as it is.
    pub fn create_bookmark_folder(&self, parent: String, name: String) -> Result<String, FfiError> {
        let path = child_path(&parent, &name)?;
        lock(&self.store).create_bookmark_folder(&path)?;
        Ok(path)
    }

    /// Gives the folder `path` (and everything in it) a new name; returns its new path. A name
    /// that is taken merges the two folders.
    pub fn rename_bookmark_folder(&self, path: String, new_name: String) -> Result<String, FfiError> {
        let path = clean_folder_path(&path);
        let parent = path.rsplit_once(FOLDER_SEPARATOR).map_or("", |(parent, _)| parent);
        let to = child_path(parent, &new_name)?;
        if to == path {
            return Ok(to);
        }
        if !lock(&self.store).rename_bookmark_folder(&path, &to)? {
            return Err(invalid("the folder cannot be renamed"));
        }
        Ok(to)
    }

    /// Moves the folder `path` into the folder `parent` (empty: the top level) and returns its
    /// new path. A folder cannot go into itself or one of its own subfolders (an error).
    pub fn move_bookmark_folder(&self, path: String, parent: String) -> Result<String, FfiError> {
        let path = clean_folder_path(&path);
        let name = path.rsplit(FOLDER_SEPARATOR).next().unwrap_or_default().to_owned();
        let to = child_path(&parent, &name)?;
        if to == path {
            return Ok(to);
        }
        if !lock(&self.store).move_bookmark_folder(&path, &parent)? {
            return Err(invalid("a folder cannot be moved into itself"));
        }
        Ok(to)
    }

    /// Deletes the folder `path` with its subfolders and all their bookmarks; returns how many
    /// bookmarks went.
    pub fn delete_bookmark_folder(&self, path: String) -> Result<u32, FfiError> {
        Ok(count(lock(&self.store).delete_bookmark_folder(&path)?))
    }

    /// Puts the bookmark `id` into `folder` (empty: the top level), before the bookmark
    /// `before` when that one is in the same folder, else at the end. An unknown id is not an
    /// error.
    pub fn move_bookmark(&self, id: i64, folder: String, before: Option<i64>) -> Result<(), FfiError> {
        lock(&self.store).move_bookmark(id, &folder, before)?;
        Ok(())
    }

    /// Changes a bookmark's title, address and folder. An address another bookmark has is an
    /// error (the bookmark stays as it was).
    pub fn update_bookmark(
        &self,
        id: i64,
        title: String,
        url: String,
        folder: String,
    ) -> Result<(), FfiError> {
        let url = url.trim();
        if url.is_empty() || url.contains(char::is_whitespace) {
            return Err(invalid("the address is not usable"));
        }
        let store = lock(&self.store);
        if !store.update_bookmark(id, title.trim(), url, &clean_folder_path(&folder))? {
            return Err(invalid("the bookmark does not exist or the address is taken"));
        }
        Ok(())
    }

    /// Bookmarks a page in `folder` (empty: the top level, "Favourites") and returns its id. A
    /// page that is bookmarked already keeps its entry, which gets this title and folder. The
    /// folder is made when it does not exist.
    pub fn add_bookmark_in_folder(
        &self,
        url: String,
        title: String,
        folder: String,
    ) -> Result<i64, FfiError> {
        let url = url.trim();
        if url.is_empty() || url.contains(char::is_whitespace) {
            return Err(invalid("the address is not usable"));
        }
        let folder = clean_folder_path(&folder);
        let store = lock(&self.store);
        let id = match store.bookmark_for(url)? {
            Some(id) => id,
            None => store.add_bookmark(url, title.trim(), now())?,
        };
        store.update_bookmark(id, title.trim(), url, &folder)?;
        Ok(id)
    }

    /// Every bookmark as a Netscape bookmarks file (HTML), the format every browser imports.
    /// Top-level bookmarks go in the "Bookmarks Bar" folder.
    pub fn export_bookmarks_html(&self) -> Result<String, FfiError> {
        let bookmarks = lock(&self.store).export_bookmarks()?;
        let mut out = Vec::new();
        axion_import::write_bookmarks_html(&mut out, &bookmarks)
            .map_err(|e| FfiError::Store { message: e.to_string() })?;
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    /// Imports the text of a bookmarks file: Netscape HTML (Safari, Chrome, Firefox, Axion),
    /// Chromium JSON, Firefox's JSON backup or Axion's own JSON. Bookmarks already there (same
    /// address) are left alone.
    pub fn import_bookmarks_text(&self, text: String) -> Result<BookmarkImportCounts, FfiError> {
        let limits = Limits { favicons: false, ..Limits::default() };
        if text.len() as u64 > limits.max_text_bytes {
            return Err(invalid("the file is too large"));
        }
        let bookmarks = axion_import::parse_bookmarks(&text, &limits)
            .map_err(|e| FfiError::InvalidInput { message: e.to_string() })?;
        let data =
            Imported { bookmarks, reading_list: axion_import::reading_list_of(&text), ..Imported::default() };
        let report = axion_import::apply(&lock(&self.store), &data, now())
            .map_err(|e| FfiError::Store { message: e.to_string() })?;
        Ok(BookmarkImportCounts {
            added: count(report.bookmarks_added),
            existing: count(report.bookmarks_existing),
            reading_added: count(report.reading_added),
        })
    }

    /// The History panel's list: one entry per address and day (a page visited on several days
    /// is under each), newest first, at most `limit`, matching every word of `query` (all when
    /// empty). `utc_offset_seconds` is the time zone's offset from UTC, so that a day is the
    /// user's day; the entry's `last_visit` is the latest visit of that day.
    pub fn history_by_day(
        &self,
        query: String,
        limit: u32,
        utc_offset_seconds: i32,
    ) -> Result<Vec<HistoryRecord>, FfiError> {
        let offset = i64::from(utc_offset_seconds);
        let day_of = move |at: i64| (at + offset).div_euclid(86_400);
        Ok(history_records(lock(&self.store).history_by_day(&query, limit as usize, &day_of)?))
    }

    /// Removes one page from the history (its visits go too; an unknown address is not an
    /// error).
    pub fn delete_history_url(&self, url: String) -> Result<(), FfiError> {
        Ok(lock(&self.store).delete_history_url(&url)?)
    }

    /// Removes every page of a site from the history (`www.` does not matter); returns how
    /// many pages.
    pub fn delete_history_site(&self, host: String) -> Result<u32, FfiError> {
        Ok(count(lock(&self.store).delete_history_host(&host)?))
    }

    /// Removes the history visited at or after `since` (unix seconds; 0: everything). Pages
    /// that were also visited before stay.
    pub fn clear_history_since(&self, since: i64) -> Result<(), FfiError> {
        Ok(lock(&self.store).clear_history_since(since.max(0))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{profile, temp};

    #[test]
    fn folders_are_made_renamed_moved_and_deleted() {
        let dir = temp();
        let p = profile(&dir);
        assert_eq!(p.create_bookmark_folder(String::new(), " Dev/Tools ".into()).unwrap(), "Dev Tools");
        assert!(matches!(
            p.create_bookmark_folder(String::new(), " / ".into()),
            Err(FfiError::InvalidInput { .. })
        ));
        assert_eq!(p.create_bookmark_folder("Dev Tools".into(), "Rust".into()).unwrap(), "Dev Tools / Rust");
        assert_eq!(p.rename_bookmark_folder("Dev Tools".into(), "Code".into()).unwrap(), "Code");
        assert_eq!(p.bookmark_folders().unwrap(), ["Code", "Code / Rust"]);
        assert_eq!(p.create_bookmark_folder(String::new(), "Reading".into()).unwrap(), "Reading");
        assert_eq!(p.move_bookmark_folder("Code".into(), "Reading".into()).unwrap(), "Reading / Code");
        assert!(p.move_bookmark_folder("Reading".into(), "Reading / Code / Rust".into()).is_err());
        assert!(p.move_bookmark_folder("Reading".into(), "Reading".into()).is_err());
        assert_eq!(p.bookmark_folders().unwrap(), ["Reading", "Reading / Code", "Reading / Code / Rust"]);
        let id = p
            .add_bookmark_in_folder("https://a.example/".into(), "A".into(), "Reading / Code".into())
            .unwrap();
        assert_eq!(p.delete_bookmark_folder("Reading".into()).unwrap(), 1);
        assert!(p.bookmarks().unwrap().iter().all(|b| b.id != id));
        assert!(p.bookmark_folders().unwrap().is_empty());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn bookmarks_are_added_edited_and_moved() {
        let dir = temp();
        let p = profile(&dir);
        let a = p.add_bookmark_in_folder("https://a.example/".into(), "A".into(), String::new()).unwrap();
        let b = p.add_bookmark_in_folder("https://b.example/".into(), "B".into(), "F".into()).unwrap();
        // The same page again keeps its entry and takes the new title and folder.
        assert_eq!(
            p.add_bookmark_in_folder("https://a.example/".into(), "A2".into(), "F".into()).unwrap(),
            a
        );
        let all = p.bookmarks().unwrap();
        assert_eq!(all.len(), 2);
        assert!(all.iter().all(|x| x.folder_path == "F"));
        p.move_bookmark(a, String::new(), None).unwrap();
        p.update_bookmark(b, "Bee".into(), "https://bee.example/".into(), "F / G".into()).unwrap();
        let all = p.bookmarks().unwrap();
        let a_rec = all.iter().find(|x| x.id == a).unwrap();
        let b_rec = all.iter().find(|x| x.id == b).unwrap();
        assert_eq!((a_rec.title.as_str(), a_rec.folder_path.as_str()), ("A2", ""));
        assert_eq!(
            (b_rec.title.as_str(), b_rec.url.as_str(), b_rec.folder_path.as_str()),
            ("Bee", "https://bee.example/", "F / G")
        );
        assert!(
            p.update_bookmark(b, "x".into(), "https://a.example/".into(), String::new()).is_err(),
            "taken"
        );
        assert!(p.update_bookmark(b, "x".into(), "  ".into(), String::new()).is_err());
        assert!(p.add_bookmark_in_folder("a b".into(), String::new(), String::new()).is_err());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn netscape_html_round_trips_through_the_core() {
        let dir = temp();
        let p = profile(&dir);
        p.add_bookmark_in_folder("https://top.example/?a=1&b=2".into(), "Top & <Bar>".into(), String::new())
            .unwrap();
        p.add_bookmark_in_folder("https://deep.example/".into(), "Deep".into(), "Dev / Rust".into()).unwrap();
        let html = p.export_bookmarks_html().unwrap();
        assert!(html.starts_with("<!DOCTYPE NETSCAPE-Bookmark-file-1>"));
        let other_dir = temp();
        let q = profile(&other_dir);
        let counts = q.import_bookmarks_text(html.clone()).unwrap();
        assert_eq!((counts.added, counts.existing), (2, 0));
        let mut got: Vec<(String, String, String)> =
            q.bookmarks().unwrap().into_iter().map(|b| (b.url, b.title, b.folder_path)).collect();
        got.sort();
        assert_eq!(got[0], ("https://deep.example/".into(), "Deep".into(), "Dev / Rust".into()));
        assert_eq!(got[1], ("https://top.example/?a=1&b=2".into(), "Top & <Bar>".into(), String::new()));
        // Again: nothing new.
        assert_eq!(
            q.import_bookmarks_text(html).unwrap(),
            BookmarkImportCounts { added: 0, existing: 2, reading_added: 0 }
        );
        assert!(q.import_bookmarks_text("hello".into()).is_err());
        std::fs::remove_dir_all(dir).ok();
        std::fs::remove_dir_all(other_dir).ok();
    }

    #[test]
    fn history_days_deletions_and_ranges() {
        let dir = temp();
        let p = profile(&dir);
        // Three visits a day apart (the day boundary is shifted by the zone offset).
        let store = lock(&p.store);
        store.record_visit("https://a.example/", "A", 1_000_000).unwrap();
        store.record_visit("https://a.example/page", "A page", 1_000_100).unwrap();
        store.record_visit("https://b.example/", "B", 1_000_000 + 86_400).unwrap();
        store.record_visit("https://a.example/", "A", 1_000_000 + 2 * 86_400).unwrap();
        drop(store);
        let all = p.history_by_day(String::new(), 100, 0).unwrap();
        // a.example/ shows on two days, newest first.
        assert_eq!(
            all.iter().map(|h| h.url.as_str()).collect::<Vec<_>>(),
            ["https://a.example/", "https://b.example/", "https://a.example/page", "https://a.example/",]
        );
        assert_eq!(p.history_by_day("page".into(), 100, 0).unwrap().len(), 1);
        assert_eq!(p.history_by_day(String::new(), 2, 0).unwrap().len(), 2);
        // Clearing from the middle day on keeps the first day's visits only.
        p.clear_history_since(1_000_000 + 86_400).unwrap();
        let left = p.recent_history(10).unwrap();
        assert_eq!(
            left.iter().map(|h| h.url.as_str()).collect::<Vec<_>>(),
            ["https://a.example/page", "https://a.example/"]
        );
        assert_eq!(p.delete_history_site("www.a.example".into()).unwrap(), 2);
        assert!(p.recent_history(10).unwrap().is_empty());
        p.record_visit("https://c.example/".into(), "C".into()).unwrap();
        p.delete_history_url("https://c.example/".into()).unwrap();
        p.clear_history_since(0).unwrap();
        assert!(p.recent_history(10).unwrap().is_empty());
        std::fs::remove_dir_all(dir).ok();
    }
}

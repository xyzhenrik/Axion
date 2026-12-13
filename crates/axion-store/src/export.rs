//! Reading everything out for export and sync, and merging history that comes from a file or
//! another device.

use rusqlite::params;

use crate::{HistoryEntry, ImportCounts, NewHistory, Result, Store, is_recordable};

/// A bookmark as an export writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportBookmark {
    pub url: String,
    pub title: String,
    /// "Dev / Rust"; empty for the top level (the bookmarks bar).
    pub folder_path: String,
    /// Unix seconds.
    pub created: i64,
}

impl Store {
    /// Every bookmark in display order, with its date.
    pub fn export_bookmarks(&self) -> Result<Vec<ExportBookmark>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT url, title, folder_path, created FROM bookmarks
             ORDER BY folder IS NOT NULL, folder, position",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(ExportBookmark {
                url: r.get(0)?,
                title: r.get(1)?,
                folder_path: r.get(2)?,
                created: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Calls `each` with every history entry, the most recently visited first, one row at a
    /// time (no list of the whole history is built), until it returns `false` or `limit`
    /// entries were given.
    pub fn for_each_history(&self, limit: usize, mut each: impl FnMut(HistoryEntry) -> bool) -> Result<()> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT url, title, visit_count, last_visit FROM urls ORDER BY last_visit DESC, id DESC LIMIT ?1",
        )?;
        let mut rows = stmt.query(params![i64::try_from(limit).unwrap_or(i64::MAX)])?;
        while let Some(r) = rows.next()? {
            let entry = HistoryEntry {
                url: r.get(0)?,
                title: r.get(1)?,
                visit_count: r.get(2)?,
                last_visit: r.get(3)?,
            };
            if !each(entry) {
                break;
            }
        }
        Ok(())
    }

    /// Merges history from a file, another browser or another device in one transaction. A new
    /// URL is added with its visit count, last visit and one visit at that time. A URL Axion
    /// already knows keeps the larger visit count and the later last visit (so importing the
    /// same file twice changes nothing) and gets its title from the import when it has none;
    /// it counts as existing.
    pub fn merge_history(&self, items: &[NewHistory]) -> Result<ImportCounts> {
        let tx = self.conn.unchecked_transaction()?;
        let mut counts = ImportCounts::default();
        {
            let mut find =
                tx.prepare("SELECT id, title, visit_count, last_visit FROM urls WHERE url = ?1")?;
            let mut insert =
                tx.prepare("INSERT INTO urls (url, title, visit_count, last_visit) VALUES (?1, ?2, ?3, ?4)")?;
            let mut update =
                tx.prepare("UPDATE urls SET title = ?2, visit_count = ?3, last_visit = ?4 WHERE id = ?1")?;
            let mut visit = tx.prepare("INSERT INTO visits (url_id, at) VALUES (?1, ?2)")?;
            for item in items {
                if !is_recordable(&item.url) || item.last_visit <= 0 {
                    counts.skipped += 1;
                    continue;
                }
                let known: Option<(i64, String, u32, i64)> = {
                    let mut rows = find.query([&item.url])?;
                    match rows.next()? {
                        Some(r) => Some((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                        None => None,
                    }
                };
                match known {
                    None => {
                        insert.execute(params![
                            item.url,
                            item.title,
                            item.visit_count.max(1),
                            item.last_visit
                        ])?;
                        visit.execute(params![tx.last_insert_rowid(), item.last_visit])?;
                        counts.added += 1;
                    }
                    Some((id, title, count, last)) => {
                        let title = if title.is_empty() { item.title.as_str() } else { title.as_str() };
                        update.execute(params![
                            id,
                            title,
                            count.max(item.visit_count),
                            last.max(item.last_visit)
                        ])?;
                        if item.last_visit > last {
                            visit.execute(params![id, item.last_visit])?;
                        }
                        counts.existing += 1;
                    }
                }
            }
        }
        tx.commit()?;
        Ok(counts)
    }

    /// Removes the bookmark with this address, if any (sync deletes by address).
    pub fn remove_bookmark_url(&self, url: &str) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM bookmarks WHERE url = ?1", [url])?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new(url: &str, title: &str, count: u32, at: i64) -> NewHistory {
        NewHistory { url: url.into(), title: title.into(), visit_count: count, last_visit: at }
    }

    fn first(store: &Store) -> HistoryEntry {
        let mut out = None;
        store
            .for_each_history(1, |e| {
                out = Some(e);
                false
            })
            .expect("list");
        out.expect("an entry")
    }

    #[test]
    fn merging_history_keeps_the_larger_counts_and_is_repeatable() {
        let store = Store::in_memory().expect("store");
        store.record_visit("https://a.example/", "", 100).expect("visit");
        let items = [new("https://a.example/", "A", 7, 200), new("https://b.example/", "B", 2, 50)];
        let once = store.merge_history(&items).expect("merge");
        assert_eq!((once.added, once.existing), (1, 1));
        let again = store.merge_history(&items).expect("merge");
        assert_eq!((again.added, again.existing), (0, 2));
        assert_eq!(
            first(&store),
            HistoryEntry {
                url: "https://a.example/".into(),
                title: "A".into(),
                visit_count: 7,
                last_visit: 200
            }
        );
        // A smaller count or an older visit does not lower anything.
        store.merge_history(&[new("https://a.example/", "x", 1, 10)]).expect("merge");
        let a = first(&store);
        assert_eq!((a.visit_count, a.last_visit, a.title.as_str()), (7, 200, "A"));
    }

    #[test]
    fn exports_bookmarks_with_dates() {
        let store = Store::in_memory().expect("store");
        store.add_bookmark("https://a.example/", "A", 42).expect("add");
        assert_eq!(store.export_bookmarks().expect("export")[0].created, 42);
        assert_eq!(store.remove_bookmark_url("https://a.example/").expect("remove"), 1);
        assert!(store.export_bookmarks().expect("export").is_empty());
    }
}

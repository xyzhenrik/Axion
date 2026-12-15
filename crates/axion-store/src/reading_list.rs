//! The reading list: pages saved to read later (Safari's Reading List). Each page is kept once,
//! by its normalised address; it is unread until it is opened or marked read.

use rusqlite::{OptionalExtension, params};

use crate::{ImportCounts, Result, Store, is_recordable, like_escape};

/// A page on the reading list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadingItem {
    pub id: i64,
    /// The normalised address (see [`normalize_reading_url`]).
    pub url: String,
    pub title: String,
    /// Unix seconds.
    pub added_at: i64,
    /// When it was read (unix seconds); `None` while it is unread.
    pub read_at: Option<i64>,
    /// A line of the article's text, when the page offered one.
    pub preview: Option<String>,
    /// The order it was added in (ascending; re-adding moves it to the end).
    pub position: i64,
}

impl ReadingItem {
    pub fn is_read(&self) -> bool {
        self.read_at.is_some()
    }
}

/// Which pages [`Store::reading_list`] lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReadingFilter {
    #[default]
    All,
    Unread,
}

/// The address the reading list keeps a page under, so the same page is not saved twice:
/// surrounding space trimmed, scheme and host lower-case, the default port dropped, an empty
/// path becomes `/`, and the fragment goes (`#section` is the same article), except a route of
/// a single-page app (`#/inbox`, `#!/inbox`).
pub fn normalize_reading_url(url: &str) -> String {
    let url = url.trim();
    let Some((scheme, rest)) = url.split_once("://") else { return url.to_owned() };
    let scheme = scheme.to_ascii_lowercase();
    let (rest, fragment) = match rest.split_once('#') {
        Some((before, f)) if f.starts_with('/') || f.starts_with('!') => (before, Some(f)),
        Some((before, _)) => (before, None),
        None => (rest, None),
    };
    let end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    let mut authority = authority.to_ascii_lowercase();
    let default_port = match scheme.as_str() {
        "http" => Some(":80"),
        "https" => Some(":443"),
        _ => None,
    };
    if let Some(port) = default_port
        && authority.ends_with(port)
    {
        authority.truncate(authority.len() - port.len());
    }
    let mut out = format!("{scheme}://{authority}");
    if !tail.starts_with('/') && !authority.is_empty() {
        out.push('/');
    }
    out.push_str(tail);
    if let Some(f) = fragment {
        out.push('#');
        out.push_str(f);
    }
    out
}

fn item(r: &rusqlite::Row<'_>) -> rusqlite::Result<ReadingItem> {
    Ok(ReadingItem {
        id: r.get(0)?,
        url: r.get(1)?,
        title: r.get(2)?,
        added_at: r.get(3)?,
        read_at: r.get(4)?,
        preview: r.get(5)?,
        position: r.get(6)?,
    })
}

const COLUMNS: &str = "id, url, title, added_at, read_at, preview, position";

impl Store {
    /// Saves a page to the reading list. A page that is already on it (by normalised address)
    /// is not added twice: it comes to the top again as unread, with the new title (and
    /// preview) when one is given. Returns the item's id and whether it is new; `None` for
    /// an address that cannot be saved (empty, `about:`, Axion's own pages).
    pub fn add_reading_item(
        &self,
        url: &str,
        title: &str,
        preview: Option<&str>,
        now: i64,
    ) -> Result<Option<(i64, bool)>> {
        let url = normalize_reading_url(url);
        if !is_recordable(&url) {
            return Ok(None);
        }
        let title = title.trim();
        let preview = preview.map(str::trim).filter(|p| !p.is_empty());
        let tx = self.conn.unchecked_transaction()?;
        let position: i64 =
            tx.query_row("SELECT COALESCE(MAX(position) + 1, 0) FROM reading_list", [], |r| r.get(0))?;
        let existing: Option<i64> =
            tx.query_row("SELECT id FROM reading_list WHERE url = ?1", [&url], |r| r.get(0)).optional()?;
        let result = match existing {
            Some(id) => {
                tx.execute(
                    "UPDATE reading_list SET
                        title = CASE WHEN ?2 = '' THEN title ELSE ?2 END,
                        preview = COALESCE(?3, preview),
                        added_at = ?4, read_at = NULL, position = ?5
                     WHERE id = ?1",
                    params![id, title, preview, now, position],
                )?;
                (id, false)
            }
            None => {
                tx.execute(
                    "INSERT INTO reading_list (url, title, added_at, preview, position)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![url, title, now, preview, position],
                )?;
                (tx.last_insert_rowid(), true)
            }
        };
        tx.commit()?;
        Ok(Some(result))
    }

    /// The reading list, newest first: `limit` items at most, only the unread with
    /// [`ReadingFilter::Unread`], only those whose title or address contains `query` (when it
    /// is not empty).
    pub fn reading_list(&self, filter: ReadingFilter, query: &str, limit: usize) -> Result<Vec<ReadingItem>> {
        let unread = filter == ReadingFilter::Unread;
        let pattern = format!("%{}%", like_escape(query.trim()));
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM reading_list
             WHERE (?1 = 0 OR read_at IS NULL)
               AND (?2 = '%%' OR url LIKE ?2 ESCAPE '\\' OR title LIKE ?2 ESCAPE '\\')
             ORDER BY added_at DESC, position DESC
             LIMIT ?3"
        ))?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let rows = stmt.query_map(params![unread, pattern, limit], item)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn reading_item(&self, id: i64) -> Result<Option<ReadingItem>> {
        Ok(self
            .conn
            .query_row(&format!("SELECT {COLUMNS} FROM reading_list WHERE id = ?1"), [id], item)
            .optional()?)
    }

    /// The item saved for `url` (compared normalised), if any.
    pub fn reading_item_for(&self, url: &str) -> Result<Option<ReadingItem>> {
        let url = normalize_reading_url(url);
        Ok(self
            .conn
            .query_row(&format!("SELECT {COLUMNS} FROM reading_list WHERE url = ?1"), [&url], item)
            .optional()?)
    }

    /// How many items are unread.
    pub fn reading_unread_count(&self) -> Result<usize> {
        let n: i64 =
            self.conn
                .query_row("SELECT count(*) FROM reading_list WHERE read_at IS NULL", [], |r| r.get(0))?;
        Ok(n.max(0) as usize)
    }

    /// Gives the item saved for `url` the page's title, if it was saved without one (a link
    /// added from a page's menu). Returns whether something changed.
    pub fn set_reading_title_if_empty(&self, url: &str, title: &str) -> Result<bool> {
        let title = title.trim();
        if title.is_empty() {
            return Ok(false);
        }
        let url = normalize_reading_url(url);
        let changed = self.conn.execute(
            "UPDATE reading_list SET title = ?2 WHERE url = ?1 AND title = ''",
            params![url, title],
        )?;
        Ok(changed > 0)
    }

    /// Marks an item read (at `now`) or unread again. Returns whether it exists.
    pub fn set_reading_read(&self, id: i64, read: bool, now: i64) -> Result<bool> {
        let changed = if read {
            // An item that was read already keeps its time.
            self.conn.execute(
                "UPDATE reading_list SET read_at = COALESCE(read_at, ?2) WHERE id = ?1",
                params![id, now],
            )?
        } else {
            self.conn.execute("UPDATE reading_list SET read_at = NULL WHERE id = ?1", [id])?
        };
        Ok(changed > 0)
    }

    /// Marks the item saved for `url` read, if there is one (the page was opened). Returns
    /// whether something changed.
    pub fn mark_reading_url_read(&self, url: &str, now: i64) -> Result<bool> {
        let url = normalize_reading_url(url);
        let changed = self.conn.execute(
            "UPDATE reading_list SET read_at = ?2 WHERE url = ?1 AND read_at IS NULL",
            params![url, now],
        )?;
        Ok(changed > 0)
    }

    pub fn remove_reading_item(&self, id: i64) -> Result<bool> {
        Ok(self.conn.execute("DELETE FROM reading_list WHERE id = ?1", [id])? > 0)
    }

    /// Removes every read item; returns how many.
    pub fn clear_read_reading_items(&self) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM reading_list WHERE read_at IS NOT NULL", [])?)
    }

    /// Adds a reading list from a file (`(url, title, added)`, added 0: `now`) in one
    /// transaction. A page already on the list is left alone (counted as existing); addresses
    /// that cannot be saved are skipped. The imported pages are unread.
    pub fn import_reading_list(&self, items: &[(String, String, i64)], now: i64) -> Result<ImportCounts> {
        let tx = self.conn.unchecked_transaction()?;
        let mut position: i64 =
            tx.query_row("SELECT COALESCE(MAX(position) + 1, 0) FROM reading_list", [], |r| r.get(0))?;
        let mut counts = ImportCounts::default();
        {
            let mut exists = tx.prepare("SELECT 1 FROM reading_list WHERE url = ?1 LIMIT 1")?;
            let mut insert = tx.prepare(
                "INSERT INTO reading_list (url, title, added_at, position) VALUES (?1, ?2, ?3, ?4)",
            )?;
            for (url, title, added) in items {
                let url = normalize_reading_url(url);
                if !is_recordable(&url) {
                    counts.skipped += 1;
                } else if exists.exists([&url])? {
                    counts.existing += 1;
                } else {
                    let added = if *added > 0 { *added } else { now };
                    insert.execute(params![url, title.trim(), added, position])?;
                    position += 1;
                    counts.added += 1;
                }
            }
        }
        tx.commit()?;
        Ok(counts)
    }

    /// The whole reading list for an export file, as `(url, title, added)`, oldest first.
    pub fn export_reading_list(&self) -> Result<Vec<(String, String, i64)>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT url, title, added_at FROM reading_list ORDER BY added_at, position")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    use super::*;
    use crate::MIGRATIONS;

    const NOW: i64 = 1_800_000_000;

    fn store() -> Store {
        Store::in_memory().expect("store")
    }

    fn urls(items: &[ReadingItem]) -> Vec<&str> {
        items.iter().map(|i| i.url.as_str()).collect()
    }

    #[test]
    fn normalises_addresses() {
        let n = normalize_reading_url;
        assert_eq!(n("  HTTPS://Example.COM  "), "https://example.com/");
        assert_eq!(n("https://example.com:443/a?b=1#intro"), "https://example.com/a?b=1");
        assert_eq!(n("http://example.com:80"), "http://example.com/");
        assert_eq!(n("http://example.com:8080/Path"), "http://example.com:8080/Path");
        assert_eq!(n("https://example.com?q=1"), "https://example.com/?q=1");
        assert_eq!(n("https://mail.example/#/inbox"), "https://mail.example/#/inbox");
        assert_eq!(n("https://x.example/#!/a"), "https://x.example/#!/a");
        assert_eq!(n("about:blank"), "about:blank");
    }

    #[test]
    fn adds_once_newest_first() {
        let s = store();
        let (a, new_a) = s.add_reading_item("https://a.example/", "A", None, NOW).unwrap().unwrap();
        let (b, new_b) =
            s.add_reading_item("https://b.example/x", "B", Some(" Intro "), NOW + 1).unwrap().unwrap();
        assert!(new_a && new_b && a != b);
        let all = s.reading_list(ReadingFilter::All, "", 10).unwrap();
        assert_eq!(urls(&all), ["https://b.example/x", "https://a.example/"]);
        assert_eq!(all[0].preview.as_deref(), Some("Intro"));
        assert!(!all[0].is_read());

        // The same page again (spelled differently): no second row, it comes to the top.
        s.set_reading_read(a, true, NOW + 2).unwrap();
        let (again, new) = s.add_reading_item("HTTPS://A.example#top", "", None, NOW + 3).unwrap().unwrap();
        assert_eq!((again, new), (a, false));
        let all = s.reading_list(ReadingFilter::All, "", 10).unwrap();
        assert_eq!(urls(&all), ["https://a.example/", "https://b.example/x"]);
        assert_eq!(all[0].title, "A", "an empty title keeps the known one");
        assert!(!all[0].is_read(), "saving it again makes it unread");

        assert_eq!(s.add_reading_item("about:blank", "", None, NOW).unwrap(), None);
        assert_eq!(s.add_reading_item("axion:settings", "", None, NOW).unwrap(), None);
        assert_eq!(s.reading_list(ReadingFilter::All, "", 1).unwrap().len(), 1, "limit");
    }

    #[test]
    fn read_state_filter_search_and_clearing() {
        let s = store();
        let (a, _) = s.add_reading_item("https://a.example/", "Rust news", None, NOW).unwrap().unwrap();
        let (b, _) = s.add_reading_item("https://b.example/", "Cooking", None, NOW + 1).unwrap().unwrap();
        s.add_reading_item("https://c.example/", "Rust 100%", None, NOW + 2).unwrap();
        assert_eq!(s.reading_unread_count().unwrap(), 3);

        assert!(s.set_reading_read(a, true, NOW + 5).unwrap());
        assert!(s.set_reading_read(a, true, NOW + 9).unwrap());
        assert_eq!(s.reading_item(a).unwrap().unwrap().read_at, Some(NOW + 5), "the first read time stays");
        assert!(!s.set_reading_read(999, true, NOW).unwrap());
        let unread = s.reading_list(ReadingFilter::Unread, "", 10).unwrap();
        assert_eq!(urls(&unread), ["https://c.example/", "https://b.example/"]);

        assert!(s.mark_reading_url_read("https://B.example", NOW + 6).unwrap());
        assert!(!s.mark_reading_url_read("https://b.example/", NOW + 7).unwrap(), "already read");
        assert!(s.reading_item_for("https://b.example").unwrap().unwrap().is_read());
        assert!(s.set_reading_read(b, false, NOW).unwrap());
        assert!(!s.reading_item(b).unwrap().unwrap().is_read());

        let rust = s.reading_list(ReadingFilter::All, "rust", 10).unwrap();
        assert_eq!(urls(&rust), ["https://c.example/", "https://a.example/"]);
        let percent = s.reading_list(ReadingFilter::All, "100%", 10).unwrap();
        assert_eq!(urls(&percent), ["https://c.example/"], "LIKE wildcards are literal");

        let (d, _) = s.add_reading_item("https://d.example/", "", None, NOW + 3).unwrap().unwrap();
        assert!(s.set_reading_title_if_empty("https://D.example", " Found ").unwrap());
        assert!(!s.set_reading_title_if_empty("https://d.example/", "Other").unwrap(), "a known title stays");
        assert_eq!(s.reading_item(d).unwrap().unwrap().title, "Found");
        s.remove_reading_item(d).unwrap();

        assert_eq!(s.clear_read_reading_items().unwrap(), 1);
        assert_eq!(s.reading_item(a).unwrap(), None);
        assert!(s.remove_reading_item(b).unwrap());
        assert!(!s.remove_reading_item(b).unwrap());
        assert_eq!(urls(&s.reading_list(ReadingFilter::All, "", 10).unwrap()), ["https://c.example/"]);
    }

    #[test]
    fn imports_and_exports() {
        let s = store();
        s.add_reading_item("https://a.example/", "A", None, NOW).unwrap();
        let counts = s
            .import_reading_list(
                &[
                    ("https://a.example".into(), "A again".into(), 5),
                    ("https://b.example/".into(), " B ".into(), 7),
                    ("https://c.example/".into(), "C".into(), 0),
                    ("about:blank".into(), String::new(), 1),
                ],
                NOW + 1,
            )
            .unwrap();
        assert_eq!((counts.added, counts.existing, counts.skipped), (2, 1, 1));
        assert_eq!(
            s.export_reading_list().unwrap(),
            [
                ("https://b.example/".to_owned(), "B".to_owned(), 7),
                ("https://a.example/".to_owned(), "A".to_owned(), NOW),
                ("https://c.example/".to_owned(), "C".to_owned(), NOW + 1),
            ]
        );
    }

    /// A profile from before the reading list (schema 22) opens, gains the table and loses
    /// nothing; the migration only adds.
    #[test]
    fn migrates_onto_an_older_profile() {
        let conn = Connection::open_in_memory().unwrap();
        for migration in &MIGRATIONS[..22] {
            conn.execute_batch(migration).unwrap();
        }
        conn.pragma_update(None, "user_version", 22).unwrap();
        conn.execute_batch(
            "INSERT INTO meta (key, value) VALUES ('keep', 'me');
             INSERT INTO bookmarks (url, title, position, created) VALUES ('https://b.example/', 'B', 0, 1);",
        )
        .unwrap();
        let s = Store::init(conn).unwrap();
        assert_eq!(s.meta("keep").unwrap().as_deref(), Some("me"));
        assert_eq!(s.bookmarks().unwrap().len(), 1);
        assert!(MIGRATIONS[22].trim_start().starts_with("CREATE TABLE reading_list"));
        s.add_reading_item("https://r.example/", "R", None, NOW).unwrap();
        assert_eq!(s.reading_list(ReadingFilter::All, "", 10).unwrap().len(), 1);
    }
}

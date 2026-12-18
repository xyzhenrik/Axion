//! Bookmark folders and bookmark order. A folder is only a path ("Dev / Rust") kept in each
//! bookmark's `folder_path`, as the desktop's bookmark manager and the importers write it; the
//! folders that hold no bookmark (yet) are listed in the `meta` key [`EMPTY_FOLDERS_KEY`], so a
//! folder made on its own survives. The desktop ignores that list.

use rusqlite::params;

use crate::{Result, Store};

/// The `meta` key of the folders without bookmarks (one path per line).
const EMPTY_FOLDERS_KEY: &str = "bookmark_folders";

/// The separator of a folder path.
pub const FOLDER_SEPARATOR: &str = " / ";

/// "Dev/Rust" and " Dev /  Rust " both become "Dev / Rust"; empty parts disappear.
pub fn clean_folder_path(path: &str) -> String {
    path.split('/').map(str::trim).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(FOLDER_SEPARATOR)
}

/// A folder's own name: one line, no slash, spaces collapsed (empty when nothing is left).
pub fn clean_folder_name(name: &str) -> String {
    name.replace(['/', '\n', '\r'], " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `path` is `ancestor` or lies below it (`"A / B"` is inside `"A"`; `"AB"` is not).
pub fn is_inside(path: &str, ancestor: &str) -> bool {
    path == ancestor || path.strip_prefix(ancestor).is_some_and(|rest| rest.starts_with(FOLDER_SEPARATOR))
}

/// `path` with its leading `from` replaced by `to` (`path` must be inside `from`).
fn rebase(path: &str, from: &str, to: &str) -> String {
    let rest = path.strip_prefix(from).unwrap_or_default();
    if to.is_empty() { rest.trim_start_matches(FOLDER_SEPARATOR).to_owned() } else { format!("{to}{rest}") }
}

/// The last part of a folder path.
fn last_part(path: &str) -> &str {
    path.rsplit(FOLDER_SEPARATOR).next().unwrap_or(path)
}

/// Every path and each of its ancestors, sorted and without repeats.
fn with_ancestors(paths: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut all = std::collections::BTreeSet::new();
    for path in paths {
        let mut built = String::new();
        for part in path.split(FOLDER_SEPARATOR).filter(|p| !p.is_empty()) {
            if !built.is_empty() {
                built.push_str(FOLDER_SEPARATOR);
            }
            built.push_str(part);
            all.insert(built.clone());
        }
    }
    all.into_iter().collect()
}

impl Store {
    fn empty_folders(&self) -> Result<Vec<String>> {
        Ok(self
            .meta(EMPTY_FOLDERS_KEY)?
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect())
    }

    fn set_empty_folders(&self, list: &[String]) -> Result<()> {
        if list.is_empty() {
            self.set_meta(EMPTY_FOLDERS_KEY, None)
        } else {
            self.set_meta(EMPTY_FOLDERS_KEY, Some(&list.join("\n")))
        }
    }

    /// The `(id, folder_path)` of every bookmark that is in a folder.
    fn foldered_bookmarks(&self) -> Result<Vec<(i64, String)>> {
        let mut stmt = self.conn.prepare("SELECT id, folder_path FROM bookmarks WHERE folder_path != ''")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Every bookmark folder (also the empty ones and the parents of nested ones), sorted by
    /// path. The top level (the bookmarks bar, "Favourites" on the Apple apps) is not listed.
    pub fn bookmark_folders(&self) -> Result<Vec<String>> {
        let used = self.foldered_bookmarks()?.into_iter().map(|(_, p)| p);
        Ok(with_ancestors(used.chain(self.empty_folders()?)))
    }

    /// Makes the folder `path` (and its parents). Returns false for an empty path.
    pub fn create_bookmark_folder(&self, path: &str) -> Result<bool> {
        let path = clean_folder_path(path);
        if path.is_empty() {
            return Ok(false);
        }
        let mut list = self.empty_folders()?;
        if !list.contains(&path) {
            list.push(path);
            self.set_empty_folders(&list)?;
        }
        Ok(true)
    }

    /// Renames or moves the folder `from` (with everything inside it) to the path `to`. Returns
    /// false, and changes nothing, when `to` is empty, equal to `from` or inside `from` (a folder
    /// cannot go into its own subtree). A `to` that exists already merges the folders.
    pub fn rename_bookmark_folder(&self, from: &str, to: &str) -> Result<bool> {
        let (from, to) = (clean_folder_path(from), clean_folder_path(to));
        if from.is_empty() || to.is_empty() || from == to || is_inside(&to, &from) {
            return Ok(false);
        }
        let affected: Vec<(i64, String)> =
            self.foldered_bookmarks()?.into_iter().filter(|(_, p)| is_inside(p, &from)).collect();
        let empty: Vec<String> = self
            .empty_folders()?
            .into_iter()
            .map(|p| if is_inside(&p, &from) { rebase(&p, &from, &to) } else { p })
            .collect();
        let tx = self.conn.unchecked_transaction()?;
        for (id, path) in affected {
            tx.execute(
                "UPDATE bookmarks SET folder_path = ?1 WHERE id = ?2",
                params![rebase(&path, &from, &to), id],
            )?;
        }
        tx.commit()?;
        self.set_empty_folders(&empty)?;
        Ok(true)
    }

    /// Moves the folder `from` into the folder `parent` (empty: the top level), keeping its
    /// name. Returns false when that is not allowed (into itself or its own subtree) or changes
    /// nothing.
    pub fn move_bookmark_folder(&self, from: &str, parent: &str) -> Result<bool> {
        let from = clean_folder_path(from);
        let parent = clean_folder_path(parent);
        if from.is_empty() {
            return Ok(false);
        }
        let name = last_part(&from).to_owned();
        let to = if parent.is_empty() { name } else { format!("{parent}{FOLDER_SEPARATOR}{name}") };
        self.rename_bookmark_folder(&from, &to)
    }

    /// Deletes the folder `path` with its subfolders and every bookmark in them; returns how
    /// many bookmarks went.
    pub fn delete_bookmark_folder(&self, path: &str) -> Result<usize> {
        let path = clean_folder_path(path);
        if path.is_empty() {
            return Ok(0);
        }
        let doomed: Vec<i64> = self
            .foldered_bookmarks()?
            .into_iter()
            .filter(|(_, p)| is_inside(p, &path))
            .map(|(id, _)| id)
            .collect();
        let empty: Vec<String> = self.empty_folders()?.into_iter().filter(|p| !is_inside(p, &path)).collect();
        let tx = self.conn.unchecked_transaction()?;
        for id in &doomed {
            tx.execute("DELETE FROM bookmarks WHERE id = ?1", [id])?;
        }
        tx.commit()?;
        self.set_empty_folders(&empty)?;
        Ok(doomed.len())
    }

    /// Puts the bookmark `id` into the folder `folder` (empty: the top level), before the
    /// bookmark `before` when that one is in that folder, else at the end of the folder. Returns
    /// whether the bookmark exists. Works for a move to another folder and for reordering.
    pub fn move_bookmark(&self, id: i64, folder: &str, before: Option<i64>) -> Result<bool> {
        let folder = clean_folder_path(folder);
        let all: Vec<(i64, String)> = {
            let mut stmt =
                self.conn.prepare("SELECT id, folder_path FROM bookmarks ORDER BY position, id")?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        if !all.iter().any(|(i, _)| *i == id) {
            return Ok(false);
        }
        let folder_of = |i: i64| all.iter().find(|(x, _)| *x == i).map(|(_, p)| p.as_str());
        let mut order: Vec<i64> = all.iter().map(|(i, _)| *i).filter(|i| *i != id).collect();
        let before_at = before
            .filter(|b| *b != id && folder_of(*b) == Some(folder.as_str()))
            .and_then(|b| order.iter().position(|i| *i == b));
        let at = before_at
            .or_else(|| order.iter().rposition(|i| folder_of(*i) == Some(folder.as_str())).map(|p| p + 1))
            .unwrap_or(order.len());
        order.insert(at, id);
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("UPDATE bookmarks SET folder_path = ?1 WHERE id = ?2", params![folder, id])?;
        for (position, i) in order.iter().enumerate() {
            tx.execute("UPDATE bookmarks SET position = ?1 WHERE id = ?2", params![position as i64, i])?;
        }
        tx.commit()?;
        Ok(true)
    }

    /// Deletes the history entries (and visits) of a site: every address whose host is `host`
    /// (see [`crate::site_host`], so `www.` does not matter). Returns how many entries went.
    pub fn delete_history_host(&self, host: &str) -> Result<usize> {
        let host = host.trim().to_ascii_lowercase();
        let host = host.strip_prefix("www.").unwrap_or(&host);
        if host.is_empty() {
            return Ok(0);
        }
        let doomed: Vec<i64> = {
            let mut stmt = self.conn.prepare("SELECT id, url FROM urls WHERE url LIKE 'http%'")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
                .into_iter()
                .filter(|(_, url)| crate::site_host(url).as_deref() == Some(host))
                .map(|(id, _)| id)
                .collect()
        };
        let tx = self.conn.unchecked_transaction()?;
        for id in &doomed {
            tx.execute("DELETE FROM urls WHERE id = ?1", [id])?;
        }
        tx.commit()?;
        Ok(doomed.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(store: &Store, url: &str, folder: &str) -> i64 {
        let id = store.add_bookmark(url, url, 1).expect("add");
        assert!(store.update_bookmark(id, url, url, folder).expect("update"));
        id
    }

    fn ids(store: &Store, folder: &str) -> Vec<i64> {
        store
            .bookmarks()
            .expect("list")
            .into_iter()
            .filter(|b| b.folder_path == folder)
            .map(|b| b.id)
            .collect()
    }

    #[test]
    fn paths_clean_and_nest() {
        assert_eq!(clean_folder_path(" a/ b //c "), "a / b / c");
        assert_eq!(clean_folder_name(" a/b \n c "), "a b c");
        assert!(is_inside("A / B", "A") && is_inside("A", "A"));
        assert!(!is_inside("AB", "A") && !is_inside("A", "A / B"));
        assert_eq!(rebase("A / B", "A", "X / Y"), "X / Y / B");
        assert_eq!(rebase("A / B", "A", ""), "B");
        assert_eq!(
            with_ancestors(vec!["A / B / C".to_owned(), "A / D".to_owned()]),
            ["A", "A / B", "A / B / C", "A / D"]
        );
    }

    #[test]
    fn folders_list_used_empty_and_parent_folders() {
        let store = Store::in_memory().expect("store");
        add(&store, "https://a/", "Dev / Rust");
        assert!(store.create_bookmark_folder("Reading").expect("create"));
        assert!(store.create_bookmark_folder("Reading").expect("again"));
        assert!(!store.create_bookmark_folder(" / ").expect("empty"));
        assert_eq!(store.bookmark_folders().expect("list"), ["Dev", "Dev / Rust", "Reading"]);
    }

    #[test]
    fn rename_moves_subfolders_and_refuses_the_own_subtree() {
        let store = Store::in_memory().expect("store");
        let a = add(&store, "https://a/", "Dev");
        let b = add(&store, "https://b/", "Dev / Rust");
        let c = add(&store, "https://c/", "Devices");
        store.create_bookmark_folder("Dev / Empty").expect("create");
        assert!(store.rename_bookmark_folder("Dev", "Work / Code").expect("rename"));
        assert_eq!(ids(&store, "Work / Code"), [a]);
        assert_eq!(ids(&store, "Work / Code / Rust"), [b]);
        assert_eq!(ids(&store, "Devices"), [c], "a name that merely starts the same is left alone");
        assert!(store.bookmark_folders().expect("list").contains(&"Work / Code / Empty".to_owned()));
        assert!(!store.rename_bookmark_folder("Work", "Work / Code / Inner").expect("subtree"));
        assert!(!store.rename_bookmark_folder("Work", "Work").expect("same"));
        assert!(!store.move_bookmark_folder("Work", "Work / Code").expect("into itself"));
        assert!(store.move_bookmark_folder("Work / Code", "").expect("to the top"));
        assert_eq!(ids(&store, "Code / Rust"), [b]);
    }

    #[test]
    fn delete_removes_the_folder_with_its_bookmarks() {
        let store = Store::in_memory().expect("store");
        add(&store, "https://a/", "Dev");
        add(&store, "https://b/", "Dev / Rust");
        let keep = add(&store, "https://c/", "Devices");
        store.create_bookmark_folder("Dev / Empty").expect("create");
        assert_eq!(store.delete_bookmark_folder("Dev").expect("delete"), 2);
        assert_eq!(store.bookmarks().expect("list").iter().map(|b| b.id).collect::<Vec<_>>(), [keep]);
        assert_eq!(store.bookmark_folders().expect("list"), ["Devices"]);
    }

    #[test]
    fn moving_a_bookmark_changes_folder_and_order() {
        let store = Store::in_memory().expect("store");
        let a = add(&store, "https://a/", "");
        let b = add(&store, "https://b/", "");
        let c = add(&store, "https://c/", "");
        let x = add(&store, "https://x/", "F");
        assert_eq!(ids(&store, ""), [a, b, c]);
        // Before another one, to the end, into a folder, before one that is elsewhere.
        assert!(store.move_bookmark(c, "", Some(a)).expect("move"));
        assert_eq!(ids(&store, ""), [c, a, b]);
        assert!(store.move_bookmark(c, "", None).expect("move"));
        assert_eq!(ids(&store, ""), [a, b, c]);
        assert!(store.move_bookmark(a, "F", Some(x)).expect("move"));
        assert_eq!(ids(&store, "F"), [a, x]);
        assert!(store.move_bookmark(b, "F", Some(c)).expect("move"));
        assert_eq!(ids(&store, "F"), [a, x, b], "an unrelated `before` means the end");
        assert_eq!(ids(&store, ""), [c]);
        assert!(!store.move_bookmark(999, "", None).expect("unknown"));
    }

    #[test]
    fn a_site_is_forgotten_with_all_its_pages() {
        let store = Store::in_memory().expect("store");
        store.record_visit("https://www.example.com/a", "A", 10).expect("visit");
        store.record_visit("https://example.com/b", "B", 11).expect("visit");
        store.record_visit("https://sub.example.com/", "S", 12).expect("visit");
        store.record_visit("https://other.org/", "O", 13).expect("visit");
        assert_eq!(store.delete_history_host("Example.com").expect("delete"), 2);
        let left: Vec<String> = store.recent_history(10).expect("list").into_iter().map(|e| e.url).collect();
        assert_eq!(left, ["https://other.org/", "https://sub.example.com/"]);
        assert_eq!(store.delete_history_host("").expect("none"), 0);
    }
}

//! Editing bookmarks (the bookmark manager page): title, address and folder.

use rusqlite::params;

use crate::{Result, Store};

impl Store {
    /// Changes a bookmark's title, address and folder (`folder_path` like "Dev / Rust"; empty
    /// puts it on the bookmarks bar). Returns whether the bookmark exists. The address of
    /// another bookmark cannot be taken: the bookmark keeps its old one then (`Ok(false)`).
    pub fn update_bookmark(&self, id: i64, title: &str, url: &str, folder_path: &str) -> Result<bool> {
        let taken: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM bookmarks WHERE url = ?1 AND id != ?2 LIMIT 1",
                params![url, id],
                |r| r.get(0),
            )
            .ok();
        if taken.is_some() {
            return Ok(false);
        }
        let changed = self.conn.execute(
            "UPDATE bookmarks SET title = ?1, url = ?2, folder_path = ?3 WHERE id = ?4",
            params![title, url, folder_path, id],
        )?;
        Ok(changed > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_title_address_and_folder() {
        let store = Store::in_memory().expect("store");
        let a = store.add_bookmark("https://a.example/", "A", 1).expect("add");
        let b = store.add_bookmark("https://b.example/", "B", 2).expect("add");
        assert!(store.update_bookmark(a, "Alpha", "https://alpha.example/", "Dev / Rust").expect("update"));
        let all = store.bookmarks().expect("list");
        let alpha = all.iter().find(|x| x.id == a).expect("a");
        assert_eq!(
            (alpha.title.as_str(), alpha.url.as_str(), alpha.folder_path.as_str()),
            ("Alpha", "https://alpha.example/", "Dev / Rust")
        );
        // B's address is taken; nothing changes. Unknown ids change nothing either.
        assert!(!store.update_bookmark(a, "x", "https://b.example/", "").expect("update"));
        assert!(!store.update_bookmark(999, "x", "https://z.example/", "").expect("update"));
        assert_eq!(store.bookmarks().expect("list").iter().find(|x| x.id == b).expect("b").title, "B");
    }
}

//! Safari (macOS): `Bookmarks.plist` (binary or XML property list) and `History.db` (SQLite),
//! both in `~/Library/Safari`. macOS keeps that folder behind Full Disk Access: without it
//! opening the files fails with "permission denied" (see [`access_denied`]).

use std::io::Cursor;
use std::path::Path;
use std::time::UNIX_EPOCH;

use plist::{Dictionary, Value};

use crate::error::{ImportError, Result};
use crate::model::{ImportBookmark, ImportHistory, Limits};
use crate::sqlite::{DbCopy, history_count, history_top};
use crate::text::{clean_title, clean_url};

/// Folders nested deeper than this are not followed.
const MAX_DEPTH: usize = 64;
/// Seconds between 1970-01-01 and Safari's epoch (2001-01-01).
const COCOA_TO_UNIX: i64 = 978_307_200;
/// 2100-01-01: later times are garbage.
const MAX_UNIX: i64 = 4_102_444_800;

/// What `Bookmarks.plist` holds.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SafariBookmarks {
    pub bookmarks: Vec<ImportBookmark>,
    /// The Reading List, as `(url, title, added)`.
    pub reading_list: Vec<(String, String, i64)>,
}

/// Whether macOS refuses to open one of Safari's files (Full Disk Access is off for the app).
pub fn access_denied(dir: &Path) -> bool {
    ["Bookmarks.plist", "History.db"].iter().any(|name| {
        matches!(std::fs::File::open(dir.join(name)), Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied)
    })
}

pub fn read_bookmarks(dir: &Path, limits: &Limits) -> Result<SafariBookmarks> {
    let path = dir.join("Bookmarks.plist");
    let io = |source| ImportError::Io { path: path.clone(), source };
    let size = std::fs::metadata(&path).map_err(io)?.len();
    if size > limits.max_text_bytes {
        return Err(ImportError::TooLarge { path, size, limit: limits.max_text_bytes });
    }
    let bytes = std::fs::read(&path).map_err(|source| ImportError::Io { path: path.clone(), source })?;
    let value = Value::from_reader(Cursor::new(bytes))
        .map_err(|e| ImportError::Format(format!("Bookmarks.plist: {e}")))?;
    let mut parsed = parse_bookmarks(&value)?;
    parsed.bookmarks.truncate(limits.max_bookmarks);
    Ok(parsed)
}

/// The bookmarks and the Reading List of a parsed `Bookmarks.plist`.
pub fn parse_bookmarks(root: &Value) -> Result<SafariBookmarks> {
    let children = root
        .as_dictionary()
        .and_then(|d| d.get("Children"))
        .and_then(Value::as_array)
        .ok_or_else(|| ImportError::Format("not a Safari bookmarks file".into()))?;
    let mut out = SafariBookmarks::default();
    for child in children {
        let Some(dict) = child.as_dictionary() else { continue };
        // The "History" entry is a proxy, not a folder.
        if string(dict, "WebBookmarkType") != "WebBookmarkTypeList" {
            continue;
        }
        match string(dict, "Title").as_str() {
            "BookmarksBar" => walk(dict, &[], 0, &mut out.bookmarks),
            "BookmarksMenu" => walk(dict, &["Bookmarks Menu".to_owned()], 0, &mut out.bookmarks),
            "com.apple.ReadingList" => reading_list(dict, &mut out.reading_list),
            other => walk(dict, &[folder_name(other)], 0, &mut out.bookmarks),
        }
    }
    Ok(out)
}

fn string(dict: &Dictionary, key: &str) -> String {
    dict.get(key).and_then(Value::as_string).unwrap_or_default().to_owned()
}

fn folder_name(title: &str) -> String {
    let name = clean_title(title);
    if name.is_empty() { "Folder".to_owned() } else { name }
}

/// A leaf's title: the page's own title in `URIDictionary`, else the entry's `Title`.
fn leaf_title(dict: &Dictionary) -> String {
    let own = dict
        .get("URIDictionary")
        .and_then(Value::as_dictionary)
        .map(|d| string(d, "title"))
        .unwrap_or_default();
    let title = if own.is_empty() { string(dict, "Title") } else { own };
    clean_title(&title)
}

fn walk(node: &Dictionary, folders: &[String], depth: usize, out: &mut Vec<ImportBookmark>) {
    let Some(children) = node.get("Children").and_then(Value::as_array) else { return };
    for child in children {
        let Some(dict) = child.as_dictionary() else { continue };
        match string(dict, "WebBookmarkType").as_str() {
            "WebBookmarkTypeLeaf" => {
                let Some(url) = clean_url(&string(dict, "URLString")) else { continue };
                out.push(ImportBookmark {
                    url,
                    title: leaf_title(dict),
                    folders: folders.to_vec(),
                    added: 0,
                });
            }
            "WebBookmarkTypeList" if depth < MAX_DEPTH => {
                let mut inner = folders.to_vec();
                inner.push(folder_name(&string(dict, "Title")));
                walk(dict, &inner, depth + 1, out);
            }
            _ => {}
        }
    }
}

fn reading_list(node: &Dictionary, out: &mut Vec<(String, String, i64)>) {
    let Some(children) = node.get("Children").and_then(Value::as_array) else { return };
    for child in children {
        let Some(dict) = child.as_dictionary() else { continue };
        let Some(url) = clean_url(&string(dict, "URLString")) else { continue };
        let added = dict
            .get("ReadingList")
            .and_then(Value::as_dictionary)
            .and_then(|d| d.get("DateAdded"))
            .and_then(Value::as_date)
            .map(std::time::SystemTime::from)
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
        out.push((url, leaf_title(dict), added));
    }
}

/// url, title (the newest visit's), visit count, newest visit (seconds since 2001).
const HISTORY_SQL: &str = "SELECT i.url,
        COALESCE((SELECT v2.title FROM history_visits v2
                  WHERE v2.history_item = i.id AND v2.title IS NOT NULL AND v2.title != ''
                  ORDER BY v2.visit_time DESC LIMIT 1), ''),
        i.visit_count, CAST(MAX(v.visit_time) AS INTEGER)
    FROM history_items i JOIN history_visits v ON v.history_item = i.id
    GROUP BY i.id ORDER BY MAX(v.visit_time) DESC";

/// Safari time (seconds since 2001-01-01) as unix seconds; 0 when unset or absurd.
fn cocoa_to_unix(seconds: i64) -> i64 {
    if seconds <= 0 {
        return 0;
    }
    let unix = seconds.saturating_add(COCOA_TO_UNIX);
    if (1..MAX_UNIX).contains(&unix) { unix } else { 0 }
}

pub fn read_history(dir: &Path, limits: &Limits) -> Result<Vec<ImportHistory>> {
    let db = DbCopy::open(&dir.join("History.db"), limits.max_db_bytes)?;
    history_top(&db.conn, HISTORY_SQL, cocoa_to_unix, limits.max_history_items)
}

/// How many history entries there are to import (not capped).
pub fn count_history(dir: &Path, limits: &Limits) -> Result<usize> {
    let db = DbCopy::open(&dir.join("History.db"), limits.max_db_bytes)?;
    history_count(&db.conn, HISTORY_SQL, cocoa_to_unix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cocoa_times_become_unix_seconds() {
        assert_eq!(cocoa_to_unix(0), 0);
        assert_eq!(cocoa_to_unix(-5), 0);
        assert_eq!(cocoa_to_unix(1), COCOA_TO_UNIX + 1);
        assert_eq!(cocoa_to_unix(i64::MAX), 0);
    }
}

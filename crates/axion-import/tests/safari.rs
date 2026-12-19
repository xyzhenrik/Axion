//! Safari's `Bookmarks.plist` and `History.db` against a fake `~/Library/Safari`.
//! Nothing here reads the real Safari.
#![allow(clippy::unwrap_used)]

use std::path::Path;

use axion_import::{Family, Home, Limits, Wanted, apply, detect, read, scan};
use axion_store::Store;
use plist::{Dictionary, Value};

fn dict(pairs: Vec<(&str, Value)>) -> Value {
    let mut d = Dictionary::new();
    for (k, v) in pairs {
        d.insert(k.to_owned(), v);
    }
    Value::Dictionary(d)
}

fn s(text: &str) -> Value {
    Value::String(text.to_owned())
}

fn leaf(title: &str, url: &str) -> Value {
    dict(vec![
        ("WebBookmarkType", s("WebBookmarkTypeLeaf")),
        ("URLString", s(url)),
        ("URIDictionary", dict(vec![("title", s(title))])),
    ])
}

fn list(title: &str, children: Vec<Value>) -> Value {
    dict(vec![
        ("WebBookmarkType", s("WebBookmarkTypeList")),
        ("Title", s(title)),
        ("Children", Value::Array(children)),
    ])
}

fn write_plist(dir: &Path, binary: bool) {
    let reading = dict(vec![
        ("WebBookmarkType", s("WebBookmarkTypeLeaf")),
        ("URLString", s("https://read.example/later")),
        ("URIDictionary", dict(vec![("title", s("Read later"))])),
        (
            "ReadingList",
            dict(vec![(
                "DateAdded",
                Value::Date(plist::Date::from_xml_format("2024-05-01T10:00:00Z").unwrap()),
            )]),
        ),
    ]);
    let root = dict(vec![
        ("WebBookmarkType", s("WebBookmarkTypeList")),
        (
            "Children",
            Value::Array(vec![
                dict(vec![("WebBookmarkType", s("WebBookmarkTypeProxy")), ("Title", s("History"))]),
                list(
                    "BookmarksBar",
                    vec![
                        leaf("Rust", "https://www.rust-lang.org/"),
                        list("Dev", vec![leaf("Docs", "https://docs.rs/")]),
                    ],
                ),
                list("BookmarksMenu", vec![leaf("Menu item", "https://menu.example/")]),
                list("com.apple.ReadingList", vec![reading]),
            ]),
        ),
    ]);
    let path = dir.join("Bookmarks.plist");
    if binary {
        plist::to_file_binary(&path, &root).unwrap();
    } else {
        plist::to_file_xml(&path, &root).unwrap();
    }
}

fn write_history(dir: &Path) {
    let conn = rusqlite::Connection::open(dir.join("History.db")).unwrap();
    conn.execute_batch(
        "CREATE TABLE history_items (id INTEGER PRIMARY KEY, url TEXT, visit_count INTEGER);
         CREATE TABLE history_visits (id INTEGER PRIMARY KEY, history_item INTEGER, visit_time REAL, title TEXT);
         INSERT INTO history_items VALUES (1, 'https://a.example/', 3), (2, 'about:blank', 1), (3, 'https://b.example/', 1);
         INSERT INTO history_visits VALUES (1, 1, 700000000.5, 'Old title'), (2, 1, 710000000.2, 'A page'),
                                           (3, 2, 705000000.0, ''), (4, 3, 690000000.0, NULL);",
    )
    .unwrap();
}

fn fake_home(binary: bool) -> (tempfile::TempDir, Home) {
    let root = tempfile::tempdir().unwrap();
    let safari = root.path().join("Library/Safari");
    std::fs::create_dir_all(&safari).unwrap();
    write_plist(&safari, binary);
    write_history(&safari);
    let home = Home::new(root.path());
    (root, home)
}

#[test]
fn safari_is_detected_and_counted() {
    let (_root, home) = fake_home(true);
    let sources = detect(&home);
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].browser, "Safari");
    assert_eq!(sources[0].family, Family::Safari);
    assert_eq!(sources[0].label(), "Safari");
    let counted = scan(&home, &Limits::default());
    assert_eq!(counted[0].bookmark_count, Some(3));
    // `about:blank` is not worth importing.
    assert_eq!(counted[0].history_count, Some(2));
    assert!(!axion_import::safari_access_denied(&counted[0].dir));
}

#[test]
fn safari_bookmarks_keep_their_folders_and_the_reading_list() {
    for binary in [true, false] {
        let (_root, home) = fake_home(binary);
        let source = detect(&home).remove(0);
        let data = read(&source, Wanted { bookmarks: true, history: false }, &Limits::default()).unwrap();
        let got: Vec<(String, String, String)> =
            data.bookmarks.iter().map(|b| (b.folder_path(), b.title.clone(), b.url.clone())).collect();
        assert_eq!(
            got,
            [
                (String::new(), "Rust".into(), "https://www.rust-lang.org/".into()),
                ("Dev".into(), "Docs".into(), "https://docs.rs/".into()),
                ("Bookmarks Menu".into(), "Menu item".into(), "https://menu.example/".into()),
            ],
            "binary: {binary}"
        );
        assert_eq!(data.reading_list.len(), 1);
        assert_eq!(data.reading_list[0].0, "https://read.example/later");
        assert_eq!(data.reading_list[0].2, 1_714_557_600);
        assert!(data.history.is_empty());
    }
}

#[test]
fn safari_history_is_newest_first_with_the_newest_title() {
    let (_root, home) = fake_home(true);
    let source = detect(&home).remove(0);
    let data = read(&source, Wanted { bookmarks: false, history: true }, &Limits::default()).unwrap();
    assert_eq!(data.history.len(), 2);
    assert_eq!(data.history[0].url, "https://a.example/");
    assert_eq!(data.history[0].title, "A page");
    assert_eq!(data.history[0].visit_count, 3);
    // 710000000 seconds after 2001-01-01.
    assert_eq!(data.history[0].last_visit, 978_307_200 + 710_000_000);
    assert_eq!(data.history[1].url, "https://b.example/");
    assert_eq!(data.history[1].title, "");
}

#[test]
fn safari_data_lands_in_the_store() {
    let (_root, home) = fake_home(true);
    let source = detect(&home).remove(0);
    let data = read(&source, Wanted::ALL, &Limits::default()).unwrap();
    let store = Store::in_memory().unwrap();
    let report = apply(&store, &data, 1_800_000_000).unwrap();
    assert_eq!((report.bookmarks_added, report.history_added, report.reading_added), (3, 2, 1));
    let again = apply(&store, &data, 1_800_000_000).unwrap();
    assert_eq!((again.bookmarks_added, again.history_added, again.reading_added), (0, 0, 0));
}

#[test]
fn a_broken_plist_is_an_error_not_a_panic() {
    let (root, home) = fake_home(true);
    std::fs::write(root.path().join("Library/Safari/Bookmarks.plist"), b"not a plist").unwrap();
    let source = detect(&home).remove(0);
    assert!(read(&source, Wanted { bookmarks: true, history: false }, &Limits::default()).is_err());
}

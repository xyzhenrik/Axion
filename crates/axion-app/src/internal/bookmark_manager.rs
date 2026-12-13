//! `axion://bookmarks/`: the bookmark manager. All bookmarks with folders on the left, search,
//! add, edit (title, address, folder), delete, open (also in a new tab), copy the address and
//! export as an HTML file.

use axion_i18n::tr;
use axion_store::Bookmark;

pub fn strings() -> Vec<(&'static str, String)> {
    let s = |k: &'static str, v: &str| (k, v.to_owned());
    vec![
        s("__title", tr("Bookmarks")),
        s("Bookmarks", tr("Bookmarks")),
        s("Title", tr("Title")),
        s("Folder (empty: bookmarks bar)", tr("Folder (empty: bookmarks bar)")),
        s("Save", tr("Save")),
        s("Cancel", tr("Cancel")),
        s("Delete", tr("Delete")),
        s("Delete?", tr("Delete?")),
        s("Edit", tr("Edit")),
        s("Export", tr("Export")),
        s("Copy Link", tr("Copy Link")),
        s("Open in New Tab", tr("Open in New Tab")),
        s("Add Bookmark", tr("Add Bookmark")),
        s("Search bookmarks", tr("Search bookmarks")),
        s("All bookmarks", tr("All bookmarks")),
        s("Bookmarks bar", tr("Bookmarks bar")),
        s("No bookmarks match.", tr("No bookmarks match.")),
        s("No bookmarks yet.", tr("No bookmarks yet.")),
        s("No Results", tr("No Results")),
        s("No Bookmarks", tr("No Bookmarks")),
        s("Bookmarks you add appear here.", tr("Bookmarks you add appear here.")),
    ]
}

/// The page's data.
pub fn data_json(bookmarks: &[Bookmark]) -> String {
    let items: Vec<_> = bookmarks
        .iter()
        .map(|b| serde_json::json!({ "id": b.id, "url": b.url, "title": b.title, "folder": b.folder_path }))
        .collect();
    serde_json::json!({ "items": items }).to_string()
}

/// What the page asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Load,
    Open { url: String, new_tab: bool },
    Add { title: String, url: String, folder: String },
    Update { id: i64, title: String, url: String, folder: String },
    Remove(i64),
    Copy(String),
}

pub fn parse(message: &str) -> Option<Message> {
    let v: serde_json::Value = serde_json::from_str(message).ok()?;
    let text = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().trim().to_owned();
    Some(match v.get("action")?.as_str()? {
        "load" => Message::Load,
        "open" => Message::Open {
            url: text("url"),
            new_tab: v.get("newtab").and_then(|x| x.as_bool()).unwrap_or(false),
        },
        "add" => {
            Message::Add { title: text("title"), url: text("url"), folder: clean_folder(&text("folder")) }
        }
        "update" => Message::Update {
            id: v.get("id")?.as_i64()?,
            title: text("title"),
            url: text("url"),
            folder: clean_folder(&text("folder")),
        },
        "remove" => Message::Remove(v.get("id")?.as_i64()?),
        "copy" => Message::Copy(text("url")),
        _ => return None,
    })
}

/// "Dev/Rust" and " Dev /  Rust " both become "Dev / Rust"; empty parts disappear.
pub fn clean_folder(path: &str) -> String {
    path.split('/').map(str::trim).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" / ")
}

/// The address a bookmark may be saved or opened with: a web, file or Axion page address.
pub fn usable_url(url: &str) -> Option<String> {
    let url = url.trim();
    let lower = url.to_ascii_lowercase();
    let ok = ["http://", "https://", "file://", "ftp://"].iter().any(|s| lower.starts_with(s))
        || super::page_of_url(url).is_some();
    (ok && !url.contains(char::is_whitespace)).then(|| url.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_lists_every_bookmark() {
        let b = Bookmark {
            id: 4,
            url: "https://a/".into(),
            title: "A".into(),
            folder: None,
            position: 0,
            folder_path: "Dev / Rust".into(),
        };
        let v: serde_json::Value = serde_json::from_str(&data_json(&[b])).expect("json");
        assert_eq!(v["items"][0]["id"], 4);
        assert_eq!(v["items"][0]["folder"], "Dev / Rust");
    }

    #[test]
    fn messages_parse_and_trim() {
        assert_eq!(
            parse(r#"{"action":"add","title":" T ","url":" https://x.example/ ","folder":"a/ b //c"}"#),
            Some(Message::Add {
                title: "T".into(),
                url: "https://x.example/".into(),
                folder: "a / b / c".into()
            })
        );
        assert_eq!(
            parse(r#"{"action":"open","url":"https://x/","newtab":true}"#),
            Some(Message::Open { url: "https://x/".into(), new_tab: true })
        );
        assert_eq!(parse(r#"{"action":"remove","id":9}"#), Some(Message::Remove(9)));
        assert_eq!(parse(r#"{"action":"update","title":"x"}"#), None, "an update needs an id");
        assert_eq!(parse(r#"{"action":"format-disk"}"#), None);
    }

    #[test]
    fn only_sane_addresses_are_saved_or_opened() {
        assert!(usable_url("https://example.com/a?b=1").is_some());
        assert!(usable_url("HTTP://example.com").is_some());
        assert!(usable_url("axion://flags/").is_some());
        assert!(usable_url("javascript:alert(1)").is_none());
        assert!(usable_url("data:text/html,x").is_none());
        assert!(usable_url("https://a b/").is_none());
        assert!(usable_url("").is_none());
    }
}

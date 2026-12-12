//! Suggestions under the address field while typing: what the input itself means (a search or
//! an address), then matching bookmarks and history - as a panel under the field, navigable with ↑/↓.

use axion_store::Store;

use crate::url::{is_address, resolve_input};

const MAX_HISTORY: usize = 6;
const MAX_BOOKMARKS: usize = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Search,
    Address,
    Bookmark,
    History,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub kind: Kind,
    pub title: String,
    /// What opening it loads.
    pub url: String,
}

/// Which page's icon the address field shows while the user edits the address: the selected
/// suggestion's, else the top one's (a search has no site: globe). `None` = globe. Cache lookups
/// only (`favicon_node` falls back to the globe for unknown hosts).
pub fn typing_icon_url<'a>(selected: Option<&'a Suggestion>, items: &'a [Suggestion]) -> Option<&'a str> {
    let pick = selected.or_else(|| items.first())?;
    (pick.kind != Kind::Search).then_some(pick.url.as_str())
}

/// Suggestions for `input`, best first. The first one is always what the input means itself.
pub fn suggest(input: &str, store: Option<&Store>, search_url: &str, now: i64) -> Vec<Suggestion> {
    let query = input.trim();
    let Some(own) = resolve_input(query, search_url) else { return Vec::new() };
    let mut out = vec![if is_address(query) {
        Suggestion { kind: Kind::Address, title: query.to_owned(), url: own }
    } else {
        Suggestion {
            kind: Kind::Search,
            title: axion_i18n::tr_fmt!("Search for “{query}”", query = query),
            url: own,
        }
    }];
    let Some(store) = store else { return out };
    let push = |s: Suggestion, out: &mut Vec<Suggestion>| {
        if !out.iter().any(|o| o.url == s.url) {
            out.push(s);
        }
    };
    match store.search_bookmarks(query, MAX_BOOKMARKS) {
        Ok(found) => {
            for b in found {
                push(Suggestion { kind: Kind::Bookmark, title: b.title, url: b.url }, &mut out);
            }
        }
        Err(e) => tracing::warn!("bookmark search failed: {e}"),
    }
    match store.search_history(query, MAX_HISTORY, now) {
        Ok(found) => {
            for h in found {
                push(Suggestion { kind: Kind::History, title: h.title, url: h.url }, &mut out);
            }
        }
        Err(e) => tracing::warn!("history search failed: {e}"),
    }
    out
}

/// What can be shown for `input` at once, before the stored matches arrive (see
/// `suggest_worker`): what the input itself means, then those of `previous` (the list shown for
/// what was typed before) that still match every word of it. Keeps the card steady while typing
/// instead of shrinking to one row and growing again at each key.
pub fn provisional(input: &str, search_url: &str, previous: &[Suggestion]) -> Vec<Suggestion> {
    let mut out = suggest(input, None, search_url, 0);
    let words: Vec<String> = input.split_whitespace().map(str::to_lowercase).collect();
    for old in previous.iter().filter(|s| matches!(s.kind, Kind::Bookmark | Kind::History)) {
        let (url, title) = (old.url.to_lowercase(), old.title.to_lowercase());
        let matches = words.iter().all(|w| url.contains(w.as_str()) || title.contains(w.as_str()));
        if matches && !out.iter().any(|o| o.url == old.url) {
            out.push(old.clone());
        }
    }
    out
}

/// The suggestions shown under the address field while it is edited (the kit draws them:
/// `browser::screens::toolbar`), with the row chosen with ↑/↓.
#[derive(Default)]
pub struct SuggestionList {
    items: Vec<Suggestion>,
    selected: Option<usize>,
    query: String,
    shown: bool,
}

impl SuggestionList {
    pub fn is_visible(&self) -> bool {
        self.shown && !self.items.is_empty()
    }

    /// Updates the list for `query`. Returns without work when the query didn't change.
    pub fn update(&mut self, query: &str, items: impl FnOnce() -> Vec<Suggestion>) {
        self.shown = true;
        if query == self.query {
            return;
        }
        self.query = query.to_owned();
        self.items = if query.trim().is_empty() { Vec::new() } else { items() };
        self.selected = None;
    }

    /// The query the list was last built for.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// The rows shown now.
    pub fn items(&self) -> &[Suggestion] {
        &self.items
    }

    /// The full list for `query` arrived (from the worker): replaces the rows when the list is
    /// still for that query. A selected row stays selected while it is still there.
    pub fn set_items(&mut self, query: &str, items: Vec<Suggestion>) {
        if query != self.query || items == self.items {
            return;
        }
        let selected = self.selected.and_then(|i| self.items.get(i)).map(|s| s.url.clone());
        self.items = if query.trim().is_empty() { Vec::new() } else { items };
        self.selected = selected.and_then(|url| self.items.iter().position(|s| s.url == url));
    }

    pub fn hide(&mut self) {
        self.items.clear();
        self.query.clear();
        self.selected = None;
        self.shown = false;
    }

    /// ↑/↓: moves the selection (`None` = the typed text).
    pub fn move_selection(&mut self, delta: isize) -> Option<&Suggestion> {
        if self.items.is_empty() {
            return None;
        }
        let n = self.items.len() as isize;
        let current = self.selected.map_or(-1, |i| i as isize);
        let next = (current + delta).clamp(-1, n - 1);
        self.selected = (next >= 0).then_some(next as usize);
        self.selected.and_then(|i| self.items.get(i))
    }

    /// The icon source for the address field while typing (see `typing_icon_url`).
    pub fn typing_icon_url(&self) -> Option<&str> {
        typing_icon_url(self.selected(), &self.items)
    }

    pub fn selected(&self) -> Option<&Suggestion> {
        self.selected.and_then(|i| self.items.get(i))
    }

    /// The selected row's index.
    pub fn selected_index(&self) -> Option<usize> {
        self.selected
    }

    pub fn get(&self, index: usize) -> Option<&Suggestion> {
        self.items.get(index)
    }
}

#[cfg(test)]
mod tests {
    fn sug(kind: Kind, url: &str) -> Suggestion {
        Suggestion { kind, title: String::new(), url: url.into() }
    }

    #[test]
    fn provisional_rows_keep_what_still_matches() {
        let mut kept = sug(Kind::History, "https://music.example/");
        kept.title = "Music".into();
        let previous = [
            sug(Kind::Search, "https://s/?q=mu"),
            kept.clone(),
            sug(Kind::Bookmark, "https://mail.example/"),
        ];
        let rows = provisional("mus", "https://s/?q={}", &previous);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].kind, Kind::Search, "what the input means comes first");
        assert_eq!(rows[1], kept);
    }

    #[test]
    fn typing_icon_choice() {
        let items = [
            sug(Kind::Search, "https://s/?q=x"),
            sug(Kind::History, "https://a.com/"),
            sug(Kind::Address, "https://b.com/"),
        ];
        assert_eq!(typing_icon_url(None, &items), None);
        assert_eq!(typing_icon_url(Some(&items[1]), &items), Some("https://a.com/"));
        assert_eq!(typing_icon_url(Some(&items[0]), &items), None);
        assert_eq!(typing_icon_url(None, &items[2..]), Some("https://b.com/"));
        assert_eq!(typing_icon_url(None, &[]), None);
    }

    use super::*;

    const SEARCH: &str = "https://search.example/?q={}";

    #[test]
    fn first_row_is_the_input_itself() {
        let s = suggest("liquid glass", None, SEARCH, 0);
        assert_eq!(s[0].kind, Kind::Search);
        assert_eq!(s[0].url, "https://search.example/?q=liquid+glass");
        let s = suggest("example.com", None, SEARCH, 0);
        assert_eq!(s[0].kind, Kind::Address);
        assert_eq!(s[0].url, "https://example.com");
        assert!(suggest("  ", None, SEARCH, 0).is_empty());
    }

    #[test]
    fn adds_bookmarks_and_history_without_duplicates() {
        let store = Store::in_memory().unwrap();
        store.record_visit("https://www.rust-lang.org/", "Rust", 100).unwrap();
        store.record_visit("https://doc.rust-lang.org/", "Docs", 100).unwrap();
        store.add_bookmark("https://www.rust-lang.org/", "Rust", 100).unwrap();
        let s = suggest("rust", Some(&store), SEARCH, 200);
        let urls: Vec<&str> = s.iter().map(|s| s.url.as_str()).collect();
        assert_eq!(
            urls,
            vec![
                "https://search.example/?q=rust",
                "https://www.rust-lang.org/",
                "https://doc.rust-lang.org/"
            ]
        );
        assert_eq!(s[1].kind, Kind::Bookmark);
    }
}

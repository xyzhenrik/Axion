//! What the address field and the Search Everything panel list while typing: what the input
//! itself means (a search or an address), then the best matches of the index (`axion_store::search`)
//! in sections - Top Hit, Open Tabs, Bookmarks, History, Reading List, Downloads, Playlist,
//! Settings, Commands, Search Suggestions - as a panel under the field, navigable with ↑/↓.
//!
//! The matching is `axion_store::search` (on `suggest_worker`'s thread); this module turns its
//! hits into rows ([`assemble`]: sections, caps, no page twice) and keeps the list the user
//! moves through ([`SuggestionList`]).

use std::collections::HashSet;

use axion_store::search::{Entry, Hit, Source};

use crate::url::{is_address, resolve_input};

/// Matches scoring less than this are no "Top Hit" (a typo or a part in the middle of a word
/// is not what the user is most likely after).
const TOP_HIT_MIN_SCORE: f32 = 60.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// What the input means as a search.
    Search,
    /// What the input means as an address.
    Address,
    Bookmark,
    History,
    /// An open tab: opening it switches to it.
    Tab,
    ReadingList,
    Download,
    Playlist,
    /// A row of Settings (its address is `settings:PANE[/PAGE]`).
    Setting,
    /// A browser action (its address is the action's name in the keymap).
    Command,
}

/// The sections of the list, in the order they are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Section {
    TopHit,
    OpenTabs,
    Bookmarks,
    History,
    ReadingList,
    Downloads,
    Playlist,
    Settings,
    Commands,
    SearchSuggestions,
}

impl Section {
    /// The sections that list the index's hits, in order, with their source.
    const OF_SOURCE: [(Section, Source); 8] = [
        (Section::OpenTabs, Source::Tab),
        (Section::Bookmarks, Source::Bookmark),
        (Section::History, Source::History),
        (Section::ReadingList, Source::ReadingList),
        (Section::Downloads, Source::Download),
        (Section::Playlist, Source::Playlist),
        (Section::Settings, Source::Setting),
        (Section::Commands, Source::Command),
    ];

    /// The header the section shows (translated).
    pub fn title(self) -> &'static str {
        use axion_i18n::tr;
        match self {
            Section::TopHit => tr("Top Hit"),
            Section::OpenTabs => tr("Open Tabs"),
            Section::Bookmarks => tr("Bookmarks"),
            Section::History => tr("History"),
            Section::ReadingList => tr("Reading List"),
            Section::Downloads => tr("Downloads"),
            Section::Playlist => tr("Playlist"),
            Section::Settings => tr("Settings"),
            Section::Commands => tr("Commands"),
            Section::SearchSuggestions => tr("Search Suggestions"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub kind: Kind,
    pub section: Section,
    pub title: String,
    /// What opening it loads (see [`Kind`] for the rows that are no pages).
    pub url: String,
    /// A second line of text: a bookmark's folder, a Settings row's pane, a command's group.
    pub detail: String,
    /// What the index entry carried (an open tab's view id, a download's id).
    pub tag: i64,
}

impl Suggestion {
    pub fn new(kind: Kind, section: Section, title: impl Into<String>, url: impl Into<String>) -> Self {
        Self { kind, section, title: title.into(), url: url.into(), detail: String::new(), tag: 0 }
    }

    /// Whether it is a page (it has a site to show an icon for and a host to complete).
    pub fn is_page(&self) -> bool {
        matches!(
            self.kind,
            Kind::Address | Kind::Bookmark | Kind::History | Kind::Tab | Kind::ReadingList | Kind::Playlist
        )
    }
}

/// The row an index hit becomes, in `section`.
pub fn row_of(hit: &Hit, section: Section) -> Suggestion {
    let e = &hit.entry;
    let kind = match e.source {
        Source::Tab => Kind::Tab,
        Source::Bookmark => Kind::Bookmark,
        Source::History => Kind::History,
        Source::ReadingList => Kind::ReadingList,
        Source::Download => Kind::Download,
        Source::Playlist => Kind::Playlist,
        Source::Setting => Kind::Setting,
        Source::Command => Kind::Command,
    };
    Suggestion {
        kind,
        section,
        title: e.title.clone(),
        url: e.url.clone(),
        detail: e.detail.clone(),
        tag: e.tag,
    }
}

/// How many rows to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// At most this many per section (the Top Hit is one more).
    pub per_section: usize,
    /// At most this many rows in all.
    pub max: usize,
}

/// What the input itself means, as the row of the Search Suggestions section (a search), or
/// an address row; `None` for empty input or text that cannot be opened.
pub fn own_row(input: &str, search_url: &str) -> Option<Suggestion> {
    let query = input.trim();
    let own = resolve_input(query, search_url)?;
    Some(if is_address(query) {
        Suggestion::new(Kind::Address, Section::SearchSuggestions, query, own)
    } else {
        Suggestion::new(
            Kind::Search,
            Section::SearchSuggestions,
            axion_i18n::tr_fmt!("Search for “{query}”", query = query),
            own,
        )
    })
}

/// The list for `hits` (best first, as the index returns them) and the input's own row:
/// the best match as the Top Hit, then each section's best matches (a page once: an open
/// tab hides its bookmark and history rows), the input's own row last. Not more than
/// `layout.max` rows.
pub fn assemble(own: Option<Suggestion>, hits: &[Hit], layout: &Layout) -> Vec<Suggestion> {
    let mut out: Vec<Suggestion> = Vec::new();
    let reserved = usize::from(own.is_some());
    let budget = layout.max.saturating_sub(reserved).max(1);
    let mut seen: HashSet<&str> = HashSet::new();
    let top = hits.iter().find(|h| {
        h.score >= TOP_HIT_MIN_SCORE
            && !matches!(h.entry.source, Source::Setting | Source::Command | Source::Download)
    });
    if let Some(top) = top {
        out.push(row_of(top, Section::TopHit));
        seen.insert(&top.entry.url);
    }
    for (section, source) in Section::OF_SOURCE {
        let mut taken = 0;
        for hit in hits.iter().filter(|h| h.entry.source == source) {
            if out.len() >= budget || taken >= layout.per_section {
                break;
            }
            if !seen.insert(&hit.entry.url) {
                continue;
            }
            out.push(row_of(hit, section));
            taken += 1;
        }
    }
    if let Some(own) = own {
        match own.kind {
            // A page of the typed site in the list makes the address redundant; else it is
            // the Top Hit when nothing better is, and comes last when something is.
            Kind::Address if out.iter().any(|r| r.is_page() && same_site(&r.url, &own.url)) => {}
            Kind::Address if top.is_none() => {
                let mut own = own;
                own.section = Section::TopHit;
                out.insert(0, own);
            }
            _ => out.push(own),
        }
    }
    out
}

fn same_site(a: &str, b: &str) -> bool {
    let host = |u: &str| axion_kit::controls::address_field::display_host(u).to_lowercase();
    host(a) == host(b)
}

/// The index entries for the search panel's and the address field's volatile sources.
pub fn entry(
    source: Source,
    key: impl Into<String>,
    title: &str,
    url: &str,
    detail: &str,
    tag: i64,
) -> Entry {
    let mut e = Entry::new(source, key, title, url);
    e.detail = detail.to_owned();
    e.tag = tag;
    e
}

/// Which page's icon the address field shows while the user edits the address: the selected
/// suggestion's, else the first page's (a search has no site: globe). `None` = globe. Cache
/// lookups only (`favicon_node` falls back to the globe for unknown hosts).
pub fn typing_icon_url<'a>(selected: Option<&'a Suggestion>, items: &'a [Suggestion]) -> Option<&'a str> {
    let pick = selected.or_else(|| items.first())?;
    pick.is_page().then_some(pick.url.as_str())
}

/// What can be shown for `input` at once, before the matches arrive (see `suggest_worker`):
/// those of `previous` (the list shown for what was typed before) that still contain every
/// word of the input, then what the input itself means. Keeps the card steady while typing
/// instead of shrinking to one row and growing again at each key.
pub fn provisional(input: &str, search_url: &str, previous: &[Suggestion]) -> Vec<Suggestion> {
    let words: Vec<String> = axion_store::search::fold::words(&axion_store::search::fold::fold(input))
        .map(str::to_owned)
        .collect();
    let mut out: Vec<Suggestion> = Vec::new();
    for old in previous.iter().filter(|s| !matches!(s.kind, Kind::Search | Kind::Address)) {
        let text = axion_store::search::fold::fold(&format!("{} {} {}", old.title, old.url, old.detail));
        if words.iter().all(|w| text.contains(w.as_str())) && !out.iter().any(|o| o.url == old.url) {
            out.push(old.clone());
        }
    }
    if let Some(own) = own_row(input, search_url) {
        match own.kind {
            Kind::Address if out.is_empty() => {
                let mut own = own;
                own.section = Section::TopHit;
                out.push(own);
            }
            Kind::Address => {}
            _ => out.push(own),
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
        let selected = self.selected.and_then(|i| self.items.get(i)).map(|s| (s.kind, s.url.clone()));
        self.items = if query.trim().is_empty() { Vec::new() } else { items };
        self.selected =
            selected.and_then(|(k, url)| self.items.iter().position(|s| s.kind == k && s.url == url));
    }

    /// Forgets the query, so the next update asks again (after a row was deleted).
    pub fn forget_query(&mut self) {
        self.query.clear();
    }

    /// Drops row `index` (it was deleted).
    pub fn remove(&mut self, index: usize) {
        if index < self.items.len() {
            self.items.remove(index);
            self.selected = None;
        }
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

    /// The Top Hit, if the list has one.
    pub fn top_hit(&self) -> Option<&Suggestion> {
        self.items.first().filter(|s| s.section == Section::TopHit)
    }
}

#[cfg(test)]
mod tests {
    use axion_store::search::{Params, SearchIndex};

    use super::*;

    const SEARCH: &str = "https://search.example/?q={}";
    const NOW: i64 = 1_800_000_000;
    const DAY: i64 = 86_400;

    fn sug(kind: Kind, url: &str) -> Suggestion {
        Suggestion::new(kind, Section::History, "", url)
    }

    fn history(url: &str, title: &str, visits: u32, days_ago: i64) -> Entry {
        let mut e = Entry::new(Source::History, url, title, url);
        e.visits = visits;
        e.last_visit = NOW - days_ago * DAY;
        e
    }

    fn index() -> SearchIndex {
        let mut i = SearchIndex::new();
        for n in 0..6 {
            i.upsert(history(&format!("https://rust{n}.example/page"), &format!("Rust page {n}"), 5 + n, 1));
        }
        i.upsert(history("https://www.rust-lang.org/", "Rust Programming Language", 40, 1));
        for n in 0..5 {
            let mut b = Entry::new(
                Source::Bookmark,
                n.to_string(),
                format!("Rust bookmark {n}"),
                format!("https://bm{n}.example/"),
            );
            b.detail = "Dev / Rust".into();
            i.upsert(b);
        }
        for n in 0..4 {
            let mut t = Entry::new(
                Source::Tab,
                n.to_string(),
                format!("Rust tab {n}"),
                format!("https://tab{n}.example/"),
            );
            t.tag = n;
            i.upsert(t);
        }
        // The same page as a tab, a bookmark and a history entry.
        i.upsert(Entry::new(Source::Tab, "9", "Rust docs", "https://doc.rust-lang.org/"));
        i.upsert(Entry::new(Source::Bookmark, "9", "Rust docs", "https://doc.rust-lang.org/"));
        i.upsert(history("https://doc.rust-lang.org/", "Rust docs", 3, 1));
        i.upsert(Entry::new(Source::Download, "1", "rust-book.pdf", "https://files.example/rust-book.pdf"));
        i.upsert(Entry::new(Source::Setting, "s", "Rust style options", "settings:general"));
        i.upsert(Entry::new(Source::Command, "c", "Rust command", "new_tab"));
        i
    }

    fn rows(query: &str, layout: Layout) -> Vec<Suggestion> {
        let hits = index().search(query, &Params { now: NOW, per_source: 12, ..Params::default() });
        assemble(own_row(query, SEARCH), &hits, &layout)
    }

    fn sections(rows: &[Suggestion]) -> Vec<Section> {
        let mut out: Vec<Section> = Vec::new();
        for r in rows {
            if out.last() != Some(&r.section) {
                out.push(r.section);
            }
        }
        out
    }

    #[test]
    fn sections_come_in_order_and_each_holds_at_most_its_cap() {
        let r = rows("rust", Layout { per_section: 3, max: 30 });
        assert_eq!(
            sections(&r),
            [
                Section::TopHit,
                Section::OpenTabs,
                Section::Bookmarks,
                Section::History,
                Section::Downloads,
                Section::Settings,
                Section::Commands,
                Section::SearchSuggestions
            ]
        );
        for s in [Section::OpenTabs, Section::Bookmarks, Section::History] {
            assert_eq!(r.iter().filter(|x| x.section == s).count(), 3, "{s:?}");
        }
        assert_eq!(r.iter().filter(|x| x.section == Section::TopHit).count(), 1);
        assert_eq!(r.last().map(|x| x.kind), Some(Kind::Search));
    }

    #[test]
    fn the_total_is_capped_and_the_search_row_stays() {
        let r = rows("rust", Layout { per_section: 3, max: 6 });
        assert_eq!(r.len(), 6);
        assert_eq!(r.last().map(|x| x.kind), Some(Kind::Search));
        assert_eq!(r[0].section, Section::TopHit);
    }

    #[test]
    fn a_page_is_listed_once_and_the_tab_wins() {
        let r = rows("rust docs", Layout { per_section: 3, max: 30 });
        let docs: Vec<&Suggestion> = r.iter().filter(|s| s.url == "https://doc.rust-lang.org/").collect();
        assert_eq!(docs.len(), 1, "{r:?}");
        assert!(matches!(docs[0].section, Section::TopHit | Section::OpenTabs));
        assert_eq!(docs[0].kind, Kind::Tab);
    }

    #[test]
    fn weak_matches_are_no_top_hit_and_settings_never_are() {
        // "rst pro": a typo match scores low.
        let r = rows("rustt", Layout { per_section: 3, max: 30 });
        assert!(r.iter().all(|s| s.section != Section::TopHit) || r[0].kind != Kind::Setting);
        let mut only_setting = SearchIndex::new();
        only_setting.upsert(Entry::new(Source::Setting, "s", "Downloads", "settings:general"));
        let hits = only_setting.search("downloads", &Params { now: NOW, ..Params::default() });
        let r = assemble(None, &hits, &Layout { per_section: 3, max: 10 });
        assert_eq!(sections(&r), [Section::Settings]);
    }

    #[test]
    fn an_address_is_the_top_hit_only_when_nothing_better_is() {
        let hits = index().search("zzz.example", &Params { now: NOW, ..Params::default() });
        let r = assemble(own_row("zzz.example", SEARCH), &hits, &Layout { per_section: 3, max: 10 });
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].kind, r[0].section), (Kind::Address, Section::TopHit));
        // A page of the same site is the Top Hit, the address adds nothing.
        let hits = index().search("rust-lang.org", &Params { now: NOW, ..Params::default() });
        let r = assemble(own_row("rust-lang.org", SEARCH), &hits, &Layout { per_section: 3, max: 10 });
        assert!(r.iter().all(|s| s.kind != Kind::Address), "{r:?}");
    }

    #[test]
    fn a_search_is_the_last_row() {
        let r = own_row("liquid glass", SEARCH).expect("row");
        assert_eq!((r.kind, r.section), (Kind::Search, Section::SearchSuggestions));
        assert_eq!(r.url, "https://search.example/?q=liquid+glass");
        let a = own_row("example.com", SEARCH).expect("row");
        assert_eq!(a.kind, Kind::Address);
        assert_eq!(a.url, "https://example.com");
        assert!(own_row("  ", SEARCH).is_none());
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
        let rows = provisional("mus", SEARCH, &previous);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], kept);
        assert_eq!(rows[1].kind, Kind::Search, "what the input means comes last");
    }

    #[test]
    fn typing_icon_choice() {
        let items = [
            sug(Kind::History, "https://a.com/"),
            sug(Kind::Search, "https://s/?q=x"),
            sug(Kind::Address, "https://b.com/"),
        ];
        assert_eq!(typing_icon_url(None, &items), Some("https://a.com/"));
        assert_eq!(typing_icon_url(Some(&items[0]), &items), Some("https://a.com/"));
        assert_eq!(typing_icon_url(Some(&items[1]), &items), None);
        assert_eq!(typing_icon_url(None, &items[2..]), Some("https://b.com/"));
        assert_eq!(typing_icon_url(None, &[]), None);
        assert_eq!(typing_icon_url(None, &[sug(Kind::Setting, "settings:tabs")]), None);
    }

    #[test]
    fn the_selection_moves_and_survives_new_rows() {
        let mut list = SuggestionList::default();
        list.update("ab", || vec![sug(Kind::History, "https://a/"), sug(Kind::History, "https://b/")]);
        assert!(list.selected().is_none());
        list.move_selection(1);
        list.move_selection(1);
        assert_eq!(list.selected().map(|s| s.url.as_str()), Some("https://b/"));
        list.move_selection(1);
        assert_eq!(list.selected_index(), Some(1), "stays on the last row");
        list.set_items("ab", vec![sug(Kind::History, "https://c/"), sug(Kind::History, "https://b/")]);
        assert_eq!(list.selected_index(), Some(1));
        list.move_selection(-5);
        assert!(list.selected().is_none());
        // Answers for older text are dropped.
        list.set_items("a", vec![sug(Kind::History, "https://z/")]);
        assert_eq!(list.items().len(), 2);
    }
}

//! The Search Everything panel's state (Ctrl+K): the query, the rows the index returned for it
//! (`suggest_worker`, the panel's channel), the selected row and the part of the list in view
//! (`search_everything.max_rows` rows; the list scrolls with the selection). The kit draws it
//! (`browser/screens/everything.rs`); the browser opens rows (`browser/search.rs`).
//!
//! Keys (those no field used): ↑/↓ move the selection (wrapping), Page Up/Down a page, Return
//! opens the selected row, Shift+Return in a new tab, Alt+Return in a new tab behind. Esc closes
//! (the popover does that).

use std::ops::Range;

use axion_config::{Chord, Config, Key};

use crate::suggestions::Suggestion;

/// The rows in view at least and at most (`search_everything.max_rows` is clamped).
const MIN_ROWS: usize = 3;
const MAX_ROWS: usize = 20;

/// How a row opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenHow {
    /// In the shown tab (an open tab: switches to it).
    Here,
    /// In a new tab that comes to the front (Shift+Return).
    NewTab,
    /// In a new tab behind the shown one (Alt+Return).
    BackgroundTab,
}

/// What a key did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyResult {
    Ignored,
    /// The selection or the part in view moved.
    Moved,
    /// Open the selected row.
    Open(OpenHow),
}

#[derive(Default)]
pub struct SearchPanel {
    open: bool,
    query: String,
    items: Vec<Suggestion>,
    selected: usize,
    /// The first row in view.
    offset: usize,
    max_rows: usize,
    /// The newest request's id: answers with another one are dropped.
    generation: u64,
}

impl SearchPanel {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens with an empty query and no rows (the first answer fills it).
    pub fn open(&mut self, config: &Config) {
        self.open = true;
        self.max_rows = (config.search_everything.max_rows as usize).clamp(MIN_ROWS, MAX_ROWS);
        self.query.clear();
        self.items.clear();
        self.selected = 0;
        self.offset = 0;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.items.clear();
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// What the field holds now; returns whether it changed (then the rows are asked for).
    pub fn set_query(&mut self, text: &str) -> bool {
        if text == self.query {
            return false;
        }
        text.clone_into(&mut self.query);
        true
    }

    /// The id of the request that was just sent.
    pub fn set_generation(&mut self, generation: u64) {
        self.generation = generation;
    }

    /// The rows for the request `generation` arrived. Dropped (`false`) when a newer request was
    /// sent since, or the panel is closed. The selected row stays selected while it is still
    /// there; else the first one is.
    pub fn set_items(&mut self, generation: u64, text: &str, items: Vec<Suggestion>) -> bool {
        if !self.open || generation != self.generation || text != self.query {
            return false;
        }
        if items == self.items {
            return false;
        }
        let keep = self.items.get(self.selected).map(|s| (s.kind, s.url.clone()));
        self.items = items;
        self.selected = keep
            .and_then(|(kind, url)| self.items.iter().position(|s| s.kind == kind && s.url == url))
            .unwrap_or(0);
        self.offset = 0;
        self.scroll_to_selection();
        true
    }

    pub fn rows(&self) -> &[Suggestion] {
        &self.items
    }

    /// The selected row's index.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// The rows in view, as a range of [`SearchPanel::rows`].
    pub fn visible(&self) -> Range<usize> {
        self.offset..(self.offset + self.max_rows).min(self.items.len())
    }

    /// The row at `position`, or the selected one.
    pub fn row_at(&self, position: Option<usize>) -> Option<&Suggestion> {
        self.items.get(position.unwrap_or(self.selected))
    }

    /// Moves the selection by `delta` rows, wrapping, keeping it in view.
    pub fn move_selection(&mut self, delta: isize) {
        let n = self.items.len() as isize;
        if n == 0 {
            return;
        }
        self.selected = (self.selected as isize + delta).rem_euclid(n) as usize;
        self.scroll_to_selection();
    }

    /// A page up or down: no wrapping.
    fn move_page(&mut self, delta: isize) {
        if self.items.is_empty() {
            return;
        }
        let last = self.items.len() as isize - 1;
        self.selected = (self.selected as isize + delta).clamp(0, last) as usize;
        self.scroll_to_selection();
    }

    fn scroll_to_selection(&mut self) {
        let rows = self.max_rows.max(1);
        if self.selected < self.offset {
            self.offset = self.selected;
        } else if self.selected >= self.offset + rows {
            self.offset = self.selected + 1 - rows;
        }
        self.offset = self.offset.min(self.items.len().saturating_sub(rows));
    }

    /// A key no field used.
    pub fn handle_key(&mut self, chord: &Chord) -> KeyResult {
        let Key::Named(name) = &chord.key else { return KeyResult::Ignored };
        let m = chord.modifiers;
        let plain = m.is_empty();
        match name.as_str() {
            "Up" if plain => self.move_selection(-1),
            "Down" if plain => self.move_selection(1),
            "PageUp" if plain => self.move_page(-(self.max_rows as isize)),
            "PageDown" if plain => self.move_page(self.max_rows as isize),
            "Enter" if !m.ctrl && !m.logo && !(m.shift && m.alt) => {
                if self.items.is_empty() {
                    return KeyResult::Ignored;
                }
                return KeyResult::Open(match (m.shift, m.alt) {
                    (true, _) => OpenHow::NewTab,
                    (_, true) => OpenHow::BackgroundTab,
                    _ => OpenHow::Here,
                });
            }
            _ => return KeyResult::Ignored,
        }
        KeyResult::Moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::suggestions::{Kind, Section};

    fn rows(n: usize) -> Vec<Suggestion> {
        (0..n)
            .map(|i| {
                Suggestion::new(
                    Kind::History,
                    Section::History,
                    format!("Page {i}"),
                    format!("https://p{i}.example/"),
                )
            })
            .collect()
    }

    fn chord(s: &str) -> Chord {
        s.parse().expect("chord")
    }

    fn opened(n: usize) -> SearchPanel {
        let mut p = SearchPanel::default();
        p.open(&Config::default());
        p.set_query("page");
        p.set_generation(1);
        assert_eq!(p.set_items(1, "page", rows(n)), n > 0);
        p
    }

    #[test]
    fn arrows_move_and_wrap_and_the_list_scrolls_with_the_selection() {
        let mut p = opened(20);
        assert_eq!((p.selected(), p.visible()), (0, 0..8));
        assert_eq!(p.handle_key(&chord("Up")), KeyResult::Moved);
        assert_eq!(p.selected(), 19, "wraps to the last row");
        assert_eq!(p.visible(), 12..20, "and scrolls to it");
        p.handle_key(&chord("Down"));
        assert_eq!((p.selected(), p.visible()), (0, 0..8));
        for _ in 0..8 {
            p.handle_key(&chord("Down"));
        }
        assert_eq!((p.selected(), p.visible()), (8, 1..9), "scrolls one row at a time");
        p.handle_key(&chord("PageDown"));
        assert_eq!(p.selected(), 16);
        p.handle_key(&chord("PageDown"));
        p.handle_key(&chord("PageDown"));
        assert_eq!(p.selected(), 19, "pages do not wrap");
        p.handle_key(&chord("PageUp"));
        assert_eq!(p.selected(), 11);
        assert!(p.visible().contains(&11));
    }

    #[test]
    fn at_most_max_rows_are_in_view() {
        let mut config = Config::default();
        config.search_everything.max_rows = 5;
        let mut p = SearchPanel::default();
        p.open(&config);
        p.set_query("x");
        p.set_generation(1);
        p.set_items(1, "x", rows(30));
        assert_eq!(p.visible(), 0..5);
        config.search_everything.max_rows = 1000;
        p.open(&config);
        p.set_query("x");
        p.set_items(1, "x", rows(30));
        assert_eq!(p.visible(), 0..MAX_ROWS);
        p.set_query("y");
        p.set_generation(2);
        p.set_items(2, "y", rows(2));
        assert_eq!(p.visible(), 0..2);
    }

    #[test]
    fn return_opens_the_selected_row_in_the_way_the_modifiers_say() {
        let mut p = opened(3);
        p.handle_key(&chord("Down"));
        assert_eq!(p.row_at(None).map(|s| s.title.as_str()), Some("Page 1"));
        assert_eq!(p.handle_key(&chord("Enter")), KeyResult::Open(OpenHow::Here));
        assert_eq!(p.handle_key(&chord("Shift+Enter")), KeyResult::Open(OpenHow::NewTab));
        assert_eq!(p.handle_key(&chord("Alt+Enter")), KeyResult::Open(OpenHow::BackgroundTab));
        assert_eq!(p.handle_key(&chord("Ctrl+Enter")), KeyResult::Ignored);
        assert_eq!(p.handle_key(&chord("Left")), KeyResult::Ignored);
        let mut empty = opened(0);
        assert_eq!(empty.handle_key(&chord("Enter")), KeyResult::Ignored);
        empty.handle_key(&chord("Down"));
    }

    #[test]
    fn answers_of_older_queries_are_dropped() {
        let mut p = opened(3);
        assert!(p.set_query("pag"));
        p.set_generation(2);
        // The answer to the older request arrives late.
        assert!(!p.set_items(1, "page", rows(1)));
        assert_eq!(p.rows().len(), 3);
        assert!(!p.set_items(2, "other text", rows(1)));
        assert!(p.set_items(2, "pag", rows(1)));
        assert_eq!(p.rows().len(), 1);
        p.close();
        assert!(!p.set_items(2, "pag", rows(2)), "a closed panel takes nothing");
        assert!(!p.set_query("pag"), "an unchanged query asks for nothing");
    }

    #[test]
    fn the_selected_row_stays_while_it_is_still_listed() {
        let mut p = opened(5);
        p.handle_key(&chord("Down"));
        p.handle_key(&chord("Down"));
        assert_eq!(p.selected(), 2);
        let mut next = rows(5);
        next.remove(0);
        p.set_query("pag");
        p.set_generation(2);
        p.set_items(2, "pag", next);
        assert_eq!(p.row_at(None).map(|s| s.title.as_str()), Some("Page 2"));
        assert_eq!(p.selected(), 1);
    }
}

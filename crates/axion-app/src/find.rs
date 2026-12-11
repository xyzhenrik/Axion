//! Find on Page: a bar that opens below the address field with the search field, the match
//! count ("3 of 17"), a case toggle, previous / next and Done.
//!
//! It searches as you type: every change of the field starts a new search in the engine
//! (Chromium's own incremental find, which highlights all matches and scrolls to the first
//! one), and the count arrives back as `EngineEvent::FindResult`. Like Safari it belongs to
//! the page it was opened on: switching tabs or loading another page closes it.

use axion_config::Config;
use axion_engine::{Engine, FindRequest, ViewId};
use axion_i18n::tr;

/// A click in the find bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindAction {
    Previous,
    Next,
    ToggleMatchCase,
    Close,
}

/// The find bar's state; the kit draws it (`browser/screens/find.rs`).
#[derive(Default)]
pub struct FindBar {
    open: bool,
    /// The page being searched (while open).
    view: Option<ViewId>,
    /// What the field holds (the kit edits it).
    text: String,
    /// What the engine was last asked to find.
    query: String,
    match_case: bool,
    /// "3 of 17", "Not found" or nothing.
    count: String,
    /// The first match of the current search was selected.
    selected_first: bool,
}

impl FindBar {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The page being searched, while the bar is open.
    pub fn view(&self) -> Option<ViewId> {
        self.view.filter(|_| self.open)
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// What the field holds now (searched in `update`).
    pub fn set_text(&mut self, text: &str) {
        if text != self.text {
            text.clone_into(&mut self.text);
        }
    }

    pub fn count(&self) -> &str {
        &self.count
    }

    pub fn match_case(&self) -> bool {
        self.match_case
    }

    /// Opens to search `view`. The field keeps the last search, which runs again on this page.
    pub fn open(&mut self, config: &Config, view: ViewId) {
        if self.view != Some(view) || !self.open {
            // Searched again (in `update`) on the page it now belongs to.
            self.query.clear();
            self.count.clear();
        }
        self.view = Some(view);
        self.match_case = config.find.match_case;
        self.open = true;
    }

    /// Closes and removes the highlights from the page.
    pub fn close(&mut self, engine: &mut impl Engine) {
        if let Some(view) = self.view.take() {
            engine.stop_finding(view);
        }
        self.query.clear();
        self.open = false;
    }

    /// Searches when the field changed; call every frame.
    pub fn update(&mut self, engine: &mut impl Engine) {
        let Some(view) = self.view() else { return };
        if self.text == self.query {
            return;
        }
        self.query = self.text.clone();
        self.selected_first = false;
        if self.query.is_empty() {
            engine.stop_finding(view);
            self.count.clear();
            return;
        }
        let request =
            FindRequest { text: self.query.clone(), forward: true, match_case: self.match_case, next: false };
        engine.find(view, &request);
    }

    /// Moves to the next (or previous) match.
    pub fn step(&mut self, engine: &mut impl Engine, forward: bool) {
        let Some(view) = self.view() else { return };
        if self.query.is_empty() {
            return;
        }
        let request =
            FindRequest { text: self.query.clone(), forward, match_case: self.match_case, next: true };
        engine.find(view, &request);
    }

    /// Flips case-sensitive matching (remembered in `config.find.match_case`) and searches
    /// again.
    pub fn toggle_match_case(&mut self, config: &mut Config) {
        self.match_case = !self.match_case;
        config.find.match_case = self.match_case;
        // A new search with the new rule, on the next frame.
        self.query.clear();
    }

    /// The engine counted matches for the page.
    pub fn set_result(
        &mut self,
        engine: &mut impl Engine,
        view: ViewId,
        (active, count, final_update): (u32, u32, bool),
    ) {
        if self.view() != Some(view) || self.query.is_empty() {
            return;
        }
        // Chromium highlights the matches of a new search without selecting one: select (and
        // scroll to) the first, as typing does in every browser.
        if final_update && active == 0 && count > 0 && !self.selected_first {
            self.selected_first = true;
            self.step(engine, true);
        }
        self.count = match count {
            0 if final_update => tr("Not found").to_owned(),
            0 => return,
            _ => axion_i18n::tr_fmt!("{index} of {count}", index = active.max(1), count = count),
        };
    }
}

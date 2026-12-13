//! Search everything in the browser: the address field's sectioned suggestions and the Search
//! Everything panel (Ctrl+K) share one index on `suggest_worker`'s thread. This is the glue:
//! what the index may show (the switches of Settings › Search, private windows), the data the
//! database does not hold (open tabs, Settings rows, commands), asking and receiving, and
//! opening a row (here, in a new tab, in a background tab; switching to a tab; running a command).

use axion_config::Action;
use axion_store::search::{Entry, Source, Sources};

use super::*;
use crate::search_panel::{KeyResult, OpenHow};
use crate::suggest_worker::{Answer, Channel, Request, Update};
use crate::suggestions::{Kind, Layout, Suggestion, entry};

/// What the worker was told of the app's side of the index.
#[derive(Default)]
pub(super) struct SearchSent {
    tabs: Vec<Entry>,
    statics: bool,
}

/// The "commands" the keymap's actions do not cover, with the key they are listed under.
const CUSTOMIZE_TOOLBAR: &str = "app:customize-toolbar";
const CLEAR_HISTORY: &str = "app:clear-history";

/// What the sources allowed for a window are: the switches of Settings › Search, and in a
/// private window only bookmarks and its own tabs (plus Settings and commands) unless
/// `address.private_suggest_history` is on.
pub(crate) fn allowed_sources(config: &Config, private: bool, panel: bool) -> Sources {
    let a = &config.address;
    let history = a.private_suggest_history || !private;
    Sources::NONE
        .with(Source::Tab, a.suggest_tabs)
        .with(Source::Bookmark, a.suggest_bookmarks)
        .with(Source::History, a.suggest_history && history)
        .with(Source::ReadingList, a.suggest_reading_list && history)
        .with(Source::Download, a.suggest_downloads && history)
        .with(Source::Playlist, a.suggest_playlist && history)
        .with(Source::Setting, a.suggest_settings)
        .with(Source::Command, panel && config.search_everything.commands)
}

/// How many rows a list has.
pub(crate) fn layout_of(config: &Config, panel: bool) -> Layout {
    if panel {
        let p = &config.search_everything;
        Layout { per_section: p.per_section.max(1) as usize, max: p.max_results.max(1) as usize }
    } else {
        let a = &config.address;
        Layout { per_section: a.suggest_per_section.max(1) as usize, max: a.suggest_max.max(1) as usize }
    }
}

/// The Settings rows as index entries: every pane, sub-page and row with a label.
fn settings_entries() -> Vec<Entry> {
    use crate::settings::schema;
    let mut out = Vec::new();
    for pane in schema::all() {
        let pane_name = axion_i18n::tr(pane.title);
        let pane_url = format!("settings:{}", pane.id.key());
        out.push(entry(Source::Setting, pane_url.clone(), pane_name, &pane_url, "", 0));
        for page in &pane.pages {
            let url = format!("settings:{}/{}", pane.id.key(), page.key);
            out.push(entry(Source::Setting, url.clone(), axion_i18n::tr(page.title), &url, pane_name, 0));
        }
        for setting in pane.sections.iter().flat_map(|s| &s.settings) {
            if setting.label.is_empty() {
                continue;
            }
            let url = match pane.page_of(setting) {
                Some(page) => format!("settings:{}/{}", pane.id.key(), page.key),
                None => pane_url.clone(),
            };
            let key = format!("{}:{}", pane.id.key(), setting.key);
            out.push(entry(Source::Setting, key, axion_i18n::tr(setting.label), &url, pane_name, 0));
        }
    }
    out
}

/// The commands as index entries (the keymap's actions, named as Settings › Keyboard names
/// them, and the two that are no actions).
fn command_entries(keymap: &axion_config::Keymap) -> Vec<Entry> {
    let mut out: Vec<Entry> = crate::palette::commands(keymap)
        .into_iter()
        .map(|c| entry(Source::Command, c.action.to_string(), &c.name, &c.action.to_string(), &c.group, 0))
        .collect();
    let windows = axion_i18n::tr("Windows");
    out.push(entry(Source::Command, CUSTOMIZE_TOOLBAR, &axion_i18n::tr("Customize Toolbar…"), CUSTOMIZE_TOOLBAR, windows, 0));
    out.push(entry(Source::Command, CLEAR_HISTORY, &axion_i18n::tr("Clear History…"), CLEAR_HISTORY, axion_i18n::tr("Bookmarks & History"), 0));
    out
}

impl Browser {
    /// Tells the worker about the open tabs (when they changed), the Settings rows and the
    /// commands (once).
    pub(super) fn push_search_data(&mut self) {
        let Some(worker) = &self.suggest_worker else { return };
        let active = self.tabs.active().map(|t| t.view);
        let tabs: Vec<Entry> = self
            .tabs
            .all()
            .iter()
            .filter(|t| Some(t.view) != active && !t.url.is_empty())
            .map(|t| entry(Source::Tab, t.view.0.to_string(), &t.label(), &t.url, "", i64::from(t.view.0)))
            .collect();
        if tabs != self.search_sent.tabs {
            worker.update(Update::Replace(Source::Tab, tabs.clone()));
            self.search_sent.tabs = tabs;
        }
        if !self.search_sent.statics {
            self.search_sent.statics = true;
            worker.update(Update::Replace(Source::Setting, settings_entries()));
            worker.update(Update::Replace(Source::Command, command_entries(&self.keymap)));
        }
    }

    /// Asks the worker for the rows of `text`. `false`: it is gone (the caller shows only what
    /// the input itself means).
    pub(super) fn ask_search(&mut self, channel: Channel, generation: u64, text: &str, complete: bool) -> bool {
        if self.is_locked() {
            return false;
        }
        self.push_search_data();
        let panel = channel == Channel::Panel;
        let Some(worker) = &self.suggest_worker else { return false };
        worker.send(Request {
            channel,
            generation,
            text: text.to_owned(),
            search_url: self.config.general.search_url.clone(),
            now: unix_now(),
            complete,
            sources: allowed_sources(&self.config, self.private_mode, panel),
            layout: layout_of(&self.config, panel),
            half_life_days: self.config.address.suggest_half_life_days,
            with_own: !panel,
        })
    }

    /// The worker's answers that arrived: the panel's are applied here, the address field's
    /// returned (`update_suggestions` applies them when the field still wants them).
    pub(super) fn poll_search_answers(&mut self) -> Vec<Answer> {
        let answers = self.suggest_worker.as_ref().map(crate::suggest_worker::SuggestWorker::poll).unwrap_or_default();
        let mut for_address = Vec::new();
        for answer in answers {
            match answer.channel {
                Channel::Address => for_address.push(answer),
                Channel::Panel => {
                    if self.search_panel.set_items(answer.generation, &answer.text, answer.items) {
                        self.kit.invalidate();
                    }
                }
            }
        }
        for_address
    }

    /// Opens `s` (a row of the address field's list or the panel).
    pub(crate) fn open_suggestion(&mut self, s: &Suggestion, how: OpenHow) {
        match s.kind {
            Kind::Tab => {
                let found = self.tabs.all().iter().position(|t| i64::from(t.view.0) == s.tag);
                self.end_address_editing();
                match found {
                    Some(index) if how == OpenHow::Here => self.select_tab(index),
                    _ => self.open_row_url(&s.url, how),
                }
            }
            Kind::Setting => {
                self.end_address_editing();
                self.open_settings_place(s.url.strip_prefix("settings:").unwrap_or(&s.url));
            }
            Kind::Command => {
                self.end_address_editing();
                match s.url.as_str() {
                    CUSTOMIZE_TOOLBAR => self.enter_toolbar_edit(),
                    CLEAR_HISTORY => {
                        self.show_list(crate::list_sheet::SheetKind::History);
                        self.history_clear = Some(screens::history::ClearForm::default());
                        self.kit.invalidate();
                    }
                    name => match name.parse::<Action>() {
                        Ok(action) => self.run(action),
                        Err(e) => tracing::warn!("the command {name:?} is unknown: {e}"),
                    },
                }
            }
            _ => self.open_row_url(&s.url, how),
        }
    }

    fn open_row_url(&mut self, url: &str, how: OpenHow) {
        match how {
            OpenHow::Here => self.navigate_to(url.to_owned()),
            OpenHow::NewTab | OpenHow::BackgroundTab => {
                self.end_address_editing();
                if let Err(e) = self.open_tab(url, how == OpenHow::NewTab) {
                    tracing::warn!("opening {url} in a new tab failed: {e}");
                }
            }
        }
    }

    /// Opens what was typed (the address field's Return without a chosen row) in a new tab.
    pub(crate) fn open_typed(&mut self, text: &str, how: OpenHow) {
        if how == OpenHow::Here {
            self.navigate_from_address(text);
            return;
        }
        let url = crate::settings::keyword_url(text, &self.config)
            .or_else(|| resolve_input(text, &self.config.general.search_url));
        if let Some(url) = url {
            self.open_row_url(&url, how);
        }
    }

    /// Opens Settings on `place` (`pane` or `pane/page`).
    pub(crate) fn open_settings_place(&mut self, place: &str) {
        let (pane, page) = place.split_once('/').unwrap_or((place, ""));
        let pane = PaneId::from_key_or_general(pane);
        let page = crate::settings::schema::get(pane).page(page).map(|p| p.key);
        self.settings.select_page(pane, page);
        self.open_settings();
    }

    /// Delete on a history row: the page leaves the history. Returns whether `s` was one.
    pub(crate) fn delete_suggestion(&mut self, s: &Suggestion) -> bool {
        if s.kind != Kind::History {
            return false;
        }
        if let Some(store) = &self.store
            && let Err(e) = store.delete_history_url(&s.url)
        {
            tracing::error!("deleting a history entry failed: {e}");
            return true;
        }
        if let Some(worker) = &self.suggest_worker {
            worker.update(Update::Remove(Source::History, s.url.clone()));
        }
        true
    }

    // ---- the panel ----

    pub(super) fn open_search_panel(&mut self) {
        if self.is_locked() {
            return;
        }
        self.close_popovers();
        self.close_palette();
        self.context_menus.close_for(crate::menu::MenuOwner::Account);
        self.end_address_editing();
        self.search_panel.open(&self.config);
        self.panel_generation += 1;
        let generation = self.panel_generation;
        self.search_panel.set_generation(generation);
        self.ask_search(Channel::Panel, generation, "", false);
        self.kit_focus_after_build = Some(format!("{}/content/search", screens::everything::KEY));
        self.kit.invalidate();
    }

    pub(super) fn close_search_panel(&mut self) {
        if !self.search_panel.is_open() {
            return;
        }
        self.search_panel.close();
        self.kit.invalidate();
        if self.ui.focused().is_none()
            && let Some(view) = self.active_view()
        {
            self.engine.set_focus(view, true);
        }
    }

    /// The panel's field changed (after a kit frame).
    pub(super) fn search_panel_text(&mut self, text: &str) {
        if self.search_panel.is_open() && self.search_panel.set_query(text) {
            self.panel_generation += 1;
            let generation = self.panel_generation;
            self.search_panel.set_generation(generation);
            self.ask_search(Channel::Panel, generation, text, false);
        }
    }

    /// Opens the panel's row `position` (the selected one for `None`).
    pub(super) fn open_panel_row(&mut self, position: Option<usize>, how: OpenHow) {
        let Some(row) = self.search_panel.row_at(position).cloned() else { return };
        self.close_search_panel();
        self.open_suggestion(&row, how);
    }

    /// Keys of the open panel that no field used. Returns whether it took the chord.
    pub(super) fn search_panel_key(&mut self, chord: &axion_config::Chord) -> bool {
        if !self.search_panel.is_open() {
            return false;
        }
        let key = self.search_panel.handle_key(chord);
        match key {
            KeyResult::Ignored => false,
            KeyResult::Moved => {
                self.kit.invalidate();
                true
            }
            KeyResult::Open(how) => {
                self.open_panel_row(None, how);
                true
            }
        }
    }
}

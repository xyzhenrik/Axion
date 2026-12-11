//! The browser's side of tab groups (named, coloured runs of tabs), tab search and the tabs'
//! speakers: what their menus, sheets and clicks do. The model is in `crate::tabs`, the rows
//! in `crate::chrome`.

use std::collections::HashSet;

use super::*;
use crate::context_menu::{GroupChoice, GroupCommand, tab_group_items};
use crate::group_sheet::{GroupSheetAction, GroupSheetPurpose};
use crate::tab_search::{ResultKind, SearchResult, search};
use crate::tabs::GroupColor;

/// The site-settings key of a muted site.
const MUTED_KEY: &str = "muted";

/// The sites muted by "Mute Site", from the profile.
pub(super) fn load_muted_sites(store: Option<&axion_store::Store>) -> HashSet<String> {
    store
        .and_then(|s| s.site_settings(MUTED_KEY).ok())
        .map(|rows| rows.into_iter().filter(|(_, v)| v == "1").map(|(host, _)| host).collect())
        .unwrap_or_default()
}

impl Browser {
    // ---- options ----

    /// Hands the tab settings to the tab lists and the tab model; true when the lists must be
    /// rebuilt for them.
    pub(super) fn sync_tab_options(&mut self) -> bool {
        let t = &self.config.tabs;
        let changed = self.chrome.set_tab_options(crate::chrome::TabOptions {
            audio_indicator: t.show_audio_indicator,
            group_chips: t.group_chips_in_bar,
        });
        for tabs in [&mut self.tabs, &mut self.parked] {
            tabs.inherit_group = t.new_tab_joins_group;
            tabs.set_closed_limit(t.closed_tabs_remembered as usize);
        }
        changed
    }

    // ---- tab groups ----

    /// The groups a tab can be moved into (the normal tabs'), for its menu.
    pub(super) fn group_choices(&self, current: Option<u32>) -> Vec<GroupChoice> {
        self.group(false)
            .groups()
            .iter()
            .map(|g| GroupChoice {
                id: g.id,
                name: g.name.clone(),
                color: g.color,
                current: current == Some(g.id),
            })
            .collect()
    }

    /// Shows another tab set (Safari's tab groups, decision 4): `None` the tabs outside every
    /// group, else a group's. Private browsing ends first (sets are the normal tabs').
    pub(super) fn show_tab_set(&mut self, set: Option<u32>) {
        self.show_tab_set_with(set, None);
    }

    /// [`Self::show_tab_set`], selecting `view` of the set if given.
    pub(super) fn show_tab_set_with(&mut self, set: Option<u32>, view: Option<ViewId>) {
        if self.private_mode && !self.private_window {
            self.toggle_private_mode();
        }
        if self.private_mode {
            return;
        }
        let previous = self.active_view();
        if self.tabs.current_set() != set {
            if let Some(index) = view.and_then(|v| self.tabs.set_tabs(set).iter().position(|t| t.view == v)) {
                self.tabs.select_in_set(set, index);
            }
            if !self.tabs.switch_set(set) {
                return;
            }
            tracing::info!(?set, "tab set shown");
            if self.tabs.is_empty() {
                // An empty group shows a fresh tab, like Safari.
                if let Some(view) = previous {
                    self.engine.set_focus(view, false);
                    self.engine.set_hidden(view, true);
                    self.mark_hidden(view);
                }
                let home = self.config.general.effective_homepage().to_owned();
                if let Err(e) = self.open_tab(&home, true) {
                    tracing::error!("opening a tab failed: {e:#}");
                }
            } else {
                self.on_active_changed(previous);
            }
        } else if let Some(index) = view.and_then(|v| self.tabs.index_of(v)) {
            self.select_tab(index);
        }
        self.tabs_changed = true;
    }

    /// The shown tab at `index` goes into another set (`None`: out of its group). The shown
    /// set gets a fresh tab if that was its last.
    pub(super) fn move_tab_to_set(&mut self, index: usize, set: Option<u32>) {
        let Some(view) = self.tabs.all().get(index).map(|t| t.view) else { return };
        let was_active = self.active_view() == Some(view);
        if !self.tabs.set_tab_group(index, set) {
            return;
        }
        if was_active {
            self.engine.set_focus(view, false);
            self.engine.set_hidden(view, true);
            self.mark_hidden(view);
        }
        if self.tabs.is_empty() {
            let home = self.config.general.effective_homepage().to_owned();
            if let Err(e) = self.open_tab(&home, true) {
                tracing::error!("opening a tab failed: {e:#}");
            }
        } else if was_active {
            self.on_active_changed(None);
        }
        self.tabs_changed = true;
    }

    /// Opens the sheet that names a tab group.
    pub(super) fn open_group_sheet(&mut self, purpose: GroupSheetPurpose) {
        let (name, color) = match purpose {
            GroupSheetPurpose::New(_) => (String::new(), self.group(false).next_group_color()),
            GroupSheetPurpose::Edit(id) => match self.group(false).group(id) {
                Some(g) => (g.name.clone(), g.color),
                None => return,
            },
        };
        self.close_other_menus();
        self.context_menus.close(&mut self.ui);
        let events = self.group_sheet.open(&mut self.ui, purpose, &name, color);
        self.handle_ui_events(events);
    }

    pub(super) fn group_sheet_action(&mut self, action: GroupSheetAction) {
        match action {
            GroupSheetAction::Color(color) => self.group_sheet.set_color(&mut self.ui, color),
            GroupSheetAction::Cancel => self.group_sheet.close(&mut self.ui),
            GroupSheetAction::Save => {
                let Some(purpose) = self.group_sheet.purpose() else { return };
                let name = self.group_sheet.name(&self.ui);
                let color = self.group_sheet.color();
                self.group_sheet.close(&mut self.ui);
                match purpose {
                    // A new group with this tab: the group comes up with the tab in it.
                    GroupSheetPurpose::New(Some(view)) => {
                        let id = self.group_mut(false).create_group(&name, color);
                        if let Some(index) = self.group(false).index_of(view) {
                            let active = self.active_view() == Some(view);
                            self.group_mut(false).set_tab_group(index, Some(id));
                            self.show_tab_set_with(Some(id), active.then_some(view));
                        }
                    }
                    // A new empty group (the sidebar's button): it comes up with a fresh tab.
                    GroupSheetPurpose::New(None) => {
                        let id = self.group_mut(false).create_group(&name, color);
                        self.show_tab_set(Some(id));
                    }
                    GroupSheetPurpose::Edit(id) => {
                        if let Some(group) = self.group_mut(false).group_mut(id) {
                            group.name = name;
                            group.color = color;
                        }
                    }
                }
                self.tabs_changed = true;
            }
        }
    }

    /// A tab group's header or chip was clicked: its tabs come up (they are a set of their own).
    pub(super) fn toggle_tab_group(&mut self, id: u32) {
        self.show_tab_set(Some(id));
    }

    /// Opens the context menu of a tab group's header (sidebar) or chip (bar), flowing out of it.
    pub(super) fn open_tab_group_menu(&mut self, id: u32, node: axion_ui::taffy::NodeId, in_sidebar: bool) {
        let anchor = self.ui.frame(node);
        self.open_tab_group_menu_at(id, anchor, in_sidebar);
    }

    /// [`Self::open_tab_group_menu`] at `anchor` (logical px; the kit's sidebar rows).
    pub(super) fn open_tab_group_menu_at(
        &mut self,
        id: u32,
        anchor: axion_compositor::Rect,
        in_sidebar: bool,
    ) {
        let Some(group) = self.group(false).group(id).cloned() else { return };
        self.close_other_menus();
        self.context_tab = None;
        self.context_group = Some(id);
        let plane = if in_sidebar {
            self.chrome.sidebar_menu_plane()
        } else if self.config.layout.tab_bar == axion_config::TabBarStyle::Separate {
            self.chrome.tab_strip_node()
        } else {
            self.chrome.bar_node()
        };
        let window = self.logical_size();
        self.context_menus.open(
            &mut self.ui,
            &self.config,
            plane,
            anchor,
            window,
            if in_sidebar { Placement::Over } else { Placement::BelowStart },
            tab_group_items(&group),
        );
    }

    pub(super) fn tab_group_command(&mut self, command: GroupCommand) {
        let Some(id) = self.context_group.take() else { return };
        match command {
            GroupCommand::NewTab => {
                self.show_tab_set(Some(id));
                if self.tabs.current_set() != Some(id) {
                    return;
                }
                let home = self.config.general.effective_homepage().to_owned();
                let end = self.tabs.len();
                self.open_tab_at(&home, end, true);
                self.edit_address();
            }
            GroupCommand::Rename => self.open_group_sheet(GroupSheetPurpose::Edit(id)),
            GroupCommand::SetColor(color) => {
                if let Some(group) = self.group_mut(false).group_mut(id) {
                    group.color = color;
                }
            }
            // The group goes; its tabs join the tabs outside every group.
            GroupCommand::Ungroup => {
                let shown = self.group(false).current_set() == Some(id);
                let previous = self.active_view();
                self.group_mut(false).ungroup(id);
                if shown && !self.private_mode {
                    self.on_active_changed(previous.filter(|&v| self.active_view() != Some(v)));
                }
            }
            // The group and its tabs go.
            GroupCommand::Close => self.delete_tab_group(id),
        }
        self.tabs_changed = true;
    }

    /// Deletes a group and closes its tabs; the window shows the tabs outside every group if
    /// it showed this one.
    pub(super) fn delete_tab_group(&mut self, id: u32) {
        let shown = self.group(false).current_set() == Some(id) && !self.private_mode;
        let tabs = self.group_mut(false).remove_group(id);
        for tab in tabs {
            if self.pip_view() == Some(tab.view) {
                self.end_pip(tab.view, None, false);
            }
            if self.now_playing == Some(tab.view) {
                self.now_playing = None;
            }
            self.engine.close_view(tab.view);
        }
        if shown {
            if self.tabs.is_empty() {
                let home = self.config.general.effective_homepage().to_owned();
                if let Err(e) = self.open_tab(&home, true) {
                    tracing::error!("opening a tab failed: {e:#}");
                }
            } else {
                // The deleted set's tab went with its view: nothing to hide.
                self.on_active_changed(None);
            }
        }
        self.tabs_changed = true;
    }

    // ---- sound ----

    /// Mutes or unmutes one tab (by hand: it is no longer muted by its site's setting).
    pub(super) fn set_tab_muted(&mut self, view: ViewId, muted: bool) {
        if let Some(tab) = tab_mut(&mut self.tabs, &mut self.parked, view) {
            tab.muted = muted;
            tab.site_muted = false;
            self.engine.set_audio_muted(view, muted);
            self.tabs_changed = true;
        }
    }

    /// A tab's speaker was clicked: the `index`th tab of the shown list (`other`: of the other).
    pub(super) fn toggle_tab_mute_at(&mut self, other: bool, index: usize) {
        let tabs = if other { &self.parked } else { &self.tabs };
        if let Some(tab) = tabs.all().get(index) {
            let (view, muted) = (tab.view, !tab.muted);
            self.set_tab_muted(view, muted);
        }
    }

    /// Whether the site of `url` is muted by "Mute Site".
    pub(super) fn site_is_muted(&self, url: &str) -> bool {
        axion_store::site_host(url).is_some_and(|h| self.muted_sites.contains(&h))
    }

    /// "Mute Site" / "Unmute Site": every tab of the site, and (if remembered) the site.
    pub(super) fn set_site_muted(&mut self, url: &str, muted: bool) {
        let Some(host) = axion_store::site_host(url) else { return };
        if self.config.tabs.remember_site_mute {
            if muted {
                self.muted_sites.insert(host.clone());
            } else {
                self.muted_sites.remove(&host);
            }
            if let Some(store) = &self.store
                && let Err(e) = store.set_site_setting(&host, MUTED_KEY, muted.then_some("1"))
            {
                tracing::warn!("saving a muted site failed: {e}");
            }
        }
        let mut views = Vec::new();
        for tabs in [&mut self.tabs, &mut self.parked] {
            for tab in tabs.all_mut() {
                if axion_store::site_host(&tab.url).as_deref() == Some(host.as_str()) {
                    tab.muted = muted;
                    tab.site_muted = muted;
                    views.push(tab.view);
                }
            }
        }
        for view in views {
            self.engine.set_audio_muted(view, muted);
        }
        self.tabs_changed = true;
    }

    /// A tab went to another address: a muted site's tab starts muted, and a tab muted by its
    /// site's setting is let go again when it leaves the site.
    pub(super) fn apply_site_mute(&mut self, view: ViewId) {
        let Some(tab) = find_tab(&self.tabs, &self.parked, view) else { return };
        let (muted, by_site) = (tab.muted, tab.site_muted);
        let site_muted = self.config.tabs.remember_site_mute && self.site_is_muted(&tab.url);
        if site_muted && !muted {
            if let Some(tab) = tab_mut(&mut self.tabs, &mut self.parked, view) {
                tab.muted = true;
                tab.site_muted = true;
            }
            self.engine.set_audio_muted(view, true);
        } else if !site_muted && by_site {
            if let Some(tab) = tab_mut(&mut self.tabs, &mut self.parked, view) {
                tab.muted = false;
                tab.site_muted = false;
            }
            self.engine.set_audio_muted(view, false);
        }
    }

    // ---- tab search ----

    pub(super) fn toggle_tab_search(&mut self) {
        if self.tab_search.is_open() {
            self.tab_search.close(&mut self.ui);
            return;
        }
        self.menu.close(&mut self.ui);
        self.account_menu.close(&mut self.ui);
        self.context_menus.close(&mut self.ui);
        self.shields_popover.close(&mut self.ui);
        self.close_find();
        self.chrome.set_editing(&mut self.ui, false);
        let events = self.tab_search.open(&mut self.ui);
        self.handle_ui_events(events);
        self.tab_search_query = None;
        self.refresh_tab_search();
    }

    /// Searches again when the field changed. Call every frame.
    pub(super) fn poll_tab_search(&mut self) {
        if !self.tab_search.is_open() {
            return;
        }
        let query = self.tab_search.query(&self.ui);
        if self.tab_search_query.as_deref() != Some(query.as_str()) {
            self.refresh_tab_search();
        }
    }

    fn refresh_tab_search(&mut self) {
        let query = self.tab_search.query(&self.ui);
        // Private browsing searches its own tabs only: no history, no closed tabs of the
        // normal ones.
        let private = self.private_mode;
        let closed: Vec<(String, String)> = if private {
            Vec::new()
        } else {
            self.tabs.recently_closed().map(|(u, t)| (u.to_owned(), t.to_owned())).collect()
        };
        let store = if private { None } else { self.store.as_ref() };
        let limit = self.config.tabs.tab_search_history_results as usize;
        let results = search(&query, &[(&self.tabs, private)], &closed, store, limit, unix_now());
        self.tab_search.set_results(&mut self.ui, results, &self.favicons);
        self.tab_search_query = Some(query);
    }

    /// Opens a search result: switches to the tab, or opens the page in a new tab.
    pub(super) fn open_search_result(&mut self, result: SearchResult) {
        self.tab_search.close(&mut self.ui);
        match result.kind {
            ResultKind::Tab { view, private } => {
                self.show_group(private);
                self.show_view(view);
            }
            ResultKind::Closed | ResultKind::History => {
                if result.kind == ResultKind::Closed {
                    self.group_mut(false).forget_closed(&result.url);
                }
                if let Err(e) = self.open_tab(&result.url, true) {
                    tracing::error!("opening a new tab failed: {e:#}");
                }
            }
        }
    }

    /// The selected result was chosen (Enter), or row `row` clicked.
    pub(super) fn choose_search_result(&mut self, row: Option<usize>) {
        let result = match row {
            Some(row) => self.tab_search.result(row).cloned(),
            None => self.tab_search.selected().cloned(),
        };
        if let Some(result) = result {
            self.open_search_result(result);
        }
    }

    // ---- session ----

    /// The saved groups for the session, in the sidebar's order.
    pub(super) fn session_groups(tabs: &Tabs) -> Vec<axion_store::SessionGroup> {
        tabs.groups()
            .iter()
            .enumerate()
            .map(|(i, g)| axion_store::SessionGroup {
                id: g.id,
                name: g.name.clone(),
                color: g.color.key().to_owned(),
                collapsed: g.collapsed,
                position: i as i64,
            })
            .collect()
    }

    /// The saved tabs of every set (the tabs outside every group first, then each group's)
    /// and the index of the shown set's selected tab.
    pub(super) fn session_tabs(tabs: &Tabs) -> (Vec<axion_store::SessionTab>, usize) {
        let shown = tabs.current_set();
        let sets = std::iter::once(None).chain(tabs.groups().iter().map(|g| Some(g.id)));
        let mut out = Vec::new();
        let mut active = 0;
        for set in sets {
            let selected = tabs.set_active_index(set);
            for (i, t) in tabs.set_tabs(set).iter().enumerate() {
                if set == shown && i == selected {
                    active = out.len();
                }
                out.push(axion_store::SessionTab {
                    url: t.url.clone(),
                    title: t.title.clone(),
                    last_viewed: t.last_viewed,
                    group: set,
                    pinned: t.pinned,
                    set_active: i == selected,
                });
            }
        }
        (out, active)
    }

    /// Brings back the saved groups (all of them: a group lives on without tabs).
    pub(super) fn restore_groups(&mut self, saved: Vec<axion_store::SessionGroup>) {
        for g in saved {
            self.tabs.restore_group(crate::tabs::TabGroup {
                id: g.id,
                name: g.name,
                color: GroupColor::from_key(&g.color).unwrap_or(GroupColor::Blue),
                collapsed: g.collapsed,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tabs::Tab;

    /// Every tab set goes into the session with its group, pins and selected tab; the active
    /// tab is the shown set's.
    #[test]
    fn the_session_keeps_every_tab_set() {
        let mut tabs = Tabs::default();
        let mut pinned = Tab::new(ViewId(1), "https://pinned.example");
        pinned.pinned = true;
        tabs.insert(pinned, true);
        tabs.insert(Tab::new(ViewId(2), "https://loose.example"), true);
        let work = tabs.create_group("Work", GroupColor::Green);
        let trip = tabs.create_group("Trip", GroupColor::Orange);
        tabs.push_to_set(Some(work), Tab::new(ViewId(3), "https://a.example"), false);
        tabs.push_to_set(Some(work), Tab::new(ViewId(4), "https://b.example"), true);
        tabs.switch_set(Some(trip));
        tabs.insert(Tab::new(ViewId(5), "https://trip.example"), true);
        let (saved, active) = Browser::session_tabs(&tabs);
        let rows: Vec<(&str, Option<u32>, bool, bool)> =
            saved.iter().map(|t| (t.url.as_str(), t.group, t.pinned, t.set_active)).collect();
        assert_eq!(
            rows,
            [
                ("https://pinned.example", None, true, false),
                ("https://loose.example", None, false, true),
                ("https://a.example", Some(work), false, false),
                ("https://b.example", Some(work), false, true),
                ("https://trip.example", Some(trip), false, true),
            ]
        );
        assert_eq!(active, 4, "the shown set's selected tab");
        let groups = Browser::session_groups(&tabs);
        assert_eq!(groups.iter().map(|g| (g.id, g.position)).collect::<Vec<_>>(), [(work, 0), (trip, 1)]);
    }
}

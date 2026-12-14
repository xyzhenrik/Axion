//! The browser's side of tab groups (named, coloured runs of tabs) and the tabs'
//! speakers: what their menus, sheets and clicks do. The model is in `crate::tabs`, the rows
//! in `crate::chrome`.

use std::collections::HashSet;

use super::*;
use crate::context_menu::{GroupChoice, GroupCommand, tab_group_items};
use crate::group_sheet::{GroupSheetAction, GroupSheetPurpose};
use crate::tabs::{GroupColor, GroupIcon};

/// The site-settings key of a muted site.
const MUTED_KEY: &str = "muted";

/// The sites muted by "Mute Site", from the profile.
pub(super) fn load_muted_sites(store: Option<&axion_store::Store>) -> HashSet<String> {
    store
        .and_then(|s| s.site_settings(MUTED_KEY).ok())
        .map(|rows| rows.into_iter().filter(|(_, v)| v == "1").map(|(host, _)| host).collect())
        .unwrap_or_default()
}

/// A tab's back/forward list as the session saves it (`None`: a list of one page, which the
/// tab's address already says).
pub(super) fn session_history(history: &axion_engine::NavHistory) -> Option<axion_store::SessionHistory> {
    (history.entries.len() > 1).then(|| axion_store::SessionHistory {
        entries: history
            .entries
            .iter()
            .map(|e| axion_store::SessionEntry { url: e.url.clone(), title: e.title.clone() })
            .collect(),
        current: history.current,
    })
}

/// A saved tab's list for the engine; `None` unless its current entry is the tab's address
/// (`url`: what the tab opens either way).
pub(super) fn nav_history(
    saved: &axion_store::SessionHistory,
    url: &str,
) -> Option<axion_engine::NavHistory> {
    let entries = saved
        .entries
        .iter()
        .map(|e| axion_engine::NavEntry { url: e.url.clone(), title: e.title.clone() })
        .collect();
    axion_engine::NavHistory::new(entries, saved.current)
        .filter(|h| h.current_entry().is_some_and(|e| e.url == url))
}

/// Where one saved tab goes when a session comes back (see [`Browser::plan_restore`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PlannedTab {
    /// Its index in the saved list.
    pub index: usize,
    pub set: Option<u32>,
    /// It is the selected tab of its set.
    pub select: bool,
}

/// What a session restore does with the saved tabs: which of them come back (the ones not
/// aged out), in which set, and which tab of each set is selected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RestorePlan {
    /// The set to show (that of the saved active tab).
    pub shown: Option<u32>,
    /// The saved index of the tab that loads at once (the active one).
    pub live: Option<usize>,
    pub tabs: Vec<PlannedTab>,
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
                icon: g.icon.icon(),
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
        // Safari: the group that comes up unfolds, the one that was shown folds.
        let left = self.tabs.current_set();
        if left != set
            && let Some(g) = left.and_then(|id| self.tabs.group_mut(id))
        {
            g.collapsed = true;
        }
        if let Some(g) = set.and_then(|id| self.tabs.group_mut(id)) {
            g.collapsed = false;
        } else if set.is_none() {
            self.tabs.ungrouped_collapsed = false;
        }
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
        self.open_group_sheet_for(purpose, false);
    }

    /// [`Self::open_group_sheet`]; `for_icon`: opened by Change Icon.
    pub(super) fn open_group_sheet_for(&mut self, purpose: GroupSheetPurpose, for_icon: bool) {
        let (name, color, icon) = match purpose {
            GroupSheetPurpose::New(_) => {
                (String::new(), self.group(false).next_group_color(), GroupIcon::DEFAULT)
            }
            GroupSheetPurpose::Edit(id) => match self.group(false).group(id) {
                Some(g) => (g.name.clone(), g.color, g.icon),
                None => return,
            },
        };
        self.close_other_menus();
        self.context_menus.close();
        self.group_sheet.open(purpose, &name, color, icon, for_icon);
        self.kit.invalidate();
    }

    pub(super) fn group_sheet_action(&mut self, action: GroupSheetAction) {
        match action {
            GroupSheetAction::Color(color) => self.group_sheet.set_color(color),
            GroupSheetAction::Icon(icon) => self.group_sheet.set_icon(icon),
            GroupSheetAction::Cancel => self.group_sheet.close(),
            GroupSheetAction::Save => {
                let Some(purpose) = self.group_sheet.purpose() else { return };
                let name = self.group_sheet.name();
                let color = self.group_sheet.color();
                let icon = self.group_sheet.icon();
                self.group_sheet.close();
                match purpose {
                    // A new group with this tab: the group comes up with the tab in it.
                    GroupSheetPurpose::New(Some(view)) => {
                        let id = self.create_group_with(&name, color, icon);
                        if let Some(index) = self.group(false).index_of(view) {
                            let active = self.active_view() == Some(view);
                            self.group_mut(false).set_tab_group(index, Some(id));
                            self.show_tab_set_with(Some(id), active.then_some(view));
                        }
                    }
                    // A new empty group (the sidebar's button): it comes up with a fresh tab.
                    GroupSheetPurpose::New(None) => {
                        let id = self.create_group_with(&name, color, icon);
                        self.show_tab_set(Some(id));
                    }
                    GroupSheetPurpose::Edit(id) => {
                        if let Some(group) = self.group_mut(false).group_mut(id) {
                            group.name = name;
                            group.color = color;
                            group.icon = icon;
                        }
                    }
                }
                self.tabs_changed = true;
            }
        }
    }

    /// A new group of the normal tabs with this name, colour and icon.
    fn create_group_with(&mut self, name: &str, color: GroupColor, icon: GroupIcon) -> u32 {
        let id = self.group_mut(false).create_group(name, color);
        if let Some(g) = self.group_mut(false).group_mut(id) {
            g.icon = icon;
        }
        id
    }

    /// A tab group's header or chip was clicked: its tabs come up (they are a set of their own).
    pub(super) fn toggle_tab_group(&mut self, id: u32) {
        self.show_tab_set(Some(id));
    }

    /// Opens the context menu of a tab group's header (sidebar), flowing out of it.
    pub(super) fn open_tab_group_menu(&mut self, id: u32, node: axion_ui::taffy::NodeId, in_sidebar: bool) {
        let anchor = self.ui.frame(node);
        self.open_tab_group_menu_at(id, anchor, in_sidebar);
    }

    /// [`Self::open_tab_group_menu`] at `anchor` (logical px; the kit's sidebar rows).
    pub(super) fn open_tab_group_menu_at(
        &mut self,
        id: u32,
        anchor: axion_compositor::Rect,
        _in_sidebar: bool,
    ) {
        let Some(group) = self.group(false).group(id).cloned() else { return };
        self.close_other_menus();
        self.context_tab = None;
        self.context_group = Some(id);
        let place = self.context_anchor(anchor);
        self.context_menus.open(place, tab_group_items(&group), crate::menu::MenuOwner::Chrome);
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
            GroupCommand::ChangeIcon => self.open_group_sheet_for(GroupSheetPurpose::Edit(id), true),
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
        axion_store::site_host(url).is_some_and(|h| self.muted_sites.borrow().contains(&h))
    }

    /// "Mute Site" / "Unmute Site": every tab of the site, and (if remembered) the site.
    pub(super) fn set_site_muted(&mut self, url: &str, muted: bool) {
        let Some(host) = axion_store::site_host(url) else { return };
        if self.config.tabs.remember_site_mute {
            if muted {
                self.muted_sites.borrow_mut().insert(host.clone());
            } else {
                self.muted_sites.borrow_mut().remove(&host);
            }
            if let Some(store) = self.store.as_ref()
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

    /// Works out where the saved tabs go. `active` is an index into `saved`, `known` the ids of
    /// the groups that exist; tabs not looked at for longer than `max_age` seconds (0: never)
    /// before `now` do not come back, except the selected tab of each set. Every set that gets a
    /// tab gets exactly one selected tab, and the shown set is that of the active tab: an
    /// `active` that points outside the list (a session written while no tab was selected)
    /// falls back to the tab last viewed instead of leaving the window without a selection.
    /// Indices are those of the full saved list, whatever tabs are left out before them.
    pub(super) fn plan_restore(
        saved: &[axion_store::SessionTab],
        active: usize,
        known: &[u32],
        max_age: i64,
        now: i64,
    ) -> RestorePlan {
        let set_of = |t: &axion_store::SessionTab| t.group.filter(|g| known.contains(g));
        let active = if active < saved.len() {
            Some(active)
        } else {
            // Selected in its set first, then the latest viewed; the last wins a tie.
            saved.iter().enumerate().max_by_key(|(i, t)| (t.set_active, t.last_viewed, *i)).map(|(i, _)| i)
        };
        let shown = active.and_then(|i| set_of(&saved[i]));
        // A set that saved no selected tab (an older session) selects its most recent one.
        let mut selected: std::collections::HashMap<Option<u32>, usize> = Default::default();
        for (i, t) in saved.iter().enumerate() {
            let set = set_of(t);
            let better = match selected.get(&set) {
                None => true,
                Some(&j) => !saved[j].set_active && (t.set_active || t.last_viewed > saved[j].last_viewed),
            };
            if better {
                selected.insert(set, i);
            }
        }
        if let Some(i) = active {
            selected.insert(shown, i);
        }
        let tabs = saved
            .iter()
            .enumerate()
            .filter_map(|(index, t)| {
                let set = set_of(t);
                let select = selected.get(&set) == Some(&index);
                let aged =
                    max_age > 0 && !select && !t.pinned && t.last_viewed > 0 && now - t.last_viewed > max_age;
                (!aged).then_some(PlannedTab { index, set, select })
            })
            .collect();
        RestorePlan { shown, live: active, tabs }
    }

    /// The page on screen must be the selected tab of the shown set. When it is not (nothing
    /// is selected, or the page belongs to another tab or set), it is logged once per
    /// transition (no addresses) and put right: the displayed page's tab is selected, in its
    /// set if that is another one; with no page on screen the latest viewed tab is.
    pub(super) fn verify_selection(&mut self) {
        use crate::tabs::Selection;
        // A view is one tab. Twins (a page's window reported twice) are dropped, after any
        // change of the tabs: the first tab keeps the page.
        if self.tabs_changed {
            let twins = self.tabs.drop_twins() + self.parked.drop_twins();
            if twins > 0 {
                tracing::warn!(twins, "tabs that shared their page with another tab: removed");
            }
        }
        let state = self.tabs.check_selection();
        let first = self.tabs.selection_transition(state);
        if state == Selection::Fine {
            return;
        }
        let shown = self.tabs.shown_view();
        if first {
            tracing::warn!(
                ?state,
                set = ?self.tabs.current_set(),
                tabs = self.tabs.len(),
                selected = self.tabs.active_index(),
                private = self.private_mode,
                "the page on screen is not the selected tab of the shown set: repairing"
            );
        }
        match state {
            Selection::Fine => {}
            Selection::StashedOutOfRange => {
                self.tabs.repair_selection(None);
            }
            Selection::NothingSelected => {
                self.tabs.repair_selection(shown);
                let hide = shown.filter(|&v| self.active_view() != Some(v));
                self.on_active_changed(hide);
            }
            Selection::ShownInSet(set) => self.show_tab_set_with(set, shown),
            Selection::ShownNotSelected => {
                if let Some(index) = shown.and_then(|v| self.tabs.index_of(v)) {
                    self.select_tab(index);
                }
            }
            // Its tab is gone and so is its view: only the selected tab needs showing.
            Selection::ShownGone => self.on_active_changed(None),
        }
    }

    // ---- session ----

    /// Reads the tab's back/forward list again for the saved session (after a load, a move
    /// in the list, an address change). Private tabs keep none.
    pub(super) fn refresh_tab_history(&mut self, view: ViewId) {
        let tabs = &self.config.tabs;
        let (keep, max) = (tabs.restore_history, tabs.restore_history_max as usize);
        let private = find_tab(&self.tabs, &self.parked, view).is_none_or(|t| t.private);
        let read = if keep && !private { self.engine.navigation_history(view) } else { None };
        // No answer while keeping lists: the page has not committed yet, the list it had stays.
        let unknown = keep && !private && read.is_none();
        let history = read.and_then(axion_engine::NavHistory::without_unloadable).and_then(|mut h| {
            h.limit(max);
            session_history(&h)
        });
        if let Some(tab) = tab_mut(&mut self.tabs, &mut self.parked, view)
            && !unknown
        {
            tab.history = history;
        }
    }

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
                icon: g.icon.key().to_owned(),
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
                    history: t.history.clone(),
                });
            }
        }
        (out, active)
    }

    /// Adds a group (unnamed, the next colour of the palette) for every group id the saved
    /// tabs name but `groups` lacks, so those tabs are never dropped into the default set
    /// silently.
    pub(super) fn complete_groups(
        groups: &mut Vec<axion_store::SessionGroup>,
        tabs: &[axion_store::SessionTab],
    ) {
        for id in tabs.iter().filter_map(|t| t.group) {
            if groups.iter().any(|g| g.id == id) {
                continue;
            }
            let color = groups
                .last()
                .and_then(|g| GroupColor::from_key(&g.color))
                .map_or(GroupColor::Blue, GroupColor::next);
            let position = groups.iter().map(|g| g.position + 1).max().unwrap_or(0);
            groups.push(axion_store::SessionGroup {
                id,
                name: String::new(),
                color: color.key().to_owned(),
                collapsed: false,
                position,
                icon: String::new(),
            });
        }
    }

    /// Brings back the saved groups (all of them: a group lives on without tabs).
    pub(super) fn restore_groups(&mut self, saved: Vec<axion_store::SessionGroup>) {
        for g in Self::tab_groups_of(saved) {
            self.tabs.restore_group(g);
        }
    }

    /// Adds saved groups to the groups of a running window (the session could only be read
    /// after the window opened). A saved group joins the running one of the same (non-empty)
    /// name; else it keeps its id when that is free, else it gets a new one. Returns the saved
    /// ids that changed, saved id -> id in the window (also for the groups it joined).
    pub(super) fn merge_saved_groups(
        tabs: &mut Tabs,
        mut saved: Vec<axion_store::SessionGroup>,
    ) -> std::collections::HashMap<u32, u32> {
        let mut remap = std::collections::HashMap::new();
        saved.sort_by_key(|g| g.position);
        for g in saved {
            let joined = (!g.name.is_empty())
                .then(|| tabs.groups().iter().find(|r| r.name == g.name).map(|r| r.id))
                .flatten();
            let color = GroupColor::from_key(&g.color).unwrap_or(GroupColor::Blue);
            let id = if let Some(id) = joined {
                id
            } else if tabs.group(g.id).is_none() {
                let [group] =
                    Self::tab_groups_of(vec![g.clone()]).try_into().unwrap_or_else(|_| unreachable!());
                tabs.restore_group(group);
                g.id
            } else {
                let id = tabs.create_group(&g.name, color);
                if let Some(group) = tabs.group_mut(id) {
                    group.collapsed = g.collapsed;
                    group.icon = GroupIcon::from_key(&g.icon);
                }
                id
            };
            if id != g.id {
                remap.insert(g.id, id);
            }
        }
        remap
    }

    /// The saved groups as tab groups, in their sidebar order.
    pub(super) fn tab_groups_of(mut saved: Vec<axion_store::SessionGroup>) -> Vec<crate::tabs::TabGroup> {
        saved.sort_by_key(|g| g.position);
        saved
            .into_iter()
            .map(|g| crate::tabs::TabGroup {
                id: g.id,
                name: g.name,
                color: GroupColor::from_key(&g.color).unwrap_or(GroupColor::Blue),
                collapsed: g.collapsed,
                icon: crate::tabs::GroupIcon::from_key(&g.icon),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tabs::Tab;

    /// A tab's list goes into the session and back; a list of one page is no list, and a
    /// saved list whose current entry is not the tab's address is not used.
    #[test]
    fn tab_history_round_trips_through_the_session() {
        let entry = |u: &str| axion_engine::NavEntry { url: u.into(), title: format!("T {u}") };
        let one = axion_engine::NavHistory::new(vec![entry("https://a/")], 0).unwrap();
        assert_eq!(session_history(&one), None);
        let list = axion_engine::NavHistory::new(vec![entry("https://a/"), entry("https://b/")], 1).unwrap();
        let saved = session_history(&list).unwrap();
        assert_eq!(nav_history(&saved, "https://b/"), Some(list));
        assert_eq!(nav_history(&saved, "https://other/"), None);
        let mut tabs = Tabs::default();
        let mut tab = Tab::new(ViewId(1), "https://b/");
        tab.history = Some(saved.clone());
        tabs.insert(tab, true);
        assert_eq!(Browser::session_tabs(&tabs).0[0].history, Some(saved));
    }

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

    fn saved_tab(url: &str, group: Option<u32>) -> axion_store::SessionTab {
        axion_store::SessionTab {
            url: url.into(),
            title: String::new(),
            last_viewed: 0,
            group,
            pinned: false,
            set_active: true,
            history: None,
        }
    }

    /// Tabs naming a group the saved groups lack get that group back (never the default set).
    #[test]
    fn a_group_only_the_tabs_know_of_is_recreated() {
        let mut groups = vec![axion_store::SessionGroup {
            id: 1,
            name: "Work".into(),
            color: "green".into(),
            collapsed: true,
            position: 0,
            icon: String::new(),
        }];
        let tabs =
            [saved_tab("a", Some(1)), saved_tab("b", Some(4)), saved_tab("c", Some(4)), saved_tab("d", None)];
        Browser::complete_groups(&mut groups, &tabs);
        assert_eq!(groups.iter().map(|g| g.id).collect::<Vec<_>>(), [1, 4]);
        assert_eq!(groups[1].position, 1);
        assert_eq!(groups[1].color, GroupColor::Green.next().key());
        assert!(groups[0].collapsed, "known groups are untouched");
    }

    /// "Quit, kill -9, restart" at the data level: the open tab sets written in one save read
    /// back as the same groups (also one without a tab) and tabs.
    #[test]
    fn groups_survive_a_save_and_a_restart() {
        let mut tabs = Tabs::default();
        tabs.insert(Tab::new(ViewId(1), "axion://start"), true);
        let school = tabs.create_group("Schule", GroupColor::Green);
        let work = tabs.create_group("Arbeit", GroupColor::Orange);
        let empty = tabs.create_group("Leer", GroupColor::Pink);
        tabs.push_to_set(Some(school), Tab::new(ViewId(2), "axion://start"), true);
        tabs.push_to_set(Some(work), Tab::new(ViewId(3), "axion://start"), true);
        tabs.group_mut(work).unwrap().collapsed = true;
        let (saved_tabs, active) = Browser::session_tabs(&tabs);
        let saved_groups = Browser::session_groups(&tabs);
        let store = axion_store::Store::in_memory().unwrap();
        store.save_session_state(&saved_tabs, active, &saved_groups, &[]).unwrap();
        let (read_tabs, read_active) = store.session().unwrap();
        let mut read_groups = store.session_groups().unwrap();
        Browser::complete_groups(&mut read_groups, &read_tabs);
        assert_eq!((read_tabs, read_active), (saved_tabs, active));
        assert_eq!(read_groups, saved_groups);
        assert!(read_groups.iter().any(|g| g.id == empty && g.name == "Leer"));
        let mut again = Tabs::default();
        let mut restored = Browser::tab_groups_of(read_groups);
        for g in restored.drain(..) {
            again.restore_group(g);
        }
        let names: Vec<(&str, bool)> =
            again.groups().iter().map(|g| (g.name.as_str(), g.collapsed)).collect();
        assert_eq!(names, [("Schule", false), ("Arbeit", true), ("Leer", false)]);
    }

    fn saved_group(id: u32, name: &str, position: i64) -> axion_store::SessionGroup {
        axion_store::SessionGroup {
            id,
            name: name.to_owned(),
            color: "green".to_owned(),
            collapsed: false,
            position,
            icon: String::new(),
        }
    }

    /// Restored groups join a window that already has groups: by name, else under their own id
    /// when free, else under a new one (and the map says which).
    #[test]
    fn saved_groups_merge_into_a_running_window_by_name_and_id() {
        let mut tabs = Tabs::default();
        let work = tabs.create_group("Work", GroupColor::Blue); // id 1
        let other = tabs.create_group("Made just now", GroupColor::Pink); // id 2
        assert_eq!((work, other), (1, 2));
        let remap = Browser::merge_saved_groups(
            &mut tabs,
            vec![saved_group(1, "Trip", 0), saved_group(7, "Work", 1), saved_group(9, "Free", 2)],
        );
        // "Trip" wanted id 1 (taken by Work): new id. "Work" joined the running Work.
        // "Free" kept its id.
        let trip = tabs.groups().iter().find(|g| g.name == "Trip").unwrap().id;
        assert!(trip > 2 && trip != 9);
        assert_eq!(remap.get(&1), Some(&trip));
        assert_eq!(remap.get(&7), Some(&work));
        assert_eq!(remap.get(&9), None);
        assert!(tabs.group(9).is_some());
        assert_eq!(tabs.groups().iter().filter(|g| g.name == "Work").count(), 1);
        assert_eq!(tabs.groups().len(), 4);
    }

    /// A window with tabs already open takes the late-read session beside them: nothing the
    /// user opened closes or loses its selection, the saved tabs land in their (merged) sets.
    #[test]
    fn a_late_session_joins_the_open_tabs_without_touching_them() {
        let mut tabs = Tabs::default();
        tabs.insert(Tab::new(ViewId(1), "https://now.example"), true);
        let work = tabs.create_group("Work", GroupColor::Blue);
        let saved = vec![saved_group(4, "Work", 0), saved_group(1, "Trip", 1)];
        let remap = Browser::merge_saved_groups(&mut tabs, saved);
        let trip = remap[&1];
        for (i, (url, group)) in
            [("https://a.example", 4), ("https://b.example", 1), ("https://c.example", 4)]
                .into_iter()
                .enumerate()
        {
            let set = Some(remap.get(&group).copied().unwrap_or(group));
            tabs.push_to_set(set, Tab::new(ViewId(10 + i as u32), url), false);
        }
        assert_eq!(tabs.current_set(), None, "the shown set stays");
        assert_eq!(tabs.active().map(|t| t.url.as_str()), Some("https://now.example"));
        assert_eq!(tabs.set_tabs(None).len(), 1);
        assert_eq!(tabs.set_tabs(Some(work)).len(), 2, "joined the running Work");
        assert_eq!(tabs.set_tabs(Some(trip)).len(), 1);
    }
    fn planned(plan: &RestorePlan) -> Vec<(usize, Option<u32>, bool)> {
        plan.tabs.iter().map(|p| (p.index, p.set, p.select)).collect()
    }

    fn saved_at(
        url: &str,
        group: Option<u32>,
        last_viewed: i64,
        set_active: bool,
    ) -> axion_store::SessionTab {
        axion_store::SessionTab {
            url: url.into(),
            title: String::new(),
            last_viewed,
            group,
            pinned: false,
            set_active,
            history: None,
        }
    }

    /// Tabs left out before the active one (aged out) never shift which tab is selected: the
    /// plan names tabs by their index in the full saved list.
    #[test]
    fn skipped_tabs_before_the_active_one_do_not_shift_the_selection() {
        let now = 10_000_000;
        let old = now - 100 * 86_400;
        let saved = [
            saved_at("old1", None, old, false),
            saved_at("old2", Some(1), old, false),
            saved_at("keep", None, now - 10, false),
            saved_at("active", None, now, true),
            saved_at("g-old", Some(1), old, false),
            saved_at("g-sel", Some(1), old, true),
        ];
        let plan = Browser::plan_restore(&saved, 3, &[1], 30 * 86_400, now);
        assert_eq!(plan.shown, None);
        assert_eq!(plan.live, Some(3));
        assert_eq!(
            planned(&plan),
            [(2, None, false), (3, None, true), (5, Some(1), true)],
            "the aged-out tabs are gone; each set keeps its selected tab even when it is old"
        );
    }

    /// An active index past the list (written while no tab was selected) still gives the
    /// window a shown set and a selected tab: the selected one, else the latest viewed.
    #[test]
    fn an_active_index_outside_the_list_falls_back_to_a_tab() {
        let saved = [
            saved_at("a", None, 10, false),
            saved_at("b", Some(2), 30, true),
            saved_at("c", Some(2), 40, false),
        ];
        let plan = Browser::plan_restore(&saved, 9, &[2], 0, 100);
        assert_eq!(plan.shown, Some(2), "the selected tab's set");
        assert_eq!(plan.live, Some(1));
        assert_eq!(planned(&plan), [(0, None, true), (1, Some(2), true), (2, Some(2), false)]);
        // Nothing saved: nothing to show, and no panic.
        let none = Browser::plan_restore(&[], 0, &[], 0, 100);
        assert_eq!((none.shown, none.live, none.tabs.len()), (None, None, 0));
    }

    /// Each set that gets tabs gets exactly one selected tab, with or without saved marks, and
    /// tabs of a group that no longer exists land in the ungrouped set (never in a set of no
    /// selection).
    #[test]
    fn every_restored_set_has_one_selected_tab() {
        let saved = [
            saved_at("a", None, 5, false),
            saved_at("b", None, 9, false),
            saved_at("c", Some(7), 3, false),
            saved_at("d", Some(7), 8, false),
            saved_at("e", Some(99), 1, false),
        ];
        for active in 0..saved.len() {
            let plan = Browser::plan_restore(&saved, active, &[7], 0, 100);
            for set in [None, Some(7)] {
                let picked = plan.tabs.iter().filter(|p| p.set == set && p.select).count();
                assert_eq!(picked, 1, "active {active}, set {set:?}: {plan:?}");
            }
            let live = plan.live.expect("an active tab");
            assert!(
                plan.tabs.iter().any(|p| p.index == live && p.select),
                "the active tab is kept and selected"
            );
            assert_eq!(plan.shown, saved[live].group.filter(|g| *g == 7));
        }
    }

    /// The restored tabs, pushed in order, leave the shown set's selected tab selected also when
    /// pinned tabs come after it, and the other sets keep theirs.
    #[test]
    fn pushing_a_plan_keeps_each_sets_selected_tab() {
        let mut saved = vec![
            saved_at("p1", None, 1, false),
            saved_at("sel", None, 9, true),
            saved_at("p2", None, 2, false),
            saved_at("g1", Some(1), 4, false),
            saved_at("g2", Some(1), 5, true),
        ];
        saved[0].pinned = true;
        saved[2].pinned = true;
        let plan = Browser::plan_restore(&saved, 1, &[1], 0, 100);
        let mut tabs = Tabs::default();
        tabs.create_group("G", GroupColor::Blue);
        tabs.switch_set(plan.shown);
        for p in &plan.tabs {
            let mut tab = Tab::new(ViewId(p.index as u32), &saved[p.index].url);
            tab.pinned = saved[p.index].pinned;
            tabs.push_to_set(p.set, tab, p.select);
        }
        assert!(tabs.is_consistent());
        assert_eq!(tabs.active().map(|t| t.view), Some(ViewId(1)));
        let g = tabs.set_tabs(Some(1));
        assert_eq!(g[tabs.set_active_index(Some(1))].view, ViewId(4));
    }

    /// A late merge (the session could only be read after the window opened) adds everything
    /// unloaded and never moves the user's selection in the shown set; a set that was empty
    /// gets its saved selected tab (the one `plan_restore` marks), not just its first tab.
    #[test]
    fn a_late_merge_keeps_the_shown_selection_and_fills_empty_sets() {
        let saved = [
            saved_at("loose", None, 5, true),
            saved_at("g-first", Some(1), 6, false),
            saved_at("g-sel", Some(1), 7, true),
        ];
        let plan = Browser::plan_restore(&saved, 0, &[1], 0, 100);
        let mut tabs = Tabs::default();
        tabs.create_group("G", GroupColor::Blue);
        tabs.insert(Tab::new(ViewId(100), "https://home.example"), true);
        tabs.insert(Tab::new(ViewId(101), "https://typed.example"), true);
        let current = tabs.current_set();
        let empty: Vec<Option<u32>> = plan
            .tabs
            .iter()
            .map(|p| p.set)
            .filter(|&s| s != current && tabs.set_tabs(s).is_empty())
            .collect();
        for p in &plan.tabs {
            let tab = Tab::new(ViewId(p.index as u32), &saved[p.index].url);
            tabs.push_to_set(p.set, tab, p.select && empty.contains(&p.set));
        }
        assert!(tabs.is_consistent());
        assert_eq!(tabs.active().map(|t| t.view), Some(ViewId(101)), "the user's tab stays selected");
        assert_eq!(tabs.len(), 3);
        let g = tabs.set_tabs(Some(1));
        assert_eq!(g[tabs.set_active_index(Some(1))].view, ViewId(2), "the group's saved selected tab");
    }
}

//! The window's tabs. When background tabs are frozen or unloaded is decided by `axion-tabs`.

use std::collections::HashSet;
use std::time::Instant;

use axion_engine::ViewId;
use axion_tabs::Lifecycle;

/// Remembered closed tabs for "reopen closed tab" unless the setting says otherwise.
const CLOSED_HISTORY: usize = 25;

/// The colour of a tab group (Safari's palette).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GroupColor {
    Blue,
    Red,
    Orange,
    Yellow,
    Green,
    Purple,
    Pink,
    Grey,
}

impl GroupColor {
    pub const ALL: [GroupColor; 8] = [
        GroupColor::Blue,
        GroupColor::Red,
        GroupColor::Orange,
        GroupColor::Yellow,
        GroupColor::Green,
        GroupColor::Purple,
        GroupColor::Pink,
        GroupColor::Grey,
    ];

    /// The name stored in the session.
    pub fn key(self) -> &'static str {
        match self {
            GroupColor::Blue => "blue",
            GroupColor::Red => "red",
            GroupColor::Orange => "orange",
            GroupColor::Yellow => "yellow",
            GroupColor::Green => "green",
            GroupColor::Purple => "purple",
            GroupColor::Pink => "pink",
            GroupColor::Grey => "grey",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.key() == key)
    }

    /// The English name (translate with `tr`).
    pub fn label(self) -> &'static str {
        match self {
            GroupColor::Blue => axion_i18n::tr_mark("Blue"),
            GroupColor::Red => axion_i18n::tr_mark("Red"),
            GroupColor::Orange => axion_i18n::tr_mark("Orange"),
            GroupColor::Yellow => axion_i18n::tr_mark("Yellow"),
            GroupColor::Green => axion_i18n::tr_mark("Green"),
            GroupColor::Purple => axion_i18n::tr_mark("Purple"),
            GroupColor::Pink => axion_i18n::tr_mark("Pink"),
            GroupColor::Grey => axion_i18n::tr_mark("Grey"),
        }
    }

    /// sRGB, the system accent colours.
    pub fn rgb(self) -> [u8; 3] {
        match self {
            GroupColor::Blue => [0x0A, 0x84, 0xFF],
            GroupColor::Red => [0xFF, 0x45, 0x3A],
            GroupColor::Orange => [0xFF, 0x9F, 0x0A],
            GroupColor::Yellow => [0xFF, 0xD6, 0x0A],
            GroupColor::Green => [0x30, 0xD1, 0x58],
            GroupColor::Purple => [0xBF, 0x5A, 0xF2],
            GroupColor::Pink => [0xFF, 0x37, 0x5F],
            GroupColor::Grey => [0x8E, 0x8E, 0x93],
        }
    }

    pub fn color(self) -> axion_config::Color {
        let [r, g, b] = self.rgb();
        axion_config::Color::rgb(u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b))
    }

    /// The colour after this one in the palette (new groups cycle through it).
    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&c| c == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

/// The icon of a tab group: the two pages by default, or one of the picker's drawings. Stored
/// in the session by its icon's slug (empty for the default).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct GroupIcon(Option<axion_compositor::Icon>);

impl GroupIcon {
    /// The default: the two overlapping pages.
    pub const DEFAULT: GroupIcon = GroupIcon(None);

    /// What the tab group sheet offers, the default first.
    pub const ALL: [GroupIcon; 21] = {
        use axion_compositor::Icon as I;
        [
            GroupIcon(None),
            GroupIcon(Some(I::GraduationCap)),
            GroupIcon(Some(I::Briefcase)),
            GroupIcon(Some(I::Star)),
            GroupIcon(Some(I::Heart)),
            GroupIcon(Some(I::Cart)),
            GroupIcon(Some(I::Gamepad)),
            GroupIcon(Some(I::MusicNote)),
            GroupIcon(Some(I::Airplane)),
            GroupIcon(Some(I::Sun)),
            GroupIcon(Some(I::Flame)),
            GroupIcon(Some(I::Leaf)),
            GroupIcon(Some(I::Lightbulb)),
            GroupIcon(Some(I::Wrench)),
            GroupIcon(Some(I::People)),
            GroupIcon(Some(I::Gift)),
            GroupIcon(Some(I::Paw)),
            GroupIcon(Some(I::Coffee)),
            GroupIcon(Some(I::Flask)),
            GroupIcon(Some(I::Palette)),
            GroupIcon(Some(I::ChartBar)),
        ]
    };

    /// The glyph to draw.
    pub fn icon(self) -> axion_compositor::Icon {
        self.0.unwrap_or(axion_compositor::Icon::TabGroup)
    }

    /// The name stored in the session (empty for the default).
    pub fn key(self) -> &'static str {
        self.0.map_or("", axion_compositor::Icon::slug)
    }

    /// The icon stored as `key`; the default for an empty or unknown one.
    pub fn from_key(key: &str) -> Self {
        Self::ALL.into_iter().find(|i| i.key() == key).unwrap_or_default()
    }

    /// The English name (translate with `tr`), for the picker's tooltips.
    pub fn label(self) -> &'static str {
        use axion_compositor::Icon as I;
        use axion_i18n::tr_mark;
        match self.0 {
            None => tr_mark("Tabs"),
            Some(I::GraduationCap) => tr_mark("Graduation Cap"),
            Some(I::Briefcase) => tr_mark("Briefcase"),
            Some(I::Star) => tr_mark("Star"),
            Some(I::Heart) => tr_mark("Heart"),
            Some(I::Cart) => tr_mark("Shopping Cart"),
            Some(I::Gamepad) => tr_mark("Game Controller"),
            Some(I::MusicNote) => tr_mark("Music"),
            Some(I::Airplane) => tr_mark("Airplane"),
            Some(I::Sun) => tr_mark("Sun"),
            Some(I::Flame) => tr_mark("Flame"),
            Some(I::Leaf) => tr_mark("Leaf"),
            Some(I::Lightbulb) => tr_mark("Light Bulb"),
            Some(I::Wrench) => tr_mark("Wrench"),
            Some(I::People) => tr_mark("People"),
            Some(I::Gift) => tr_mark("Gift"),
            Some(I::Paw) => tr_mark("Paw"),
            Some(I::Coffee) => tr_mark("Coffee"),
            Some(I::Flask) => tr_mark("Flask"),
            Some(I::Palette) => tr_mark("Palette"),
            Some(I::ChartBar) => tr_mark("Chart"),
            Some(_) => tr_mark("Tabs"),
        }
    }
}

/// A named, coloured tab group: a tab set of its own, like Safari's (decision 4 of
/// docs/macos). The window shows one set at a time, the tabs outside every group or one
/// group's; a group lives on without tabs until it is deleted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabGroup {
    pub id: u32,
    pub name: String,
    pub color: GroupColor,
    /// Folded in the sidebar: the group's row without its tabs (kept in the session).
    pub collapsed: bool,
    /// Shown wherever the group is (sidebar, toolbar, menus, overview).
    pub icon: GroupIcon,
}

/// The tabs of a set the window doesn't show (see [`Tabs::switch_set`]).
#[derive(Debug, Default)]
struct Stashed {
    set: Option<u32>,
    tabs: Vec<Tab>,
    active: usize,
}

#[derive(Clone, Debug)]
pub struct Tab {
    pub view: ViewId,
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub progress: f64,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub zoom: f64,
    /// A background tab keeps rendering until it has a thumbnail, then gets hidden.
    pub needs_snapshot: bool,
    /// Private tabs keep no history.
    pub private: bool,
    /// Requests, popups and redirects Shields blocked on the current page.
    pub blocked: u32,
    pub blocked_urls: HashSet<String>,
    /// The hosts behind the blocked requests, first seen first, with how often each was blocked
    /// (at most `shields.page_list_max`). Memory only, for the Shields popover; it goes with the
    /// page and the tab, so a private tab leaves no trace.
    pub blocked_hosts: Vec<(String, u32)>,
    pub lifecycle: Lifecycle,
    /// When the tab was last hidden (`None` while shown).
    pub hidden_since: Option<Instant>,
    /// Plays audible media.
    pub playing_media: bool,
    /// Muted from the address bar's speaker.
    pub muted: bool,
    /// Muted because its site is (Mute Site): let go again when the tab leaves the site.
    pub site_muted: bool,
    /// When the tab was last shown (unix seconds), for closing unused tabs.
    pub last_viewed: i64,
    /// The page's media, as the bridge last reported it.
    pub media: Option<axion_media::PageMedia>,
    /// Pinned tabs sit first, shown as just their favicon in the tab bar.
    pub pinned: bool,
    /// The tab group it belongs to (`TabGroup::id`).
    pub group: Option<u32>,
    /// What it records now (microphone, camera, screen).
    pub capture: crate::permissions::Capture,
    /// The tab whose page opened this one with `window.open()` and is still connected to it
    /// (`window.opener`): when the page closes itself, the opener is shown again.
    pub opener: Option<ViewId>,
    /// Its back/forward list as last read from the engine, for the saved session (`None`
    /// unless `tabs.restore_history`).
    pub history: Option<axion_store::SessionHistory>,
    /// The page failed to load and the tab shows "Can't open page" for `url` (see
    /// `internal::error_page`). `Tab::url` is the address that failed, so the address field, share,
    /// bookmark and the session all keep it; no history entry is made for it.
    pub error: Option<crate::internal::error_page::PageError>,
    /// The address of the page the tab last committed (`""`: none yet): what Stop gives back when
    /// a navigation is cancelled before the server answered.
    pub committed_url: String,
}

impl Tab {
    pub fn new(view: ViewId, url: &str) -> Self {
        Self {
            view,
            url: url.to_owned(),
            title: String::new(),
            loading: true,
            progress: 0.0,
            can_go_back: false,
            can_go_forward: false,
            zoom: 0.0,
            needs_snapshot: false,
            private: false,
            blocked: 0,
            blocked_urls: HashSet::new(),
            blocked_hosts: Vec::new(),
            lifecycle: Lifecycle::Background,
            hidden_since: Some(Instant::now()),
            playing_media: false,
            media: None,
            muted: false,
            site_muted: false,
            pinned: false,
            group: None,
            capture: Default::default(),
            opener: None,
            history: None,
            error: None,
            committed_url: String::new(),
            last_viewed: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64),
        }
    }

    /// Whether visits to this tab's pages go into the history (and the top sites): not for
    /// private tabs, the page source or a page that could not be loaded.
    pub fn records_history(&self) -> bool {
        !self.private
            && self.error.is_none()
            && !self.url.starts_with("view-source:")
            && !self.url.starts_with("axion://network/")
    }

    /// The address whose site icon the tab shows: none while the tab shows "Can't open page" (the
    /// tab keeps the failed address, but that page has no icon of its own and the failed host's
    /// or a previous page's icon would be wrong for it).
    pub fn icon_page(&self) -> Option<&str> {
        self.error.is_none().then_some(self.url.as_str())
    }

    /// The glyph that stands in for the site icon: the crossed-out globe of the error page while
    /// the tab shows it, else the plain globe (an icon not yet known).
    pub fn fallback_icon(&self) -> axion_compositor::Icon {
        if self.error.is_some() { axion_compositor::Icon::GlobeSlash } else { axion_compositor::Icon::Globe }
    }

    /// Title, or the host while the page has none.
    pub fn label(&self) -> String {
        if self.title.trim().is_empty() { crate::url::display_host(&self.url) } else { self.title.clone() }
    }
}

/// The window's tabs: the shown set's (everything but the `set` methods works on these), and
/// the other tab sets' in the stash. Tabs never carry a group while they are in a set: the
/// set they are in is their group.
pub struct Tabs {
    tabs: Vec<Tab>,
    active: usize,
    /// Closed tabs (url, title), oldest first.
    closed: Vec<(String, String)>,
    closed_limit: usize,
    /// The tab groups (sets), in the sidebar's order.
    groups: Vec<TabGroup>,
    next_group: u32,
    /// New tabs inserted next to a grouped tab join its group.
    pub inherit_group: bool,
    /// The set shown: `None` the tabs outside every group, else a group's id.
    set: Option<u32>,
    /// The tabs outside every group are folded in the sidebar (a group's fold is
    /// [`TabGroup::collapsed`]). The normal and the private [`Tabs`] each keep their own.
    pub ungrouped_collapsed: bool,
    /// The other sets' tabs.
    stash: Vec<Stashed>,
    /// The view the window put on screen last (`note_shown`, set by the window each time it
    /// shows the selected tab): what the user looks at, whatever the lists say.
    shown: Option<ViewId>,
    /// The last [`Self::check_selection`] found the selection and the shown view apart (so it
    /// is reported once per transition, not once per frame).
    selection_reported: bool,
}

/// How the selected tab and the page on screen relate (see [`Tabs::check_selection`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    /// Fine: the selected tab is the one on screen (or there is nothing to show yet).
    Fine,
    /// The shown set has tabs but none is selected.
    NothingSelected,
    /// A set that is not shown points its selection outside its tabs.
    StashedOutOfRange,
    /// The page on screen belongs to another tab set than the one shown.
    ShownInSet(Option<u32>),
    /// The page on screen is a tab of the shown set that is not the selected one.
    ShownNotSelected,
    /// The page on screen belongs to no tab any more.
    ShownGone,
}

impl Default for Tabs {
    fn default() -> Self {
        Self {
            tabs: Vec::new(),
            active: 0,
            closed: Vec::new(),
            closed_limit: CLOSED_HISTORY,
            groups: Vec::new(),
            next_group: 1,
            inherit_group: true,
            set: None,
            ungrouped_collapsed: false,
            stash: Vec::new(),
            shown: None,
            selection_reported: false,
        }
    }
}

impl Tabs {
    pub fn all(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn len(&self) -> usize {
        self.tabs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    pub fn active_index(&self) -> usize {
        self.active
    }

    pub fn active(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    pub fn all_mut(&mut self) -> &mut [Tab] {
        &mut self.tabs
    }

    pub fn active_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active)
    }

    pub fn by_view_mut(&mut self, view: ViewId) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.view == view)
    }

    /// How many tabs are pinned (they are the first ones).
    pub fn pinned_count(&self) -> usize {
        self.tabs.iter().take_while(|t| t.pinned).count()
    }

    /// The indices a tab may take: pinned tabs stay among the pinned ones, the others after them.
    fn allowed_range(&self, pinned: bool, len: usize) -> std::ops::RangeInclusive<usize> {
        let pinned_count = self.pinned_count();
        if pinned { 0..=pinned_count.min(len) } else { pinned_count.min(len)..=len }
    }

    /// Inserts after the active tab (like Safari), but never among the pinned tabs unless it is
    /// pinned itself, and optionally activates it.
    pub fn insert(&mut self, tab: Tab, activate: bool) -> usize {
        let after = if self.tabs.is_empty() { 0 } else { self.active + 1 };
        let range = self.allowed_range(tab.pinned, self.tabs.len());
        let index = after.clamp(*range.start(), *range.end());
        if !self.tabs.is_empty() && index <= self.active && !activate {
            self.active += 1;
        }
        self.tabs.insert(index, tab);
        if activate || self.tabs.len() == 1 {
            self.active = index;
        }
        self.inherit_neighbour_group(index);
        index
    }

    /// A tab without a group inserted inside or at the end of a group's run joins it.
    fn inherit_neighbour_group(&mut self, index: usize) {
        if !self.inherit_group || self.tabs[index].group.is_some() || self.tabs[index].pinned || index == 0 {
            return;
        }
        let before = self.tabs[index - 1].group;
        if before.is_some() {
            self.tabs[index].group = before;
        }
    }

    /// Removes a tab, remembering its URL; returns it. The neighbour to the right becomes
    /// active, or the left one at the end.
    pub fn remove(&mut self, index: usize) -> Option<Tab> {
        if index >= self.tabs.len() {
            return None;
        }
        let tab = self.tabs.remove(index);
        self.closed.push((tab.url.clone(), tab.title.clone()));
        while self.closed.len() > self.closed_limit.max(1) {
            self.closed.remove(0);
        }
        if index < self.active || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        Some(tab)
    }

    /// Inserts at `index` (clamped to the end) and optionally activates it; the active tab
    /// stays the same tab otherwise.
    pub fn insert_at(&mut self, index: usize, tab: Tab, activate: bool) -> usize {
        let range = self.allowed_range(tab.pinned, self.tabs.len());
        let index = index.clamp(*range.start(), *range.end());
        let was_empty = self.tabs.is_empty();
        self.tabs.insert(index, tab);
        if activate || was_empty {
            self.active = index;
        } else if index <= self.active {
            self.active += 1;
        }
        self.tabs[index].group = None;
        self.inherit_neighbour_group(index);
        index
    }

    /// Takes a tab out without remembering it as closed (it moves to the other group).
    pub fn take(&mut self, index: usize) -> Option<Tab> {
        if index >= self.tabs.len() {
            return None;
        }
        let mut tab = self.tabs.remove(index);
        tab.group = None;
        if index < self.active || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        Some(tab)
    }

    /// Moves the tab at `from` to `to` (an index among the other tabs, clamped). The active
    /// tab stays active. Returns whether the order changed.
    pub fn move_tab(&mut self, from: usize, to: usize) -> bool {
        if from >= self.tabs.len() {
            return false;
        }
        // Pinned tabs stay first: a tab only moves within its own part.
        let pinned_count = self.pinned_count();
        let to = if self.tabs[from].pinned {
            to.min(pinned_count.saturating_sub(1))
        } else {
            to.clamp(pinned_count, self.tabs.len() - 1)
        };
        if from == to {
            return false;
        }
        let active = self.tabs.get(self.active).map(|t| t.view);
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.active = active.and_then(|v| self.tabs.iter().position(|t| t.view == v)).unwrap_or(0);
        self.gather_groups();
        true
    }

    /// Pins or unpins the tab at `index`: it moves to the end of the pinned tabs, or to just
    /// after them. The active tab stays active. Returns its new index.
    pub fn set_pinned(&mut self, index: usize, pinned: bool) -> Option<usize> {
        let tab = self.tabs.get(index)?;
        if tab.pinned == pinned {
            return Some(index);
        }
        let active = self.tabs.get(self.active).map(|t| t.view);
        let mut tab = self.tabs.remove(index);
        tab.pinned = pinned;
        tab.group = None;
        let at = self.pinned_count();
        self.tabs.insert(at, tab);
        self.active = active.and_then(|v| self.tabs.iter().position(|t| t.view == v)).unwrap_or(0);
        Some(at)
    }

    /// The index of `view`'s tab.
    pub fn index_of(&self, view: ViewId) -> Option<usize> {
        self.tabs.iter().position(|t| t.view == view)
    }

    /// Whether closed tabs are remembered (for "reopen closed tab").
    pub fn has_closed(&self) -> bool {
        !self.closed.is_empty()
    }

    pub fn pop_closed(&mut self) -> Option<String> {
        self.closed.pop().map(|(url, _)| url)
    }

    /// How many closed tabs are remembered.
    pub fn set_closed_limit(&mut self, limit: usize) {
        self.closed_limit = limit.max(1);
        while self.closed.len() > self.closed_limit {
            self.closed.remove(0);
        }
    }

    // ---- tab groups ----

    pub fn groups(&self) -> &[TabGroup] {
        &self.groups
    }

    pub fn group(&self, id: u32) -> Option<&TabGroup> {
        self.groups.iter().find(|g| g.id == id)
    }

    pub fn group_mut(&mut self, id: u32) -> Option<&mut TabGroup> {
        self.groups.iter_mut().find(|g| g.id == id)
    }

    /// Adds a group (without tabs; give it some with [`Self::set_tab_group`]).
    pub fn create_group(&mut self, name: &str, color: GroupColor) -> u32 {
        let id = self.next_group;
        self.next_group += 1;
        self.groups.push(TabGroup {
            id,
            name: name.to_owned(),
            color,
            collapsed: false,
            icon: GroupIcon::DEFAULT,
        });
        id
    }

    /// Re-creates a restored group under its saved id.
    pub fn restore_group(&mut self, group: TabGroup) {
        self.next_group = self.next_group.max(group.id + 1);
        self.groups.retain(|g| g.id != group.id);
        self.groups.push(group);
    }

    /// The colour a new group takes: the one after the last created group's.
    pub fn next_group_color(&self) -> GroupColor {
        self.groups.last().map_or(GroupColor::Blue, |g| g.color.next())
    }

    /// Whether the tab at `index` is shown in the tab bar (every tab of the shown set is: a
    /// group's fold is the sidebar's).
    pub fn is_shown(&self, index: usize) -> bool {
        index < self.tabs.len()
    }

    /// Moves the shown tab at `index` into the set `group` (a group, or `None` for the tabs
    /// outside every group), at its end. It leaves the shown tabs unless that is the shown
    /// set. Returns whether it moved.
    pub fn set_tab_group(&mut self, index: usize, group: Option<u32>) -> bool {
        if index >= self.tabs.len() || group == self.set || group.is_some_and(|g| self.group(g).is_none()) {
            return false;
        }
        let mut tab = self.tabs.remove(index);
        tab.pinned = false;
        tab.group = None;
        if index < self.active || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        let stash = self.stash_of(group);
        stash.tabs.push(tab);
        true
    }

    // ---- tab sets ----

    /// The set shown: `None` the tabs outside every group, else a group's id.
    pub fn current_set(&self) -> Option<u32> {
        self.set
    }

    /// The tabs of a set (the shown tabs for the shown set).
    pub fn set_tabs(&self, set: Option<u32>) -> &[Tab] {
        if set == self.set {
            return &self.tabs;
        }
        self.stash.iter().find(|s| s.set == set).map_or(&[], |s| &s.tabs)
    }

    /// The index of a set's selected tab.
    pub fn set_active_index(&self, set: Option<u32>) -> usize {
        if set == self.set {
            return self.active;
        }
        self.stash.iter().find(|s| s.set == set).map_or(0, |s| s.active)
    }

    /// Shows another set: the shown tabs go to the stash, the set's come out of it (none for a
    /// set never shown or emptied). Returns whether the shown set changed.
    pub fn switch_set(&mut self, set: Option<u32>) -> bool {
        if set == self.set || set.is_some_and(|g| self.group(g).is_none()) {
            return false;
        }
        let incoming = match self.stash.iter().position(|s| s.set == set) {
            Some(i) => self.stash.remove(i),
            None => Stashed { set, ..Stashed::default() },
        };
        let outgoing = Stashed {
            set: self.set,
            tabs: std::mem::replace(&mut self.tabs, incoming.tabs),
            active: self.active,
        };
        if !outgoing.tabs.is_empty() {
            self.stash.push(outgoing);
        }
        self.active = incoming.active.min(self.tabs.len().saturating_sub(1));
        self.set = set;
        true
    }

    /// Puts a tab into a set without showing it (restoring a session): at the end of the set,
    /// as its selected tab if `select`. Tabs for the shown set go to the shown tabs.
    pub fn push_to_set(&mut self, set: Option<u32>, mut tab: Tab, select: bool) {
        tab.group = None;
        let (tabs, active) = if set == self.set {
            (&mut self.tabs, &mut self.active)
        } else {
            let stash = self.stash_of(set);
            (&mut stash.tabs, &mut stash.active)
        };
        let pinned = tab.pinned;
        let at = if pinned { tabs.iter().take_while(|t| t.pinned).count() } else { tabs.len() };
        let selected = tabs.get(*active).map(|t| t.view);
        tabs.insert(at, tab);
        *active = if select {
            at
        } else {
            selected.and_then(|v| tabs.iter().position(|t| t.view == v)).unwrap_or(0)
        };
    }

    /// Every tab, the shown set's first, then those of the sets that are not shown (the
    /// freeze/discard planner looks at all of them: a hidden set's tabs still use memory).
    pub fn every(&self) -> impl Iterator<Item = &Tab> {
        self.tabs.iter().chain(self.stashed())
    }

    /// Every tab of the sets that are not shown.
    pub fn stashed(&self) -> impl Iterator<Item = &Tab> {
        self.stash.iter().flat_map(|s| s.tabs.iter())
    }

    pub fn stashed_mut(&mut self) -> impl Iterator<Item = &mut Tab> {
        self.stash.iter_mut().flat_map(|s| s.tabs.iter_mut())
    }

    /// A tab of a set that is not shown, and its set.
    pub fn stashed_by_view(&self, view: ViewId) -> Option<(Option<u32>, &Tab)> {
        self.stash.iter().find_map(|s| s.tabs.iter().find(|t| t.view == view).map(|t| (s.set, t)))
    }

    pub fn stashed_by_view_mut(&mut self, view: ViewId) -> Option<&mut Tab> {
        self.stashed_mut().find(|t| t.view == view)
    }

    /// Takes a tab out of a set that is not shown (it closed); `None` if it is not stashed.
    pub fn take_stashed(&mut self, view: ViewId) -> Option<Tab> {
        for s in &mut self.stash {
            if let Some(i) = s.tabs.iter().position(|t| t.view == view) {
                let tab = s.tabs.remove(i);
                if i < s.active || s.active >= s.tabs.len() {
                    s.active = s.active.saturating_sub(1);
                }
                return Some(tab);
            }
        }
        None
    }

    /// Selects a stashed tab in its set (shown when the set is).
    pub fn select_in_set(&mut self, set: Option<u32>, index: usize) {
        if set == self.set {
            self.select(index);
        } else if let Some(s) = self.stash.iter_mut().find(|s| s.set == set)
            && index < s.tabs.len()
        {
            s.active = index;
        }
    }

    /// Deletes a group and returns its tabs (for the caller to close). The shown set becomes
    /// the tabs outside every group if it was this one.
    pub fn remove_group(&mut self, id: u32) -> Vec<Tab> {
        if self.group(id).is_none() {
            return Vec::new();
        }
        if self.set == Some(id) {
            self.switch_set(None);
        }
        self.groups.retain(|g| g.id != id);
        match self.stash.iter().position(|s| s.set == Some(id)) {
            Some(i) => self.stash.remove(i).tabs,
            None => Vec::new(),
        }
    }

    /// The stash of a set that is not shown, made if it has none.
    fn stash_of(&mut self, set: Option<u32>) -> &mut Stashed {
        let i = match self.stash.iter().position(|s| s.set == set) {
            Some(i) => i,
            None => {
                self.stash.push(Stashed { set, ..Stashed::default() });
                self.stash.len() - 1
            }
        };
        &mut self.stash[i]
    }

    /// A drop: puts the tab at `to` (an index among the other tabs, clamped) and into `group`.
    /// Returns the tab's new index.
    pub fn place(&mut self, from: usize, to: usize, group: Option<u32>) -> Option<usize> {
        if from >= self.tabs.len() || self.tabs[from].pinned {
            return None;
        }
        let active = self.tabs.get(self.active).map(|t| t.view);
        let mut tab = self.tabs.remove(from);
        tab.group = group;
        let at = to.clamp(self.pinned_count(), self.tabs.len());
        let view = tab.view;
        self.tabs.insert(at, tab);
        self.active = active.and_then(|v| self.tabs.iter().position(|t| t.view == v)).unwrap_or(0);
        self.gather_groups();
        self.index_of(view)
    }

    /// Dissolves a group: its tabs join the tabs outside every group (at their end), which
    /// are shown if the group was.
    pub fn ungroup(&mut self, id: u32) {
        let shown = self.set == Some(id);
        let tabs = self.remove_group(id);
        for tab in tabs {
            self.push_to_set(None, tab, false);
        }
        if shown {
            // `remove_group` showed the ungrouped tabs already; keep their selection.
            self.active = self.active.min(self.tabs.len().saturating_sub(1));
        }
    }

    /// Makes every group's tabs one run again (a tab moved into the middle of one): later
    /// pieces join the first.
    fn gather_groups(&mut self) {
        let active = self.tabs.get(self.active).map(|t| t.view);
        let mut rest = std::mem::take(&mut self.tabs);
        let mut out: Vec<Tab> = Vec::with_capacity(rest.len());
        let mut placed: Vec<u32> = Vec::new();
        let mut i = 0;
        while i < rest.len() {
            match rest[i].group {
                Some(g) if !placed.contains(&g) => {
                    placed.push(g);
                    let (mine, others): (Vec<Tab>, Vec<Tab>) =
                        rest.drain(i..).partition(|x| x.group == Some(g));
                    out.extend(mine);
                    rest.extend(others);
                }
                Some(_) => i += 1,
                None => {
                    out.push(rest.remove(i));
                }
            }
        }
        // Whatever is left belongs to groups placed before the walk reached it.
        let _ = i;
        self.tabs = out;
        self.active = active.and_then(|v| self.tabs.iter().position(|t| t.view == v)).unwrap_or(0);
    }

    // ---- the selection invariant ----

    /// Records the view the window put on screen (`None`: nothing).
    pub fn note_shown(&mut self, view: Option<ViewId>) {
        self.shown = view;
    }

    /// The view the window put on screen last.
    pub fn shown_view(&self) -> Option<ViewId> {
        self.shown
    }

    /// Whether the shown set's selected tab is the page on screen. Nothing is wrong while the
    /// set has no tabs (the window opens one) or nothing was put on screen yet.
    pub fn check_selection(&self) -> Selection {
        if self.stash.iter().any(|s| !s.tabs.is_empty() && s.active >= s.tabs.len()) {
            return Selection::StashedOutOfRange;
        }
        if self.tabs.is_empty() {
            return Selection::Fine;
        }
        let Some(selected) = self.tabs.get(self.active) else { return Selection::NothingSelected };
        match self.shown {
            None => Selection::Fine,
            Some(view) if view == selected.view => Selection::Fine,
            Some(view) if self.tabs.iter().any(|t| t.view == view) => Selection::ShownNotSelected,
            Some(view) => match self.stashed_by_view(view) {
                Some((set, _)) => Selection::ShownInSet(set),
                None => Selection::ShownGone,
            },
        }
    }

    /// `true` the first time a bad `selection` is seen after a good one (log it once).
    pub fn selection_transition(&mut self, selection: Selection) -> bool {
        let bad = selection != Selection::Fine;
        let edge = bad && !self.selection_reported;
        self.selection_reported = bad;
        edge
    }

    /// Gives a set without a valid selected tab one: `prefer` if it is among them, else the
    /// tab viewed most recently. Every set (also the stashed ones) keeps `active` in range.
    /// Returns whether the shown set's selection changed.
    pub fn repair_selection(&mut self, prefer: Option<ViewId>) -> bool {
        for s in &mut self.stash {
            s.active = if s.tabs.is_empty() { 0 } else { s.active.min(s.tabs.len() - 1) };
        }
        let before = self.tabs.get(self.active).map(|t| t.view);
        if self.tabs.is_empty() {
            self.active = 0;
        } else if let Some(i) = prefer.and_then(|v| self.tabs.iter().position(|t| t.view == v)) {
            self.active = i;
        } else if self.active >= self.tabs.len() {
            // The latest one wins a tie (a restored session shares its times).
            self.active =
                self.tabs.iter().enumerate().max_by_key(|(i, t)| (t.last_viewed, *i)).map_or(0, |(i, _)| i);
        }
        self.tabs.get(self.active).map(|t| t.view) != before
    }

    /// Removes every tab that shares its view with an earlier one (shown set first, then the
    /// stashed sets), keeping each set's selected view selected where it survives. A view is
    /// one page: two tabs of it show the same page twice, and closing either one closes the
    /// other's page too. Returns how many tabs went (their views stay: the first tab has them).
    pub fn drop_twins(&mut self) -> usize {
        let mut seen: HashSet<ViewId> = HashSet::new();
        let mut dropped = 0;
        let mut dedup = |tabs: &mut Vec<Tab>, active: &mut usize| {
            let selected = tabs.get(*active).map(|t| t.view);
            let before = tabs.len();
            tabs.retain(|t| seen.insert(t.view));
            if tabs.len() == before {
                return;
            }
            dropped += before - tabs.len();
            *active = selected
                .and_then(|v| tabs.iter().position(|t| t.view == v))
                .unwrap_or_else(|| (*active).min(tabs.len().saturating_sub(1)));
        };
        dedup(&mut self.tabs, &mut self.active);
        for s in &mut self.stash {
            dedup(&mut s.tabs, &mut s.active);
        }
        dropped
    }

    /// Whether the bookkeeping is consistent: every set's selected index is in range, no set
    /// is stashed twice or while shown, no view is in two places, and no tab carries a group.
    #[cfg(test)]
    pub fn is_consistent(&self) -> bool {
        let mut views: HashSet<ViewId> = HashSet::new();
        let mut sets: HashSet<Option<u32>> = HashSet::new();
        sets.insert(self.set);
        let in_range = |tabs: &[Tab], active: usize| tabs.is_empty() || active < tabs.len();
        if !in_range(&self.tabs, self.active) {
            return false;
        }
        if self.tabs.iter().any(|t| !views.insert(t.view)) {
            return false;
        }
        if self.set.is_some_and(|g| self.group(g).is_none()) {
            return false;
        }
        for s in &self.stash {
            if !sets.insert(s.set) || !in_range(&s.tabs, s.active) {
                return false;
            }
            if s.set.is_some_and(|g| self.group(g).is_none()) {
                return false;
            }
            if s.tabs.iter().any(|t| !views.insert(t.view)) {
                return false;
            }
        }
        true
    }

    pub fn select(&mut self, index: usize) -> bool {
        if index < self.tabs.len() && index != self.active {
            self.active = index;
            true
        } else {
            false
        }
    }

    pub fn select_relative(&mut self, delta: isize) -> bool {
        let n = self.tabs.len() as isize;
        if n < 2 {
            return false;
        }
        self.select((self.active as isize + delta).rem_euclid(n) as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs(n: u32) -> Tabs {
        let mut t = Tabs::default();
        for i in 0..n {
            t.insert(Tab::new(ViewId(i), &format!("https://t{i}.example")), true);
        }
        t
    }

    /// A page that could not be loaded is no visit: not in the history, not in the top sites.
    #[test]
    fn a_failed_page_leaves_no_history() {
        use crate::internal::error_page::PageError;
        let mut tab = Tab::new(ViewId(1), "https://gone.example/");
        assert!(tab.records_history());
        tab.error = PageError::failed("https://gone.example/", -105);
        assert!(tab.error.is_some());
        assert!(!tab.records_history());
        tab.error = None;
        assert!(tab.records_history());
        tab.private = true;
        assert!(!tab.records_history());
    }

    /// The icon of a tab that shows the error page is the crossed-out globe, never a site icon;
    /// it is the site's again once the error is gone.
    #[test]
    fn an_error_page_has_the_crossed_out_globe_not_a_site_icon() {
        use crate::internal::error_page::PageError;
        use axion_compositor::Icon;
        let mut tab = Tab::new(ViewId(1), "https://gone.example/");
        assert_eq!(tab.icon_page(), Some("https://gone.example/"));
        assert_eq!(tab.fallback_icon(), Icon::Globe);
        tab.error = PageError::failed("https://gone.example/", -105);
        assert!(tab.error.is_some());
        assert_eq!(tab.icon_page(), None, "no favicon lookup for the failed address");
        assert_eq!(tab.fallback_icon(), Icon::GlobeSlash);
        tab.error = None;
        assert_eq!(tab.icon_page(), Some("https://gone.example/"));
        assert_eq!(tab.fallback_icon(), Icon::Globe);
    }

    /// A group's fold belongs to the sidebar: the tab bar still shows every tab of the set.
    #[test]
    fn a_folded_group_keeps_its_tabs_in_the_tab_bar() {
        let mut t = Tabs::default();
        let id = t.create_group("Work", GroupColor::Green);
        t.switch_set(Some(id));
        t.insert(Tab::new(ViewId(1), "https://a.example"), true);
        t.insert(Tab::new(ViewId(2), "https://b.example"), true);
        t.group_mut(id).expect("group").collapsed = true;
        assert!(t.is_shown(0) && t.is_shown(1) && !t.is_shown(2));
    }

    #[test]
    fn insert_after_active() {
        let mut t = tabs(3);
        t.select(0);
        let i = t.insert(Tab::new(ViewId(9), "https://new.example"), false);
        assert_eq!(i, 1);
        assert_eq!(t.active_index(), 0);
    }

    #[test]
    fn closing_moves_selection_sensibly() {
        let mut t = tabs(3);
        assert_eq!(t.active_index(), 2);
        t.remove(2);
        assert_eq!(t.active_index(), 1);
        t.select(0);
        t.remove(1);
        assert_eq!(t.active_index(), 0);
        t.remove(0);
        assert!(t.is_empty());
        assert_eq!(t.pop_closed().as_deref(), Some("https://t0.example"));
    }

    #[test]
    fn closing_left_of_active_keeps_it() {
        let mut t = tabs(3);
        t.select(2);
        t.remove(0);
        assert_eq!(t.active().map(|t| t.view), Some(ViewId(2)));
    }

    #[test]
    fn moving_keeps_the_active_tab() {
        let mut t = tabs(4);
        t.select(1);
        assert!(t.move_tab(1, 3));
        assert_eq!(t.all().iter().map(|t| t.view.0).collect::<Vec<_>>(), [0, 2, 3, 1]);
        assert_eq!(t.active().map(|t| t.view), Some(ViewId(1)));
        // Another tab moving past the active one.
        assert!(t.move_tab(0, usize::MAX));
        assert_eq!(t.all().iter().map(|t| t.view.0).collect::<Vec<_>>(), [2, 3, 1, 0]);
        assert_eq!(t.active().map(|t| t.view), Some(ViewId(1)));
        assert!(!t.move_tab(2, 2));
        assert!(!t.move_tab(9, 0));
    }

    #[test]
    fn taking_and_inserting_between_groups() {
        let mut normal = tabs(3);
        let mut private = Tabs::default();
        normal.select(2);
        let tab = normal.take(0).unwrap();
        // Not remembered as closed: it lives on in the other group.
        assert_eq!(normal.pop_closed(), None);
        assert_eq!(normal.active().map(|t| t.view), Some(ViewId(2)));
        assert_eq!(private.insert_at(usize::MAX, tab, false), 0);
        assert_eq!(private.active_index(), 0);
        let i = private.insert_at(0, Tab::new(ViewId(9), "https://x.example"), false);
        assert_eq!(i, 0);
        // The active tab stays the same tab.
        assert_eq!(private.active().map(|t| t.view), Some(ViewId(0)));
        assert_eq!(private.index_of(ViewId(9)), Some(0));
    }

    #[test]
    fn pinned_tabs_stay_first() {
        let mut t = tabs(4);
        t.select(2);
        assert_eq!(t.set_pinned(2, true), Some(0));
        assert_eq!(t.active().map(|t| t.view), Some(ViewId(2)));
        assert_eq!(t.pinned_count(), 1);
        // A new tab from the pinned one opens after the pinned tabs.
        let i = t.insert(Tab::new(ViewId(9), "https://new.example"), false);
        assert_eq!(i, 1);
        assert_eq!(t.active().map(|t| t.view), Some(ViewId(2)));
        // Unpinned tabs can't move in front of the pinned one, nor the pinned one behind them.
        assert!(t.move_tab(3, 0));
        assert_eq!(t.all()[0].view, ViewId(2));
        assert_eq!(t.all()[1].view, ViewId(1));
        assert!(!t.move_tab(0, 4));
        assert_eq!(t.set_pinned(3, true), Some(1));
        assert_eq!(t.pinned_count(), 2);
        assert!(t.move_tab(1, 0));
        // Unpinning puts it right after the pinned tabs.
        let view = t.all()[0].view;
        assert_eq!(t.set_pinned(0, false), Some(1));
        assert_eq!(t.all()[1].view, view);
        assert_eq!(t.pinned_count(), 1);
        // Moved in from the other group: never among the pinned tabs.
        assert_eq!(t.insert_at(0, Tab::new(ViewId(10), "https://x.example"), false), 1);
    }

    fn order(t: &Tabs) -> Vec<u32> {
        t.all().iter().map(|t| t.view.0).collect()
    }

    fn views(tabs: &[Tab]) -> Vec<u32> {
        tabs.iter().map(|t| t.view.0).collect()
    }

    #[test]
    fn tabs_of_hidden_sets_stay_in_the_lifecycle() {
        let mut tabs = Tabs::default();
        tabs.insert(Tab::new(ViewId(1), "https://a.example/"), true);
        tabs.insert(Tab::new(ViewId(2), "https://b.example/"), false);
        let id = tabs.create_group("Work", GroupColor::Blue);
        assert!(tabs.set_tab_group(1, Some(id)));
        assert!(tabs.switch_set(Some(id)) || tabs.current_set() == Some(id));
        let shown: Vec<ViewId> = tabs.all().iter().map(|t| t.view).collect();
        let every: Vec<ViewId> = tabs.every().map(|t| t.view).collect();
        assert!(every.len() == 2 && every.contains(&ViewId(1)) && every.contains(&ViewId(2)), "{every:?}");
        assert!(shown.len() < every.len(), "one tab is in a set that is not shown");
        // The planner can freeze it: a background tab hidden long enough.
        let now = std::time::Instant::now();
        let hidden = tabs.every().find(|t| !shown.contains(&t.view)).map(|t| t.view).expect("stashed tab");
        let infos: Vec<axion_tabs::TabInfo<ViewId>> = tabs
            .every()
            .map(|t| axion_tabs::TabInfo {
                key: t.view,
                lifecycle: t.lifecycle,
                hidden_since: (t.view == hidden).then(|| now - std::time::Duration::from_secs(3600)),
                playing_media: false,
                loading: false,
                devtools_open: false,
                capturing: false,
            })
            .collect();
        let policy = crate::lifecycle::policy(&axion_config::Config::default());
        let plan = axion_tabs::plan(&policy, &infos, now, None);
        assert!(
            plan.iter().any(|t| matches!(t, axion_tabs::Transition::Freeze(v) | axion_tabs::Transition::Discard(v) if *v == hidden)),
            "{plan:?}"
        );
    }

    #[test]
    fn groups_are_tab_sets_of_their_own() {
        let mut t = tabs(4);
        t.select(1);
        let g = t.create_group("Work", GroupColor::Green);
        // A tab moved into a group leaves the shown tabs.
        assert!(t.set_tab_group(3, Some(g)));
        assert!(t.set_tab_group(2, Some(g)));
        assert_eq!(order(&t), [0, 1]);
        assert_eq!(t.active().map(|t| t.view), Some(ViewId(1)));
        assert_eq!(views(t.set_tabs(Some(g))), [3, 2]);
        assert_eq!(t.stashed().count(), 2);
        assert!(t.all().iter().chain(t.stashed()).all(|t| t.group.is_none()));
        // Showing the group: its tabs are the shown ones, the others wait in the stash.
        assert!(t.switch_set(Some(g)));
        assert_eq!(t.current_set(), Some(g));
        assert_eq!(order(&t), [3, 2]);
        t.select(1);
        assert_eq!(views(t.set_tabs(None)), [0, 1]);
        assert_eq!(t.set_active_index(None), 1);
        // Back: each set kept its selected tab.
        assert!(t.switch_set(None));
        assert_eq!(t.active().map(|t| t.view), Some(ViewId(1)));
        assert!(t.switch_set(Some(g)));
        assert_eq!(t.active().map(|t| t.view), Some(ViewId(2)));
        assert!(!t.switch_set(Some(g)));
        assert!(!t.switch_set(Some(99)), "no such group");
    }

    #[test]
    fn groups_live_on_without_tabs() {
        let mut t = tabs(2);
        let g = t.create_group("Empty", GroupColor::Red);
        assert!(t.switch_set(Some(g)));
        assert!(t.is_empty());
        assert_eq!(t.groups().len(), 1);
        t.insert(Tab::new(ViewId(7), "https://seven.example"), true);
        t.remove(0);
        assert!(t.is_empty());
        assert_eq!(t.groups().len(), 1, "a group stays when its last tab closes");
        // Pinning no longer takes a tab out of its group.
        t.insert(Tab::new(ViewId(8), "https://eight.example"), true);
        t.set_pinned(0, true);
        assert_eq!(t.groups().len(), 1);
    }

    #[test]
    fn deleting_and_dissolving_groups() {
        let mut t = tabs(2);
        let a = t.create_group("A", GroupColor::Blue);
        let b = t.create_group("B", GroupColor::Pink);
        t.push_to_set(Some(a), Tab::new(ViewId(10), "https://a.example"), true);
        t.push_to_set(Some(b), Tab::new(ViewId(20), "https://b.example"), true);
        t.push_to_set(Some(b), Tab::new(ViewId(21), "https://b2.example"), false);
        assert_eq!(t.set_active_index(Some(b)), 0);
        assert_eq!(t.stashed_by_view(ViewId(21)).map(|(s, _)| s), Some(Some(b)));
        // Deleting the shown group shows the ungrouped tabs and hands back its tabs.
        t.switch_set(Some(a));
        assert_eq!(views(&t.remove_group(a)), [10]);
        assert_eq!(t.current_set(), None);
        assert_eq!(order(&t), [0, 1]);
        // Dissolving keeps the tabs: they join the ungrouped ones.
        t.ungroup(b);
        assert_eq!(order(&t), [0, 1, 20, 21]);
        assert!(t.groups().is_empty());
        assert_eq!(t.stashed().count(), 0);
    }

    #[test]
    fn stashed_tabs_close() {
        let mut t = tabs(1);
        let a = t.create_group("A", GroupColor::Blue);
        t.push_to_set(Some(a), Tab::new(ViewId(10), "https://a.example"), false);
        t.push_to_set(Some(a), Tab::new(ViewId(11), "https://a2.example"), true);
        assert_eq!(t.take_stashed(ViewId(10)).map(|t| t.view), Some(ViewId(10)));
        assert_eq!(t.set_active_index(Some(a)), 0);
        assert_eq!(views(t.set_tabs(Some(a))), [11]);
        assert!(t.take_stashed(ViewId(0)).is_none(), "shown tabs are not stashed");
    }

    #[test]
    fn closed_tabs_reopen_most_recent_first() {
        let mut t = tabs(3);
        t.remove(1);
        t.remove(1);
        assert_eq!(t.pop_closed().as_deref(), Some("https://t2.example"));
        assert_eq!(t.pop_closed().as_deref(), Some("https://t1.example"));
        assert!(!t.has_closed());
    }

    #[test]
    fn relative_selection_wraps() {
        let mut t = tabs(3);
        t.select(2);
        t.select_relative(1);
        assert_eq!(t.active_index(), 0);
        t.select_relative(-1);
        assert_eq!(t.active_index(), 2);
    }
    // ---- the selection invariant ----

    /// A small deterministic generator for the operation fuzz below.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n.max(1) as u64) as usize
        }
    }

    /// No sequence of the tab operations leaves a set without a valid selected tab, a view in
    /// two sets, or a set stashed twice: "no tab selected while a page shows" cannot come
    /// from the tab lists themselves.
    #[test]
    fn no_operation_sequence_breaks_the_selection() {
        for seed in 1..=40u64 {
            let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            let mut t = Tabs::default();
            let mut next_view = 0u32;
            let mut fresh = |pinned: bool| {
                next_view += 1;
                let mut tab = Tab::new(ViewId(next_view), "https://x.example");
                tab.pinned = pinned;
                tab.last_viewed = i64::from(next_view);
                tab
            };
            for step in 0..400 {
                let sets: Vec<Option<u32>> =
                    std::iter::once(None).chain(t.groups().iter().map(|g| Some(g.id))).collect();
                let set = sets[rng.next(sets.len())];
                let n = t.len();
                let op = rng.next(18);
                match op {
                    0 => {
                        let tab = fresh(rng.next(5) == 0);
                        t.insert(tab, rng.next(2) == 0);
                    }
                    1 => {
                        let tab = fresh(false);
                        t.insert_at(rng.next(n + 2), tab, rng.next(2) == 0);
                    }
                    2 => {
                        t.remove(rng.next(n + 1));
                    }
                    3 => {
                        t.take(rng.next(n + 1));
                    }
                    4 => {
                        t.move_tab(rng.next(n + 1), rng.next(n + 1));
                    }
                    5 => {
                        t.set_pinned(rng.next(n + 1), rng.next(2) == 0);
                    }
                    6 => {
                        t.place(rng.next(n + 1), rng.next(n + 1), None);
                    }
                    7 => {
                        t.set_tab_group(rng.next(n + 1), set);
                    }
                    8 | 9 => {
                        t.switch_set(set);
                    }
                    10 | 11 => {
                        let tab = fresh(rng.next(6) == 0);
                        t.push_to_set(set, tab, rng.next(2) == 0);
                    }
                    12 => {
                        let views: Vec<ViewId> = t.stashed().map(|x| x.view).collect();
                        if !views.is_empty() {
                            t.take_stashed(views[rng.next(views.len())]);
                        }
                    }
                    13 => {
                        if t.groups().len() < 4 {
                            t.create_group("G", GroupColor::Blue);
                        }
                    }
                    14 => {
                        if let Some(id) = set {
                            t.remove_group(id);
                        }
                    }
                    15 => {
                        if let Some(id) = set {
                            t.ungroup(id);
                        }
                    }
                    16 => {
                        let len = t.set_tabs(set).len();
                        t.select_in_set(set, rng.next(len + 1));
                    }
                    _ => {
                        t.select_relative(if rng.next(2) == 0 { 1 } else { -1 });
                    }
                }
                assert!(t.is_consistent(), "seed {seed} step {step} op {op}");
                if !t.is_empty() {
                    assert!(t.active().is_some(), "seed {seed} step {step} op {op}: nothing selected");
                }
            }
        }
    }

    /// A popup's page made again (restored after it was unloaded) was once reported as a new
    /// window: a second tab of the same view, selected. The twin goes, its page stays selected.
    #[test]
    fn a_twin_tab_of_a_view_is_dropped_and_its_page_stays_selected() {
        let mut t = tabs(3);
        t.insert(Tab::new(ViewId(1), "https://t1.example"), true);
        assert_eq!(t.len(), 4);
        assert_eq!(t.active().map(|x| x.view), Some(ViewId(1)));
        assert_eq!(t.drop_twins(), 1);
        assert_eq!(t.len(), 3);
        assert_eq!(t.active().map(|x| x.view), Some(ViewId(1)));
        assert!(t.is_consistent());
        assert_eq!(t.drop_twins(), 0, "nothing left to drop");
        // In a set that is not shown, and against the shown set's tabs, too.
        let g = t.create_group("Work", GroupColor::Green);
        t.push_to_set(Some(g), Tab::new(ViewId(10), "https://g.example"), true);
        t.push_to_set(Some(g), Tab::new(ViewId(2), "https://t2.example"), false);
        t.push_to_set(Some(g), Tab::new(ViewId(10), "https://g.example"), false);
        assert_eq!(t.drop_twins(), 2);
        assert!(t.is_consistent());
        t.switch_set(Some(g));
        assert_eq!(t.len(), 1);
        assert_eq!(t.active().map(|x| x.view), Some(ViewId(10)));
    }

    #[test]
    fn the_check_names_each_way_the_page_and_the_selection_part() {
        let mut t = tabs(3);
        let g = t.create_group("Work", GroupColor::Green);
        t.push_to_set(Some(g), Tab::new(ViewId(10), "https://g.example"), true);
        // Nothing on screen yet: nothing to compare.
        assert_eq!(t.check_selection(), Selection::Fine);
        t.note_shown(Some(ViewId(2)));
        assert_eq!(t.check_selection(), Selection::Fine);
        t.select(0);
        assert_eq!(t.check_selection(), Selection::ShownNotSelected);
        t.note_shown(Some(ViewId(10)));
        assert_eq!(t.check_selection(), Selection::ShownInSet(Some(g)));
        t.note_shown(Some(ViewId(77)));
        assert_eq!(t.check_selection(), Selection::ShownGone);
        // The report comes once per transition.
        assert!(t.selection_transition(Selection::ShownGone));
        assert!(!t.selection_transition(Selection::ShownGone));
        assert!(!t.selection_transition(Selection::Fine));
        assert!(t.selection_transition(Selection::ShownGone));
    }

    #[test]
    fn a_set_without_a_selected_tab_gets_the_shown_one_or_the_latest_viewed() {
        let mut t = tabs(3);
        for (i, tab) in t.all_mut().iter_mut().enumerate() {
            tab.last_viewed = [10, 30, 20][i];
        }
        // An index that points past the tabs (what no operation should leave behind).
        t.active = 9;
        assert_eq!(t.check_selection(), Selection::NothingSelected);
        assert!(t.repair_selection(None));
        assert_eq!(t.active().map(|t| t.view), Some(ViewId(1)), "the most recently viewed");
        t.active = 9;
        assert!(t.repair_selection(Some(ViewId(2))));
        assert_eq!(t.active().map(|t| t.view), Some(ViewId(2)), "the one on screen wins");
        // Nothing is on screen for this set's tabs yet, so the check has nothing to compare.
        assert_eq!(t.check_selection(), Selection::Fine);
    }

    #[test]
    fn stashed_selections_are_kept_in_range_by_the_repair() {
        let mut t = tabs(1);
        let g = t.create_group("G", GroupColor::Red);
        t.push_to_set(Some(g), Tab::new(ViewId(5), "https://a.example"), true);
        t.stash[0].active = 7;
        assert_eq!(t.check_selection(), Selection::StashedOutOfRange);
        assert!(!t.is_consistent());
        t.repair_selection(None);
        assert!(t.is_consistent());
        assert_eq!(t.set_active_index(Some(g)), 0);
    }
}

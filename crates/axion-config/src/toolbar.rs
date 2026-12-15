//! `[toolbar]`: which buttons the toolbar shows, in which order, and which share a capsule
//! ("pill"), like Safari's Customize Toolbar.
//!
//! # Model
//!
//! The toolbar has two zones around the address field, which is fixed (centred, never removed,
//! never an item): `left` and `right`. Each zone is a list of entries; an entry is either one
//! item id (a standalone round button) or a list of ids (one capsule holding those cells):
//!
//! ```toml
//! [toolbar]
//! left = [["sidebar", "tab_groups"], ["back", "forward"], "home", "flexible_space", "shields"]
//! right = ["extensions", ["downloads", "share", "new_tab", "tab_overview"]]
//! always_show_downloads = false
//! ```
//!
//! - Ids are [`ToolbarItem::id`]. An unknown id (a typo, an item of a newer version) is skipped
//!   with a warning, never refusing the file; a second use of an item is dropped.
//! - `flexible_space` takes the zone's free room (shared when there are several); without one
//!   the free room lies between the zone and the field on the left (the left items pack to the
//!   window's edge) and before the zone on the right. `fixed_space` is one empty cell. Spaces
//!   may repeat and never sit inside a pill (a pill is split there).
//! - A pill of one item is a standalone item; an empty pill is dropped.
//! - What an item shows and does lives in the app (`axion-app/src/toolbar_items.rs`).
//!
//! The editor (the toolbar's edit mode) works on [`Toolbar::slots`]: the whole toolbar as one
//! sequence (left, the field, right) in which every item knows whether it shares a pill with
//! the one before it. Moving an item past the field moves it to the other zone.

use serde::{Deserialize, Serialize, Serializer};

/// One toolbar item (see the module docs). The order of [`ToolbarItem::ALL`] is the order of
/// the "Add Item" list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ToolbarItem {
    Sidebar,
    /// Tab groups: a chevron with "New Tab Group" while the window has none, else the tab
    /// group capsule (the shown group's glyph and name).
    TabGroups,
    Back,
    Forward,
    Home,
    /// Reload, Stop while the page loads.
    Reload,
    Shields,
    Extensions,
    /// While there are downloads (or always, `toolbar.always_show_downloads`).
    Downloads,
    Share,
    NewTab,
    TabOverview,
    Reader,
    Translate,
    ZoomOut,
    ZoomIn,
    AddBookmark,
    Bookmarks,
    History,
    ReadingList,
    Playlist,
    Print,
    Screenshot,
    Find,
    CopyLink,
    NewWindow,
    PrivateWindow,
    PageMenu,
    DevTools,
    /// Responsive Design Mode on or off for the tab.
    ResponsiveMode,
    Passwords,
    Settings,
    Fullscreen,
    Mute,
    FlexibleSpace,
    FixedSpace,
}

impl ToolbarItem {
    pub const ALL: [ToolbarItem; 36] = [
        ToolbarItem::Sidebar,
        ToolbarItem::TabGroups,
        ToolbarItem::Back,
        ToolbarItem::Forward,
        ToolbarItem::Home,
        ToolbarItem::Reload,
        ToolbarItem::Shields,
        ToolbarItem::Extensions,
        ToolbarItem::Downloads,
        ToolbarItem::Share,
        ToolbarItem::NewTab,
        ToolbarItem::TabOverview,
        ToolbarItem::Reader,
        ToolbarItem::Translate,
        ToolbarItem::ZoomOut,
        ToolbarItem::ZoomIn,
        ToolbarItem::AddBookmark,
        ToolbarItem::Bookmarks,
        ToolbarItem::History,
        ToolbarItem::ReadingList,
        ToolbarItem::Playlist,
        ToolbarItem::Print,
        ToolbarItem::Screenshot,
        ToolbarItem::Find,
        ToolbarItem::CopyLink,
        ToolbarItem::NewWindow,
        ToolbarItem::PrivateWindow,
        ToolbarItem::PageMenu,
        ToolbarItem::DevTools,
        ToolbarItem::ResponsiveMode,
        ToolbarItem::Passwords,
        ToolbarItem::Settings,
        ToolbarItem::Fullscreen,
        ToolbarItem::Mute,
        ToolbarItem::FlexibleSpace,
        ToolbarItem::FixedSpace,
    ];

    /// Its id in `config.toml`.
    pub fn id(self) -> &'static str {
        match self {
            ToolbarItem::Sidebar => "sidebar",
            ToolbarItem::TabGroups => "tab_groups",
            ToolbarItem::Back => "back",
            ToolbarItem::Forward => "forward",
            ToolbarItem::Home => "home",
            ToolbarItem::Reload => "reload",
            ToolbarItem::Shields => "shields",
            ToolbarItem::Extensions => "extensions",
            ToolbarItem::Downloads => "downloads",
            ToolbarItem::Share => "share",
            ToolbarItem::NewTab => "new_tab",
            ToolbarItem::TabOverview => "tab_overview",
            ToolbarItem::Reader => "reader",
            ToolbarItem::Translate => "translate",
            ToolbarItem::ZoomOut => "zoom_out",
            ToolbarItem::ZoomIn => "zoom_in",
            ToolbarItem::AddBookmark => "add_bookmark",
            ToolbarItem::Bookmarks => "bookmarks",
            ToolbarItem::History => "history",
            ToolbarItem::ReadingList => "reading_list",
            ToolbarItem::Playlist => "playlist",
            ToolbarItem::Print => "print",
            ToolbarItem::Screenshot => "screenshot",
            ToolbarItem::Find => "find",
            ToolbarItem::CopyLink => "copy_link",
            ToolbarItem::NewWindow => "new_window",
            ToolbarItem::PrivateWindow => "private_window",
            ToolbarItem::PageMenu => "page_menu",
            ToolbarItem::DevTools => "devtools",
            ToolbarItem::ResponsiveMode => "responsive_mode",
            ToolbarItem::Passwords => "passwords",
            ToolbarItem::Settings => "settings",
            ToolbarItem::Fullscreen => "fullscreen",
            ToolbarItem::Mute => "mute",
            ToolbarItem::FlexibleSpace => "flexible_space",
            ToolbarItem::FixedSpace => "fixed_space",
        }
    }

    pub fn from_id(id: &str) -> Option<ToolbarItem> {
        ToolbarItem::ALL.into_iter().find(|i| i.id() == id)
    }

    /// A flexible or fixed space: may repeat, never in a pill.
    pub fn is_space(self) -> bool {
        matches!(self, ToolbarItem::FlexibleSpace | ToolbarItem::FixedSpace)
    }
}

/// One entry of a zone: a standalone item or a pill of several.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolbarEntry {
    Item(ToolbarItem),
    Pill(Vec<ToolbarItem>),
}

impl ToolbarEntry {
    /// Its items, left to right.
    pub fn items(&self) -> &[ToolbarItem] {
        match self {
            ToolbarEntry::Item(i) => std::slice::from_ref(i),
            ToolbarEntry::Pill(items) => items,
        }
    }
}

impl Serialize for ToolbarEntry {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            ToolbarEntry::Item(i) => s.serialize_str(i.id()),
            ToolbarEntry::Pill(items) => items.iter().map(|i| i.id()).collect::<Vec<_>>().serialize(s),
        }
    }
}

/// An entry as written in the file, before its ids are checked.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawEntry {
    One(String),
    Many(Vec<String>),
    Other(serde::de::IgnoredAny),
}

/// The zones' sides of the field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Left,
    Right,
}

/// `[toolbar]` (see the module docs).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "RawToolbar")]
pub struct Toolbar {
    /// Left of the address field, from the window's edge.
    pub left: Vec<ToolbarEntry>,
    /// Right of the address field, towards the window's edge.
    pub right: Vec<ToolbarEntry>,
    /// The Downloads button shows also while there are no downloads (else only while there
    /// are some).
    pub always_show_downloads: bool,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawToolbar {
    left: Option<Vec<RawEntry>>,
    right: Option<Vec<RawEntry>>,
    always_show_downloads: bool,
}

impl Default for RawToolbar {
    fn default() -> Self {
        Self { left: None, right: None, always_show_downloads: Toolbar::default().always_show_downloads }
    }
}

impl From<RawToolbar> for Toolbar {
    fn from(raw: RawToolbar) -> Self {
        let defaults = Toolbar::default();
        let mut seen = Vec::new();
        let mut zone = |entries: Option<Vec<RawEntry>>, fallback: Vec<ToolbarEntry>, name: &str| {
            let Some(entries) = entries else {
                seen.extend(fallback.iter().flat_map(|e| e.items().to_vec()));
                return fallback;
            };
            let mut out = Vec::new();
            for entry in entries {
                let ids = match entry {
                    RawEntry::One(id) => vec![id],
                    RawEntry::Many(ids) => ids,
                    RawEntry::Other(_) => {
                        tracing::warn!("toolbar.{name}: ignoring an entry that is no item id or list of ids");
                        continue;
                    }
                };
                let pill = ids.len() > 1;
                let mut items = Vec::new();
                for id in ids {
                    let Some(item) = ToolbarItem::from_id(&id) else {
                        tracing::warn!("toolbar.{name}: ignoring the unknown item {id:?}");
                        continue;
                    };
                    if !item.is_space() && seen.contains(&item) {
                        tracing::warn!("toolbar.{name}: ignoring the second {id:?}");
                        continue;
                    }
                    seen.push(item);
                    items.push(item);
                }
                push_group(&mut out, items, pill);
            }
            out
        };
        let left = zone(raw.left, defaults.left, "left");
        let right = zone(raw.right, defaults.right, "right");
        Toolbar { left, right, always_show_downloads: raw.always_show_downloads }
    }
}

/// Appends `items` as entries: a pill (`pill`) split at spaces, one-item pills standalone.
fn push_group(out: &mut Vec<ToolbarEntry>, items: Vec<ToolbarItem>, pill: bool) {
    if !pill {
        out.extend(items.into_iter().map(ToolbarEntry::Item));
        return;
    }
    let mut run = Vec::new();
    let flush = |run: &mut Vec<ToolbarItem>, out: &mut Vec<ToolbarEntry>| match run.len() {
        0 => {}
        1 => out.push(ToolbarEntry::Item(run[0])),
        _ => out.push(ToolbarEntry::Pill(std::mem::take(run))),
    };
    for item in items {
        if item.is_space() {
            flush(&mut run, out);
            run.clear();
            out.push(ToolbarEntry::Item(item));
        } else {
            run.push(item);
        }
    }
    flush(&mut run, out);
}

impl Default for Toolbar {
    fn default() -> Self {
        use ToolbarItem as I;
        Self {
            left: vec![
                ToolbarEntry::Pill(vec![I::Sidebar, I::TabGroups]),
                ToolbarEntry::Pill(vec![I::Back, I::Forward]),
                ToolbarEntry::Item(I::Home),
                ToolbarEntry::Item(I::FlexibleSpace),
                ToolbarEntry::Item(I::Shields),
            ],
            right: vec![
                ToolbarEntry::Item(I::Extensions),
                ToolbarEntry::Pill(vec![I::Downloads, I::Share, I::NewTab, I::TabOverview]),
            ],
            always_show_downloads: false,
        }
    }
}

/// One place of the editor's sequence (see [`Toolbar::slots`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub zone: Zone,
    pub item: ToolbarItem,
    /// It shares a pill with the item before it (in the same zone).
    pub joined: bool,
}

/// Where a dragged item lands (the toolbar's edit mode). Indices count entries of a zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropTarget {
    /// A standalone entry of its own before entry `index` (`index` = the zone's length: at its
    /// end).
    Between { zone: Zone, index: usize },
    /// Into entry `entry` (a pill, or a standalone button that becomes one) before its cell
    /// `at`.
    Into { zone: Zone, entry: usize, at: usize },
}

/// `items` as one entry: a pill when `pill` and there are several.
fn rebuild(items: Vec<ToolbarItem>, pill: bool) -> ToolbarEntry {
    if pill && items.len() > 1 { ToolbarEntry::Pill(items) } else { ToolbarEntry::Item(items[0]) }
}

/// A place in the sequence: an item, or the field between the zones.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Item(ToolbarItem, bool),
    Field,
}

impl Toolbar {
    /// The entries of `zone`.
    pub fn zone(&self, zone: Zone) -> &[ToolbarEntry] {
        match zone {
            Zone::Left => &self.left,
            Zone::Right => &self.right,
        }
    }

    /// Whether `item` is on the toolbar.
    pub fn contains(&self, item: ToolbarItem) -> bool {
        self.left.iter().chain(&self.right).any(|e| e.items().contains(&item))
    }

    /// The items that can be added: those not on the toolbar, and the spaces.
    pub fn available(&self) -> Vec<ToolbarItem> {
        ToolbarItem::ALL.into_iter().filter(|i| i.is_space() || !self.contains(*i)).collect()
    }

    /// Every item, left to right (left zone first).
    pub fn slots(&self) -> Vec<Slot> {
        let mut slots = Vec::new();
        for (zone, entries) in [(Zone::Left, &self.left), (Zone::Right, &self.right)] {
            for entry in entries {
                for (i, item) in entry.items().iter().enumerate() {
                    slots.push(Slot { zone, item: *item, joined: i > 0 });
                }
            }
        }
        slots
    }

    fn places(&self) -> Vec<Place> {
        let slots = self.slots();
        let mut places: Vec<Place> =
            slots.iter().filter(|s| s.zone == Zone::Left).map(|s| Place::Item(s.item, s.joined)).collect();
        places.push(Place::Field);
        places.extend(slots.iter().filter(|s| s.zone == Zone::Right).map(|s| Place::Item(s.item, s.joined)));
        places
    }

    /// Rebuilds the zones from the sequence (joins only where allowed).
    fn set_places(&mut self, places: &[Place]) {
        let field = places.iter().position(|p| *p == Place::Field).unwrap_or(places.len());
        let zone = |part: &[Place]| {
            let mut out = Vec::new();
            let mut run: Vec<ToolbarItem> = Vec::new();
            for place in part {
                let Place::Item(item, joined) = *place else { continue };
                let joins = joined && !item.is_space() && run.last().is_some_and(|i| !i.is_space());
                if !joins && !run.is_empty() {
                    push_group(&mut out, std::mem::take(&mut run), true);
                }
                run.push(item);
            }
            push_group(&mut out, run, true);
            out
        };
        self.left = zone(&places[..field]);
        self.right = zone(places.get(field + 1..).unwrap_or_default());
    }

    /// The sequence index of slot `index` (of [`Toolbar::slots`]).
    fn place_of(&self, index: usize) -> Option<usize> {
        let slots = self.slots();
        let slot = slots.get(index)?;
        Some(if slot.zone == Zone::Left { index } else { index + 1 })
    }

    /// Moves slot `index` one place left (`up`) or right; past the field it changes zones. It
    /// takes the place's pill membership (moving inside a pill reorders the pill). Returns
    /// whether something moved.
    pub fn move_slot(&mut self, index: usize, up: bool) -> bool {
        let mut places = self.places();
        let Some(at) = self.place_of(index) else { return false };
        let to = if up { at.checked_sub(1) } else { Some(at + 1).filter(|t| *t < places.len()) };
        let Some(to) = to else { return false };
        let (Place::Item(a, ja), other) = (places[at], places[to]) else { return false };
        match other {
            Place::Field => {
                places.swap(at, to);
                // Arriving next to the field: no pill with the field's other side.
                places[to] = Place::Item(a, false);
                if let Some(Place::Item(next, _)) = places.get(at + 1).copied().filter(|_| !up) {
                    places[at + 1] = Place::Item(next, false);
                }
            }
            Place::Item(b, jb) => {
                places[at] = Place::Item(b, ja);
                places[to] = Place::Item(a, jb);
            }
        }
        self.set_places(&places);
        true
    }

    /// Whether slot `index` can join or leave a pill: not a space, and with a neighbour (not a
    /// space) in its zone to share one with.
    pub fn can_toggle_pill(&self, index: usize) -> bool {
        let slots = self.slots();
        let Some(s) = slots.get(index) else { return false };
        if s.item.is_space() {
            return false;
        }
        if s.joined || slots.get(index + 1).is_some_and(|n| n.joined) {
            return true;
        }
        let ok = |n: Option<&Slot>| n.is_some_and(|n| n.zone == s.zone && !n.item.is_space());
        ok(index.checked_sub(1).and_then(|i| slots.get(i))) || ok(slots.get(index + 1))
    }

    /// Slot `index` in a pill: makes it standalone (the pill splits around it). Standalone:
    /// it joins the pill (or item) before it, or, first in its zone, the one after it.
    pub fn toggle_pill(&mut self, index: usize) -> bool {
        if !self.can_toggle_pill(index) {
            return false;
        }
        let mut slots = self.slots();
        let in_pill = slots[index].joined || slots.get(index + 1).is_some_and(|n| n.joined);
        if in_pill {
            slots[index].joined = false;
            if let Some(next) = slots.get_mut(index + 1) {
                next.joined = false;
            }
        } else {
            let zone = slots[index].zone;
            let before = index.checked_sub(1).and_then(|i| slots.get(i)).filter(|b| b.zone == zone);
            if before.is_some_and(|b| !b.item.is_space()) {
                slots[index].joined = true;
            } else if let Some(next) = slots.get_mut(index + 1) {
                next.joined = true;
            }
        }
        self.set_slots(&slots);
        true
    }

    fn set_slots(&mut self, slots: &[Slot]) {
        let mut places: Vec<Place> =
            slots.iter().filter(|s| s.zone == Zone::Left).map(|s| Place::Item(s.item, s.joined)).collect();
        places.push(Place::Field);
        places.extend(slots.iter().filter(|s| s.zone == Zone::Right).map(|s| Place::Item(s.item, s.joined)));
        self.set_places(&places);
    }

    /// Removes slot `index`.
    pub fn remove_slot(&mut self, index: usize) {
        let mut slots = self.slots();
        if index >= slots.len() {
            return;
        }
        let removed = slots.remove(index);
        // The next item stays in the pill only if the removed one was not its pill's first.
        if let Some(next) = slots.get_mut(index).filter(|n| n.zone == removed.zone) {
            next.joined = next.joined && removed.joined;
        }
        self.set_slots(&slots);
    }

    /// Removes `item` wherever it is (the toolbar button's "Hide Button").
    pub fn remove_item(&mut self, item: ToolbarItem) {
        if let Some(i) = self.slots().iter().position(|s| s.item == item) {
            self.remove_slot(i);
        }
    }

    /// The toolbar without slot `index` (what the others look like while it is dragged: the
    /// indices of a [`DropTarget`] for [`Toolbar::move_slot_to`] count in this one).
    pub fn without_slot(&self, index: usize) -> Toolbar {
        let mut t = self.clone();
        t.remove_slot(index);
        t
    }

    /// Puts `entry` at `target` (items already on the toolbar are left out; spaces never join a
    /// pill: dropped into one, they land beside it). Returns whether something was added.
    pub fn insert_at(&mut self, entry: ToolbarEntry, target: DropTarget) -> bool {
        let items: Vec<ToolbarItem> =
            entry.items().iter().copied().filter(|i| i.is_space() || !self.contains(*i)).collect();
        if items.is_empty() {
            return false;
        }
        let pill = matches!(entry, ToolbarEntry::Pill(_));
        let joins = |target: &[ToolbarItem]| {
            !items.iter().any(|i| i.is_space()) && !target.iter().any(|i| i.is_space())
        };
        match target {
            DropTarget::Between { zone, index } => {
                let entries = self.zone_mut(zone);
                let index = index.min(entries.len());
                let mut group = Vec::new();
                push_group(&mut group, items, pill);
                entries.splice(index..index, group);
            }
            DropTarget::Into { zone, entry, at } => {
                let entries = self.zone_mut(zone);
                let Some(old) = entries.get(entry) else {
                    let index = entries.len();
                    return self.insert_at(rebuild(items, pill), DropTarget::Between { zone, index });
                };
                if !joins(old.items()) {
                    let index = if at == 0 { entry } else { entry + 1 };
                    return self.insert_at(rebuild(items, pill), DropTarget::Between { zone, index });
                }
                let mut cells = old.items().to_vec();
                let at = at.min(cells.len());
                cells.splice(at..at, items);
                entries[entry] = ToolbarEntry::Pill(cells);
            }
        }
        true
    }

    /// Moves slot `index` to `target` (whose indices count in [`Toolbar::without_slot`]).
    /// Returns whether the toolbar changed.
    pub fn move_slot_to(&mut self, index: usize, target: DropTarget) -> bool {
        let Some(slot) = self.slots().get(index).copied() else { return false };
        let mut moved = self.without_slot(index);
        moved.insert_at(ToolbarEntry::Item(slot.item), target);
        if moved == *self {
            return false;
        }
        *self = moved;
        true
    }

    fn zone_mut(&mut self, zone: Zone) -> &mut Vec<ToolbarEntry> {
        match zone {
            Zone::Left => &mut self.left,
            Zone::Right => &mut self.right,
        }
    }

    /// Adds `entry` at the end of `zone` (items already on the toolbar are left out).
    pub fn add(&mut self, zone: Zone, entry: ToolbarEntry) {
        let items: Vec<ToolbarItem> =
            entry.items().iter().copied().filter(|i| i.is_space() || !self.contains(*i)).collect();
        let pill = matches!(entry, ToolbarEntry::Pill(_));
        let target = match zone {
            Zone::Left => &mut self.left,
            Zone::Right => &mut self.right,
        };
        push_group(target, items, pill);
    }
}

/// Builds `[toolbar]` for a file from before it existed (`layout.home_button = false`,
/// `layout.hidden_toolbar_buttons`): the default toolbar without those buttons.
pub fn toolbar_from_layout(home_button: bool, hidden: &[String]) -> Toolbar {
    let mut toolbar = Toolbar::default();
    if !home_button {
        toolbar.remove_item(ToolbarItem::Home);
    }
    for id in hidden {
        if let Some(item) = ToolbarItem::from_id(id) {
            toolbar.remove_item(item);
        }
    }
    toolbar
}

#[cfg(test)]
mod tests {
    use super::*;
    use ToolbarItem as I;

    fn parse(text: &str) -> Toolbar {
        #[derive(Deserialize)]
        struct File {
            toolbar: Toolbar,
        }
        toml::from_str::<File>(text).expect("parses").toolbar
    }

    #[test]
    fn ids_round_trip_and_are_unique() {
        for item in ToolbarItem::ALL {
            assert_eq!(ToolbarItem::from_id(item.id()), Some(item));
        }
        let mut ids: Vec<_> = ToolbarItem::ALL.iter().map(|i| i.id()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), ToolbarItem::ALL.len());
    }

    #[test]
    fn the_default_is_todays_toolbar_without_copy_link() {
        let t = Toolbar::default();
        let text = toml::to_string(&t).expect("serializes");
        assert!(text.contains(r#"left = [["sidebar", "tab_groups"], ["back", "forward"], "home""#), "{text}");
        assert!(!t.contains(I::CopyLink));
        assert_eq!(parse(&format!("[toolbar]\n{text}")), t);
    }

    #[test]
    fn unknown_ids_and_duplicates_are_skipped() {
        let t = parse(
            "[toolbar]\nleft = [\"home\", \"nonsense\", [\"back\", \"warp\", \"forward\"], 7, \"home\"]\n\
             right = [[\"share\"], [], \"flexible_space\", \"flexible_space\", [\"print\", \"fixed_space\", \"find\"]]",
        );
        assert_eq!(t.left, vec![ToolbarEntry::Item(I::Home), ToolbarEntry::Pill(vec![I::Back, I::Forward])]);
        assert_eq!(
            t.right,
            vec![
                ToolbarEntry::Item(I::Share),
                ToolbarEntry::Item(I::FlexibleSpace),
                ToolbarEntry::Item(I::FlexibleSpace),
                ToolbarEntry::Item(I::Print),
                ToolbarEntry::Item(I::FixedSpace),
                ToolbarEntry::Item(I::Find),
            ]
        );
    }

    #[test]
    fn a_missing_zone_keeps_its_default() {
        let t = parse("[toolbar]\nright = [\"print\"]");
        assert_eq!(t.left, Toolbar::default().left);
        assert_eq!(t.right, vec![ToolbarEntry::Item(I::Print)]);
    }

    #[test]
    fn moving_reorders_crosses_the_field_and_keeps_pills() {
        let mut t = Toolbar {
            left: vec![ToolbarEntry::Pill(vec![I::Back, I::Forward]), ToolbarEntry::Item(I::Home)],
            right: vec![ToolbarEntry::Pill(vec![I::Share, I::NewTab])],
            always_show_downloads: false,
        };
        // Forward moves in front of Back inside the pill.
        assert!(t.move_slot(1, true));
        assert_eq!(t.left[0], ToolbarEntry::Pill(vec![I::Forward, I::Back]));
        // Home past the field: the first item on the right, standalone.
        assert!(t.move_slot(2, false));
        assert_eq!(t.left, vec![ToolbarEntry::Pill(vec![I::Forward, I::Back])]);
        assert_eq!(t.right, vec![ToolbarEntry::Item(I::Home), ToolbarEntry::Pill(vec![I::Share, I::NewTab])]);
        // And back.
        assert!(t.move_slot(2, true));
        assert_eq!(t.left.last(), Some(&ToolbarEntry::Item(I::Home)));
        assert!(!t.move_slot(0, true), "nothing before the first");
        let last = t.slots().len() - 1;
        assert!(!t.move_slot(last, false), "nothing after the last");
    }

    #[test]
    fn pills_join_and_split() {
        let mut t = Toolbar {
            left: vec![],
            right: vec![
                ToolbarEntry::Item(I::Print),
                ToolbarEntry::Pill(vec![I::Share, I::NewTab, I::TabOverview]),
                ToolbarEntry::Item(I::FlexibleSpace),
            ],
            always_show_downloads: false,
        };
        // Splitting the middle cell leaves three standalone parts.
        assert!(t.toggle_pill(2));
        assert_eq!(
            t.right[..4],
            [
                ToolbarEntry::Item(I::Print),
                ToolbarEntry::Item(I::Share),
                ToolbarEntry::Item(I::NewTab),
                ToolbarEntry::Item(I::TabOverview)
            ]
        );
        // Joining: with the one before; the first in its zone joins the next.
        assert!(t.toggle_pill(2));
        assert_eq!(t.right[1], ToolbarEntry::Pill(vec![I::Share, I::NewTab]));
        assert!(t.toggle_pill(0));
        assert_eq!(t.right[0], ToolbarEntry::Pill(vec![I::Print, I::Share, I::NewTab]));
        assert!(!t.can_toggle_pill(4), "spaces never join");
        assert!(!t.toggle_pill(4));
    }

    #[test]
    fn removing_and_adding() {
        let mut t = Toolbar::default();
        t.remove_item(I::Share);
        assert_eq!(t.right[1], ToolbarEntry::Pill(vec![I::Downloads, I::NewTab, I::TabOverview]));
        t.remove_item(I::Sidebar);
        assert_eq!(t.left[0], ToolbarEntry::Item(I::TabGroups));
        assert!(t.available().contains(&I::Share) && t.available().contains(&I::FlexibleSpace));
        t.add(Zone::Right, ToolbarEntry::Pill(vec![I::ZoomOut, I::ZoomIn]));
        t.add(Zone::Right, ToolbarEntry::Pill(vec![I::Back, I::CopyLink]));
        assert_eq!(t.right[2], ToolbarEntry::Pill(vec![I::ZoomOut, I::ZoomIn]));
        assert_eq!(t.right[3], ToolbarEntry::Item(I::CopyLink), "Back is already there");
        assert!(!t.available().contains(&I::ZoomIn));
    }

    /// What the edit mode's drops do, and that the result writes and reads back the same.
    #[test]
    fn drops_insert_join_split_and_round_trip() {
        use DropTarget::{Between, Into};
        let round_trip = |t: &Toolbar| {
            let text = toml::to_string(t).expect("serializes");
            assert_eq!(&parse(&format!("[toolbar]\n{text}")), t, "{text}");
        };
        let mut t = Toolbar::default();
        // A new standalone item between two entries, and at the zone's ends.
        assert!(t.insert_at(ToolbarEntry::Item(I::Print), Between { zone: Zone::Right, index: 1 }));
        assert_eq!(t.right[1], ToolbarEntry::Item(I::Print));
        assert!(t.insert_at(ToolbarEntry::Item(I::Find), Between { zone: Zone::Left, index: 0 }));
        assert_eq!(t.left[0], ToolbarEntry::Item(I::Find));
        assert!(t.insert_at(ToolbarEntry::Item(I::Reload), Between { zone: Zone::Left, index: 99 }));
        assert_eq!(t.left.last(), Some(&ToolbarEntry::Item(I::Reload)));
        round_trip(&t);
        // Into a pill at a cell, and onto a standalone button (a new pill).
        assert!(t.insert_at(ToolbarEntry::Item(I::CopyLink), Into { zone: Zone::Left, entry: 2, at: 1 }));
        assert_eq!(t.left[2], ToolbarEntry::Pill(vec![I::Back, I::CopyLink, I::Forward]));
        assert!(t.insert_at(ToolbarEntry::Item(I::History), Into { zone: Zone::Right, entry: 0, at: 0 }));
        assert_eq!(t.right[0], ToolbarEntry::Pill(vec![I::History, I::Extensions]));
        round_trip(&t);
        // A pair from the tray joins as two cells; something already there is not added twice.
        assert!(t.insert_at(
            ToolbarEntry::Pill(vec![I::ZoomOut, I::ZoomIn]),
            Into { zone: Zone::Right, entry: 0, at: 2 }
        ));
        assert_eq!(t.right[0], ToolbarEntry::Pill(vec![I::History, I::Extensions, I::ZoomOut, I::ZoomIn]));
        assert!(!t.insert_at(ToolbarEntry::Item(I::Home), Between { zone: Zone::Right, index: 0 }));
        // Spaces never join: dropped into a pill they land beside it (and nothing joins them).
        let len = t.left.len();
        assert!(t.insert_at(ToolbarEntry::Item(I::FixedSpace), Into { zone: Zone::Left, entry: 2, at: 2 }));
        assert_eq!(t.left.len(), len + 1);
        assert_eq!(t.left[3], ToolbarEntry::Item(I::FixedSpace));
        let flex = t.left.iter().position(|e| *e == ToolbarEntry::Item(I::FlexibleSpace)).expect("flex");
        assert!(t.insert_at(ToolbarEntry::Item(I::Bookmarks), Into { zone: Zone::Left, entry: flex, at: 0 }));
        assert_eq!(t.left[flex], ToolbarEntry::Item(I::Bookmarks));
        round_trip(&t);
    }

    /// Moving by dragging: indices count in the toolbar without the dragged slot; out of a
    /// pill it becomes standalone, onto a pill it joins, back where it was nothing changes.
    #[test]
    fn moves_by_drag_reorder_and_cross_pills() {
        use DropTarget::{Between, Into};
        let mut t = Toolbar::default();
        let slot = |t: &Toolbar, item| t.slots().iter().position(|s| s.item == item).expect("slot");
        // Share out of its pill to the right zone's start: standalone.
        assert!(t.move_slot_to(slot(&t, I::Share), Between { zone: Zone::Right, index: 0 }));
        assert_eq!(t.right[0], ToolbarEntry::Item(I::Share));
        assert_eq!(t.right[2], ToolbarEntry::Pill(vec![I::Downloads, I::NewTab, I::TabOverview]));
        // And back into the pill at its old cell.
        let back = Into { zone: Zone::Right, entry: 1, at: 1 };
        assert!(t.move_slot_to(slot(&t, I::Share), back));
        assert_eq!(t, Toolbar::default());
        // Home (standalone) onto the back/forward pill; then across the field.
        assert!(t.move_slot_to(slot(&t, I::Home), Into { zone: Zone::Left, entry: 1, at: 2 }));
        assert_eq!(t.left[1], ToolbarEntry::Pill(vec![I::Back, I::Forward, I::Home]));
        assert!(t.move_slot_to(slot(&t, I::Home), Between { zone: Zone::Right, index: 2 }));
        assert_eq!(t.right.last(), Some(&ToolbarEntry::Item(I::Home)));
        assert_eq!(t.left[1], ToolbarEntry::Pill(vec![I::Back, I::Forward]));
        // A drop where it already is changes nothing.
        let same = t.clone();
        let home = slot(&t, I::Home);
        assert!(!t.move_slot_to(home, Between { zone: Zone::Right, index: 2 }));
        assert_eq!(t, same);
        // Taking the first cell of a two-cell pill leaves the other standalone.
        let first = slot(&t, I::Back);
        assert_eq!(t.without_slot(first).left[1], ToolbarEntry::Item(I::Forward));
    }

    #[test]
    fn old_layout_keys_become_a_toolbar() {
        let t = toolbar_from_layout(false, &["share".into(), "downloads".into(), "bogus".into()]);
        assert!(!t.contains(I::Home) && !t.contains(I::Share) && !t.contains(I::Downloads));
        assert!(t.contains(I::NewTab) && t.contains(I::Extensions));
        assert_eq!(toolbar_from_layout(true, &[]), Toolbar::default());
    }
}

//! The toolbar on the kit (E1; design spec §4.1–4.2, safari-chrome §2–3), filling the toolbar
//! row's slot (`Chrome::kit_slot(KitSlot::Toolbar)`), edge to edge beside a docked sidebar.
//!
//! # Built from `[toolbar]`
//!
//! What the toolbar holds is the user's (`config.toml`'s `[toolbar]`; model
//! and editing operations in `axion-config/src/toolbar.rs`, each item's glyph, name and
//! description in `crate::toolbar_items`, its click in [`click`]). Left to right: the window
//! buttons (sidebar closed, always first), the left zone, the Smart Search field centred on the
//! toolbar (fixed, never an item), the right zone, the "»" menu when something did not fit.
//! The default reproduces Safari's Separate layout: [sidebar | ⌄] [‹ | ›] Home, a flexible
//! space, Shields directly left of the field; then extensions and [Downloads · Share · New Tab ·
//! Tab Overview]. Copy Link and the other items are offered in "Add Item".
//!
//! - **Zones** pack towards the window's edges: the free room on the left lies between the left
//!   items and the field (or in the left zone's flexible spaces), on the right before the right
//!   items (or in its flexible spaces). A fixed space is one empty cell.
//! - **Pills**: an entry of several items is one glass capsule ([`Ui::glass_group`]); a single
//!   item is its own round button. A configured pill stays a capsule while only one of its
//!   cells shows, so cells coming and going split off their neighbours (the kit's split
//!   animation); Reload ↔ Stop and Mute ↔ Unmute swap their glyph in place.
//! - **Items that show only sometimes**: the sidebar toggle while the sidebar is closed; Tab
//!   Groups as a chevron ("New Tab Group") while the window has no group and the sidebar is
//!   closed, else as the tab group capsule [glyph, name, ⌄] right after its entry; Extensions
//!   while extensions are on; Downloads while there are downloads (or always,
//!   `toolbar.always_show_downloads`). Locked private browsing and the Playlist page keep only
//!   the sidebar toggle, Back/Forward, the spaces and (not on the Playlist page) Tab Overview.
//! - **Overflow** ("»"): when the field would get narrower than `layout.address_min_width`,
//!   first the tab group capsule loses its name, then items move into the "»" menu one by one,
//!   nearest to the field first, the left zone before the right one; the sidebar toggle, Back,
//!   Forward, Shields, Downloads, Tab Overview and spaces stay; the group capsule goes last.
//! - Right click on an item: its menu with "Hide Button", "Customize Toolbar…" (the edit mode
//!   in the toolbar itself, `super::toolbar_edit`) and "Settings…". The "»" menu ends with
//!   "Customize Toolbar…" too. In edit mode [`view`] hands the whole row to the edit mode.
//! - Kit keys: an item's cell is [`key`]; a pill is `side` (with the sidebar toggle), `nav`
//!   (Back or Forward), `actions` (Tab Overview) or `pill-<first cell>`. The pills built last
//!   are remembered for [`super::popovers::button_paths`] (popover anchors).
//!
//! In the Compact layout the tabs take the field's place (`super::tab_bar::compact`): the
//! selected tab *is* the field. The field's key is `toolbar/content/address` in both.
//!
//! Editing the address: the bound text lives in [`ToolbarUi::address`]; the kit field edits it
//! (focus, selection, clipboard, IME). The browser reads what was typed after each kit frame
//! ([`Browser::address_changed`]): inline completion, suggestions (a kit panel under the field,
//! ↑/↓ move its highlight), Return goes.

use axion_compositor::Rect as Frame;
use axion_config::{Action, Color, Config, TabBarStyle, Toolbar, ToolbarEntry, ToolbarItem, ToolbarZone};
use axion_i18n::{tr, tr_n};
use axion_kit::controls::editor;
use axion_kit::{
    Align, ColorRole, Icon, Ink, KeyId, Level, PaintOp, Role, Sense, TextRole, Transition, Ui, Weight, rgba,
};
use glam::Vec2;

use super::results::{Row, rows_view};
use super::tab_bar;
use super::{Browser, Msg as ScreenMsg, WindowView, area, window_buttons};
use crate::chrome::{Chrome, KitSlot};
use crate::context_registry::Target as MenuTarget;
use crate::search_panel::OpenHow;
use axion_engine::Engine as _;

/// The address field's key (both layouts).
pub(crate) const ADDRESS: &str = "toolbar/content/address";

/// The toolbar's own messages.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    /// Return in the address field (the typed text is in [`ToolbarUi::address`]).
    Submit,
    /// A suggestion row was clicked.
    Suggestion(usize),
    PageMenu,
    ReloadOrStop,
    Translate,
    Shields,
    Extensions,
    Downloads,
    Share,
    Home,
    Audio,
    /// The Mute Tab item.
    Mute,
    CopyLink,
    ReadingList,
    Capture,
    Playlist,
    Network,
    Circuit,
    ZoomReset,
    /// The microphone button of the edited field.
    Voice,
    /// The chevron menu's "New Tab Group" (`true`: with the shown tab).
    NewTabGroup(bool),
    /// The tab group capsule (or its "»" entry): the tab groups popover.
    TabGroups,
    /// A right click on a toolbar item at this point ("Hide Button", "Customize Toolbar…").
    ButtonMenu(ToolbarItem, [f32; 2]),
    /// A right click on the network indicator.
    NetworkMenu([f32; 2]),
    /// A right click on the idle address field: the shown tab's menu.
    AddressMenu,
    /// The edited field's "Paste and Go".
    PasteAndGo,
}

/// The browser's toolbar state that is not the chrome's layout (what the indicators show, the
/// text being edited).
#[derive(Default)]
pub(crate) struct ToolbarUi {
    /// The text the address field edits.
    pub address: String,
    /// The field is being edited (as of the last kit frame).
    pub editing: bool,
    /// The downloads button: shown, with this progress (`None` inside: unknown size).
    pub downloads: Option<Option<f32>>,
    /// `extensions.enabled`.
    pub extensions: bool,
    /// The shown tab plays sound (`Some(muted)`).
    pub audio: Option<bool>,
    /// The shown tab records: the indicator's glyph and colour.
    pub capture: Option<(Icon, Color)>,
    /// The Playlist button: `Some(saved)`.
    pub playlist: Option<bool>,
    /// The Translate button: `Some(translated)`.
    pub translate: Option<bool>,
    /// The network indicator: its state and whether a session route is on.
    pub network: Option<(crate::network::ChipState, bool)>,
    pub circuit: bool,
    /// How the page was loaded (the lock's look); Safari shows only "Not Secure".
    pub page_info: Option<(Icon, Option<Color>)>,
    /// The page's zoom when it is not the default ("125%").
    pub zoom: Option<String>,
    /// Shields protect the page (green) or are off for the site.
    pub shield_active: bool,
    /// While typing: the site whose icon the compact field shows (`Some(None)`: a search).
    pub icon_override: Option<Option<String>>,
    /// Text put into the field before it took the focus (it starts editing with the page's
    /// address): applied once it has (`Browser::address_focus`).
    pub pending_text: Option<String>,
}

/// The address field as shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Address {
    /// The page's address (empty for the start page).
    pub url: String,
    /// The search words when the page is a search engine's results (shown in place of the
    /// domain while the field is idle).
    pub query: Option<String>,
    /// The text being edited (bound to the field; written back after the frame).
    pub text: String,
    pub progress: Option<f32>,
    pub translate: Option<bool>,
    pub not_secure: bool,
    pub favicon: Option<u64>,
    pub audio: Option<bool>,
    pub capture: Option<(Icon, [f32; 4])>,
    pub playlist: Option<bool>,
    pub network: Option<(crate::network::ChipState, bool)>,
    pub circuit: bool,
    pub zoom: Option<String>,
    /// The microphone button while editing: `Some(listening)`.
    pub voice: Option<bool>,
    pub rows: Vec<Row>,
    pub selected: Option<usize>,
    /// The indicators that went into the "»" menu (set by [`view`] from the plan).
    pub hidden: Vec<Indicator>,
    /// Private browsing is shown: the field is black (dark) glass with light text whatever the
    /// appearance; nothing else in the chrome goes dark.
    pub private: bool,
    /// A private window whose sidebar (where the Private row says so) is closed: the field
    /// carries a small "Private" marker before its other indicators.
    pub private_marker: bool,
}

/// The tab group capsule: the shown tab set (Safari's tab group button).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GroupButton {
    /// The group's name ("N Tabs" for the tabs outside every group).
    pub name: String,
    /// The group's colour, a small accent on the glyph (none for the ungrouped tabs).
    pub color: Option<Color>,
    /// The group's icon (the default two pages for the ungrouped tabs).
    pub icon: Icon,
    /// The name's width (pt, cut at `layout.tab_group_name_max_width`), measured by [`view`].
    pub name_w: f32,
}

/// What the toolbar shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    /// The slot (pt), while the toolbar shows one.
    pub slot: Option<Frame>,
    pub lights: bool,
    pub sidebar_toggle: bool,
    /// How far the sidebar is in (0 out, 1 in place; follows its slide). The sidebar-closed
    /// items (the window buttons' room, the toggle's capsule) grow and fade with `1 - this`;
    /// the default 0 is the sidebar out.
    pub sidebar_reveal: f32,
    /// The sidebar is wanted in (its slide heads there).
    pub sidebar_in: bool,
    /// The window buttons are drawn by the sidebar's header (the toolbar keeps their room).
    pub lights_in_sidebar: bool,
    pub back: bool,
    pub forward: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    /// Locked private browsing or the Playlist page: no field, no page buttons.
    pub bare: bool,
    pub playlist_page: bool,
    pub compact: bool,
    pub address: Address,
    pub shield_active: bool,
    pub extensions: bool,
    /// The Downloads item shows, with this progress.
    pub downloads: Option<Option<f32>>,
    /// The window has tab groups (the capsule shows; the chevron does not).
    pub has_groups: bool,
    /// "New Tab Group with This Tab" is offered.
    pub can_group: bool,
    pub metrics: Metrics,
    /// The tab group capsule, while it is shown.
    pub group: Option<GroupButton>,
    /// `[toolbar]`: the items and pills.
    pub items: Toolbar,
    /// The shown tab loads (Reload shows Stop).
    pub loading: bool,
    /// The shown tab is muted (the Mute item shows Unmute).
    pub muted: bool,
    /// Customize Toolbar: the edit mode (`super::toolbar_edit`).
    pub edit: Option<super::toolbar_edit::EditView>,
}

/// The toolbar's geometry (pt), from `[layout]`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    /// Gap between capsules, and the room at the bar's right end (and left end without the
    /// window buttons).
    pub gap: f32,
    pub inset: f32,
    pub cell: f32,
    /// Room before the window buttons (the first centre sits at
    /// `layout.traffic_light_center_x` from the window's edge), their width, the room after.
    pub lights_lead: f32,
    /// Where the window buttons' room ends, from the slot's left edge (the buttons stay at the
    /// window's corner while the slot's edge moves with the sidebar): the first item after
    /// them starts here when the sidebar is out.
    pub lights_end: f32,
    pub lights_width: f32,
    pub lights_margin: f32,
    /// The window buttons sit at the bar's right end (`window.controls_side`), mirrored: as far
    /// from the window's right edge as they are from its left at the left.
    pub lights_right: bool,
    pub lights_trail: f32,
    pub address_max: f32,
    pub address_min: f32,
    /// The tab group capsule: glyph size, the widest the name gets, the capsule's height.
    pub group_glyph: f32,
    pub group_name_max: f32,
    pub capsule_height: f32,
}

/// The search words of `url` when it is a results page of a known engine, the default engine
/// or one of the user's own.
fn search_query(url: &str, config: &axion_config::Config) -> Option<String> {
    let mut templates: Vec<&str> = vec![config.general.search_url.as_str()];
    templates.extend(crate::settings::SEARCH_ENGINES.iter().map(|(_, t)| *t));
    templates.extend(config.preferences.search_engines.custom.iter().map(|e| e.url.as_str()));
    crate::url::search_query(url, &templates)
}

pub(crate) fn state(b: &Browser) -> State {
    let tab = b.tabs.active();
    let history = (tab.is_some_and(|t| t.can_go_back), tab.is_some_and(|t| t.can_go_forward));
    let mut s = State::new(&b.chrome, &b.ui, &b.config, history);
    let t = &b.toolbar_ui;
    s.shield_active = t.shield_active;
    s.extensions = t.extensions;
    s.downloads = t.downloads.or(b.config.toolbar.always_show_downloads.then_some(None));
    s.loading = tab.is_some_and(|t| t.loading);
    s.muted = tab.is_some_and(|t| t.muted);
    // Private browsing has no tab groups (the sets are the normal tabs').
    s.has_groups = !b.private_mode && !b.tabs.groups().is_empty();
    if s.has_groups && !s.bare {
        let current = b.tabs.current_set().and_then(|id| b.tabs.groups().iter().find(|g| g.id == id));
        s.group = Some(GroupButton {
            name: match current {
                Some(g) => crate::chrome::group_title(g),
                None => tr_n("{n} Tab", "{n} Tabs", b.tabs.set_tabs(None).len()),
            },
            color: current.map(|g| g.color.color()),
            icon: current.map_or(Icon::TabGroup, |g| g.icon.icon()),
            name_w: 0.0,
        });
    }
    s.can_group = !b.private_mode && tab.is_some_and(|t| !t.pinned);
    s.edit = if s.bare { None } else { b.toolbar_edit_view() };
    let url = tab.map(|t| t.url.as_str()).unwrap_or_default();
    let home = crate::home::is_home_url(url) || url == "about:blank";
    let favicon_url = match &t.icon_override {
        Some(over) => over.as_deref(),
        None => tab.map_or(Some(url), |t| t.icon_page()),
    };
    s.address = Address {
        url: if home { String::new() } else { url.to_owned() },
        query: if home { None } else { search_query(url, &b.config) },
        text: t.address.clone(),
        progress: tab.filter(|t| t.loading).map(|t| t.progress.max(0.08) as f32),
        translate: t.translate,
        not_secure: t.page_info.is_some_and(|(icon, _)| icon != Icon::Lock),
        favicon: favicon_url.filter(|u| !u.is_empty()).and_then(|u| b.kit_favicon(u)),
        audio: t.audio,
        capture: t.capture.map(|(icon, color)| (icon, color.to_f32())),
        playlist: t.playlist,
        network: t.network,
        circuit: t.circuit,
        zoom: t.zoom.clone(),
        voice: b.voice_button(crate::voice::Target::Address),
        private: b.private_mode,
        private_marker: b.private_mode && s.sidebar_toggle,
        rows: b
            .suggestions
            .items()
            .iter()
            .map(|r| {
                let favicon = r.is_page().then(|| b.kit_favicon(&r.url)).flatten();
                Row::of(r, b.suggestions.query(), favicon, None)
            })
            .collect(),
        selected: b.suggestions.selected_index(),
        hidden: Vec::new(),
    };
    s
}

impl State {
    /// From the old chrome's layout and the shown tab's history (`can go back, forward`).
    pub(crate) fn new(chrome: &Chrome, ui: &axion_ui::Ui, config: &Config, history: (bool, bool)) -> Self {
        let bar = chrome.kit_bar();
        let layout = &config.layout;
        // A floating sidebar lies over the toolbar's left end: the slot starts at its right edge.
        let slot = chrome.kit_slot(ui, KitSlot::Toolbar);
        let first_left = layout.traffic_light_center_x - layout.traffic_light_size / 2.0;
        Self {
            slot,
            lights: bar.lights,
            sidebar_toggle: bar.sidebar_toggle,
            sidebar_reveal: bar.sidebar_reveal,
            sidebar_in: bar.sidebar_in,
            lights_in_sidebar: bar.sidebar_lights,
            back: bar.back,
            forward: bar.forward,
            can_go_back: history.0,
            can_go_forward: history.1,
            bare: bar.bare,
            playlist_page: bar.playlist_page,
            compact: layout.tab_bar == TabBarStyle::Compact,
            items: config.toolbar.clone(),
            metrics: Metrics {
                gap: layout.capsule_gap,
                inset: layout.margin,
                cell: layout.toolbar_cell_width,
                lights_lead: slot.map_or(0.0, |s| (first_left - s.origin.x).max(0.0)),
                lights_end: first_left
                    + 3.0 * layout.traffic_light_size
                    + 2.0 * layout.traffic_light_gap
                    + layout.traffic_light_margin
                    - slot.map_or(0.0, |s| s.origin.x),
                lights_right: config.window.controls_side == axion_config::ControlsSide::Right,
                // The slot ends at the window's right edge.
                lights_trail: first_left.max(0.0),
                lights_width: 3.0 * layout.traffic_light_size + 2.0 * layout.traffic_light_gap,
                lights_margin: layout.traffic_light_margin,
                address_max: layout.address_max_width,
                address_min: layout.address_min_width,
                group_glyph: 0.5 * layout.capsule_height,
                group_name_max: layout.tab_group_name_max_width,
                capsule_height: layout.capsule_height,
            },
            ..Self::default()
        }
    }
}

/// What went into the "»" menu because the field would get too narrow.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Overflow {
    /// The tab group capsule lost its name (the first thing to go).
    pub group_name: bool,
    /// The tab group capsule moved into the menu (the last).
    pub group: bool,
    /// The items in the menu, in the order they went.
    pub items: Vec<ToolbarItem>,
    /// The field's own indicators that went into the menu too (they would squeeze the domain).
    pub indicators: Vec<Indicator>,
}

/// An indicator inside the address field that can move into the "»" menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Indicator {
    /// The speaker (Mute Tab).
    Audio,
    /// Add to Playlist.
    Playlist,
}

impl Overflow {
    fn hash_into(&self, h: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        self.group_name.hash(h);
        self.group.hash(h);
        for i in &self.items {
            i.hash(h);
        }
        for i in &self.indicators {
            (*i as u32).hash(h);
        }
    }

    pub(crate) fn any(&self) -> bool {
        self.group || !self.items.is_empty() || !self.indicators.is_empty()
    }

    pub(crate) fn has_indicator(&self, indicator: Indicator) -> bool {
        self.indicators.contains(&indicator)
    }

    pub(crate) fn has(&self, item: ToolbarItem) -> bool {
        self.items.contains(&item)
    }
}

/// One part of a zone as laid out.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Block {
    /// A capsule of these cells (its key: [`pill_key`] of the configured pill).
    Pill { key: String, cells: Vec<ToolbarItem> },
    /// A standalone round button.
    Single(ToolbarItem),
    /// The tab group capsule.
    Group,
    /// A flexible space (its width is the plan's).
    Flex,
    /// A fixed space: one empty cell.
    Fixed,
}

/// Where the toolbar's parts go (pt from the slot's left edge), computed from the metrics so
/// the field centres in one pass.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Plan {
    /// End of the left zone (with its trailing gap).
    pub left: f32,
    /// Start of the right zone (with its leading gap).
    pub right: f32,
    /// The field (Separate) or the tabs (Compact): left edge and width.
    pub field_x: f32,
    pub field_w: f32,
    pub overflow: Overflow,
    pub left_blocks: Vec<Block>,
    pub right_blocks: Vec<Block>,
    /// The width of each of the left zone's flexible spaces (without one, the room between
    /// the left zone and the field).
    pub left_flex: f32,
}

/// Items that never move into "»": the window's own controls, Shields beside the field,
/// Downloads (a status), the spaces.
fn stays(item: ToolbarItem) -> bool {
    use ToolbarItem as I;
    matches!(
        item,
        I::Sidebar | I::TabGroups | I::Back | I::Forward | I::Shields | I::Downloads | I::TabOverview
    ) || item.is_space()
}

/// The items that stay while anything else can go, and leave the bar last, in this order, when
/// the field would still be narrower than its minimum (the window's size is a hard limit).
const LAST_RESORT: [ToolbarItem; 3] =
    [ToolbarItem::Downloads, ToolbarItem::Shields, ToolbarItem::TabOverview];

/// The kit key of a pill (see the module docs).
pub(crate) fn pill_key(items: &[ToolbarItem]) -> String {
    use ToolbarItem as I;
    if items.contains(&I::Sidebar) {
        "side".into()
    } else if items.contains(&I::Back) || items.contains(&I::Forward) {
        "nav".into()
    } else if items.contains(&I::TabOverview) {
        "actions".into()
    } else {
        format!("pill-{}", items.first().map_or("", |i| key(*i)))
    }
}

/// The kit key of an item's cell.
pub(crate) fn key(item: ToolbarItem) -> &'static str {
    use ToolbarItem as I;
    match item {
        I::Sidebar => "sidebar",
        I::TabGroups => "groups",
        I::Back => "back",
        I::Forward => "forward",
        I::Home => "home",
        I::Reload => "reload",
        I::Shields => "shields",
        I::Extensions => "extensions",
        I::Downloads => "downloads",
        I::Share => "share",
        I::NewTab => "new-tab",
        I::TabOverview => "overview",
        I::Reader => "reader",
        I::Translate => "translate",
        I::ZoomOut => "zoom-out",
        I::ZoomIn => "zoom-in",
        I::AddBookmark => "add-bookmark",
        I::Bookmarks => "bookmarks",
        I::History => "history",
        I::ReadingList => "reading-list",
        I::Playlist => "playlist",
        I::Print => "print",
        I::Screenshot => "screenshot",
        I::Find => "find",
        I::CopyLink => "copy-link",
        I::NewWindow => "new-window",
        I::PrivateWindow => "private-window",
        I::PageMenu => "page-menu",
        I::DevTools => "devtools",
        I::ResponsiveMode => "responsive-mode",
        I::Passwords => "passwords",
        I::Settings => "settings",
        I::Fullscreen => "fullscreen",
        I::Mute => "mute",
        I::FlexibleSpace => "flexible-space",
        I::FixedSpace => "fixed-space",
    }
}

/// What a click on `item` does (`None` for the spaces; Tab Groups' chevron opens its menu).
pub(crate) fn click(item: ToolbarItem) -> Option<ScreenMsg> {
    use ToolbarItem as I;
    let run = |a| Some(ScreenMsg::Run(a));
    let own = |m| Some(ScreenMsg::Toolbar(m));
    match item {
        I::Sidebar => run(Action::ToggleSidebar),
        I::TabGroups => own(Msg::TabGroups),
        I::Back => run(Action::Back),
        I::Forward => run(Action::Forward),
        I::Home => own(Msg::Home),
        I::Reload => own(Msg::ReloadOrStop),
        I::Shields => own(Msg::Shields),
        I::Extensions => own(Msg::Extensions),
        I::Downloads => own(Msg::Downloads),
        I::Share => own(Msg::Share),
        I::NewTab => run(Action::NewTab),
        I::TabOverview => run(Action::TabOverview),
        I::Reader => run(Action::ToggleReader),
        I::Translate => own(Msg::Translate),
        I::ZoomOut => run(Action::ZoomOut),
        I::ZoomIn => run(Action::ZoomIn),
        I::AddBookmark => run(Action::BookmarkPage),
        I::Bookmarks => run(Action::ShowBookmarks),
        I::History => run(Action::ShowHistory),
        I::ReadingList => own(Msg::ReadingList),
        I::Playlist => run(Action::OpenPlaylist),
        I::Print => run(Action::Print),
        I::Screenshot => run(Action::Screenshot),
        I::Find => run(Action::Find),
        I::CopyLink => own(Msg::CopyLink),
        I::NewWindow => run(Action::NewWindow),
        I::PrivateWindow => run(Action::NewPrivateWindow),
        I::PageMenu => own(Msg::PageMenu),
        I::DevTools => run(Action::DevTools),
        I::ResponsiveMode => run(Action::ToggleResponsiveMode),
        I::Passwords => run(Action::OpenPasswords),
        I::Settings => run(Action::OpenSettings),
        I::Fullscreen => run(Action::ToggleFullscreen),
        I::Mute => own(Msg::Mute),
        I::FlexibleSpace | I::FixedSpace => None,
    }
}

/// What the toolbar remembers between frames, in its window's kit `Ui` (see `Ui::memo`):
/// each window has its own.
#[derive(Default)]
struct ToolbarMemo {
    /// The pill keys the toolbar built last (for the popovers' anchors).
    pills: Vec<String>,
    /// The address field's step easing (see `ease_field`).
    field: FieldMemo,
}

/// The keys of the pills the toolbar of `ui`'s window built last (`toolbar/content/<key>`).
pub(crate) fn built_pills<M>(ui: &Ui<M>) -> Vec<String> {
    ui.memo_ref::<ToolbarMemo>().map(|m| m.pills.clone()).unwrap_or_default()
}

impl State {
    /// The tab group capsule's width (pt) with or without its name (the name's room is
    /// `group.name_w`, at most `group_name_max`).
    fn group_width(&self, with_name: bool) -> f32 {
        let (Some(g), m) = (&self.group, &self.metrics) else { return 0.0 };
        let pad = 0.5 * (m.capsule_height - m.group_glyph).max(0.0);
        let mut w = 2.0 * pad + m.group_glyph + pad + 0.5 * m.group_glyph;
        if with_name && g.name_w > 0.0 {
            w += pad + g.name_w.min(m.group_name_max);
        }
        w
    }

    /// Whether `item` shows now (before overflow; see the module docs).
    pub(crate) fn shown(&self, item: ToolbarItem) -> bool {
        use ToolbarItem as I;
        match item {
            I::Sidebar => self.sidebar_toggle,
            I::Back => self.back,
            I::Forward => self.forward,
            I::FlexibleSpace | I::FixedSpace => true,
            I::TabOverview => !self.playlist_page,
            _ if self.bare => false,
            // The chevron with the sidebar's toggle (the open sidebar has New Tab Group), the
            // capsule while there are groups.
            I::TabGroups => self.group.is_some() || (!self.has_groups && self.sidebar_toggle),
            I::Extensions => self.extensions,
            I::Downloads => self.downloads.is_some(),
            _ => true,
        }
    }

    /// The items that may move into "»", in the order they go: the left zone's from the field
    /// outwards, then the right zone's.
    fn overflow_order(&self) -> Vec<ToolbarItem> {
        let shown = |i: &&ToolbarItem| !stays(**i) && self.shown(**i);
        let mut order: Vec<ToolbarItem> = self
            .items
            .left
            .iter()
            .rev()
            .flat_map(|e| e.items().iter().rev())
            .filter(shown)
            .copied()
            .collect();
        order.extend(self.items.right.iter().flat_map(ToolbarEntry::items).filter(shown));
        order
    }

    /// The blocks of `zone` with `overflow` applied.
    pub(crate) fn blocks(&self, zone: ToolbarZone, overflow: &Overflow) -> Vec<Block> {
        let mut blocks = Vec::new();
        for entry in self.items.zone(zone) {
            match entry {
                ToolbarEntry::Item(ToolbarItem::FlexibleSpace) => blocks.push(Block::Flex),
                ToolbarEntry::Item(ToolbarItem::FixedSpace) => blocks.push(Block::Fixed),
                _ => {
                    let mut group = false;
                    let mut cells = Vec::new();
                    for &item in entry.items() {
                        if !self.shown(item) || overflow.has(item) {
                            continue;
                        }
                        if item == ToolbarItem::TabGroups && self.group.is_some() {
                            group = !overflow.group;
                            continue;
                        }
                        cells.push(item);
                    }
                    match entry {
                        ToolbarEntry::Pill(items) if !cells.is_empty() => {
                            blocks.push(Block::Pill { key: pill_key(items), cells });
                        }
                        ToolbarEntry::Item(_) if !cells.is_empty() => blocks.push(Block::Single(cells[0])),
                        _ => {}
                    }
                    if group {
                        blocks.push(Block::Group);
                    }
                }
            }
        }
        blocks
    }

    /// A block's width with the gap that goes with it (none for a flexible space).
    fn block_width(&self, block: &Block, overflow: &Overflow) -> f32 {
        let m = &self.metrics;
        let share = if is_cluster(block) { self.closed_share() } else { 1.0 };
        share
            * match block {
                Block::Pill { cells, .. } => cells.len() as f32 * m.cell + m.gap,
                Block::Single(_) | Block::Fixed => m.cell + m.gap,
                Block::Group => self.group_width(!overflow.group_name) + m.gap,
                Block::Flex => 0.0,
            }
    }

    /// The cells at the idle field's right end: its indicators (less those in the menu), the
    /// translate button and the reload button.
    fn indicator_cells(&self, overflow: &Overflow) -> usize {
        let a = &self.address;
        let shown = |on: bool| usize::from(on);
        2 * shown(a.zoom.is_some())
            + shown(a.network.is_some())
            + shown(a.circuit)
            + shown(a.playlist.is_some() && !overflow.has_indicator(Indicator::Playlist))
            + shown(a.capture.is_some())
            + shown(a.audio.is_some() && !overflow.has_indicator(Indicator::Audio))
            + shown(a.translate.is_some())
            + shown(!a.url.is_empty())
    }

    /// How much of the sidebar-closed items shows: 0 with the sidebar in place, 1 with it out.
    /// They grow (and the items after them move) with the sidebar's slide, so nothing jumps.
    pub(crate) fn closed_share(&self) -> f32 {
        (1.0 - self.sidebar_reveal).clamp(0.0, 1.0)
    }

    /// The room before the first block: the inset, and with the window buttons at the left the
    /// room that holds them (they are pinned to the window's corner, the room grows with the
    /// sidebar's slide).
    pub(crate) fn lead_width(&self) -> f32 {
        let m = &self.metrics;
        if self.lights && !m.lights_right {
            m.inset + self.closed_share() * (m.lights_end - m.inset).max(0.0)
        } else {
            m.inset
        }
    }

    fn left_width(&self, overflow: &Overflow) -> f32 {
        self.lead_width()
            + self
                .blocks(ToolbarZone::Left, overflow)
                .iter()
                .map(|b| self.block_width(b, overflow))
                .sum::<f32>()
    }

    fn right_width(&self, overflow: &Overflow) -> f32 {
        let m = &self.metrics;
        let mut w = if self.lights && m.lights_right {
            m.lights_margin + m.lights_width + m.lights_trail
        } else {
            m.inset
        };
        w += self
            .blocks(ToolbarZone::Right, overflow)
            .iter()
            .map(|b| self.block_width(b, overflow))
            .sum::<f32>();
        if overflow.any() && !self.bare {
            w += m.cell + m.gap;
        }
        w
    }

    /// Lays the row out for a slot `width` wide whose centre line is `centre` (pt from the
    /// slot's left edge).
    pub(crate) fn plan(&self, width: f32, centre: f32) -> Plan {
        self.plan_as(self.compact, width, centre)
    }

    /// [`Self::plan`] as the separate (`compact` false) or the compact bar would lay the row
    /// out: the switch between them blends the two fields.
    pub(crate) fn plan_as(&self, compact: bool, width: f32, centre: f32) -> Plan {
        let m = &self.metrics;
        let room = |o: &Overflow| width - self.right_width(o) - self.left_width(o);
        // The field's minimum, plus the room the indicators in it take from the domain (the
        // domain is centred: every cell beyond the first on the right costs two).
        let wanted = |o: &Overflow| {
            let base = if compact { 2.0 * m.address_min } else { m.address_min };
            base + 2.0 * m.cell * self.indicator_cells(o).saturating_sub(1) as f32
        };
        let mut overflow = Overflow::default();
        if !self.bare {
            // The group's name goes first, then the items one by one (the configured order),
            // then the field's own speaker and playlist indicators, then, as a last resort,
            // Downloads, Shields and Tab Overview; the group capsule last of all.
            let order = self.overflow_order();
            let indicators: Vec<Indicator> = [
                (Indicator::Audio, self.address.audio.is_some()),
                (Indicator::Playlist, self.address.playlist.is_some()),
            ]
            .into_iter()
            .filter_map(|(i, shown)| shown.then_some(i))
            .collect();
            let last: Vec<ToolbarItem> = LAST_RESORT.into_iter().filter(|i| self.shown(*i)).collect();
            let mut steps = Vec::new();
            if self.group.is_some() {
                steps.push(Overflow { group_name: true, ..Overflow::default() });
            }
            for n in 1..=order.len() {
                steps.push(Overflow { group_name: true, items: order[..n].to_vec(), ..Overflow::default() });
            }
            for n in 1..=indicators.len() {
                steps.push(Overflow {
                    group_name: true,
                    items: order.clone(),
                    indicators: indicators[..n].to_vec(),
                    ..Overflow::default()
                });
            }
            for n in 1..=last.len() {
                let mut items = order.clone();
                items.extend(&last[..n]);
                steps.push(Overflow {
                    group_name: true,
                    items,
                    indicators: indicators.clone(),
                    group: false,
                });
            }
            if self.group.is_some() {
                let mut items = order.clone();
                items.extend(&last);
                steps.push(Overflow { group_name: true, group: true, items, indicators });
            }
            for step in steps {
                if room(&overflow) >= wanted(&overflow) {
                    break;
                }
                overflow = step;
            }
        }
        let left = self.left_width(&overflow);
        let right = width - self.right_width(&overflow);
        let (field_x, field_w) = if compact {
            (left, (right - left).max(0.0))
        } else {
            // The field is at least as wide as its indicators leave room for the domain.
            let min = wanted(&overflow).min(m.address_max);
            centred(left, right, centre, m.address_max, min)
        };
        let left_blocks = self.blocks(ToolbarZone::Left, &overflow);
        let flexes = left_blocks.iter().filter(|b| **b == Block::Flex).count().max(1);
        Plan {
            left,
            right,
            field_x,
            field_w,
            left_flex: (field_x - left).max(0.0) / flexes as f32,
            right_blocks: self.blocks(ToolbarZone::Right, &overflow),
            left_blocks,
            overflow,
        }
    }
}

/// The blocks that exist only with the sidebar out: the sidebar toggle's capsule and the lone
/// New Tab Group chevron. They grow and fade with the sidebar's slide (see
/// [`State::closed_share`]).
fn is_cluster(block: &Block) -> bool {
    use ToolbarItem as I;
    match block {
        Block::Pill { cells, .. } => cells.contains(&I::Sidebar),
        Block::Single(item) => matches!(item, I::Sidebar | I::TabGroups),
        _ => false,
    }
}

/// How the sidebar-closed blocks look right now.
#[derive(Clone, Copy, Debug)]
struct ClusterLook {
    /// Share of their width (follows the sidebar's slide).
    share: f32,
    /// Opacity (`motion.sidebar_chrome`).
    fade: f32,
}

/// The key of the spring that fades the sidebar-closed blocks.
const CLUSTER_FADE: &str = "cluster-fade";

impl ClusterLook {
    /// From the share of the width, the fade spring's value and `motion.sidebar_chrome_grow`: a
    /// sliver of a capsule is not shown, it comes in as it grows.
    fn of(share: f32, fade: f32, grow: f32) -> Self {
        let gate = (share / grow.max(1e-3)).clamp(0.0, 1.0);
        Self { share, fade: snap_unit(fade * gate * gate * (3.0 - 2.0 * gate)) }
    }

    fn settled(self) -> bool {
        self.share >= 1.0 && self.fade >= 1.0
    }
}

/// A spring value within a hair of 0 or 1 is that (the rest state is exact).
fn snap_unit(k: f32) -> f32 {
    if k < 1e-3 {
        0.0
    } else if k > 1.0 - 1e-3 {
        1.0
    } else {
        k
    }
}

/// The field between `left` and `right` (pt): centred on `centre`, at most `max` wide; when
/// symmetric room is less than `min`, as close to the centre as the room allows. Returns its
/// left edge and width.
pub(crate) fn centred(left: f32, right: f32, centre: f32, max: f32, min: f32) -> (f32, f32) {
    let room = (right - left).max(0.0);
    let half = (centre - left).min(right - centre).max(0.0);
    let symmetric = (2.0 * half).min(max);
    if symmetric >= min.min(room) {
        return (centre - symmetric / 2.0, symmetric);
    }
    let w = room.min(max).min(min.max(symmetric));
    let x = (centre - w / 2.0).clamp(left, (right - w).max(left));
    (x, w)
}

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &mut State, tabs: &tab_bar::State, window: &WindowView) {
    let Some(slot) = s.slot else { return };
    if let Some(edit) = &s.edit {
        // Customize Toolbar: no popovers point at its buttons.
        ui.memo::<ToolbarMemo>().pills.clear();
        super::toolbar_edit::view(ui, s, edit, window);
        return;
    }
    if let Some(g) = &mut s.group {
        let max = s.metrics.group_name_max;
        g.name_w = ui.measure_text(&g.name, TextRole::Chrome, false, None)[0].ceil().min(max);
    }
    // The centre line: the window's, or beside a docked sidebar the content area's (Safari).
    let centre = slot.size.x / 2.0;
    let mut plan = s.plan(slot.size.x, centre);
    // The switch between the separate and the compact tab bar: one spring (`motion.tab_bar_layout`)
    // carries the field's place and width from one layout to the other while the compact tabs
    // grow in (or out). Reduce Motion: the layout changes at once and the tabs cross-fade.
    let style_target = f32::from(s.compact);
    let k = ui.animated("tablayout", style_target, axion_kit::MotionToken::TabBarLayout);
    let fade = if ui.theme().motion.moves() {
        k
    } else {
        let crossfade = ui.theme().motion.reduce.crossfade;
        ui.animated_exact("tablayout-fade", style_target, axion_kit::Motion::linear(crossfade))
    };
    let (k, fade) = (snap_unit(k), snap_unit(fade));
    let mid = k > 0.0 && k < 1.0;
    // The sidebar's slide: the toggle's capsule grows with it (`State::closed_share`) and fades
    // on its own spring, so the items never pop in or out.
    let cluster = {
        let fade = super::sidebar_chrome_fade(ui, CLUSTER_FADE, if s.sidebar_in { 0.0 } else { 1.0 });
        let grow = ui.theme().theme.motion.sidebar_chrome_grow;
        ClusterLook::of(s.closed_share(), fade, grow)
    };
    if mid {
        let (sep, comp) = (s.plan_as(false, slot.size.x, centre), s.plan_as(true, slot.size.x, centre));
        plan.field_x = sep.field_x + (comp.field_x - sep.field_x) * k;
        plan.field_w = sep.field_w + (comp.field_w - sep.field_w) * k;
        let flexes = plan.left_blocks.iter().filter(|b| **b == Block::Flex).count().max(1);
        plan.left_flex = (plan.field_x - plan.left).max(0.0) / flexes as f32;
    }
    // Items that move into or out of the "»" menu change the room at once: the field eases
    // from where it was instead of jumping.
    ease_field(ui, &mut plan);
    let pills: Vec<String> = plan
        .left_blocks
        .iter()
        .chain(&plan.right_blocks)
        .filter_map(|b| if let Block::Pill { key, .. } = b { Some(key.clone()) } else { None })
        .collect();
    ui.memo::<ToolbarMemo>().pills = pills;
    s.address.hidden.clone_from(&plan.overflow.indicators);
    let m = s.metrics;
    area(ui, "toolbar", slot, Some(slot.size.x), |ui| {
        // Free space is the window's: a press there moves it (`Chrome::is_drag_region`).
        ui.row("content", |ui| {
            // ---- left ----
            // The room before the first block. The window buttons are pinned to the window's
            // corner (the sidebar's header draws them while it shows), so they never move.
            ui.element("lead").width(s.lead_width()).height(0.0);
            if s.lights && !m.lights_right && !s.lights_in_sidebar {
                window_buttons(ui, window, true);
            }
            let has_flex = plan.left_blocks.contains(&Block::Flex);
            for (i, block) in plan.left_blocks.iter().enumerate() {
                if *block == Block::Flex {
                    ui.element(("flex-left", i as u64)).width(plan.left_flex).height(0.0);
                    continue;
                }
                build_block(ui, s, block, &plan.overflow, i, cluster, false);
                let share = if is_cluster(block) { cluster.share } else { 1.0 };
                ui.element(("gap-left", i as u64)).width(m.gap * share).height(0.0);
            }
            // ---- the field (or the compact tabs) ----
            if !has_flex {
                ui.element("field-lead").width(plan.left_flex).height(0.0);
            }
            if !s.bare {
                if s.compact || mid || fade > 0.0 {
                    tab_bar::compact(ui, tabs, &mut s.address, plan.field_w, k, fade);
                } else {
                    address(ui, &mut s.address, plan.field_w, None);
                }
            }
            // ---- right ----
            if !plan.right_blocks.contains(&Block::Flex) {
                ui.spacer();
            }
            for (i, block) in plan.right_blocks.iter().enumerate() {
                if *block == Block::Flex {
                    ui.spacer();
                    continue;
                }
                ui.element(("gap-right", i as u64)).width(m.gap).height(0.0);
                build_block(ui, s, block, &plan.overflow, i, cluster, true);
            }
            if plan.overflow.any() && !s.bare {
                ui.element("overflow-gap").width(m.gap).height(0.0);
                overflow_menu(ui, s, &plan.overflow);
            }
            if s.lights && m.lights_right {
                ui.element("lights-gap").width(m.lights_margin).height(0.0);
                window_buttons(ui, window, false);
                if m.lights_trail > 0.0 {
                    ui.element("lights-trail").width(m.lights_trail).height(0.0);
                }
            } else {
                ui.element("trail").width(m.inset).height(0.0);
            }
        })
        .role(Role::Toolbar)
        .a11y_label(tr("Toolbar"))
        .width(slot.size.x)
        .height(slot.size.y);
    });
}

/// What the field was drawn as, to ease it when the plan changes in a step.
#[derive(Clone, Copy, Debug, Default)]
struct FieldMemo {
    /// What decides the step: the items in the menu and the blocks shown.
    signature: u64,
    /// The field (left edge, width) as drawn last.
    drawn: Option<(f32, f32)>,
    /// How far it was from the new plan when the step came (left edge, width).
    offset: (f32, f32),
    /// Counts the steps: each has its own spring.
    epoch: u64,
    /// The step's spring has not been started yet (it starts at 0 this frame).
    fresh: bool,
}

/// Smooths the field's place and width across a step of the plan (an item went into or came
/// out of the "»" menu, the tab group capsule lost its name): the offset to where it was
/// decays on `motion.tab_bar_layout`, while the plan keeps following the room continuously.
fn ease_field(ui: &mut Ui<ScreenMsg>, plan: &mut Plan) {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    plan.overflow.hash_into(&mut h);
    plan.left_blocks.len().hash(&mut h);
    plan.right_blocks.len().hash(&mut h);
    let signature = h.finish();
    let mut memo = ui.memo::<ToolbarMemo>().field;
    if let Some((x, w)) = memo.drawn
        && memo.signature != signature
        && ui.theme().motion.moves()
    {
        memo.epoch += 1;
        memo.offset = (x - plan.field_x, w - plan.field_w);
        memo.fresh = true;
    }
    memo.signature = signature;
    let rest = memo.epoch == 0 || memo.offset == (0.0, 0.0);
    let t = if rest {
        1.0
    } else {
        let key = format!("field-ease-{}", memo.epoch);
        let t = ui.animated(key, if memo.fresh { 0.0 } else { 1.0 }, axion_kit::MotionToken::TabBarLayout);
        memo.fresh = false;
        t
    };
    if t < 1.0 - 1e-3 {
        let left = plan.left;
        let right = plan.right;
        let x = (plan.field_x + memo.offset.0 * (1.0 - t)).max(left);
        let w = (plan.field_w + memo.offset.1 * (1.0 - t)).clamp(0.0, (right - x).max(0.0));
        let flexes = plan.left_blocks.iter().filter(|b| **b == Block::Flex).count().max(1);
        plan.field_x = x;
        plan.field_w = w;
        plan.left_flex = (x - left).max(0.0) / flexes as f32;
    } else {
        memo.offset = (0.0, 0.0);
    }
    memo.drawn = Some((plan.field_x, plan.field_w));
    ui.memo::<ToolbarMemo>().field = memo;
}

/// One block of a zone (`i`: its index, for the keys of fixed spaces). `cluster`: how the
/// sidebar-closed blocks look while the sidebar slides (they are plain at rest).
fn build_block(
    ui: &mut Ui<ScreenMsg>,
    s: &State,
    block: &Block,
    overflow: &Overflow,
    i: usize,
    cluster: ClusterLook,
    right: bool,
) {
    use ToolbarItem as I;
    let m = &s.metrics;
    let sliding = is_cluster(block) && !cluster.settled();
    match block {
        Block::Pill { key, cells } => {
            let dividers = cells.iter().any(|c| matches!(c, I::Back | I::Forward | I::ZoomOut | I::ZoomIn));
            let mut group = ui.glass_group(key, |ui| {
                for &item in cells {
                    cell(ui, s, item, false);
                }
            });
            if right {
                // Items on the right going into or out of the "»" menu as the room changes fade
                // (the left ones move with the sidebar's slide, a fading copy would stay behind).
                group = group.transition(Transition::Fade);
            }
            if sliding {
                // The capsule grows (its cells are cut at its edge) and fades with the slide.
                let natural = cells.len() as f32 * m.cell;
                group = group.width(natural * cluster.share).clip().opacity(cluster.fade);
            }
            if dividers {
                group = group.dividers();
            }
            drop(group);
        }
        Block::Single(item) if sliding => {
            // A lone button: its cell has a fixed size, so a clipped row of the growing width
            // holds it (only while it slides).
            ui.row(format!("cluster-{}", key(*item)), |ui| cell(ui, s, *item, false))
                .width(m.cell * cluster.share)
                .clip()
                .opacity(cluster.fade);
        }
        Block::Single(item) => cell(ui, s, *item, right),
        Block::Group => {
            if let Some(g) = &s.group {
                group_button(ui, g, m, !overflow.group_name);
            }
        }
        Block::Fixed => drop(ui.element(("fixed-space", i as u64)).width(m.cell).height(0.0)),
        Block::Flex => {}
    }
}

/// Shields' green (the old chrome's `Paint::Shield`).
fn shield_green() -> [f32; 4] {
    axion_kit::rgba(Color::rgb(0x34C759))
}

/// One item's button (a cell of a pill, or alone its own round button).
fn cell(ui: &mut Ui<ScreenMsg>, s: &State, item: ToolbarItem, fades: bool) {
    use ToolbarItem as I;
    let info = crate::toolbar_items::info(item);
    let (icon, tooltip) = match item {
        I::Sidebar => (Icon::Sidebar, tr("Show Sidebar")),
        I::TabGroups => (Icon::ChevronDown, tr("Tab Groups")),
        I::TabOverview => (Icon::TabOverview, tr("Show Tab Overview")),
        // Half filled while Shields protect the page, an outline when they are off.
        I::Shields if !s.shield_active => (Icon::Shield, tr(info.label)),
        I::Reload if s.loading => (Icon::X, tr("Stop")),
        I::Mute if s.muted => (Icon::Muted, tr("Unmute Tab")),
        _ => (info.icon, tr(info.label)),
    };
    let mut b = ui.toolbar_button(key(item), icon).tooltip(tooltip);
    b = match item {
        I::Back => b.enabled(s.can_go_back),
        I::Forward => b.enabled(s.can_go_forward),
        I::Shields if s.shield_active => b.ink(Ink::Rgba(shield_green())),
        I::Shields => b.ink(Ink::from(ColorRole::SecondaryLabel)),
        I::Downloads => b.progress(s.downloads.flatten()),
        _ => b,
    };
    if fades {
        // A lone button comes and goes with a fade (the "»" menu takes it when room is short).
        b = b.transition(Transition::Fade);
    }
    let r = b.response();
    if let Some(p) = r.context_click() {
        ui.send(ScreenMsg::Toolbar(Msg::ButtonMenu(item, p)));
    }
    if item == I::TabGroups {
        // The chevron: the way to make a tab group (with groups, the capsule's popover has it).
        ui.menu_for("group-menu", &r, |m| {
            m.item(tr("New Tab Group")).on_click(ScreenMsg::Toolbar(Msg::NewTabGroup(false)));
            m.item(tr("New Tab Group with This Tab"))
                .enabled(s.can_group)
                .on_click(ScreenMsg::Toolbar(Msg::NewTabGroup(true)));
        });
        return;
    }
    if r.clicked()
        && let Some(msg) = click(item)
    {
        ui.send(msg);
    }
}

/// The tab group capsule: a glass capsule [glyph, name, chevron] that opens the tab groups
/// popover (Safari's tab group button). Without `with_name` only the glyph and the chevron
/// show.
fn group_button(ui: &mut Ui<ScreenMsg>, g: &GroupButton, m: &Metrics, with_name: bool) {
    let size = m.group_glyph;
    let pad = 0.5 * (m.capsule_height - size).max(0.0);
    let name_w = if with_name && g.name_w > 0.0 { Some(g.name_w.min(m.group_name_max)) } else { None };
    let glyph_ink = g.color.map_or(Ink::from(ColorRole::SecondaryLabel), |c| Ink::Rgba(rgba(c)));
    let r = ui
        .element("tab-groups")
        .horizontal()
        .align(Align::Center)
        .padding_x(pad)
        .gap(pad)
        .height(m.capsule_height)
        .shrink(0.0)
        .glass(Level::CHROME)
        .capsule()
        .bounce()
        .sense(Sense::CLICK | Sense::FOCUS)
        .tooltip(tr("Tab Groups"))
        .on_click(ScreenMsg::Toolbar(Msg::TabGroups))
        .children(|ui| {
            let n = ui.element("glyph").width(size).height(size).shrink(0.0).node();
            ui.paint(n, PaintOp::Icon { icon: g.icon, weight: Weight::Regular, size, color: glyph_ink });
            if let Some(w) = name_w {
                ui.label(&g.name).text_role(TextRole::Chrome).width(w).clip();
            }
            let side = 0.5 * size;
            let n = ui.element("chevron").width(side).height(side).shrink(0.0).node();
            let color = ColorRole::SecondaryLabel.into();
            ui.paint(n, PaintOp::Icon { icon: Icon::ChevronDown, weight: Weight::Bold, size: side, color });
        })
        .response();
    if let Some(p) = r.context_click() {
        ui.send(ScreenMsg::Toolbar(Msg::ButtonMenu(ToolbarItem::TabGroups, p)));
    }
}

/// The "»" button and its menu: the items that did not fit.
fn overflow_menu(ui: &mut Ui<ScreenMsg>, s: &State, overflow: &Overflow) {
    let r = ui
        .toolbar_button("overflow", Icon::ChevronDoubleRight)
        .tooltip(tr("More Toolbar Items"))
        .transition(Transition::Fade)
        .response();
    ui.menu_for("overflow-menu", &r, |m| {
        if overflow.group
            && let Some(g) = &s.group
        {
            m.item(&g.name).menu_icon(g.icon).on_click(ScreenMsg::Toolbar(Msg::TabGroups));
        }
        // In the toolbar's order.
        let order: Vec<ToolbarItem> = s.items.slots().iter().map(|slot| slot.item).collect();
        for item in order.into_iter().filter(|i| overflow.has(*i)) {
            let info = crate::toolbar_items::info(item);
            if let Some(msg) = click(item) {
                m.item(tr(info.label)).menu_icon(info.icon).on_click(msg);
            }
        }
        if overflow.has_indicator(Indicator::Playlist) && s.address.playlist.is_some() {
            m.item(tr("Add to Playlist"))
                .menu_icon(Icon::PlaylistAdd)
                .on_click(ScreenMsg::Toolbar(Msg::Playlist));
        }
        if overflow.has_indicator(Indicator::Audio)
            && let Some(muted) = s.address.audio
        {
            let (label, icon) =
                if muted { (tr("Unmute Tab"), Icon::Muted) } else { (tr("Mute Tab"), Icon::Volume) };
            m.item(label).menu_icon(icon).on_click(ScreenMsg::Toolbar(Msg::Audio));
        }
        m.separator();
        m.item(tr("Customize Toolbar…"))
            .menu_icon(Icon::Toolbar)
            .on_click(ScreenMsg::ToolbarEdit(super::toolbar_edit::Msg::Enter));
    });
}

/// The Smart Search field, `width` wide (compact: the selected tab, `favicon` before its
/// domain).
pub(crate) fn address(ui: &mut Ui<ScreenMsg>, a: &mut Address, width: f32, favicon: Option<u64>) {
    let rows = a.rows.clone();
    let selected = a.selected;
    let indicators = Indicators::of(a);
    let tokens = &ui.theme().theme.controls.text_field.address;
    let (private_tint, private_prominence) = (tokens.private_tint, tokens.private_prominence);
    let field = ui
        .address_field("address", &mut a.text)
        .url(&a.url)
        .idle_text(a.query.as_deref())
        .tooltips(axion_kit::controls::address_field::AddressTips {
            reader: tr("Show Reader"),
            page_menu: tr("Page Menu"),
            translate: tr("Translate Page"),
            reload: tr("Reload Page"),
            stop: tr("Stop Loading"),
        })
        .placeholder(tr("Search or enter website name"))
        .progress(a.progress)
        .translate(a.translate.is_some())
        .favicon(favicon)
        .on_submit(ScreenMsg::Toolbar(Msg::Submit))
        .on_page_menu(ScreenMsg::Toolbar(Msg::PageMenu))
        .on_reload(ScreenMsg::Toolbar(Msg::ReloadOrStop))
        .on_stop(ScreenMsg::Toolbar(Msg::ReloadOrStop))
        .on_translate(ScreenMsg::Toolbar(Msg::Translate))
        .trailing(move |ui| indicators.build(ui))
        .width(width);
    let field = if a.private {
        field.fixed_face(false).glass_tint_ink(private_tint, private_prominence)
    } else {
        field
    };
    // The panel only while there is something to suggest.
    let field = if rows.is_empty() {
        field
    } else {
        field.suggestions(move |ui| {
            rows_view(ui, &rows, selected, |i| ScreenMsg::Toolbar(Msg::Suggestion(i)));
        })
    };
    let field = if a.not_secure { field.not_secure(tr("Not Secure")) } else { field };
    let field = match a.voice {
        Some(listening) => {
            let tip = if listening { tr("Stop Voice Search") } else { tr("Search by Voice") };
            field.voice(listening, tip, ScreenMsg::Toolbar(Msg::Voice))
        }
        None => field,
    };
    let r = field.response();
    if r.focused {
        ui.context_menu("address-menu", &r, |m| {
            m.item(tr("Paste and Go")).on_click(ScreenMsg::Toolbar(Msg::PasteAndGo));
        });
    } else if r.context_click().is_some() {
        ui.send(ScreenMsg::Toolbar(Msg::AddressMenu));
    }
}

/// The cells the private marker takes at the field's right end (a glyph and the word).
const PRIVATE_MARKER_CELLS: usize = 3;

/// The indicators at the idle field's right end.
#[derive(Clone)]
struct Indicators {
    audio: Option<bool>,
    capture: Option<(Icon, [f32; 4])>,
    playlist: Option<bool>,
    network: Option<(crate::network::ChipState, bool)>,
    circuit: bool,
    zoom: Option<String>,
    translated: bool,
    /// What is in the "»" menu instead.
    hidden: Vec<Indicator>,
    private_marker: bool,
}

impl Indicators {
    fn of(a: &Address) -> Self {
        Self {
            audio: a.audio,
            capture: a.capture,
            playlist: a.playlist,
            network: a.network,
            circuit: a.circuit,
            zoom: a.zoom.clone(),
            translated: a.translate == Some(true),
            hidden: a.hidden.clone(),
            private_marker: a.private_marker,
        }
    }

    fn build(self, ui: &mut Ui<ScreenMsg>) -> usize {
        use crate::network::ChipState;
        let mut n = 0;
        if self.private_marker {
            // Which window this is, while the sidebar's Private row is out of sight.
            ui.toolbar_button("private-marker", Icon::Hand)
                .label(tr("Private"))
                .tooltip(tr("Private Browsing"));
            n += PRIVATE_MARKER_CELLS;
        }
        if let Some(zoom) = &self.zoom {
            ui.toolbar_button("zoom", Icon::ZoomIn)
                .label(zoom)
                .tooltip(tr("Reset Zoom"))
                .on_click(ScreenMsg::Toolbar(Msg::ZoomReset));
            n += 2;
        }
        if let Some((state, _session)) = self.network {
            let (icon, ink): (Icon, Ink) = match state {
                ChipState::Down => (Icon::WifiOff, Ink::Rgba(axion_kit::rgba(Color::rgb(0xE2453A)))),
                ChipState::Bypassed => (Icon::GlobeLock, ColorRole::SecondaryLabel.into()),
                ChipState::Connecting => (Icon::Network, ColorRole::Accent.into()),
                ChipState::Up => (Icon::Network, Ink::Rgba(shield_green())),
            };
            let r = ui.toolbar_button("network", icon).ink(ink).tooltip(tr("Network connection")).response();
            if r.clicked() {
                ui.send(ScreenMsg::Toolbar(Msg::Network));
            }
            if let Some(p) = r.context_click() {
                ui.send(ScreenMsg::Toolbar(Msg::NetworkMenu(p)));
            }
            n += 1;
        }
        if self.circuit {
            ui.toolbar_button("circuit", Icon::Route)
                .tooltip(tr("Tor circuit for this site"))
                .on_click(ScreenMsg::Toolbar(Msg::Circuit));
            n += 1;
        }
        if let Some(saved) = self.playlist.filter(|_| !self.hidden.contains(&Indicator::Playlist)) {
            let (icon, ink) = if saved {
                (Icon::Playlist, ColorRole::Accent)
            } else {
                (Icon::PlaylistAdd, ColorRole::Label)
            };
            ui.toolbar_button("playlist", icon)
                .ink(ink)
                .tooltip(tr("Add to Playlist"))
                .on_click(ScreenMsg::Toolbar(Msg::Playlist));
            n += 1;
        }
        if let Some((icon, color)) = self.capture {
            ui.toolbar_button("capture", icon)
                .ink(Ink::Rgba(color))
                .tooltip(tr("Recording: Stop…"))
                .on_click(ScreenMsg::Toolbar(Msg::Capture));
            n += 1;
        }
        if let Some(muted) = self.audio.filter(|_| !self.hidden.contains(&Indicator::Audio)) {
            let icon = if muted { Icon::Muted } else { Icon::Volume };
            let ink = if muted { ColorRole::SecondaryLabel } else { ColorRole::Accent };
            ui.toolbar_button("audio", icon)
                .ink(ink)
                .tooltip(if muted { tr("Unmute Tab") } else { tr("Mute Tab") })
                .on_click(ScreenMsg::Toolbar(Msg::Audio));
            n += 1;
        }
        let _ = self.translated;
        n
    }
}

impl Browser {
    pub(super) fn toolbar_message(&mut self, msg: Msg) {
        if self.is_locked() && !matches!(msg, Msg::ButtonMenu(..)) {
            // Locked private browsing: nothing about the page, nothing new in it.
            return;
        }
        match msg {
            Msg::Submit => self.submit_address(),
            Msg::Suggestion(i) => {
                // A click on a row: the press kept the field focused (the panel lies inside
                // it), so editing ends here, as Return ends it.
                self.kit.set_focus(None);
                if let Some(row) = self.suggestions.get(i).cloned() {
                    self.open_suggestion(&row, OpenHow::Here);
                }
            }
            Msg::PageMenu => self.open_page_menu(),
            Msg::ReloadOrStop => {
                if let Some(tab) = self.tabs.active() {
                    let (view, loading) = (tab.view, tab.loading);
                    if loading {
                        self.stop_navigation(view);
                    } else if !self.reload_crashed_page(view) && !self.reload_error_page(view) {
                        self.engine.reload(view, false);
                    }
                }
            }
            Msg::Translate => self.translate_button_clicked(),
            Msg::Shields => self.toggle_shields_popover(),
            Msg::Extensions => self.toggle_extensions_popover(),
            Msg::Downloads => self.toggle_downloads_popover(),
            // Until the share sheet exists: copy the address.
            Msg::Share => self.copy_link(),
            Msg::Home => {
                let home = self.config.general.effective_homepage().to_owned();
                self.navigate_to(home);
            }
            Msg::Audio => self.audio_button_clicked(),
            Msg::Mute => self.mute_active_tab(),
            Msg::CopyLink => self.copy_link(),
            Msg::ReadingList => self.show_panel(crate::browser::Panel::ReadingList),
            Msg::Capture => self.toggle_capture_popover(),
            Msg::Playlist => self.toggle_playlist_popover(),
            Msg::Network => self.toggle_network_popover(),
            Msg::Circuit => self.toggle_circuit_popover(),
            Msg::ZoomReset => self.run(Action::ZoomReset),
            Msg::Voice => self.voice_toggle(crate::voice::Target::Address),
            Msg::NewTabGroup(with_tab) => {
                let view = if with_tab { self.active_view() } else { None };
                self.open_group_sheet(crate::group_sheet::GroupSheetPurpose::New(view));
            }
            Msg::TabGroups => self.toggle_popover(super::popovers::Kind::TabGroups),
            Msg::ButtonMenu(button, p) => {
                self.open_registry_menu(MenuTarget::Toolbar(button), Vec2::new(p[0], p[1]));
            }
            Msg::NetworkMenu(p) => self.open_registry_menu(MenuTarget::Network, Vec2::new(p[0], p[1])),
            Msg::AddressMenu => {
                if self.config.tabs.address_context_menu
                    && let Some(active) = self.group(self.private_mode).active().map(|t| t.view)
                {
                    self.open_address_menu(active);
                }
            }
            Msg::PasteAndGo => {
                let text = self.clipboard.as_mut().and_then(|c| c.get_text().ok());
                let text = text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
                if let Some(text) = text {
                    self.set_address_text(&text);
                    let text = self.finish_completion(text);
                    self.navigate_from_address(&text);
                }
            }
        }
    }

    /// The kit key of the address field.
    pub(crate) fn address_key() -> KeyId {
        Ui::<ScreenMsg>::key_for(ADDRESS)
    }

    /// Whether the address is being edited.
    pub(crate) fn address_editing(&self) -> bool {
        self.toolbar_ui.editing
    }

    /// Where the address field is (logical px): the anchor of the suggestions, the palette
    /// and popovers without a button of their own.
    pub(crate) fn address_frame(&self) -> Frame {
        self.kit_frame_of(ADDRESS).unwrap_or_else(|| {
            let w = self.logical_size().x;
            let width = self.config.layout.address_max_width.min(w);
            Frame::new(
                (w - width) / 2.0,
                self.config.layout.capsule_top,
                width,
                self.config.layout.capsule_height,
            )
        })
    }

    /// Where a toolbar widget (by key path) was laid out last (logical px), if it was shown.
    pub(crate) fn kit_frame_of(&self, path: &str) -> Option<Frame> {
        let ui = self.kit.ui_ref();
        let key = Ui::<ScreenMsg>::key_for(path);
        ui.key_path(key)?;
        ui.rect_of(key).filter(|r| r.w > 0.0).map(|r| Frame::new(r.x, r.y, r.w, r.h))
    }

    /// A toolbar button's frame (logical px), or the address field's while it is not shown
    /// (it went into the overflow menu): the anchor of the button's popover.
    pub(crate) fn toolbar_frame(&self, name: &str) -> Frame {
        super::popovers::button_paths(self.kit.ui_ref(), name)
            .iter()
            .find_map(|p| self.kit_frame_of(p))
            .unwrap_or_else(|| self.address_frame())
    }

    /// Where the extensions popup hangs from: the extensions button, else the "\u{bb}" button
    /// it moved into when the toolbar is narrow, else the address field.
    pub(crate) fn extensions_anchor(&self) -> Frame {
        let mut paths = super::popovers::button_paths(self.kit.ui_ref(), "extensions");
        paths.push("toolbar/content/overflow".into());
        paths.iter().find_map(|p| self.kit_frame_of(p)).unwrap_or_else(|| self.address_frame())
    }

    /// The room the toolbar's sidebar toggle needs at the window's left (the Playlist page
    /// keeps clear of it).
    pub(crate) fn sidebar_button_room(&self) -> f32 {
        let toggle = self
            .kit_frame_of("toolbar/content/side")
            .or_else(|| self.kit_frame_of("toolbar/content/sidebar"));
        toggle.map_or(0.0, |f| f.origin.x + f.size.x + self.config.layout.margin)
    }

    /// Starts editing the address (Ctrl+L, a click on the field, a new tab).
    pub(crate) fn edit_address(&mut self) {
        // Already editing: the click places the caret or selects inside the field.
        if self.address_editing() {
            return;
        }
        if let Some(view) = self.active_view() {
            self.engine.set_focus(view, false);
        }
        // The old UI's fields give up the keyboard.
        if self.ui.focused().is_some() {
            let events = self.ui.blur();
            self.handle_ui_events(events);
        }
        self.kit.set_focus(Some(Self::address_key()));
        self.toolbar_ui.editing = true;
        // The field writes the page's address into the text when editing starts (all selected;
        // the start page starts empty).
        self.toolbar_ui.address = self
            .tabs
            .active()
            .map(|t| t.url.clone())
            .filter(|u| !crate::home::is_home_url(u) && u != "about:blank")
            .unwrap_or_default();
        self.address_typed = self.toolbar_ui.address.clone();
        self.idle_redraw_at = None;
    }

    /// Ends editing (the page or a menu takes over); the field shows the page's address again.
    pub(crate) fn end_address_editing(&mut self) {
        if self.kit.ui_ref().focused() == Some(Self::address_key()) {
            self.kit.set_focus(None);
        }
        if self.toolbar_ui.editing {
            self.address_editing_ended();
        }
    }

    /// Puts `text` into the field being edited (the caret at the end).
    pub(crate) fn set_address_text(&mut self, text: &str) {
        if !self.address_editing() {
            self.edit_address();
        }
        // A field that was not built with the focus yet takes the page's address when it is;
        // the text goes in after that (`address_focus`).
        if self.kit_address_seen_focus && self.toolbar_ui.pending_text.is_none() {
            self.toolbar_ui.address = text.to_owned();
            self.address_typed = text.to_owned();
        } else {
            self.toolbar_ui.pending_text = Some(text.to_owned());
        }
        self.kit.invalidate();
    }

    /// Return in the field: the selected suggestion, or what was typed.
    fn submit_address(&mut self) {
        let text = self.finish_completion(self.toolbar_ui.address.clone());
        match self.suggestions.selected().cloned() {
            Some(row) => self.open_suggestion(&row, OpenHow::Here),
            None => self.navigate_from_address(&text),
        }
    }

    /// Keys of the edited address field the field itself would take (Shift+Return, Alt+Return,
    /// Delete, Tab) but that mean something for the suggestions. Returns whether it took the key.
    ///
    /// - Shift+Return / Alt+Return open the chosen row (or what was typed) in a new tab / in a
    ///   new tab behind this one.
    /// - Delete on a chosen history row removes the page from the history.
    /// - Tab completes the text to the Top Hit's site (or accepts the inline completion).
    pub(crate) fn address_prekey(&mut self, chord: &axion_config::Chord) -> bool {
        let axion_config::Key::Named(name) = &chord.key else { return false };
        if !self.address_editing() {
            return false;
        }
        let m = chord.modifiers;
        match name.as_str() {
            "Enter" if !m.ctrl && !m.logo && (m.shift != m.alt) => {
                let how = if m.shift { OpenHow::NewTab } else { OpenHow::BackgroundTab };
                let typed = self.finish_completion(self.toolbar_ui.address.clone());
                match self.suggestions.selected().cloned() {
                    Some(row) => self.open_suggestion(&row, how),
                    None => self.open_typed(&typed, how),
                }
                true
            }
            "Delete" if m.is_empty() => {
                let Some(index) = self.suggestions.selected_index() else { return false };
                let Some(row) = self.suggestions.get(index).cloned() else { return false };
                if !self.delete_suggestion(&row) {
                    return false;
                }
                self.suggestions.remove(index);
                self.suggestions.forget_query();
                self.kit.invalidate();
                true
            }
            "Tab" if m.is_empty() => self.complete_to_top_hit(),
            _ => false,
        }
    }

    /// Tab: the text up to the caret becomes the Top Hit's site; with an inline completion
    /// showing, it is accepted. Returns whether anything changed (else Tab moves the focus).
    fn complete_to_top_hit(&mut self) -> bool {
        let key = Self::address_key();
        let text = self.toolbar_ui.address.clone();
        if let Some((cursor, Some(anchor))) = editor::selection_of(self.kit.ui_ref(), key)
            && cursor.max(anchor) == text.len()
            && cursor != anchor
        {
            editor::set_text_selecting(self.kit.ui(), key, &text, text.len()..text.len());
            self.kit.invalidate();
            return true;
        }
        let typed = self.typed_address();
        if typed.is_empty() || typed.contains(char::is_whitespace) {
            return false;
        }
        let Some(top) = self.suggestions.top_hit().filter(|s| s.is_page()) else { return false };
        let host = axion_kit::controls::address_field::display_host(&top.url).to_owned();
        if host.len() > typed.len() && host.to_lowercase().starts_with(&typed.to_lowercase()) {
            self.set_address_text(&host);
            return true;
        }
        false
    }

    /// After a kit frame: whether the field's editing started or ended, what was typed.
    /// Call before the frame's messages (Return reads the text); [`Browser::address_focus`]
    /// after them (it ends editing, which hides the suggestions Return may have chosen).
    pub(crate) fn address_changed(&mut self, text: String) {
        let editing = self.kit.ui_ref().focused() == Some(Self::address_key());
        if editing && !self.toolbar_ui.editing {
            // Editing began from a click in the field.
            self.toolbar_ui.editing = true;
            if let Some(view) = self.active_view() {
                self.engine.set_focus(view, false);
            }
            if self.ui.focused().is_some() {
                let events = self.ui.blur();
                self.handle_ui_events(events);
            }
        }
        if text != self.toolbar_ui.address {
            let grew = text.len() > self.address_typed.len() && text.starts_with(self.address_typed.as_str());
            self.toolbar_ui.address = text.clone();
            self.address_typed = text;
            if editing && grew {
                self.autocomplete_address();
            }
        }
    }

    /// After a kit frame's messages: editing ended when the field lost the focus.
    pub(crate) fn address_focus(&mut self) {
        let editing = self.kit.ui_ref().focused() == Some(Self::address_key());
        self.kit_address_seen_focus = editing;
        if editing && let Some(text) = self.toolbar_ui.pending_text.take() {
            self.toolbar_ui.address.clone_from(&text);
            self.address_typed.clone_from(&text);
            self.kit.invalidate();
        }
        if !editing && self.toolbar_ui.editing {
            self.toolbar_ui.pending_text = None;
            self.address_editing_ended();
        }
    }

    /// Editing ended (Return, Esc, a click elsewhere): the suggestions go.
    fn address_editing_ended(&mut self) {
        self.toolbar_ui.editing = false;
        self.voice_address_left();
        self.suggestions.hide();
        self.completion_wanted = None;
        self.toolbar_ui.icon_override = None;
        self.tabs_changed = true;
        // Esc gives the page its keyboard back (a click on the page does so itself).
        if self.ui.focused().is_none()
            && self.kit.ui_ref().focused().is_none()
            && let Some(view) = self.active_view()
        {
            self.engine.set_focus(view, true);
        }
    }

    /// ↑/↓ in the field: moves the suggestions' highlight. Returns whether it used the key.
    pub(crate) fn address_key_pressed(&mut self, chord: &axion_config::Chord) -> bool {
        let axion_config::Key::Named(name) = &chord.key else { return false };
        if !self.address_editing()
            || !(name == "Up" || name == "Down")
            || chord.modifiers != Default::default()
        {
            return false;
        }
        self.suggestions.move_selection(if name == "Up" { -1 } else { 1 });
        self.kit.invalidate();
        true
    }

    /// After a keystroke in the address bar: completes what was typed inline from history, the
    /// completed part selected so the next keystroke replaces it (Backspace removes it).
    pub(crate) fn autocomplete_address(&mut self) {
        if !self.config.address.inline_autocomplete {
            return;
        }
        let typed = self.toolbar_ui.address.clone();
        // Only while typing at the end of the text.
        if editor::selection_of(self.kit.ui_ref(), Self::address_key()) != Some((typed.len(), None)) {
            return;
        }
        if self.suggest_worker.is_some() {
            // Looked up with the suggestions (`update_suggestions`), applied when it arrives.
            self.completion_wanted = Some(typed);
            return;
        }
        if let Some(completion) = self.store.as_ref().and_then(|s| s.autocomplete(&typed).ok().flatten()) {
            self.apply_completion(&typed, &completion);
        }
    }

    /// Puts the inline `completion` of `typed` into the address field, its added part selected,
    /// if the field still holds exactly `typed` with the caret at its end.
    pub(crate) fn apply_completion(&mut self, typed: &str, completion: &str) {
        let key = Self::address_key();
        if self.toolbar_ui.address != typed
            || editor::selection_of(self.kit.ui_ref(), key) != Some((typed.len(), None))
        {
            return;
        }
        if completion.len() > typed.len() && completion.starts_with(typed) {
            editor::set_text_selecting(self.kit.ui(), key, completion, typed.len()..completion.len());
            self.toolbar_ui.address = completion.to_owned();
            self.kit.invalidate();
        }
    }

    /// What the user typed in the address bar, without an inline completion.
    pub(crate) fn typed_address(&self) -> String {
        let text = &self.toolbar_ui.address;
        match editor::selection_of(self.kit.ui_ref(), Self::address_key()) {
            Some((cursor, Some(anchor))) if cursor.max(anchor) == text.len() && cursor != anchor => {
                text[..cursor.min(anchor)].to_owned()
            }
            _ => text.clone(),
        }
    }

    /// The suggestions while the address is edited and differs from the page.
    pub(crate) fn update_suggestions(&mut self) {
        let editing = self.address_editing() && !self.overview.is_open();
        let text = self.typed_address();
        let typed = editing && self.tabs.active().is_none_or(|t| t.url != text);
        let answers = self.poll_search_answers();
        if !typed {
            self.completion_wanted = None;
            if self.suggestions.is_visible() || !self.suggestions.query().is_empty() {
                self.suggestions.hide();
            }
            self.toolbar_ui.icon_override = None;
            return;
        }
        let newest = self.suggest_generation;
        for answer in answers.into_iter().filter(|a| a.generation == newest) {
            self.suggestions.set_items(&answer.text, answer.items);
            if let Some(completion) = answer.completion
                && self.completion_wanted.as_deref() == Some(answer.text.as_str())
            {
                self.completion_wanted = None;
                self.apply_completion(&answer.text, &completion);
            }
        }
        let search_url = self.config.general.search_url.clone();
        let mut asked = false;
        if text != self.suggestions.query() && self.suggest_worker.is_some() {
            self.suggest_generation += 1;
            let complete = self.completion_wanted.as_deref() == Some(text.as_str());
            let generation = self.suggest_generation;
            asked = self.ask_search(crate::suggest_worker::Channel::Address, generation, &text, complete);
            if !asked {
                // The worker is gone (it could not open the database): looked up here from now on.
                self.suggest_worker = None;
            }
        }
        let previous = if asked { self.suggestions.items().to_vec() } else { Vec::new() };
        self.suggestions.update(&text, || crate::suggestions::provisional(&text, &search_url, &previous));
        self.toolbar_ui.icon_override = Some(self.suggestions.typing_icon_url().map(str::to_owned));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::screens::results::row_fill;
    use crate::suggestions::{Kind, Section};

    use ToolbarItem as I;

    fn state(compact: bool) -> State {
        State {
            slot: Some(Frame::new(0.0, 0.0, 1440.0, 52.0)),
            lights: true,
            sidebar_toggle: true,
            back: true,
            forward: true,
            compact,
            extensions: true,
            items: without(&[I::Home]),
            metrics: Metrics {
                gap: 8.0,
                inset: 8.0,
                cell: 36.0,
                lights_lead: 19.0,
                lights_end: 93.0,
                lights_width: 60.0,
                lights_margin: 14.0,
                lights_right: false,
                lights_trail: 0.0,
                address_max: 640.0,
                address_min: 200.0,
                group_glyph: 24.0,
                group_name_max: 100.0,
                capsule_height: 36.0,
            },
            ..State::default()
        }
    }

    /// The default toolbar without `items`.
    fn without(items: &[ToolbarItem]) -> Toolbar {
        let mut t = Toolbar::default();
        for i in items {
            t.remove_item(*i);
        }
        t
    }

    fn with_group(name_w: f32) -> State {
        State {
            has_groups: true,
            group: Some(GroupButton {
                name: "School".into(),
                color: Some(Color::rgb(0x34C759)),
                icon: Icon::GraduationCap,
                name_w,
            }),
            ..state(false)
        }
    }

    #[test]
    fn no_group_capsule_without_groups() {
        let plain = state(false);
        assert!(plain.group.is_none() && !plain.has_groups);
        assert_eq!(plain.group_width(true), 0.0);
    }

    #[test]
    fn the_group_capsule_takes_room_before_the_back_buttons() {
        let plain = state(false).plan(1440.0, 720.0);
        let s = with_group(60.0);
        let plan = s.plan(1440.0, 720.0);
        // Padding 6 both sides, glyph 24, chevron 12, gaps 6, name 60, plus the capsule gap;
        // the sidebar capsule's chevron (one cell) goes with it.
        assert_eq!(plan.left - plain.left, 6.0 + 24.0 + 6.0 + 12.0 + 6.0 + 6.0 + 60.0 + 8.0 - 36.0);
        assert_eq!(plan.overflow, Overflow::default());
        // Right after the pill it belongs to.
        assert_eq!(plan.left_blocks[0], Block::Pill { key: "side".into(), cells: vec![I::Sidebar] });
        assert_eq!(plan.left_blocks[1], Block::Group);
    }

    #[test]
    fn narrow_windows_drop_the_group_name_first_and_its_capsule_last() {
        let s = with_group(60.0);
        let first = |w: f32| s.plan(w, w / 2.0).overflow;
        let narrow = (700..1440).rev().find(|w| first(*w as f32).group_name).expect("the name goes");
        let o = first(narrow as f32);
        assert!(!o.has(I::Extensions) && !o.group, "only the name went at {narrow}: {o:?}");
        let tiny = s.plan(400.0, 200.0);
        assert!(tiny.overflow.group && tiny.overflow.has(I::NewTab), "{:?}", tiny.overflow);
    }

    #[test]
    fn home_goes_into_the_overflow_menu_before_the_right_buttons_and_shields_stay() {
        let s = State { items: Toolbar::default(), ..state(false) };
        let plain = state(false).plan(1440.0, 720.0);
        let with = s.plan(1440.0, 720.0);
        assert_eq!(with.left - plain.left, 36.0 + 8.0, "a cell and a gap for Home");
        let first = |w: f32| s.plan(w, w / 2.0).overflow;
        let w = (560..1440).rev().find(|w| first(*w as f32).has(I::Home)).expect("home goes");
        let o = first(w as f32);
        // The "»" button costs what Home frees, so the first step takes the extensions too.
        assert!(
            !o.has(I::Share) && !o.has(I::NewTab) && !o.group,
            "only Home and the extensions went at {w}: {o:?}"
        );
        // Home is always gone before Share, New Tab or the group capsule.
        for w in 560..1440 {
            let o = first(w as f32);
            assert!(o.has(I::Home) || !o.any(), "{w}: {o:?}");
        }
        // Shields stay (they sit directly left of the field) until nothing else can go.
        for w in 560..1440 {
            let o = first(w as f32);
            assert!(
                !o.has(I::Shields) || (o.has(I::Home) && o.has(I::Share) && o.has(I::NewTab)),
                "{w}: Shields left before the rest: {o:?}"
            );
        }
    }

    #[test]
    fn the_field_centres_on_the_toolbar() {
        let s = state(false);
        let plan = s.plan(1440.0, 720.0);
        assert_eq!(plan.field_w, 640.0);
        assert_eq!(plan.field_x + plan.field_w / 2.0, 720.0);
        assert!(!plan.overflow.any());
        assert_eq!(
            plan.right_blocks.last(),
            Some(&Block::Pill { key: "actions".into(), cells: vec![I::Share, I::NewTab, I::TabOverview] }),
            "no downloads yet"
        );
    }

    #[test]
    fn narrow_windows_move_buttons_into_the_overflow_menu_first() {
        let s = state(false);
        let plan = s.plan(560.0, 280.0);
        assert!(plan.overflow.has(I::Extensions), "{plan:?}");
        assert!(plan.field_w >= s.metrics.address_min || plan.overflow.has(I::NewTab), "{plan:?}");
        assert!(plan.field_x >= plan.left && plan.field_x + plan.field_w <= plan.right + 0.01, "{plan:?}");
        // Wide windows keep everything.
        assert!(!s.plan(1000.0, 500.0).overflow.any());
    }

    #[test]
    fn pills_and_standalone_items_follow_the_config() {
        let items = Toolbar {
            left: vec![
                ToolbarEntry::Item(I::Back),
                ToolbarEntry::Item(I::Forward),
                ToolbarEntry::Item(I::FixedSpace),
            ],
            right: vec![ToolbarEntry::Pill(vec![I::Print, I::Find]), ToolbarEntry::Item(I::CopyLink)],
            always_show_downloads: false,
        };
        let s = State { items, lights: false, sidebar_toggle: false, ..state(false) };
        let plan = s.plan(1440.0, 720.0);
        assert_eq!(plan.left_blocks, vec![Block::Single(I::Back), Block::Single(I::Forward), Block::Fixed]);
        assert_eq!(
            plan.right_blocks,
            vec![
                Block::Pill { key: "pill-print".into(), cells: vec![I::Print, I::Find] },
                Block::Single(I::CopyLink)
            ]
        );
        let m = s.metrics;
        assert_eq!(plan.left, m.inset + 3.0 * (m.cell + m.gap));
        assert_eq!(plan.right, 1440.0 - (m.inset + 2.0 * m.cell + m.gap + m.cell + m.gap));
    }

    #[test]
    fn items_overflow_from_the_field_outwards_left_zone_first() {
        let items = Toolbar {
            left: vec![
                ToolbarEntry::Item(I::Home),
                ToolbarEntry::Item(I::Reader),
                ToolbarEntry::Item(I::Shields),
            ],
            right: vec![
                ToolbarEntry::Pill(vec![I::Print, I::Find]),
                ToolbarEntry::Item(I::CopyLink),
                ToolbarEntry::Item(I::TabOverview),
            ],
            always_show_downloads: false,
        };
        let s = State { items, ..state(false) };
        assert_eq!(s.overflow_order(), vec![I::Reader, I::Home, I::Print, I::Find, I::CopyLink]);
        let tiny = s.plan(500.0, 250.0);
        assert!(tiny.overflow.has(I::Reader), "{tiny:?}");
        assert!(tiny.right_blocks.contains(&Block::Single(I::TabOverview)), "the overview stays");
    }

    #[test]
    fn flexible_spaces_share_the_room_before_the_field() {
        let mut s = state(false);
        s.items.left = vec![
            ToolbarEntry::Item(I::FlexibleSpace),
            ToolbarEntry::Item(I::Reader),
            ToolbarEntry::Item(I::FlexibleSpace),
        ];
        let plan = s.plan(1440.0, 720.0);
        assert!((2.0 * plan.left_flex - (plan.field_x - plan.left)).abs() < 0.01, "{plan:?}");
    }

    #[test]
    fn bare_toolbars_keep_only_the_windows_controls() {
        let s = State { bare: true, items: Toolbar::default(), ..state(false) };
        let plan = s.plan(1440.0, 720.0);
        let cells: Vec<ToolbarItem> = plan
            .left_blocks
            .iter()
            .chain(&plan.right_blocks)
            .flat_map(|b| match b {
                Block::Pill { cells, .. } => cells.clone(),
                Block::Single(i) => vec![*i],
                _ => Vec::new(),
            })
            .collect();
        assert_eq!(cells, vec![I::Sidebar, I::Back, I::Forward, I::TabOverview]);
        assert!(!plan.overflow.any());
    }

    #[test]
    fn every_item_has_a_click_but_the_spaces() {
        for item in ToolbarItem::ALL {
            assert_eq!(click(item).is_none(), item.is_space(), "{item:?}");
        }
        let mut keys: Vec<_> = ToolbarItem::ALL.iter().map(|i| key(*i)).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), ToolbarItem::ALL.len());
    }

    /// A results page shows its search words in the idle field: built-in engines, the default
    /// engine and the user's own.
    #[test]
    fn results_pages_show_the_search_words() {
        let mut config = Config::default();
        config.preferences.search_engines.custom.push(axion_config::SearchEngine {
            name: "Wiki".into(),
            keyword: "@wiki".into(),
            url: "https://de.wikipedia.org/w/index.php?search=%s".into(),
        });
        let q = |u: &str| search_query(u, &config);
        assert_eq!(q("https://www.google.com/search?q=10%2B10").as_deref(), Some("10+10"));
        assert_eq!(q("https://duckduckgo.com/?q=10%2B10&ia=calculator").as_deref(), Some("10+10"));
        assert_eq!(q("https://de.wikipedia.org/w/index.php?search=Glas").as_deref(), Some("Glas"));
        assert_eq!(q("https://example.com/"), None);
    }

    /// ↑/↓ in the edited address field are not the field's: they reach the browser, which
    /// moves the suggestions' highlight (`Browser::address_key_pressed`); typing stays the
    /// field's.
    #[test]
    fn up_and_down_leave_the_field_for_the_suggestions() {
        use axion_kit::{FrameInfo, InputEvent, KitTheme};
        let mut ui: Ui<ScreenMsg> =
            Ui::new(KitTheme::from_config(&Config::default(), axion_config::Scheme::Light));
        let mut a = Address {
            url: "https://example.com/".into(),
            rows: vec![Row::plain(Kind::Search, Section::SearchSuggestions, "x", "https://s/?q=x")],
            ..Address::default()
        };
        let build = |ui: &mut Ui<ScreenMsg>, a: &mut Address| {
            ui.row("toolbar", |ui| {
                ui.row("content", |ui| address(ui, a, 600.0, None));
            });
        };
        let info = |t: f32| FrameInfo { viewport: [1000.0, 300.0], scale: 1.0, time: t };
        ui.frame(info(0.0), |ui| build(ui, &mut a));
        ui.set_focus(Some(Ui::<ScreenMsg>::key_for(ADDRESS)));
        ui.frame(info(0.1), |ui| build(ui, &mut a));
        assert_eq!(a.text, a.url, "editing starts with the page's address");
        let _ = ui.drain_unhandled_keys().count();
        for (key, pressed) in [("Down", true), ("Down", false)] {
            ui.push_input(InputEvent::Key { chord: key.parse().expect("chord"), pressed });
        }
        ui.push_input(InputEvent::Text("a".into()));
        ui.frame(info(0.2), |ui| build(ui, &mut a));
        let keys: Vec<_> = ui.drain_unhandled_keys().collect();
        assert_eq!(keys, vec!["Down".parse::<axion_config::Chord>().expect("chord")]);
        assert_eq!(a.text, "a", "typing replaced the selected address");
        assert!(ui.key_path(Ui::<ScreenMsg>::key_for("toolbar/content/address/suggestions")).is_some());
    }

    /// A mouse click on a suggestion row picks it: the press inside the panel keeps the field
    /// focused (the panel lies inside the field), so the rows are still there on release.
    #[test]
    fn a_click_on_a_suggestion_picks_it() {
        use axion_kit::{FrameInfo, InputEvent, KitTheme, PointerButton};
        let mut ui: Ui<ScreenMsg> =
            Ui::new(KitTheme::from_config(&Config::default(), axion_config::Scheme::Light));
        let row =
            |t: &str| Row::plain(Kind::Search, Section::SearchSuggestions, t, &format!("https://s/?q={t}"));
        let mut a = Address {
            url: "https://example.com/".into(),
            rows: vec![row("x"), row("y")],
            ..Address::default()
        };
        let build = |ui: &mut Ui<ScreenMsg>, a: &mut Address| {
            ui.row("toolbar", |ui| {
                ui.row("content", |ui| address(ui, a, 600.0, None));
            });
        };
        let info = |t: f32| FrameInfo { viewport: [1000.0, 300.0], scale: 1.0, time: t };
        let field = Ui::<ScreenMsg>::key_for(ADDRESS);
        ui.frame(info(0.0), |ui| build(ui, &mut a));
        ui.set_focus(Some(field));
        ui.frame(info(0.1), |ui| build(ui, &mut a));
        ui.frame(info(0.2), |ui| build(ui, &mut a));
        let _ = ui.drain_messages().count();
        let second = ui
            .rect_of(Ui::<ScreenMsg>::key_for("toolbar/content/address/suggestions").child(&("row", 1usize)))
            .expect("the second row is laid out");
        let at = [second.x + 0.5 * second.w, second.y + 0.5 * second.h];
        ui.push_input(InputEvent::PointerMoved(at));
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.frame(info(0.3), |ui| build(ui, &mut a));
        assert_eq!(ui.focused(), Some(field), "a press in the panel keeps the field focused");
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        ui.frame(info(0.4), |ui| build(ui, &mut a));
        let msgs: Vec<_> = ui.drain_messages().collect();
        assert!(
            msgs.iter().any(|m| matches!(m, ScreenMsg::Toolbar(Msg::Suggestion(1)))),
            "the click picks the second row: {msgs:?}"
        );
    }

    /// Moving the pointer over a suggestion row marks that row hovered (and fills it); the
    /// keyboard-highlighted row keeps the accent.
    #[test]
    fn hovering_row_n_marks_row_n_hovered() {
        assert_eq!(row_fill(false, false), None);
        assert_eq!(row_fill(false, true), Some(ColorRole::Fill2));
        assert_eq!(row_fill(true, true), Some(ColorRole::Accent));
        assert_eq!(row_fill(true, false), Some(ColorRole::Accent));
        use axion_kit::{FrameInfo, InputEvent, KitTheme};
        let config = Config::default();
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Dark));
        let row = |i: usize| {
            Row::plain(
                Kind::History,
                Section::History,
                &format!("Page {i}"),
                &format!("https://example.com/{i}"),
            )
        };
        let mut a = Address {
            url: "https://example.com/".into(),
            rows: vec![row(0), row(1), row(2)],
            ..Address::default()
        };
        let build = |ui: &mut Ui<ScreenMsg>, a: &mut Address| {
            ui.row("toolbar", |ui| {
                ui.row("content", |ui| address(ui, a, 600.0, None));
            });
        };
        let info = |t: f32| FrameInfo { viewport: [1000.0, 300.0], scale: 1.0, time: t };
        let field = Ui::<ScreenMsg>::key_for(ADDRESS);
        ui.frame(info(0.0), |ui| build(ui, &mut a));
        ui.set_focus(Some(field));
        ui.frame(info(0.1), |ui| build(ui, &mut a));
        ui.frame(info(0.2), |ui| build(ui, &mut a));
        let panel = Ui::<ScreenMsg>::key_for("toolbar/content/address/suggestions");
        for n in 0..3 {
            let rect = ui.rect_of(panel.child(&("row", n))).expect("row is laid out");
            ui.push_input(InputEvent::PointerMoved([rect.x + 0.5 * rect.w, rect.y + 0.5 * rect.h]));
            ui.frame(info(0.3 + n as f32), |ui| build(ui, &mut a));
            ui.frame(info(0.35 + n as f32), |ui| build(ui, &mut a));
            for m in 0..3 {
                let hovered =
                    ui.state(panel.child(&("row", m))).is_some_and(axion_kit::WidgetState::is_hovered);
                assert_eq!(hovered, m == n, "pointer over row {n}: row {m} hovered = {hovered}");
            }
        }
    }

    /// Private browsing in the light appearance: the chrome stays light (its labels and icons
    /// dark), only the address field is black glass with light text.
    #[test]
    fn a_private_field_is_dark_glass_in_a_light_toolbar() {
        use axion_kit::{FrameInfo, KitTheme, Prim};
        let config = Config::default();
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Light));
        let light_label = ui.theme().color(ColorRole::Label);
        let dark_label = KitTheme::from_config(&config, axion_config::Scheme::Dark).color(ColorRole::Label);
        assert_ne!(light_label, dark_label);
        let mut field = Address { url: "https://example.com/".into(), private: true, ..Address::default() };
        let build = |ui: &mut Ui<ScreenMsg>, a: &mut Address| {
            ui.row("toolbar", |ui| {
                ui.row("content", |ui| {
                    ui.label("Beside");
                    address(ui, a, 600.0, None);
                });
            });
        };
        let info = FrameInfo { viewport: [1000.0, 300.0], scale: 1.0, time: 0.0 };
        let colour = |ui: &Ui<ScreenMsg>, text: &str| {
            ui.draw_list().prims().find_map(|p| match p {
                Prim::Text { text: t, color, .. } if ui.draw_list().text(*t) == text => Some(*color),
                _ => None,
            })
        };
        ui.frame(info, |ui| build(ui, &mut field));
        assert_eq!(colour(&ui, "Beside"), Some(light_label), "the rest of the chrome is light");
        assert_eq!(
            colour(&ui, "example.com"),
            Some(dark_label),
            "the field's text is light on its black glass"
        );
        // The same field in a normal window follows the appearance.
        field.private = false;
        ui.frame(info, |ui| build(ui, &mut field));
        assert_eq!(colour(&ui, "example.com"), Some(light_label));
    }

    /// The switch between the separate and the compact tab bar runs on one spring: the address
    /// field's width and place move monotonically between the two layouts, the compact tabs
    /// grow in (or out) beside it, both ends are exactly the layouts at rest, and a reversal
    /// mid-flight turns around from where it is.
    #[test]
    fn the_style_switch_blends_field_and_tabs_on_one_spring() {
        use axion_kit::{FrameInfo, KitTheme};
        let config = Config::default();
        let l = &config.layout;
        let width = 1440.0;
        let base = State {
            slot: Some(Frame::new(0.0, 0.0, width, l.bar_height)),
            back: true,
            forward: true,
            extensions: true,
            metrics: Metrics {
                gap: l.capsule_gap,
                inset: l.margin,
                cell: l.toolbar_cell_width,
                lights_lead: l.traffic_light_center_x - l.traffic_light_size / 2.0,
                lights_end: l.traffic_light_center_x - l.traffic_light_size / 2.0
                    + 3.0 * l.traffic_light_size
                    + 2.0 * l.traffic_light_gap
                    + l.traffic_light_margin,
                lights_width: 3.0 * l.traffic_light_size + 2.0 * l.traffic_light_gap,
                lights_margin: l.traffic_light_margin,
                lights_right: false,
                lights_trail: 0.0,
                address_max: l.address_max_width,
                address_min: l.address_min_width,
                group_glyph: 0.5 * l.capsule_height,
                group_name_max: l.tab_group_name_max_width,
                capsule_height: l.capsule_height,
            },
            address: Address { url: "https://example.com/".into(), ..Address::default() },
            lights: true,
            sidebar_toggle: true,
            ..State::default()
        };
        let tabs = tab_bar::State {
            tabs: (0..4)
                .map(|i| tab_bar::Tab {
                    view: axion_engine::ViewId(i + 1),
                    index: i as usize,
                    title: format!("Tab {i}"),
                    favicon: None,
                    fallback: Icon::Globe,
                    active: i == 1,
                    pinned: false,
                    audio: None,
                    recording: None,
                    group: None,
                    group_color: None,
                })
                .collect(),
            metrics: tab_bar::Metrics {
                min: l.tab_min_width,
                icon: l.tab_icon_width.min(l.tab_min_width),
                pinned: l.pinned_tab_width,
                always_titles: false,
                compact_active: l.tab_width,
                compact_editing: l.compact_address_width,
                compact_max: f32::INFINITY,
            },
            ..tab_bar::State::default()
        };
        let window = WindowView {
            size: Vec2::new(width, 700.0),
            fullscreen: false,
            button_colors: axion_kit::controls::window_buttons::WindowButtonColors::from_config(
                &config.window,
            ),
        };
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Light));
        let mut t = 0.0;
        let mut frame = |ui: &mut Ui<ScreenMsg>, compact: bool| {
            t += 0.016;
            let mut st = State { compact, ..base.clone() };
            let info = FrameInfo { viewport: [width, 700.0], scale: 1.0, time: t };
            ui.frame(info, |ui| view(ui, &mut st, &tabs, &window));
            let field = rect_at(ui, ADDRESS).expect("the field");
            // The first compact tab after the field: its room is what the others have grown to.
            let others: f32 = ui
                .key_paths()
                .into_iter()
                .filter(|p| p.starts_with("toolbar/content/tabs-") && p.matches('/').count() == 3)
                .filter_map(|p| rect_at(ui, &p))
                .map(|r| r.w)
                .sum();
            (field, others)
        };
        // At rest, separate: the field is the centred one, no compact tabs.
        for _ in 0..4 {
            frame(&mut ui, false);
        }
        let (sep_field, sep_others) = frame(&mut ui, false);
        assert_eq!(sep_others, 0.0, "no compact tabs at rest");
        // Switch to compact: the field narrows monotonically, the tabs grow monotonically.
        let mut series = Vec::new();
        for _ in 0..80 {
            series.push(frame(&mut ui, true));
        }
        let (comp_field, comp_others) = *series.last().expect("frames");
        assert!(comp_others > 100.0, "the compact tabs are there at the end: {comp_others}");
        assert!(sep_field.w > comp_field.w, "the field narrows ({} to {})", sep_field.w, comp_field.w);
        assert!(
            series.windows(2).all(|w| w[1].0.w <= w[0].0.w + 0.01 && w[1].1 >= w[0].1 - 0.01),
            "field only narrows, tabs only grow: {:?}",
            series.iter().map(|(f, o)| (f.w.round(), o.round())).collect::<Vec<_>>()
        );
        assert!(
            series.iter().filter(|(f, _)| f.w > comp_field.w + 2.0 && f.w < sep_field.w - 2.0).count() >= 3,
            "it takes several frames, not a snap"
        );
        // The end is exactly a toolbar that was compact from the start.
        let mut fresh: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Light));
        let mut end = (comp_field, comp_others);
        for _ in 0..3 {
            end = frame(&mut fresh, true);
        }
        assert_eq!(end, (comp_field, comp_others), "exactly the compact layout at rest");
        // Back, reversed half way: it turns around from where it is, and ends exactly separate.
        let mut back = Vec::new();
        for _ in 0..80 {
            back.push(frame(&mut ui, false));
        }
        let (field, others) = *back.last().expect("frames");
        assert_eq!((field.w, others), (sep_field.w, 0.0), "exactly the separate layout at rest");
        let mut mid = Vec::new();
        for _ in 0..8 {
            mid.push(frame(&mut ui, true));
        }
        let turn = mid.last().expect("frames").0.w;
        assert!(turn < sep_field.w - 1.0 && turn > comp_field.w + 1.0, "in flight: {turn}");
        let mut after = Vec::new();
        for _ in 0..8 {
            after.push(frame(&mut ui, false));
        }
        // A spring keeps its velocity when it is retargeted: the first frame carries on about as
        // far as the last one went (no jump), then it turns around and widens again.
        let step = (mid[mid.len() - 1].0.w - mid[mid.len() - 2].0.w).abs();
        assert!(
            (after[0].0.w - turn).abs() <= 1.5 * step + 0.5,
            "the reversal does not jump: {} vs {turn} (a step is {step})",
            after[0].0.w
        );
        let low = after.iter().map(|a| a.0.w).fold(f32::MAX, f32::min);
        assert!(after[7].0.w > low + 0.5 && after[7].0.w > after[4].0.w, "and it widens again");
    }

    /// Reduce Motion: the layout changes at once; only the compact tabs cross-fade.
    #[test]
    fn reduce_motion_switches_the_layout_at_once() {
        use axion_kit::{FrameInfo, KitTheme};
        let mut config = Config::default();
        config.preferences.accessibility.reduce_motion = true;
        let l = &config.layout;
        let width = 1440.0;
        let st = State {
            slot: Some(Frame::new(0.0, 0.0, width, l.bar_height)),
            metrics: Metrics {
                gap: l.capsule_gap,
                inset: l.margin,
                cell: l.toolbar_cell_width,
                address_max: l.address_max_width,
                address_min: l.address_min_width,
                capsule_height: l.capsule_height,
                ..Metrics::default()
            },
            ..State::default()
        };
        let window = WindowView {
            size: Vec2::new(width, 700.0),
            fullscreen: false,
            button_colors: axion_kit::controls::window_buttons::WindowButtonColors::from_config(
                &config.window,
            ),
        };
        let tabs = tab_bar::State::default();
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Light));
        let frame = |ui: &mut Ui<ScreenMsg>, compact: bool, t: f32| {
            let mut st = State { compact, ..st.clone() };
            ui.frame(FrameInfo { viewport: [width, 700.0], scale: 1.0, time: t }, |ui| {
                view(ui, &mut st, &tabs, &window)
            });
            rect_at(ui, ADDRESS).expect("the field")
        };
        frame(&mut ui, false, 0.0);
        let sep = frame(&mut ui, false, 0.1);
        let first = frame(&mut ui, true, 0.2);
        assert_ne!(first.w, sep.w, "the field already has the compact layout on the next frame");
        assert_eq!(frame(&mut ui, true, 0.3), first, "and stays: nothing moves");
    }

    /// The toolbar as the kit lays it out in a slot `width` wide, from the default config.
    fn laid_out(width: f32, s: impl FnOnce(&mut State)) -> Ui<ScreenMsg> {
        use axion_kit::{FrameInfo, KitTheme};
        let config = Config::default();
        let l = &config.layout;
        let mut st = State {
            slot: Some(Frame::new(0.0, 0.0, width, l.bar_height)),
            back: true,
            forward: true,
            extensions: true,
            metrics: Metrics {
                gap: l.capsule_gap,
                inset: l.margin,
                cell: l.toolbar_cell_width,
                lights_lead: l.traffic_light_center_x - l.traffic_light_size / 2.0,
                lights_end: l.traffic_light_center_x - l.traffic_light_size / 2.0
                    + 3.0 * l.traffic_light_size
                    + 2.0 * l.traffic_light_gap
                    + l.traffic_light_margin,
                lights_width: 3.0 * l.traffic_light_size + 2.0 * l.traffic_light_gap,
                lights_margin: l.traffic_light_margin,
                lights_right: false,
                lights_trail: 0.0,
                address_max: l.address_max_width,
                address_min: l.address_min_width,
                group_glyph: 0.5 * l.capsule_height,
                group_name_max: l.tab_group_name_max_width,
                capsule_height: l.capsule_height,
            },
            address: Address { url: "https://www.youtube.com/".into(), ..Address::default() },
            ..State::default()
        };
        s(&mut st);
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Dark));
        let window = WindowView {
            size: Vec2::new(width, 700.0),
            fullscreen: false,
            button_colors: axion_kit::controls::window_buttons::WindowButtonColors::from_config(
                &config.window,
            ),
        };
        let tabs = tab_bar::State::default();
        let info = FrameInfo { viewport: [width + 400.0, 700.0], scale: 1.0, time: 0.0 };
        for t in [0.0, 0.1, 2.0] {
            let mut st = st.clone();
            ui.frame(FrameInfo { time: t, ..info }, |ui| view(ui, &mut st, &tabs, &window));
        }
        ui
    }

    fn rect_at(ui: &Ui<ScreenMsg>, path: &str) -> Option<axion_kit::Rect> {
        ui.rect_of(Ui::<ScreenMsg>::key_for(path))
            .filter(|_| ui.key_path(Ui::<ScreenMsg>::key_for(path)).is_some())
    }

    /// The toolbar's top-level items (path, rect) that take room, left to right.
    fn items(ui: &Ui<ScreenMsg>) -> Vec<(String, axion_kit::Rect)> {
        let mut items: Vec<_> = ui
            .key_paths()
            .into_iter()
            .filter(|p| p.matches('/').count() == 2 && p.starts_with("toolbar/content/"))
            .filter_map(|p| {
                let r = rect_at(ui, &p)?;
                (r.w > 0.0 && r.h > 0.0).then_some((p, r))
            })
            .collect();
        items.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
        items
    }

    /// At every width and with every button (window buttons, sidebar capsule, a tab group
    /// capsule, Home, Downloads, extensions), the kit lays the field out where the plan has
    /// it, at least `layout.address_min_width` wide; the buttons that do not fit went into
    /// "»" first; nothing overlaps or leaves the slot; everything is centred vertically.
    #[test]
    fn the_field_keeps_its_minimum_and_nothing_overlaps() {
        let config = Config::default();
        let l = &config.layout;
        let group =
            |name: &str| GroupButton { name: name.into(), color: None, icon: Icon::TabGroup, name_w: 0.0 };
        type Setup = fn(&mut State);
        let setups: [(&str, Setup); 6] = [
            ("plain, sidebar open", |_| {}),
            ("sidebar closed", |s| {
                s.lights = true;
                s.sidebar_toggle = true;
            }),
            ("closed with a group", |s| {
                s.lights = true;
                s.sidebar_toggle = true;
                s.has_groups = true;
            }),
            ("downloads and a group", |s| {
                s.downloads = Some(Some(0.5));
                s.has_groups = true;
            }),
            ("compact", |s| {
                s.lights = true;
                s.sidebar_toggle = true;
                s.compact = true;
            }),
            ("every optional item and indicator", |s| {
                s.lights = true;
                s.sidebar_toggle = true;
                s.has_groups = true;
                s.downloads = Some(Some(0.5));
                s.address.audio = Some(false);
                s.address.playlist = Some(false);
                s.address.translate = Some(false);
            }),
        ];
        for (name, setup) in setups {
            for width in [628.0, 728.0, 900.0, 1000.0, 1168.0, 1200.0, 1440.0] {
                let ui = laid_out(width, |s| {
                    setup(s);
                    if s.has_groups {
                        s.group = Some(group("A rather long group name"));
                    }
                });
                let case = format!("{name} at {width}");
                let field = rect_at(&ui, ADDRESS).unwrap_or_else(|| panic!("{case}: field"));
                // With the sidebar closed the slot is the window: below `layout.narrow_below`
                // (800) only the field can give way after everything else went into "»".
                let closed = rect_at(&ui, "toolbar/content/lights").is_some();
                if !closed || width >= 800.0 || name.starts_with("every") {
                    assert!(field.w >= l.address_min_width, "{case}: field {field:?}");
                }
                if name.starts_with("every") {
                    // The domain keeps room between the field's buttons and indicators.
                    let domain = rect_at(&ui, &format!("{ADDRESS}/centre"))
                        .unwrap_or_else(|| panic!("{case}: centre"));
                    assert!(domain.w >= 60.0, "{case}: the domain has {domain:?} in {field:?}");
                }
                let items = items(&ui);
                for pair in items.windows(2) {
                    let ((a, ra), (b, rb)) = (&pair[0], &pair[1]);
                    assert!(ra.x + ra.w <= rb.x + 0.01, "{case}: {a} {ra:?} overlaps {b} {rb:?}");
                }
                let (last, r) = items.last().expect("items");
                assert!(r.x + r.w <= width - l.margin + 0.01, "{case}: {last} leaves the slot");
                for (path, r) in &items {
                    assert_eq!(r.y + r.h / 2.0, l.bar_height / 2.0, "{case}: {path} centred");
                }
            }
        }
    }

    /// The plan matches what the kit lays out: with the sidebar closed and a tab group (no
    /// chevron in the sidebar capsule), the field is centred on the toolbar in a wide window.
    #[test]
    fn the_plan_matches_the_laid_out_row() {
        for groups in [false, true] {
            for width in [1000.0, 1200.0, 1440.0] {
                let ui = laid_out(width, |s| {
                    s.lights = true;
                    s.sidebar_toggle = true;
                    s.has_groups = groups;
                    if groups {
                        s.group = Some(GroupButton {
                            name: "9 Tabs".into(),
                            color: None,
                            icon: Icon::TabGroup,
                            name_w: 0.0,
                        });
                    }
                });
                let field = rect_at(&ui, ADDRESS).expect("field");
                let shields = rect_at(&ui, "toolbar/content/shields").expect("shields");
                let gap = Config::default().layout.capsule_gap;
                assert_eq!(
                    field.x - (shields.x + shields.w),
                    gap,
                    "Shields directly left ({groups}, {width})"
                );
                if width >= 1200.0 {
                    assert!(
                        (field.x + field.w / 2.0 - width / 2.0).abs() < 0.5,
                        "centred ({groups}, {width}): {field:?}"
                    );
                }
            }
        }
    }

    /// The sidebar closing and opening in a simulated frame loop (a spring-like slide of the
    /// slot's edge): the toggle's capsule grows and fades without a jump, the items after it
    /// and the field move by small steps, and the nodes keep their identity.
    #[test]
    fn the_sidebar_slide_moves_everything_continuously() {
        use axion_kit::{FrameInfo, KitTheme};
        let config = Config::default();
        let l = &config.layout;
        let width = 1440.0;
        let sidebar = l.sidebar_width;
        let first_left = l.traffic_light_center_x - l.traffic_light_size / 2.0;
        let lights_width = 3.0 * l.traffic_light_size + 2.0 * l.traffic_light_gap;
        let window = WindowView {
            size: Vec2::new(width, 700.0),
            fullscreen: false,
            button_colors: axion_kit::controls::window_buttons::WindowButtonColors::from_config(
                &config.window,
            ),
        };
        let tabs = tab_bar::State::default();
        let state = |reveal: f32, sidebar_in: bool| {
            let edge = sidebar * reveal;
            State {
                slot: Some(Frame::new(edge, 0.0, width - edge, l.bar_height)),
                back: true,
                forward: true,
                lights: reveal < 1.0 || !sidebar_in,
                sidebar_toggle: reveal < 1.0 || !sidebar_in,
                sidebar_reveal: reveal,
                sidebar_in,
                lights_in_sidebar: reveal > 0.0,
                metrics: Metrics {
                    gap: l.capsule_gap,
                    inset: l.margin,
                    cell: l.toolbar_cell_width,
                    lights_lead: (first_left - edge).max(0.0),
                    lights_end: first_left + lights_width + l.traffic_light_margin - edge,
                    lights_width,
                    lights_margin: l.traffic_light_margin,
                    lights_right: false,
                    lights_trail: 0.0,
                    address_max: l.address_max_width,
                    address_min: l.address_min_width,
                    group_glyph: 0.5 * l.capsule_height,
                    group_name_max: l.tab_group_name_max_width,
                    capsule_height: l.capsule_height,
                },
                address: Address { url: "https://example.com/".into(), ..Address::default() },
                ..State::default()
            }
        };
        let ease = |k: f32| k * k * (3.0 - 2.0 * k);
        for closing in [true, false] {
            let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Light));
            let mut t = 0.0;
            // (reveal, sidebar wanted in) of each frame; settled frames first.
            let (from, to) = if closing { (1.0_f32, 0.0_f32) } else { (0.0, 1.0) };
            let mut frames: Vec<(f32, bool)> = vec![(from, from > 0.5); 4];
            for n in 0..=32 {
                frames.push((from + (to - from) * ease(n as f32 / 32.0), to > 0.5));
            }
            frames.extend(vec![(to, to > 0.5); 40]);
            let mut series: Vec<[f32; 5]> = Vec::new();
            let mut fades: Vec<f32> = Vec::new();
            let mut identity: Vec<(bool, bool)> = Vec::new();
            for (reveal, sidebar_in) in frames {
                t += 0.016;
                let mut st = state(reveal, sidebar_in);
                let info = FrameInfo { viewport: [width, 700.0], scale: 1.0, time: t };
                ui.frame(info, |ui| view(ui, &mut st, &tabs, &window));
                let back = rect_at(&ui, "toolbar/content/nav/back").expect("back").x;
                let field = rect_at(&ui, ADDRESS).expect("the field");
                let side = rect_at(&ui, "toolbar/content/side");
                let fade = ui.state(Ui::<ScreenMsg>::key_for(CLUSTER_FADE)).map_or(0.0, |s| s.value.value());
                let look = ClusterLook::of(1.0 - reveal, fade, config.motion.sidebar_chrome_grow);
                fades.push(look.fade);
                series.push([back, field.x, field.w, side.map_or(0.0, |r| r.w), look.fade]);
                identity.push((side.is_some(), rect_at(&ui, "toolbar/content/nav").is_some()));
            }
            let name = if closing { "closing" } else { "opening" };
            // Nothing jumps from one frame to the next.
            for (i, w) in series.windows(2).enumerate() {
                for (what, limit, a, b) in [
                    ("back button", 14.0, w[0][0], w[1][0]),
                    ("field left edge", 14.0, w[0][1], w[1][1]),
                    ("field width", 20.0, w[0][2], w[1][2]),
                    ("toggle capsule width", 12.0, w[0][3], w[1][3]),
                    ("toggle capsule opacity", 0.35, w[0][4], w[1][4]),
                ] {
                    assert!((a - b).abs() <= limit, "{name}: the {what} jumps {} -> {} at frame {i}", a, b);
                }
            }
            // The capsule is not there while the sidebar is in place, whole when it is out, and it
            // starts and ends invisible or whole (no pop at either end).
            let (first, last) = (series[0], series[series.len() - 1]);
            let (closed, open) = if closing { (last, first) } else { (first, last) };
            assert!(open[3] == 0.0 && open[4] == 0.0, "{name}: nothing of it in place: {open:?}");
            assert!(
                closed[3] >= 2.0 * l.toolbar_cell_width - 0.5 && closed[4] == 1.0,
                "{name}: whole when out: {closed:?}"
            );
            assert!(
                fades.windows(2).any(|w| w[0] > 0.05 && w[0] < 0.95),
                "{name}: it takes several frames to fade"
            );
            // The nav pill keeps its node all along; the toggle's capsule exists from the first
            // frame of the slide to the last one of the fade (none at rest in place).
            assert!(identity.iter().all(|(_, nav)| *nav), "{name}: the nav pill is always there");
            let present: Vec<bool> = identity.iter().map(|(side, _)| *side).collect();
            let runs = present.windows(2).filter(|w| w[0] != w[1]).count();
            assert_eq!(runs, 1, "{name}: the capsule comes (or goes) once: {present:?}");
        }
    }

    #[test]
    fn centring_shifts_when_one_side_is_short() {
        // Symmetric room 2 × 100 < min 300: as close to the centre as the room allows.
        let (x, w) = centred(400.0, 900.0, 500.0, 640.0, 300.0);
        assert_eq!(w, 300.0);
        assert_eq!(x, 400.0);
        let (x, w) = centred(100.0, 900.0, 500.0, 640.0, 200.0);
        assert_eq!((x, w), (180.0, 640.0));
    }
}

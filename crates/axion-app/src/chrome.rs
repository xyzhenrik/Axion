//! The browser chrome, modelled on iPadOS 26 Safari:
//!
//! - a toolbar of three glass groups: navigation (sidebar toggle when the sidebar is closed,
//!   back, forward), one capsule holding all tabs as equal segments — the active tab is the
//!   light pill with close, Shields, address, reload and page menu — and actions (share, new
//!   tab, tab overview);
//! - a full-height sidebar: header buttons, the tab list, Private, and a "Saved" section with
//!   bookmarks, reading list and history; Now Playing and the account button sit at its
//!   bottom. Docked in wide windows, floating otherwise.

use axion_compositor::{Icon, IconWeight, Rect as Frame};
use axion_config::{Action, Color, Config, ControlsSide, SidebarMode, TabBarStyle};
use axion_i18n::{tr, tr_n};
use axion_physics::{Animated, Spring};
use axion_ui::taffy::prelude::*;
use axion_ui::{
    ActionId, Align, Background, CAPSULE, FlatRole, GlassLevel, Paint, TextStyle, Ui, UiEvent, Widget,
};
use glam::Vec2;

use axion_engine::ViewId;

use crate::favicons::{Favicons, favicon_node, favicon_or};
use crate::tabs::{Tab, Tabs};
use crate::url::display_host;
use crate::window_frame::{Light, LightColors, LightsState};

pub use crate::now_playing::NowPlaying;
use crate::now_playing::{Art, NowPlayingCard};

/// The dot on the account button that says an update is available (Apple's notification red).
const UPDATE_BADGE: Color = Color::rgb(0xFF3B30);
const UPDATE_BADGE_SIZE: f32 = 11.0;
/// How far the dot sticks out of the avatar's top right corner.
const UPDATE_BADGE_OVERHANG: f32 = 3.0;
/// The account button at the bottom of the sidebar, and its avatar.
const ACCOUNT_HEIGHT: f32 = 48.0;
const ACCOUNT_AVATAR: f32 = 30.0;
/// The separate tab bar's row of tabs, and its gap to the toolbar.
const TAB_STRIP_HEIGHT: f32 = 38.0;
/// Tint of the capsule under the tabs that aren't open.
const TAB_CAPSULE_TINT: f32 = 0.06;
const TAB_STRIP_GAP: f32 = 8.0;
/// Below this the F11 fullscreen transition counts as settled.
const PRESENTATION_SETTLED: f32 = 0.001;
/// The tab row counts as slid away (and is not drawn) below this share.
const STRIP_GONE: f32 = 0.01;
/// The tab close button's dot at rest: the label colour at this opacity.
const CLOSE_DOT_OPACITY: f32 = 0.85;
/// The loading line's distance from the address field's ends.
const PROGRESS_INSET: f32 = 16.0;
const ADDRESS_FAVICON: f32 = 18.0;
const DOWNLOAD_BAR_WIDTH: f32 = 18.0;
const PANEL_PROGRESS_HEIGHT: f32 = 4.0;
/// Extra height of a panel row with a progress bar.
const PANEL_PROGRESS_ROOM: f32 = 12.0;
/// Between two tabs (separate tab bar and compact capsule), and the strip's inner padding.
const TAB_GAP: f32 = 4.0;
const TAB_STRIP_PADDING: f32 = 4.0;
const TAB_CAPSULE_PADDING: f32 = 5.0;
/// The hairline between two tabs of the separate tab bar.
const TAB_SEPARATOR_HEIGHT: f32 = 18.0;
/// Its strength (label colour at this opacity, so it reads on light and dark chrome).
const TAB_SEPARATOR_ALPHA: f32 = 0.22;
/// The bookmarks bar under the toolbar (and the separate tab bar), its items and their gap.
const BOOKMARKS_BAR_HEIGHT: f32 = 34.0;
const BOOKMARK_ITEM_HEIGHT: f32 = 26.0;
const BOOKMARK_MAX_WIDTH: f32 = 180.0;
const BOOKMARK_GAP: f32 = 2.0;
const BOOKMARKS_BAR_PADDING: f32 = 5.0;
const BOOKMARK_FAVICON: f32 = 16.0;

/// The recording dot of a tab row (logical px).
const CAPTURE_DOT: f32 = 8.0;
/// The speaker of a playing or muted tab, and a tab group's markers (logical px).
const TAB_SPEAKER: f32 = 14.0;
const GROUP_MARKER_HEIGHT: f32 = 3.0;
/// The colour line's share of its tab's width.
const GROUP_MARKER_SHARE: f32 = 0.7;
const GROUP_BAR_WIDTH: f32 = 3.0;
const GROUP_BAR_INSET: f32 = 4.0;
const GROUP_BAR_MARGIN: f32 = 10.0;
const GROUP_HEADER_HEIGHT: f32 = 34.0;
const GROUP_DOT: f32 = 10.0;
const GROUP_CHIP_HEIGHT: f32 = 24.0;
const GROUP_CHIP_MAX_WIDTH: f32 = 140.0;

/// What a click in the chrome means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChromeAction {
    ToggleSidebar,
    Back,
    Forward,
    ReloadOrStop,
    Shield,
    EditAddress,
    PageMenu,
    Share,
    NewTab,
    Overview,
    ToggleTabsSection,
    ToggleSavedSection,
    Private,
    Bookmarks,
    ReadingList,
    History,
    ClosePanel,
    /// The speaker in the address field: mutes or unmutes the active tab.
    MuteTab,
    /// The recording indicator in the address field: what the tab records, with Stop.
    Capture,
    /// The zoom in the address field: resets the page to its default zoom.
    ZoomIndicator,
    /// The lock in the address field: the page info popover.
    PageInfo,
    /// The network chip in the address field: the route of this site, with a switch.
    Network,
    /// The Tor circuit of the page.
    Circuit,
    /// The Now Playing card: open its tab.
    NowPlaying,
    /// The bookmarks bar's chevron: the bookmarks that don't fit, as a menu.
    BookmarksOverflow,
    /// The toolbar's home button: opens the homepage.
    Home,
    /// A bookmark of the bookmarks bar (index into the bar's list).
    OpenBookmark(usize),
    NowPlayingToggle,
    NowPlayingPrevious,
    NowPlayingNext,
    SelectTab(usize),
    /// A tab of the other group (private while browsing normally, or the reverse): switches
    /// group and selects it.
    SelectOtherTab(usize),
    CloseTab(usize),
    /// An entry in the open bookmarks/history panel.
    OpenPanelItem(usize),
    /// The × of a panel entry (deletes it from history).
    DeletePanelItem(usize),
    /// The panel header's clear button ("Clear History…").
    ClearPanel,
    /// The sidebar's Downloads row.
    Downloads,
    /// The sidebar's Playlist row: opens the Playlist page.
    Playlist,
    /// The Playlist button in the address field: Add to Playlist (or what is saved).
    PlaylistButton,
    /// The Translate button in the address field.
    Translate,
    /// The toolbar's download button (opens the downloads popover).
    DownloadsButton,
    /// The toolbar's extensions button (opens the extensions popover).
    ExtensionsButton,
    /// The `k`th trailing button of panel entry `i` (a download's pause, open …).
    PanelButton(usize, usize),
    /// Opens the Passwords sheet.
    Passwords,
    /// The account button: opens the account menu.
    Account,
    /// The chevron of "N Tabs": collapses or expands the normal tabs' list.
    CollapseTabs,
    /// The chevron of "Private" (while unlocked): collapses or expands the private list.
    CollapsePrivate,
    /// The heading of the `i`th folding group (a history day) in the open panel.
    ToggleGroup(usize),
    /// The speaker of the `i`th tab of the shown list: mutes or unmutes it.
    MuteTabAt(usize),
    /// The speaker of the `i`th tab of the other list.
    MuteOtherTabAt(usize),
    /// A tab group's header or chip (by group id): folds or unfolds its tabs.
    ToggleTabGroup(u32),
    /// The window buttons (custom decorations): the red, yellow and green lights.
    WindowClose,
    WindowMinimize,
    WindowZoom,
}

/// The sidebar's sections that fold away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Tabs,
    Private,
    Saved,
}

/// Where tabs are shown, for dragging them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Surface {
    /// The sidebar's lists (both groups: drops can move a tab to the other group).
    Sidebar,
    /// The toolbar's tab capsule or the separate tab bar's row (the shown group only).
    Bar,
}

/// A tab as one of the chrome's draggable items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabItem {
    pub node: NodeId,
    pub view: ViewId,
    /// Its group (`true`: private).
    pub private: bool,
    /// Its index in that group.
    pub index: usize,
    pub surface: Surface,
    /// The tab group it belongs to.
    pub group: Option<u32>,
}

/// A tab row of the sidebar as laid out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SidebarRow {
    pub view: ViewId,
    pub frame: Frame,
    /// The tab's index in its list (rows of tabs folded away in a group are missing).
    pub index: usize,
    pub group: Option<u32>,
}

/// A tab group's header row as laid out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SidebarHeader {
    pub group: u32,
    pub frame: Frame,
    /// The index of the group's first tab.
    pub first: usize,
}

/// What the tab lists show, from the config (`tabs.*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabOptions {
    /// A speaker on tabs that play sound or are muted.
    pub audio_indicator: bool,
    /// Tab groups get a named chip in the tab bar (else only a colour marker).
    pub group_chips: bool,
}

impl Default for TabOptions {
    fn default() -> Self {
        Self { audio_indicator: true, group_chips: true }
    }
}

/// A tab's node taken out of the chrome by [`Chrome::detach_tab`].
#[derive(Clone, Copy, Debug)]
pub struct DetachedTab {
    pub surface: Surface,
    /// `None` for the compact bar's open segment (it stays; the tab looks like it).
    pub node: Option<NodeId>,
    /// Where it was drawn.
    pub frame: Frame,
}

/// How far beyond the tabs' row the pointer still keeps closed tabs' widths held (logical px).
const TAB_HOLD_MARGIN: f32 = 4.0;

/// The sidebar's lists as laid out when a drag starts (logical px): a drop's place is decided
/// against these, so the rows sliding aside don't move the targets.
#[derive(Clone, Debug, Default)]
pub struct SidebarLayout {
    /// The "Private" row, and each list's rows.
    pub private_header: Frame,
    pub normal: Vec<SidebarRow>,
    pub private: Vec<SidebarRow>,
    /// The tab groups' header rows (in the normal tabs' list).
    pub headers: Vec<SidebarHeader>,
    /// Whether the lists are shown (folded away, or private tabs locked).
    pub normal_open: bool,
    pub private_open: bool,
}

const SELECT_TAB_BASE: u32 = 1000;
const CLOSE_TAB_BASE: u32 = 2000;
const PANEL_ITEM_BASE: u32 = 7000;
const DELETE_PANEL_ITEM_BASE: u32 = 10_000;
const SELECT_OTHER_TAB_BASE: u32 = 12_000;
const PANEL_BUTTON_BASE: u32 = 13_000;
const BOOKMARK_BASE: u32 = 18_000;
const GROUP_BASE: u32 = 11_000;
const TAB_MUTE_BASE: u32 = 60_000;
const TAB_MUTE_OTHER_BASE: u32 = 61_000;
const TAB_GROUP_BASE: u32 = 100_000;
/// Trailing buttons a panel entry can have.
pub const PANEL_BUTTONS: usize = 4;

impl ChromeAction {
    const SIMPLE: [ChromeAction; 43] = [
        ChromeAction::ToggleSidebar,
        ChromeAction::Back,
        ChromeAction::Forward,
        ChromeAction::ReloadOrStop,
        ChromeAction::Shield,
        ChromeAction::EditAddress,
        ChromeAction::PageMenu,
        ChromeAction::Share,
        ChromeAction::NewTab,
        ChromeAction::Overview,
        ChromeAction::ToggleTabsSection,
        ChromeAction::ToggleSavedSection,
        ChromeAction::Private,
        ChromeAction::Bookmarks,
        ChromeAction::ReadingList,
        ChromeAction::History,
        ChromeAction::ClosePanel,
        ChromeAction::NowPlaying,
        ChromeAction::NowPlayingToggle,
        ChromeAction::NowPlayingPrevious,
        ChromeAction::NowPlayingNext,
        ChromeAction::MuteTab,
        ChromeAction::ClearPanel,
        ChromeAction::Downloads,
        ChromeAction::DownloadsButton,
        ChromeAction::ExtensionsButton,
        ChromeAction::Passwords,
        ChromeAction::Account,
        ChromeAction::CollapseTabs,
        ChromeAction::CollapsePrivate,
        ChromeAction::BookmarksOverflow,
        ChromeAction::Home,
        ChromeAction::Playlist,
        ChromeAction::PlaylistButton,
        ChromeAction::Capture,
        ChromeAction::Translate,
        ChromeAction::ZoomIndicator,
        ChromeAction::Network,
        ChromeAction::Circuit,
        ChromeAction::PageInfo,
        ChromeAction::WindowClose,
        ChromeAction::WindowMinimize,
        ChromeAction::WindowZoom,
    ];

    pub fn id(self) -> ActionId {
        ActionId(match self {
            ChromeAction::SelectTab(i) => SELECT_TAB_BASE + i as u32,
            ChromeAction::CloseTab(i) => CLOSE_TAB_BASE + i as u32,
            ChromeAction::SelectOtherTab(i) => SELECT_OTHER_TAB_BASE + i as u32,
            ChromeAction::OpenPanelItem(i) => PANEL_ITEM_BASE + i as u32,
            ChromeAction::DeletePanelItem(i) => DELETE_PANEL_ITEM_BASE + i as u32,
            ChromeAction::PanelButton(i, k) => PANEL_BUTTON_BASE + (i * PANEL_BUTTONS + k) as u32,
            ChromeAction::OpenBookmark(i) => BOOKMARK_BASE + i as u32,
            ChromeAction::ToggleGroup(i) => GROUP_BASE + i as u32,
            ChromeAction::MuteTabAt(i) => TAB_MUTE_BASE + i as u32,
            ChromeAction::MuteOtherTabAt(i) => TAB_MUTE_OTHER_BASE + i as u32,
            ChromeAction::ToggleTabGroup(g) => TAB_GROUP_BASE + g,
            simple => 1 + Self::SIMPLE.iter().position(|&a| a == simple).unwrap_or(0) as u32,
        })
    }

    pub fn from_id(id: ActionId) -> Option<Self> {
        match id.0 {
            n if (1..=Self::SIMPLE.len() as u32).contains(&n) => Some(Self::SIMPLE[n as usize - 1]),
            n if n >= TAB_GROUP_BASE => Some(ChromeAction::ToggleTabGroup(n - TAB_GROUP_BASE)),
            n if (TAB_MUTE_BASE..TAB_MUTE_BASE + 1000).contains(&n) => {
                Some(ChromeAction::MuteTabAt((n - TAB_MUTE_BASE) as usize))
            }
            n if (TAB_MUTE_OTHER_BASE..TAB_MUTE_OTHER_BASE + 1000).contains(&n) => {
                Some(ChromeAction::MuteOtherTabAt((n - TAB_MUTE_OTHER_BASE) as usize))
            }
            n if (GROUP_BASE..GROUP_BASE + 1000).contains(&n) => {
                Some(ChromeAction::ToggleGroup((n - GROUP_BASE) as usize))
            }
            n if (BOOKMARK_BASE..BOOKMARK_BASE + 1000).contains(&n) => {
                Some(ChromeAction::OpenBookmark((n - BOOKMARK_BASE) as usize))
            }
            n if (PANEL_BUTTON_BASE..PANEL_BUTTON_BASE + 1000 * PANEL_BUTTONS as u32).contains(&n) => {
                let k = (n - PANEL_BUTTON_BASE) as usize;
                Some(ChromeAction::PanelButton(k / PANEL_BUTTONS, k % PANEL_BUTTONS))
            }
            n if (SELECT_OTHER_TAB_BASE..SELECT_OTHER_TAB_BASE + 1000).contains(&n) => {
                Some(ChromeAction::SelectOtherTab((n - SELECT_OTHER_TAB_BASE) as usize))
            }
            n if (DELETE_PANEL_ITEM_BASE..DELETE_PANEL_ITEM_BASE + 1000).contains(&n) => {
                Some(ChromeAction::DeletePanelItem((n - DELETE_PANEL_ITEM_BASE) as usize))
            }
            n if (PANEL_ITEM_BASE..PANEL_ITEM_BASE + 1000).contains(&n) => {
                Some(ChromeAction::OpenPanelItem((n - PANEL_ITEM_BASE) as usize))
            }
            n if (SELECT_TAB_BASE..CLOSE_TAB_BASE).contains(&n) => {
                Some(ChromeAction::SelectTab((n - SELECT_TAB_BASE) as usize))
            }
            n if (CLOSE_TAB_BASE..CLOSE_TAB_BASE + 1000).contains(&n) => {
                Some(ChromeAction::CloseTab((n - CLOSE_TAB_BASE) as usize))
            }
            _ => None,
        }
    }
}

/// One row of a sidebar panel.
#[derive(Default)]
pub struct PanelItem {
    pub title: String,
    pub url: String,
    /// Second line (host, or when it was visited).
    pub detail: String,
    /// A heading shown above this row (e.g. the day in history).
    pub section: Option<String>,
    /// The row has a × that sends [`ChromeAction::DeletePanelItem`].
    pub deletable: bool,
    /// Shown instead of the URL's favicon (a download's file).
    pub icon: Option<Icon>,
    /// With `icon`: the URL's site icon comes first, `icon` is only the fallback for a site that
    /// has none (a download's source site).
    pub site_icon: bool,
    /// A progress bar under the detail (0–1; a download's).
    pub progress: Option<f32>,
    /// Trailing buttons, sending [`ChromeAction::PanelButton`] (at most [`PANEL_BUTTONS`]).
    pub buttons: Vec<Icon>,
}

impl PanelItem {
    /// The fields that decide a row's icon, for a copy with another `icon`.
    pub fn clone_shallow(&self) -> PanelItem {
        PanelItem {
            url: self.url.clone(),
            site_icon: self.site_icon,
            icon: self.icon,
            ..PanelItem::default()
        }
    }
}

/// The icon at the start of a panel row (sidebar list or sheet): the file's glyph, the site's
/// favicon, or a favicon that falls back to the glyph. Returns whether it is the site's icon.
pub fn panel_row_icon(ui: &mut Ui, parent: NodeId, item: &PanelItem, side: f32, favicons: &Favicons) -> bool {
    match item.icon {
        Some(icon) if item.site_icon => {
            let found = favicons.get(&item.url).is_some();
            favicon_or(ui, parent, &item.url, side, favicons, icon);
            found
        }
        Some(icon) => {
            ui.add(parent, Widget::icon(icon, side + 2.0).with_paint(Paint::Accent), Style::default());
            false
        }
        None => {
            favicon_node(ui, parent, &item.url, side, favicons);
            favicons.get(&item.url).is_some()
        }
    }
}

/// A folding group of panel rows (a history day): its heading's chevron, and the clipped
/// container whose height springs between 0 and `full`.
struct PanelGroup {
    label: String,
    chevron: NodeId,
    content: NodeId,
    /// 0 (folded) to 1 (open).
    open: Animated<f32>,
    /// The rows' height when open (logical px).
    full: f32,
}

/// Rotation of a folded group's chevron (degrees; it points down when open).
const FOLDED_CHEVRON: f32 = -90.0;

/// The three layouts from the design's responsive boards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Sidebar docked beside the page.
    Wide,
    /// Sidebar floats over the page.
    Regular,
    /// Only the active tab is shown in the toolbar.
    Narrow,
}

/// Gap between the toolbar's glass groups (wide enough that they don't flow together at rest).
const GROUP_GAP: f32 = 14.0;
const BUTTON: f32 = 38.0;
const SIDEBAR_BUTTON: f32 = 48.0;
const SEGMENT_HEIGHT: f32 = 36.0;
/// The toolbar's capsules (navigation, tabs, actions).
const BAR_CAPSULE: f32 = 46.0;
const ROW_HEIGHT: f32 = 42.0;
/// The active tab's segment grows this much more than the others and never gets narrower
/// than its minimum, so the address stays readable with many tabs.
const ACTIVE_SEGMENT_GROW: f32 = 1.5;
const ACTIVE_SEGMENT_MIN: f32 = 300.0;
const PANEL_SEARCH_HEIGHT: f32 = 36.0;
const PANEL_ROW_HEIGHT: f32 = 52.0;
/// Extra distance the sidebar slides past the window edge, so its shadow leaves too.
const SLIDE_OVERSHOOT: f32 = 24.0;
const SLIDE_SETTLED: f32 = 0.3;
/// Indentation of tab rows under "N Tabs".
const TAB_INDENT: f32 = 10.0;
/// A tab row's close button: a small dot beside the favicon (its slot is kept on every row so
/// titles line up).
const ROW_CLOSE_SLOT: f32 = 20.0;
const ROW_CLOSE_DOT: f32 = 16.0;
const ROW_FAVICON: f32 = 20.0;
/// The chevron buttons of "N Tabs" and "Private".
const CHEVRON_BUTTON: f32 = 28.0;

/// One row of the three window buttons (lights): in the toolbar's left end, its right end, or
/// the sidebar's header. Only one of them is shown at a time (see `Chrome::apply_layout`).
struct LightSet {
    group: NodeId,
    discs: [NodeId; 3],
    /// The flat disc inside each ring (the `discs` node itself is the ring).
    inners: [NodeId; 3],
    glyphs: [NodeId; 3],
}

pub struct Chrome {
    /// The sidebar's top row (window buttons, sidebar toggle).
    sidebar_header: NodeId,
    /// The window buttons: left end of the toolbar, right end of the toolbar, sidebar header.
    lights: [LightSet; 3],
    lights_state: LightsState,
    /// Their colours and ring width as last drawn (`window.light_*`, `layout.traffic_light_ring`).
    lights_look: (LightColors, f32),
    /// Their size, glyph share, capsule padding and hover growth as last laid out.
    lights_geometry: (f32, f32, f32, f32),
    /// The layout config the lights are sized from (hover growth is applied per frame).
    lights_layout: axion_config::Layout,
    /// The look of the lights is drawn again (a set was shown, or the layout changed).
    lights_dirty: bool,
    /// How much of the toolbar's left end the lights take (0 while elsewhere).
    bar_lights_inset: f32,
    /// Flat mode: the one surface the toolbar rows lie on (and its bottom rule).
    toolbar_band: NodeId,
    account: NodeId,
    account_avatar: NodeId,
    account_initials: NodeId,
    /// The profile picture over the initials (hidden without one).
    account_picture: NodeId,
    /// A dot on the avatar while an update is available.
    update_badge: NodeId,
    account_name: NodeId,
    now_playing: NowPlayingCard,
    mode: Mode,
    docked: bool,
    /// Sidebar shown while docked (remembered across resizes).
    docked_open: bool,
    /// Floating sidebar shown (narrower windows); closes when the page is used.
    overlay_open: bool,
    page_fullscreen: bool,
    tabs_section_open: bool,
    saved_section_open: bool,

    sidebar: NodeId,
    /// Horizontal offset of the sidebar (0 = in place), animated.
    slide: Animated<f32>,
    private_row: NodeId,
    private_lock: NodeId,
    /// The chevron of "Private", shown instead of the lock while private tabs are unlocked.
    private_chevron: NodeId,
    private_chevron_icon: NodeId,
    private_section_open: bool,
    /// The tab rows of the sidebar and the bar, as built by `sync_tabs`.
    items: Vec<TabItem>,
    tab_options: TabOptions,
    /// The tab groups' headers (sidebar) and chips (bar), as built by `sync_tabs`: group, node,
    /// index of its first tab, whether it is a sidebar header.
    group_nodes: Vec<(u32, NodeId, usize, bool)>,
    /// The colour lines under the bar's grouped tabs and the tabs they belong to.
    group_markers: Vec<(NodeId, NodeId)>,
    /// The row under the pointer, lit with a glass highlight (`update_hover`).
    hovered_row: Option<NodeId>,
    /// The tab close button the pointer is on (its dot is lit red), see `update_hover`.
    hovered_close: Option<NodeId>,
    /// `appearance.destructive`.
    destructive: Color,
    /// Private tabs are the current group (listed under "Private" instead of "N Tabs").
    private_mode: bool,
    /// How many normal tabs there are while private tabs are shown.
    normal_count: usize,
    locked: bool,
    /// Private tab titles are hidden (a lock is set and locked), in either mode.
    private_hidden: bool,
    sections: NodeId,
    sections_viewport: NodeId,
    sections_scroll: f32,
    panel: NodeId,
    panel_title: NodeId,
    /// The panel header's clear button and its label ("Clear History…").
    panel_clear: NodeId,
    panel_clear_label: NodeId,
    panel_viewport: NodeId,
    /// The search row above the list (bookmarks, history, reading list) and its field.
    panel_search: NodeId,
    panel_search_field: NodeId,
    /// Shown when the list is empty ("Nothing here yet", or that nothing matched the search).
    panel_empty: String,
    panel_scroll: f32,
    panel_list: NodeId,
    /// The open panel's folding groups (history days), if its rows are grouped that way.
    panel_groups: Vec<PanelGroup>,
    /// Whether the next `show_panel` makes its sections foldable, and whether the days other
    /// than today start folded (see [`Self::set_panel_groups`]).
    panel_foldable: Option<bool>,
    /// Groups the user opened or folded in this panel session, by heading.
    panel_group_state: std::collections::HashMap<String, bool>,
    group_spring: Spring,
    tab_group_label: NodeId,
    tab_group_chevron: NodeId,
    /// The current group's tabs, under its row.
    sidebar_tabs: NodeId,
    /// The other group's tabs, under its row (normal tabs under "N Tabs" in private browsing).
    sidebar_other: NodeId,
    saved_chevron: NodeId,
    saved_list: NodeId,

    bar: NodeId,
    bar_sidebar_button: NodeId,
    back: NodeId,
    new_tab: NodeId,
    forward: NodeId,
    home_button: NodeId,
    tab_capsule: NodeId,
    /// Where the address segment goes with the separate tab bar.
    address_slot: NodeId,
    /// The separate tab bar's row of tabs.
    tab_strip: NodeId,
    tab_bar: TabBarStyle,
    /// The separate tab row is shown (1) or slid away (0), animated: it is away while one
    /// lone tab is open (`layout.hide_single_tab_bar`).
    strip_k: Animated<f32>,
    /// `strip_k` has been given its first target (the first one is taken at once).
    strip_placed: bool,
    /// Exactly one tab is open and it is neither pinned nor in a group (see `sync_tabs`).
    lone_tab: bool,
    /// `layout.hide_single_tab_bar`.
    hide_lone_tab: bool,
    /// Whole-page fullscreen (F11): all of the chrome gives way to the page …
    presentation: bool,
    /// … animated 0 (chrome shown) → 1 (only the page).
    presentation_k: Animated<f32>,
    /// The bar's resting top inset (logical px), for the fullscreen transition.
    bar_top: f32,
    /// `layout.address_max_width`: the widest the separate bar's address field gets.
    address_max: f32,
    /// The separate tab row's and the bookmarks bar's resting top insets (logical px).
    strip_top: f32,
    bookmarks_top: f32,
    /// F11 fullscreen: the pointer at the window's top edge brings the bars back over the
    /// page for a while (`layout.fullscreen_reveal_chrome`) …
    revealed: bool,
    /// … animated 0 (hidden) → 1 (shown). The page keeps its size meanwhile.
    reveal_k: Animated<f32>,
    /// The active tab's segment; persistent so typing survives tab-list rebuilds.
    address: NodeId,
    address_close: NodeId,
    address_label: NodeId,
    pub address_field: NodeId,
    reload_icon: NodeId,
    page_menu: NodeId,
    /// The page menu button of the actions group: in the compact tab bar the open segment is
    /// only as wide as the other tabs, so the menu lives here instead of in the segment.
    page_menu_bar: NodeId,
    shield: NodeId,
    share: NodeId,
    /// The extensions button (left of share) and whether it is wanted at all
    /// (`extensions.enabled`).
    extensions: NodeId,
    extensions_shown: bool,
    /// `layout.hidden_toolbar_buttons` as of the last layout.
    hidden_buttons: Vec<String>,
    shield_glyph: NodeId,
    address_favicon: NodeId,
    /// While typing a new address: `Some(url)` whose icon to show (`None` inside = globe).
    address_icon_override: Option<Option<String>>,
    audio_button: NodeId,
    audio_icon: NodeId,
    /// The recording indicator (microphone, camera, screen) and its glyph.
    capture_button: NodeId,
    capture_icon: NodeId,
    /// The active tab records (the indicator wants to be shown).
    capture_wanted: bool,
    /// Whether the speaker / Playlist button want to be shown (the squeezed compact segment
    /// may still hide them, see `apply_address_fit`).
    audio_wanted: bool,
    playlist_wanted: bool,
    translate_wanted: bool,
    /// The network chip's state (`None`: hidden).
    network_wanted: Option<crate::network::ChipState>,
    /// The network chip in the address field, and its glyph.
    network_button: NodeId,
    circuit_button: NodeId,
    circuit_wanted: bool,
    /// The lock in front of the address (page info), its glyph and whether the page has one.
    page_info_button: NodeId,
    page_info_icon: NodeId,
    page_info_wanted: bool,
    network_icon: NodeId,
    /// "Session" next to the glyph while a session route is on (hidden otherwise).
    network_label: NodeId,
    /// The zoom indicator: its button and label, and the text it wants (`None`: hidden).
    zoom_button: NodeId,
    zoom_label: NodeId,
    zoom_wanted: Option<String>,
    /// The address is being edited (the compact segment expands).
    editing: bool,
    /// The Playlist button in the address field, and its glyph.
    playlist_button: NodeId,
    playlist_icon: NodeId,
    /// The Translate button in the address field, and its glyph.
    translate_button: NodeId,
    translate_icon: NodeId,
    /// The toolbar's right group (Share, New Tab, Overview …).
    actions: NodeId,
    /// The Playlist page is up: the toolbar shows only the sidebar button.
    playlist_page: bool,
    /// The sidebar's Playlist row, which holds the selection highlight while the page is up.
    playlist_row: Option<NodeId>,
    progress: NodeId,
    /// Inactive tab segments, rebuilt by `sync_tabs`.
    pills: Vec<NodeId>,
    overview: NodeId,
    tab_count: NodeId,
    tab_count_label: NodeId,
    /// The toolbar's download button, its progress bar and the bar's fill.
    downloads: NodeId,
    download_track: NodeId,
    download_fill: NodeId,
    /// What the download button last showed (visible, progress in %).
    download_state: Option<(bool, Option<u8>)>,
    tab_widths: TabWidths,
    bookmarks: BookmarkRow,
    /// Toolbar parts that stay hidden while locked private browsing is shown (only the sidebar
    /// button and the overview button remain).
    lock_hidden: Vec<NodeId>,
    /// The glass group of the toolbar's left buttons (empty while locked with the sidebar open).
    nav: NodeId,
    /// The window size of the last `apply_layout`.
    window: Vec2,
}

/// Tab segment widths: every tab of the bar is equally wide (the preferred width, shrinking
/// equally when they don't all fit), and changes spring there.
struct TabWidths {
    /// Segments that follow the shared width (not the compact address segment), and whether
    /// each is pinned (pinned tabs have their own, fixed width).
    pills: Vec<(NodeId, bool)>,
    width: Animated<f32>,
    /// The open segment's width in the compact bar (equal to `width` at rest; wider while the
    /// address is edited).
    address_width: Animated<f32>,
    /// Compact bar: the widest a segment gets (infinite = fill), and the editing width.
    compact_max: f32,
    editing_width: f32,
    /// What the open segment last applied: its width and the parts it showed.
    address_applied: f32,
    address_fit: Option<(AddressFit, bool, bool)>,
    /// The width was set once (the first one snaps instead of springing from nothing).
    ready: bool,
    applied: f32,
    preferred: f32,
    /// Below this width the tabs show their favicon only.
    min: f32,
    /// The narrowest a tab gets (favicon only).
    floor: f32,
    /// Configured width of a pinned tab (0: a square as high as the row).
    pinned: f32,
    /// What hides when the tabs are icon-only: titles and close buttons of the unpinned tabs.
    hideable: Vec<NodeId>,
    /// The tabs currently show their titles.
    labels_shown: bool,
    reduce_motion: bool,
    /// The separate tab bar's tabs: (segment, the hairline before it, active).
    separators: Vec<(NodeId, Option<NodeId>, bool)>,
    /// The hovered node the hairlines were last shown for (`None`: not yet).
    separator_hover: Option<Option<NodeId>>,
    /// Where the separate tab bar may lie (left edge, width; logical px): it is only as wide
    /// as its tabs, centred in this span.
    strip_area: (f32, f32),
    /// The strip's applied left edge and width.
    strip_applied: (f32, f32),
    /// A tab was closed with the pointer in the bar: the width the tabs had then, which they
    /// keep until the pointer leaves (`tabs.keep_width_while_closing`), and the separate
    /// bar's width then.
    hold: Option<f32>,
    hold_strip: f32,
    /// How much wider than its tabs the separate bar is held (it springs back to 0 once the
    /// hold ends).
    strip_extra: Animated<f32>,
}

/// The bookmarks bar: favicons and titles on a glass capsule, what doesn't fit behind a
/// chevron.
struct BookmarkRow {
    bar: NodeId,
    list: NodeId,
    more: NodeId,
    hint: NodeId,
    items: Vec<NodeId>,
    /// The items' natural widths, measured after they were built (`None` until then).
    widths: Option<Vec<f32>>,
    /// How many items fit (the rest are in the chevron's menu).
    fit: usize,
    /// What the items were built from (url, title, has a favicon), to rebuild only on change.
    signature: Vec<(String, String, bool)>,
    shown: bool,
    /// Where the bar lies (left edge, width; logical px).
    area: (f32, f32),
    /// The bar's applied left edge and width.
    applied: (f32, f32),
}

/// The width each of `count` equally wide tabs gets in `available` px (gaps between them
/// included): `preferred`, or less when they don't fit, but never under `floor`.
pub fn equal_tab_width(available: f32, count: usize, gap: f32, preferred: f32, floor: f32) -> f32 {
    if count == 0 {
        return preferred.max(floor);
    }
    let share = (available - gap * (count - 1) as f32) / count as f32;
    share.min(preferred).max(floor)
}

/// The tabs' sizes in a row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TabSizes {
    /// The one width every unpinned tab gets.
    pub flexible: f32,
    /// The one width every pinned tab gets.
    pub pinned: f32,
}

/// Margins `(left, right)` that make an item in the span `[left, right]` (the room between the
/// toolbar's button groups) centred on `centre`: its width is `min(max, 2 x the shorter distance
/// from the centre to the span's edges)`, so it shrinks symmetrically and never overlaps a
/// group. With no room it collapses at the span's nearer edge.
fn centred_margins(left: f32, right: f32, centre: f32, max: f32) -> (f32, f32) {
    let room = (2.0 * (centre - left).min(right - centre)).max(0.0);
    let width = room.min(max.max(0.0));
    let ml = (centre - width / 2.0 - left).max(0.0);
    let mr = (right - centre - width / 2.0).max(0.0);
    (ml, mr)
}

/// Distributes `span` px (a row's inner width, minus the compact bar's address segment) over
/// `pinned` pinned and `flexible` unpinned tabs `gap` apart. Pinned tabs keep `pinned_width`;
/// every unpinned one gets the same width: `preferred`, shrinking together when the rest
/// doesn't fit, down to `floor`. The active tab (the compact bar's address segment) is not
/// part of `flexible`.
pub fn distribute_tab_widths(
    span: f32,
    pinned: usize,
    flexible: usize,
    gap: f32,
    preferred: f32,
    floor: f32,
    pinned_width: f32,
) -> TabSizes {
    let taken = pinned as f32 * (pinned_width + gap);
    let flexible = equal_tab_width(span - taken, flexible, gap, preferred, floor);
    TabSizes { flexible, pinned: pinned_width }
}

/// The compact bar's tab widths: every tab, the open one included, is equally wide at rest;
/// while the address is edited the open one grows to `editing` and the others shrink equally.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompactSizes {
    /// The open tab's segment (it hosts the address).
    pub active: f32,
    /// Every other unpinned tab.
    pub others: f32,
    /// Every pinned tab.
    pub pinned: f32,
}

/// Distributes `span` px over `pinned` pinned tabs, `others` unpinned ones and the open tab
/// (`gap` apart). At rest all unpinned tabs share one width (`preferred` at most, `floor` at
/// least). With `editing` (`Some(wanted width)`) the open tab takes `wanted` (never less than
/// its resting width, never so much that the others fall under `floor`) and the others share
/// what is left, equally.
#[allow(clippy::too_many_arguments)] // The same inputs as `distribute_tab_widths`, plus the editing width.
pub fn distribute_compact_widths(
    span: f32,
    pinned: usize,
    others: usize,
    gap: f32,
    preferred: f32,
    floor: f32,
    pinned_width: f32,
    editing: Option<f32>,
) -> CompactSizes {
    let rest = distribute_tab_widths(span, pinned, others + 1, gap, preferred, floor, pinned_width);
    let at_rest = CompactSizes { active: rest.flexible, others: rest.flexible, pinned: pinned_width };
    let Some(wanted) = editing else { return at_rest };
    let room = span - pinned as f32 * (pinned_width + gap);
    let k = others as f32;
    let most = room - k * (floor + gap);
    let active = wanted.min(most).max(rest.flexible);
    if others == 0 {
        return CompactSizes { active, ..at_rest };
    }
    let share = ((room - active - k * gap) / k).clamp(floor, rest.flexible.max(floor));
    CompactSizes { active, others: share, pinned: pinned_width }
}

/// Which parts of the open segment fit at a given width (the compact bar's address field is
/// only as wide as a tab). Dropped from the right: the close button first, then reload, then
/// the shield, then the host text; the site's icon always stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddressFit {
    pub close: bool,
    pub shield: bool,
    pub reload: bool,
    pub text: bool,
    /// Room for the speaker and Playlist buttons too.
    pub extras: bool,
}

impl AddressFit {
    pub const ALL: Self = Self { close: true, shield: true, reload: true, text: true, extras: true };
}

/// Padding and gap of the open segment, and the smallest useful text width.
const ADDRESS_PAD: f32 = 6.0;
const ADDRESS_GAP: f32 = 4.0;
const ADDRESS_TEXT_MIN: f32 = 56.0;
/// Space the speaker and Playlist buttons need beside the rest.
const ADDRESS_EXTRAS_ROOM: f32 = 60.0 + 2.0 * ADDRESS_GAP;

pub fn address_fit(width: f32) -> AddressFit {
    let mut used = 2.0 * ADDRESS_PAD + ADDRESS_FAVICON;
    let mut fits = [false; 4];
    for (slot, w) in fits.iter_mut().zip([ADDRESS_TEXT_MIN, 30.0, 34.0, 32.0]) {
        let next = used + ADDRESS_GAP + w;
        if next > width {
            break;
        }
        used = next;
        *slot = true;
    }
    let [text, shield, reload, close] = fits;
    AddressFit { close, shield, reload, text, extras: close && used + ADDRESS_EXTRAS_ROOM <= width }
}

/// How many of the bookmarks bar's items (natural `widths`, `gap` apart) fit into `available`
/// px; when not all do, room for the chevron (`more` px) is kept.
pub fn bookmarks_that_fit(widths: &[f32], gap: f32, available: f32, more: f32) -> usize {
    let total: f32 = widths.iter().sum::<f32>() + gap * widths.len().saturating_sub(1) as f32;
    if total <= available {
        return widths.len();
    }
    let room = available - more - gap;
    let mut used = 0.0;
    for (i, w) in widths.iter().enumerate() {
        used += w + if i > 0 { gap } else { 0.0 };
        if used > room {
            return i;
        }
    }
    widths.len()
}

/// One tab open, neither pinned nor in a tab group: the separate tab row has nothing to show
/// that the address field doesn't (`layout.hide_single_tab_bar`).
fn lone_tab(tabs: &Tabs) -> bool {
    matches!(tabs.all(), [tab] if !tab.pinned && tab.group.is_none())
}

/// What decides whether the toolbar area's rows are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarsState {
    /// The separate tab bar (tabs in a row of their own).
    pub separate: bool,
    /// The bookmarks bar is wanted (`layout.bookmarks_bar` for this page).
    pub bookmarks: bool,
    /// Locked private browsing or the Playlist page: no address, tab row or bookmarks.
    pub bare: bool,
    /// A page element (video) is fullscreen.
    pub page_fullscreen: bool,
    /// F11 fullscreen has moved the bars out of sight and they aren't revealed.
    pub gone: bool,
}

/// Which of the toolbar area's rows are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarsShown {
    pub bar: bool,
    pub tab_strip: bool,
    pub bookmarks: bool,
}

/// The toolbar, tab row and bookmarks bar shown for `s`: none of them in either fullscreen
/// (a video's, or F11 once the transition has moved them away; revealed by the pointer at
/// the top edge they come back); the tab row and bookmarks bar never while bare.
pub fn bars_shown(s: BarsState) -> BarsShown {
    let out = s.page_fullscreen || s.gone;
    BarsShown {
        bar: !out,
        tab_strip: s.separate && !s.bare && !out,
        bookmarks: s.bookmarks && !s.bare && !out,
    }
}

/// The spring the chrome's own transitions move on (sidebar slide, F11): the smooth motion,
/// critically damped in flat mode, quick and plain with Reduce Motion.
fn chrome_spring(config: &Config) -> Spring {
    let motion = &config.motion;
    if config.glass.reduce_motion {
        Spring::new(0.2, 1.0)
    } else {
        Spring::new(motion.smooth.response * motion.speed, config.glass.damping(motion.smooth.damping))
    }
}

/// A 0–1 transition's value, exactly its target once settled (a fullscreen page is edge to
/// edge with square corners, not a hair off).
fn settled_value(k: &Animated<f32>) -> f32 {
    if k.is_settled(PRESENTATION_SETTLED) { k.target } else { k.value.clamp(0.0, 1.0) }
}

fn square(side: f32) -> Size<Dimension> {
    Size { width: length(side), height: length(side) }
}

fn row(gap: f32) -> Style {
    Style {
        display: Display::Flex,
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::CENTER,
        gap: Size { width: length(gap), height: length(0.0) },
        flex_shrink: 0.0,
        ..Default::default()
    }
}

fn column(gap: f32) -> Style {
    Style {
        flex_direction: FlexDirection::Column,
        gap: Size { width: length(0.0), height: length(gap) },
        ..Default::default()
    }
}

fn padding(left: f32, right: f32, top: f32, bottom: f32) -> Rect<LengthPercentage> {
    Rect { left: length(left), right: length(right), top: length(top), bottom: length(bottom) }
}

fn shrinking_label() -> Style {
    Style {
        flex_grow: 1.0,
        flex_shrink: 1.0,
        min_size: Size { width: length(0.0), height: auto() },
        ..Default::default()
    }
}

/// The sizes of one window button while it is `grown` times its resting size (the one under the
/// pointer grows a little): the disc, the flat colour inside its ring, the glyph's box and the
/// negative margin that keeps the growth out of the layout (the neighbours stay put).
struct LightMetrics {
    disc: f32,
    inner: f32,
    glyph: f32,
    margin: f32,
}

fn light_metrics(layout: &axion_config::Layout, grown: bool) -> LightMetrics {
    // Grown in steps of two whole pixels, so the disc stays centred on its slot.
    let size = layout.traffic_light_size;
    let disc = if grown {
        size + (size * (layout.traffic_light_hover_grow.max(1.0) - 1.0) / 2.0).round() * 2.0
    } else {
        size
    };
    LightMetrics {
        disc,
        inner: (disc - 2.0 * layout.traffic_light_ring).max(0.0),
        // The same parity as the disc, so the glyph's box sits on whole pixels in the middle.
        glyph: ((disc * layout.traffic_light_glyph - disc.round()) / 2.0).round() * 2.0 + disc.round(),
        margin: (layout.traffic_light_size - disc) / 2.0,
    }
}

/// Sets a window button's nodes to `m` (only what differs).
fn apply_light_metrics(ui: &mut Ui, disc: NodeId, inner: NodeId, glyph: NodeId, m: &LightMetrics) {
    let mut style = ui.style(disc);
    style.size = square(m.disc);
    style.margin = Rect {
        left: length(m.margin),
        right: length(m.margin),
        top: length(m.margin),
        bottom: length(m.margin),
    };
    if style != ui.style(disc) {
        ui.set_style(disc, style);
    }
    let mut style = ui.style(inner);
    style.size = square(m.inner);
    if style != ui.style(inner) {
        ui.set_style(inner, style);
    }
    ui.set_icon_size(glyph, m.glyph);
    // The gloss (the one other child): the top 40% of the disc, a fifth in from each side.
    for gloss in ui.children(inner).into_iter().filter(|&n| n != glyph) {
        let mut style = ui.style(gloss);
        style.inset = Rect { left: length(m.inner * 0.2), right: auto(), top: length(1.0), bottom: auto() };
        style.size = Size { width: length(m.inner * 0.6), height: length(m.inner * 0.4) };
        if style != ui.style(gloss) {
            ui.set_style(gloss, style);
        }
    }
}

/// The padding of the glass capsule around the window buttons.
fn lights_padding(layout: &axion_config::Layout) -> Rect<LengthPercentage> {
    let p = layout.traffic_light_pill_padding;
    Rect { left: length(p), right: length(p), top: length(p), bottom: length(p) }
}

/// Builds the window buttons in `parent` the way iPadOS draws them: three slightly glossy
/// round discs (red, yellow, green; flat colour with a soft highlight on top, an explicit
/// exception to the all-glass rule) in one glass capsule with even padding. Each disc is a
/// ring-coloured disc with a slightly smaller disc inside it and a glyph that shows while the
/// pointer is over the row. Sizes and spacing follow the config (`Chrome::apply_layout`).
fn build_lights(
    ui: &mut Ui,
    parent: NodeId,
    layout: &axion_config::Layout,
    colors: &LightColors,
    right: bool,
) -> LightSet {
    let m = light_metrics(layout, false);
    let group = ui.add(
        parent,
        Widget::container()
            .with_background(Background::TintedGlass(GlassLevel::Thick, Paint::Fixed(colors.pill)))
            .with_radius(CAPSULE),
        Style { flex_shrink: 0.0, padding: lights_padding(layout), ..row(layout.traffic_light_gap) },
    );
    let look = LightsState::default();
    let mut discs = [group; 3];
    let mut inners = [group; 3];
    let mut glyphs = [group; 3];
    for light in Light::order(right) {
        let (action, label, key) = match light {
            Light::Close => (ChromeAction::WindowClose, tr("Close"), Action::CloseWindow),
            Light::Minimize => (ChromeAction::WindowMinimize, tr("Minimize"), Action::MinimizeWindow),
            Light::Zoom => (ChromeAction::WindowZoom, tr("Maximize"), Action::ToggleMaximize),
        };
        let appearance = look.look(light, colors);
        let disc = ui.add(
            group,
            Widget::container()
                .with_background(Background::Fill(Paint::Fixed(appearance.ring), 1.0))
                .with_radius(CAPSULE)
                .with_action(action.id())
                .with_tooltip(label, Some(key)),
            Style {
                size: square(m.disc),
                flex_shrink: 0.0,
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                ..row(0.0)
            },
        );
        let inner = ui.add(
            disc,
            Widget::container()
                .with_background(Background::Fill(Paint::Fixed(appearance.color), 1.0))
                .with_radius(CAPSULE),
            Style {
                size: square(m.inner),
                flex_shrink: 0.0,
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                ..row(0.0)
            },
        );
        // The soft highlight on the disc's top half.
        if layout.traffic_light_gloss > 0.0 {
            ui.add(
                inner,
                Widget::container()
                    .with_background(Background::Soft(
                        Paint::Fixed(Color::rgb(0xFFFFFF)),
                        layout.traffic_light_gloss.clamp(0.0, 1.0),
                        2.0,
                    ))
                    .with_radius(CAPSULE),
                Style {
                    position: Position::Absolute,
                    inset: Rect {
                        left: length(m.inner * 0.2),
                        right: auto(),
                        top: length(1.0),
                        bottom: auto(),
                    },
                    size: Size { width: length(m.inner * 0.6), height: length(m.inner * 0.4) },
                    ..Default::default()
                },
            );
        }
        let glyph = ui.add(
            inner,
            Widget::icon(appearance.glyph, m.glyph).with_paint(Paint::Fixed(appearance.glyph_color)),
            Style::default(),
        );
        ui.set_visible(glyph, false);
        discs[light.index()] = disc;
        inners[light.index()] = inner;
        glyphs[light.index()] = glyph;
    }
    ui.set_visible(group, false);
    LightSet { group, discs, inners, glyphs }
}

/// A round icon button. Returns the button and its glyph.
/// Gives a button a tooltip (see `crate::tooltip`); `action` adds its keyboard shortcut.
fn tip(ui: &mut Ui, button: NodeId, label: &str, action: Option<Action>) {
    if let Some(w) = ui.widget_mut(button) {
        w.tooltip = Some(axion_ui::Tooltip { label: label.to_owned(), action });
    }
}

fn icon_button(
    ui: &mut Ui,
    parent: NodeId,
    action: ChromeAction,
    glyph: Widget,
    side: f32,
) -> (NodeId, NodeId) {
    let button = ui.add(
        parent,
        Widget::container().with_action(action.id()).with_radius(CAPSULE),
        Style { size: square(side), justify_content: JustifyContent::CENTER, ..row(0.0) },
    );
    let glyph = ui.add(button, glyph, Style::default());
    (button, glyph)
}

/// Safari's ⓧ: a small filled circle with a cross, closing a tab.
fn close_dot(ui: &mut Ui, parent: NodeId, action: ChromeAction, hit: f32) -> NodeId {
    close_dot_sized(ui, parent, action, hit, 20.0)
}

fn close_dot_sized(ui: &mut Ui, parent: NodeId, action: ChromeAction, hit: f32, dot: f32) -> NodeId {
    let button = ui.add(
        parent,
        Widget::container().with_action(action.id()).with_radius(CAPSULE),
        Style { size: square(hit), justify_content: JustifyContent::CENTER, flex_shrink: 0.0, ..row(0.0) },
    );
    let dot_node = ui.add(
        button,
        Widget::container()
            .with_background(Background::Fill(Paint::Label, CLOSE_DOT_OPACITY))
            .with_radius(CAPSULE),
        Style { size: square(dot), justify_content: JustifyContent::CENTER, ..row(0.0) },
    );
    let cross =
        Widget::icon(Icon::Close, dot * 0.55).with_icon_weight(IconWeight::Bold).with_paint(Paint::Surface);
    ui.add(dot_node, cross, Style::default());
    button
}

/// A group's row ("N Tabs", "Private"): accent icon and label, then a chevron button that
/// folds its list, and (Private only) a lock shown instead while locked. Returns (label,
/// chevron button, chevron icon, lock).
fn group_row(
    ui: &mut Ui,
    parent: NodeId,
    action: ChromeAction,
    collapse: ChromeAction,
    icon: Icon,
    text: &str,
    lock: bool,
) -> (NodeId, NodeId, NodeId, Option<NodeId>) {
    let row_node = ui.add(
        parent,
        Widget::container().with_action(action.id()).with_radius(CAPSULE),
        Style {
            size: Size { width: auto(), height: length(ROW_HEIGHT) },
            padding: padding(10.0, 6.0, 0.0, 0.0),
            ..row(12.0)
        },
    );
    ui.add(row_node, Widget::icon(icon, 22.0).with_paint(Paint::Accent), Style::default());
    let label = ui.add_label(row_node, text, TextStyle::Body, shrinking_label());
    let lock = lock.then(|| {
        let slot = ui.add(
            row_node,
            Widget::container(),
            Style { size: square(CHEVRON_BUTTON), justify_content: JustifyContent::CENTER, ..row(0.0) },
        );
        ui.add(slot, Widget::icon(Icon::Lock, 16.0).with_paint(Paint::Secondary), Style::default());
        slot
    });
    let glyph = Widget::icon(Icon::ChevronDown, 16.0).with_paint(Paint::Secondary);
    let (chevron, chevron_icon) = icon_button(ui, row_node, collapse, glyph, CHEVRON_BUTTON);
    (label, chevron, chevron_icon, lock)
}

/// A glass capsule grouping toolbar buttons: one element, so pressing any of its buttons
/// presses the whole capsule (see `Widget::press_whole`).
fn glass_group(ui: &mut Ui, parent: NodeId) -> NodeId {
    ui.add(
        parent,
        Widget::container()
            .with_background(Background::Glass(GlassLevel::Thin))
            .with_flat_role(FlatRole::Bare)
            .with_radius(CAPSULE)
            .pressed_whole(),
        Style {
            size: Size { width: auto(), height: length(BAR_CAPSULE) },
            padding: padding(4.0, 4.0, 0.0, 0.0),
            ..row(2.0)
        },
    )
}

/// A sidebar row: accent icon, label, optional trailing glyph. Returns (label, trailing).
fn sidebar_row(
    ui: &mut Ui,
    parent: NodeId,
    action: ChromeAction,
    icon: Icon,
    text: &str,
    trailing: Option<Icon>,
) -> (NodeId, Option<NodeId>) {
    let row_node = ui.add(
        parent,
        Widget::container().with_action(action.id()).with_radius(CAPSULE),
        Style {
            size: Size { width: auto(), height: length(ROW_HEIGHT) },
            padding: padding(10.0, 12.0, 0.0, 0.0),
            ..row(12.0)
        },
    );
    ui.add(row_node, Widget::icon(icon, 22.0).with_paint(Paint::Accent), Style::default());
    let label = ui.add_label(row_node, text, TextStyle::Body, shrinking_label());
    let trailing = trailing
        .map(|t| ui.add(row_node, Widget::icon(t, 16.0).with_paint(Paint::Secondary), Style::default()));
    (label, trailing)
}

impl Chrome {
    pub fn build(ui: &mut Ui, config: &Config) -> Self {
        let root = ui.root();
        let layout = &config.layout;
        let light_colors = LightColors::from_config(config);

        // ---- flat mode's toolbar surface (first, so everything lies above it) ----
        let toolbar_band = ui.add(
            root,
            Widget::container().with_background(Background::Fill(Paint::Surface, 1.0)),
            Style { position: Position::Absolute, ..Default::default() },
        );
        ui.add(
            toolbar_band,
            Widget::container().with_background(Background::Fill(Paint::Hairline, 1.0)),
            Style {
                position: Position::Absolute,
                inset: Rect { left: length(0.0), right: length(0.0), top: auto(), bottom: length(0.0) },
                size: Size { width: auto(), height: length(1.0) },
                ..Default::default()
            },
        );
        ui.set_visible(toolbar_band, false);

        // ---- sidebar ----
        let sidebar = ui.add(
            root,
            Widget::container().with_background(Background::Glass(GlassLevel::Regular)),
            Style {
                position: Position::Absolute,
                flex_direction: FlexDirection::Column,
                padding: padding(14.0, 14.0, 16.0, 16.0),
                gap: Size { width: length(0.0), height: length(2.0) },
                ..Default::default()
            },
        );
        let header = ui.add(
            sidebar,
            Widget::container(),
            Style {
                justify_content: JustifyContent::END,
                size: Size { width: auto(), height: length(layout.bar_height) },
                margin: Rect {
                    left: length(0.0),
                    right: length(0.0),
                    top: length(0.0),
                    bottom: length(14.0),
                },
                ..row(GROUP_GAP)
            },
        );
        let sidebar_lights = build_lights(ui, header, layout, &light_colors, false);
        let header_toggle = ui.add(
            header,
            Widget::container()
                .with_background(Background::Glass(GlassLevel::Thin))
                .with_radius(CAPSULE)
                .with_action(ChromeAction::ToggleSidebar.id())
                .with_tooltip(tr("Hide Sidebar"), Some(Action::ToggleSidebar)),
            Style { size: square(SIDEBAR_BUTTON), justify_content: JustifyContent::CENTER, ..row(0.0) },
        );
        ui.add(header_toggle, Widget::icon(Icon::Sidebar, 22.0), Style::default());
        // The normal sidebar content; a panel (bookmarks, history) replaces it when open. It
        // scrolls in a clipped viewport, so the footer (account) stays pinned and rows slide
        // away behind its edge.
        let sections_viewport = ui.add(
            sidebar,
            Widget::container().with_clip(),
            Style {
                flex_grow: 1.0,
                flex_basis: length(0.0),
                min_size: Size { width: auto(), height: length(0.0) },
                flex_direction: FlexDirection::Column,
                overflow: axion_ui::taffy::Point {
                    x: axion_ui::taffy::Overflow::Hidden,
                    y: axion_ui::taffy::Overflow::Hidden,
                },
                ..Default::default()
            },
        );
        let sections = ui.add(
            sections_viewport,
            Widget::container(),
            Style { flex_shrink: 0.0, size: Size { width: percent(1.0), height: auto() }, ..column(2.0) },
        );
        let (tab_group_label, _, tab_group_chevron, _) = group_row(
            ui,
            sections,
            ChromeAction::ToggleTabsSection,
            ChromeAction::CollapseTabs,
            Icon::TabGroup,
            tr("Tabs"),
            false,
        );
        let sidebar_tabs = ui.add(
            sections,
            Widget::container(),
            Style {
                flex_direction: FlexDirection::Column,
                gap: Size { width: length(0.0), height: length(2.0) },
                ..Default::default()
            },
        );
        let sidebar_other = ui.add(sections, Widget::container(), ui.style(sidebar_tabs));
        let (private_label, private_chevron, private_chevron_icon, private_lock) = group_row(
            ui,
            sections,
            ChromeAction::Private,
            ChromeAction::CollapsePrivate,
            Icon::Hand,
            tr("Private"),
            true,
        );
        let saved_header = ui.add(
            sections,
            Widget::container().with_action(ChromeAction::ToggleSavedSection.id()).with_radius(CAPSULE),
            Style {
                size: Size { width: auto(), height: length(ROW_HEIGHT) },
                margin: Rect {
                    left: length(0.0),
                    right: length(0.0),
                    top: length(18.0),
                    bottom: length(0.0),
                },
                padding: padding(10.0, 12.0, 0.0, 0.0),
                ..row(8.0)
            },
        );
        let saved_title = ui.add_label(saved_header, tr("Saved"), TextStyle::Title2, shrinking_label());
        if let Some(w) = ui.widget_mut(saved_title) {
            w.set_paint(Paint::Secondary);
        }
        let saved_chevron = ui.add(
            saved_header,
            Widget::icon(Icon::ChevronDown, 16.0).with_paint(Paint::Secondary),
            Style::default(),
        );
        let saved_list = ui.add(
            sections,
            Widget::container(),
            Style {
                flex_direction: FlexDirection::Column,
                gap: Size { width: length(0.0), height: length(2.0) },
                ..Default::default()
            },
        );
        sidebar_row(ui, saved_list, ChromeAction::Bookmarks, Icon::Book, tr("Bookmarks"), None);
        sidebar_row(ui, saved_list, ChromeAction::ReadingList, Icon::Glasses, tr("Reading List"), None);
        sidebar_row(ui, saved_list, ChromeAction::History, Icon::History, tr("History"), None);
        let (playlist_label, _) =
            sidebar_row(ui, saved_list, ChromeAction::Playlist, Icon::Playlist, tr("Playlist"), None);
        let playlist_row = ui.parent(playlist_label);
        sidebar_row(ui, saved_list, ChromeAction::Downloads, Icon::Download, tr("Downloads"), None);
        sidebar_row(ui, saved_list, ChromeAction::Passwords, Icon::Key, tr("Passwords"), None);

        // Fills the sidebar below its header, so the list scrolls inside it.
        let panel = ui.add(
            sidebar,
            Widget::container(),
            Style {
                flex_grow: 1.0,
                flex_basis: length(0.0),
                min_size: Size { width: auto(), height: length(0.0) },
                ..column(2.0)
            },
        );
        let panel_header = ui.add(
            panel,
            Widget::container(),
            Style { size: Size { width: auto(), height: length(ROW_HEIGHT) }, ..row(6.0) },
        );
        icon_button(
            ui,
            panel_header,
            ChromeAction::ClosePanel,
            Widget::icon(Icon::Back, 20.0).with_paint(Paint::Accent),
            36.0,
        );
        let panel_title = ui.add_label(panel_header, "", TextStyle::Title2, shrinking_label());
        let panel_clear = ui.add(
            panel_header,
            Widget::container().with_action(ChromeAction::ClearPanel.id()).with_radius(CAPSULE),
            Style {
                size: Size { width: auto(), height: length(32.0) },
                padding: padding(12.0, 12.0, 0.0, 0.0),
                flex_shrink: 0.0,
                ..row(0.0)
            },
        );
        let panel_clear_label = ui.add_label(panel_clear, "", TextStyle::Callout, Style::default());
        if let Some(w) = ui.widget_mut(panel_clear_label) {
            w.set_paint(Paint::Accent);
        }
        // Filters the list as you type (bookmarks, history, reading list).
        let panel_search = ui.add(
            panel,
            Widget::container().with_background(Background::Fill(Paint::Label, 0.07)).with_radius(CAPSULE),
            Style {
                size: Size { width: auto(), height: length(PANEL_SEARCH_HEIGHT) },
                flex_shrink: 0.0,
                padding: padding(12.0, 12.0, 0.0, 0.0),
                margin: Rect { left: length(0.0), right: length(0.0), top: length(2.0), bottom: length(6.0) },
                ..row(8.0)
            },
        );
        ui.add(panel_search, Widget::icon(Icon::Search, 15.0).with_paint(Paint::Secondary), Style::default());
        let panel_search_field = ui.add_text_field(
            panel_search,
            tr("Search"),
            TextStyle::Body,
            Style {
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_size: Size { width: length(0.0), height: auto() },
                size: Size { width: auto(), height: length(22.0) },
                ..Default::default()
            },
        );
        ui.set_visible(panel_search, false);
        // Long lists (history) scroll inside a clipped viewport.
        let panel_viewport = ui.add(
            panel,
            Widget::container().with_clip(),
            Style {
                flex_grow: 1.0,
                flex_basis: length(0.0),
                flex_direction: FlexDirection::Column,
                overflow: axion_ui::taffy::Point {
                    x: axion_ui::taffy::Overflow::Hidden,
                    y: axion_ui::taffy::Overflow::Hidden,
                },
                ..Default::default()
            },
        );
        let panel_list = ui.add(
            panel_viewport,
            Widget::container(),
            Style { flex_shrink: 0.0, size: Size { width: percent(1.0), height: auto() }, ..column(2.0) },
        );
        ui.set_visible(panel, false);

        // Pinned to the bottom of the sidebar: Now Playing (while a tab plays media) above the
        // account button.
        let footer = ui.add(
            sidebar,
            Widget::container(),
            Style {
                margin: Rect { left: length(0.0), right: length(0.0), top: auto(), bottom: length(0.0) },
                flex_shrink: 0.0,
                ..column(0.0)
            },
        );
        let now_playing = NowPlayingCard::build(ui, footer, config);
        // The account button (like Claude's app): avatar with initials, then the name, on a
        // thin glass capsule lying on the sidebar's glass. The account menu flows out of it.
        let account = ui.add(
            footer,
            Widget::container()
                .with_background(Background::Glass(GlassLevel::Thin))
                .with_action(ChromeAction::Account.id())
                .with_radius(CAPSULE)
                .pressed_whole(),
            Style {
                size: Size { width: auto(), height: length(ACCOUNT_HEIGHT) },
                padding: padding(6.0, 12.0, 0.0, 0.0),
                ..row(10.0)
            },
        );
        let account_avatar = ui.add(
            account,
            Widget::container().with_background(Background::Fill(Paint::Accent, 1.0)).with_radius(CAPSULE),
            Style {
                size: square(ACCOUNT_AVATAR),
                flex_shrink: 0.0,
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                ..Default::default()
            },
        );
        let account_initials = ui.add_label(account_avatar, "", TextStyle::Callout, Style::default());
        if let Some(w) = ui.widget_mut(account_initials) {
            w.set_paint(Paint::Fixed(Color::rgb(0xFFFFFF)));
        }
        let account_picture = ui.add(
            account_avatar,
            Widget::image().with_radius(ACCOUNT_AVATAR / 2.0),
            Style {
                position: Position::Absolute,
                inset: Rect { left: length(0.0), right: auto(), top: length(0.0), bottom: auto() },
                size: square(ACCOUNT_AVATAR),
                ..Default::default()
            },
        );
        ui.set_visible(account_picture, false);
        let update_badge = ui.add(
            account_avatar,
            Widget::container()
                .with_background(Background::Fill(Paint::Fixed(UPDATE_BADGE), 1.0))
                .with_radius(CAPSULE)
                .without_feedback(),
            Style {
                position: Position::Absolute,
                inset: Rect {
                    left: length(ACCOUNT_AVATAR - UPDATE_BADGE_SIZE + UPDATE_BADGE_OVERHANG),
                    right: auto(),
                    top: length(-UPDATE_BADGE_OVERHANG),
                    bottom: auto(),
                },
                size: square(UPDATE_BADGE_SIZE),
                ..Default::default()
            },
        );
        ui.set_visible(update_badge, false);
        let account_name = ui.add_label(account, "", TextStyle::BodyEmphasis, shrinking_label());
        ui.add(
            account,
            Widget::icon(Icon::ChevronUpDown, 15.0).with_paint(Paint::Secondary),
            Style::default(),
        );

        // ---- toolbar ----
        let bar = ui.add(
            root,
            Widget::container(),
            Style {
                position: Position::Absolute,
                size: Size { width: auto(), height: length(layout.bar_height) },
                ..row(GROUP_GAP)
            },
        );
        let bar_lights = build_lights(ui, bar, layout, &light_colors, false);
        let nav = glass_group(ui, bar);
        let (bar_sidebar_button, _) =
            icon_button(ui, nav, ChromeAction::ToggleSidebar, Widget::icon(Icon::Sidebar, 21.0), BUTTON);
        tip(ui, bar_sidebar_button, tr("Show Sidebar"), Some(Action::ToggleSidebar));
        let (back, _) = icon_button(ui, nav, ChromeAction::Back, Widget::icon(Icon::Back, 21.0), BUTTON);
        tip(ui, back, tr("Back"), Some(Action::Back));
        let (forward, _) =
            icon_button(ui, nav, ChromeAction::Forward, Widget::icon(Icon::Forward, 21.0), BUTTON);
        tip(ui, forward, tr("Forward"), Some(Action::Forward));
        let (home_button, _) =
            icon_button(ui, nav, ChromeAction::Home, Widget::icon(Icon::Home, 20.0), BUTTON);
        tip(ui, home_button, tr("Home"), None);

        // Separate tab bar: the address segment sits here, centred between the groups.
        let address_slot = ui.add(
            bar,
            Widget::container(),
            Style {
                flex_grow: 1.0,
                flex_shrink: 1.0,
                flex_basis: length(0.0),
                min_size: Size { width: length(0.0), height: auto() },
                justify_content: JustifyContent::CENTER,
                ..row(0.0)
            },
        );
        ui.set_visible(address_slot, false);
        // The other tabs sit on a plain tinted capsule; only the open tab (the address) is glass,
        // lying on top of them.
        let tab_capsule = ui.add(
            bar,
            Widget::container()
                .with_background(Background::Fill(Paint::Label, TAB_CAPSULE_TINT))
                .with_radius(CAPSULE),
            Style {
                flex_grow: 1.0,
                flex_shrink: 1.0,
                // Its width is the room between the groups, whatever the tabs in it want.
                flex_basis: length(0.0),
                min_size: Size { width: length(160.0), height: auto() },
                size: Size { width: auto(), height: length(BAR_CAPSULE) },
                padding: padding(TAB_CAPSULE_PADDING, TAB_CAPSULE_PADDING, 0.0, 0.0),
                ..row(TAB_GAP)
            },
        );
        let address = ui.add(
            tab_capsule,
            Widget::container()
                .with_background(Background::Glass(GlassLevel::Thin))
                .with_radius(CAPSULE)
                .with_action(ChromeAction::EditAddress.id())
                .pressed_whole()
                .pressing_in_place(),
            Style {
                flex_grow: ACTIVE_SEGMENT_GROW,
                flex_shrink: 1.0,
                flex_basis: length(0.0),
                min_size: Size { width: length(ACTIVE_SEGMENT_MIN), height: auto() },
                size: Size { width: auto(), height: length(SEGMENT_HEIGHT) },
                padding: padding(6.0, 6.0, 0.0, 0.0),
                ..row(4.0)
            },
        );
        let address_close = close_dot(ui, address, ChromeAction::CloseTab(0), 32.0);
        let shield_glyph = Widget::icon(Icon::Shield, 18.0).with_paint(Paint::Shield);
        let (shield, shield_glyph) = icon_button(ui, address, ChromeAction::Shield, shield_glyph, 30.0);
        tip(ui, shield, tr("Shields"), None);
        // How the page was loaded (lock, warning): opens the page info popover.
        let (page_info_button, page_info_icon) = icon_button(
            ui,
            address,
            ChromeAction::PageInfo,
            Widget::icon(Icon::Lock, 16.0).with_paint(Paint::Secondary),
            28.0,
        );
        tip(ui, page_info_button, tr("Site Information"), None);
        ui.set_visible(page_info_button, false);
        // The site's icon, like on the other tabs' segments.
        let address_favicon = ui.add(
            address,
            Widget::container(),
            Style { size: square(ADDRESS_FAVICON), flex_shrink: 0.0, ..Default::default() },
        );
        // While the tab plays sound (Safari: a blue speaker in the address field).
        let (audio_button, audio_icon) = icon_button(
            ui,
            address,
            ChromeAction::MuteTab,
            Widget::icon(Icon::Volume, 18.0).with_paint(Paint::Accent),
            30.0,
        );
        tip(ui, audio_button, tr("Tab Volume"), None);
        ui.set_visible(audio_button, false);
        // While the tab records the microphone, camera or screen (coloured like the desktop's
        // own indicators); a click lists what it records, with Stop.
        let (capture_button, capture_icon) =
            icon_button(ui, address, ChromeAction::Capture, Widget::icon(Icon::Microphone, 18.0), 30.0);
        tip(ui, capture_button, tr("Recording: Stop…"), None);
        ui.set_visible(capture_button, false);
        // Pages with a video: save it for later (Playlist).
        let (playlist_button, playlist_icon) = icon_button(
            ui,
            address,
            ChromeAction::PlaylistButton,
            Widget::icon(Icon::PlaylistAdd, 18.0),
            30.0,
        );
        tip(ui, playlist_button, tr("Add to Playlist"), Some(Action::PlaylistAdd));
        ui.set_visible(playlist_button, false);
        // Pages in another language: Translate. (Reader view lives in the page menu.)
        let (translate_button, translate_icon) =
            icon_button(ui, address, ChromeAction::Translate, Widget::icon(Icon::Translate, 18.0), 30.0);
        tip(ui, translate_button, tr("Translate"), None);
        ui.set_visible(translate_button, false);
        // Pages that go through Tor: their circuit (Tor Browser's circuit display).
        let (circuit_button, _circuit_icon) =
            icon_button(ui, address, ChromeAction::Circuit, Widget::icon(Icon::Route, 18.0), 30.0);
        tip(ui, circuit_button, tr("Tor circuit for this site"), None);
        ui.set_visible(circuit_button, false);
        // The network connection (proxy, VPN, Tor) the page goes through; hidden for direct.
        let network_button = ui.add(
            address,
            Widget::container().with_action(ChromeAction::Network.id()).with_radius(CAPSULE),
            Style {
                size: Size { width: auto(), height: length(30.0) },
                padding: padding(6.0, 6.0, 0.0, 0.0),
                flex_shrink: 0.0,
                justify_content: JustifyContent::CENTER,
                ..row(4.0)
            },
        );
        let network_icon = ui.add(network_button, Widget::icon(Icon::Network, 18.0), Style::default());
        // The session route is visible right in the address field, next to the glyph.
        let network_label =
            ui.add_label(network_button, tr("Session"), TextStyle::Footnote, Style::default());
        if let Some(w) = ui.widget_mut(network_label) {
            w.set_paint(Paint::Accent);
        }
        ui.set_visible(network_label, false);
        tip(ui, network_button, tr("Network connection"), Some(Action::ToggleNetwork));
        ui.set_visible(network_button, false);
        // A page that is not at its default zoom: the zoom, and a click resets it.
        let zoom_button = ui.add(
            address,
            Widget::container().with_action(ChromeAction::ZoomIndicator.id()).with_radius(CAPSULE),
            Style {
                size: Size { width: auto(), height: length(30.0) },
                padding: padding(8.0, 8.0, 0.0, 0.0),
                flex_shrink: 0.0,
                justify_content: JustifyContent::CENTER,
                ..row(0.0)
            },
        );
        let zoom_label = ui.add_label(zoom_button, "", TextStyle::Footnote, Style::default());
        if let Some(w) = ui.widget_mut(zoom_label) {
            w.set_paint(Paint::Accent);
        }
        tip(ui, zoom_button, tr("Reset Zoom"), Some(Action::ZoomReset));
        ui.set_visible(zoom_button, false);
        let address_label = ui.add_label(address, "", TextStyle::BodyEmphasis, shrinking_label());
        ui.set_label_align(address_label, Align::Start);
        let address_field = ui.add_text_field(
            address,
            tr(crate::home::ADDRESS_PLACEHOLDER),
            TextStyle::Body,
            Style { size: Size { width: auto(), height: length(22.0) }, ..shrinking_label() },
        );
        ui.set_visible(address_field, false);
        let (reload_button, reload_icon) =
            icon_button(ui, address, ChromeAction::ReloadOrStop, Widget::icon(Icon::Reload, 19.0), 34.0);
        tip(ui, reload_button, tr("Reload"), Some(Action::Reload));
        let (page_menu, _) =
            icon_button(ui, address, ChromeAction::PageMenu, Widget::icon(Icon::Menu, 20.0), 34.0);
        tip(ui, page_menu, tr("Page Menu"), None);
        let progress = ui.add(
            address,
            Widget::progress(Paint::Accent),
            Style {
                position: Position::Absolute,
                inset: Rect {
                    left: length(PROGRESS_INSET),
                    right: length(PROGRESS_INSET),
                    top: auto(),
                    bottom: length(0.0),
                },
                size: Size { width: auto(), height: length(3.0) },
                ..Default::default()
            },
        );

        let actions = glass_group(ui, bar);
        let bar_lights_right = build_lights(ui, bar, layout, &light_colors, true);
        // Compact tab bar: the page menu moves out of the (narrow) open segment to here.
        let (page_menu_bar, _) =
            icon_button(ui, actions, ChromeAction::PageMenu, Widget::icon(Icon::Menu, 20.0), BUTTON);
        tip(ui, page_menu_bar, tr("Page Menu"), None);
        ui.set_visible(page_menu_bar, false);
        // Separate tab bar: the row of tabs under the toolbar.
        let tab_strip = ui.add(
            root,
            Widget::container()
                .with_background(Background::Fill(Paint::Label, TAB_CAPSULE_TINT))
                .with_radius(CAPSULE),
            Style {
                position: Position::Absolute,
                size: Size { width: auto(), height: length(TAB_STRIP_HEIGHT) },
                padding: padding(TAB_STRIP_PADDING, TAB_STRIP_PADDING, 0.0, 0.0),
                // Equal-width tabs sit in the middle of the strip until they fill it.
                justify_content: JustifyContent::CENTER,
                ..row(TAB_GAP)
            },
        );
        ui.set_visible(tab_strip, false);
        let bookmarks = BookmarkRow::build(ui, root);
        // While downloads run (Safari): an arrow over a thin progress bar; opens the list.
        let downloads = ui.add(
            actions,
            Widget::container()
                .with_action(ChromeAction::DownloadsButton.id())
                .with_radius(CAPSULE)
                .with_tooltip(tr("Downloads"), None),
            Style {
                size: square(BUTTON),
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                ..column(2.0)
            },
        );
        ui.add(downloads, Widget::icon(Icon::Download, 19.0), Style::default());
        let download_track = ui.add(
            downloads,
            Widget::container().with_background(Background::Fill(Paint::Label, 0.15)).with_radius(CAPSULE),
            Style { size: Size { width: length(DOWNLOAD_BAR_WIDTH), height: length(3.0) }, ..row(0.0) },
        );
        let download_fill = ui.add(
            download_track,
            Widget::container().with_background(Background::Fill(Paint::Accent, 1.0)).with_radius(CAPSULE),
            Style { size: Size { width: percent(0.0), height: percent(1.0) }, ..Default::default() },
        );
        ui.set_visible(downloads, false);
        let (extensions_button, _) = icon_button(
            ui,
            actions,
            ChromeAction::ExtensionsButton,
            Widget::icon(Icon::Extensions, 21.0),
            BUTTON,
        );
        tip(ui, extensions_button, tr("Extensions"), None);
        let (share_button, _) =
            icon_button(ui, actions, ChromeAction::Share, Widget::icon(Icon::Share, 21.0), BUTTON);
        tip(ui, share_button, tr("Copy Link"), None);
        let (new_tab_button, _) =
            icon_button(ui, actions, ChromeAction::NewTab, Widget::icon(Icon::Plus, 22.0), BUTTON);
        tip(ui, new_tab_button, tr("New Tab"), Some(Action::NewTab));
        let (overview, _) =
            icon_button(ui, actions, ChromeAction::Overview, Widget::icon(Icon::Overview, 20.0), BUTTON);
        tip(ui, overview, tr("Show Tab Overview"), Some(Action::TabOverview));
        // Narrow windows: the overview button shows the tab count instead.
        let tab_count = ui.add(
            actions,
            Widget::container()
                .with_action(ChromeAction::Overview.id())
                .with_radius(CAPSULE)
                .with_tooltip(tr("Show Tab Overview"), Some(Action::TabOverview)),
            Style { size: square(BUTTON), justify_content: JustifyContent::CENTER, ..row(0.0) },
        );
        let count_box = ui.add(
            tab_count,
            Widget::container().with_background(Background::Fill(Paint::Label, 0.10)).with_radius(7.0),
            Style { size: square(22.0), justify_content: JustifyContent::CENTER, ..row(0.0) },
        );
        let tab_count_label = ui.add_label(count_box, "1", TextStyle::Caption, Style::default());

        // The tab row is drawn before the toolbar, so the toolbar's popovers (page menu,
        // suggestions, Shields) lie above it.
        let mut planes = ui.children(root);
        if let (Some(strip_at), Some(bar_at)) =
            (planes.iter().position(|&n| n == tab_strip), planes.iter().position(|&n| n == bar))
            && strip_at > bar_at
        {
            planes.remove(strip_at);
            planes.insert(bar_at, tab_strip);
            ui.set_children(root, &planes);
        }
        // The bookmarks bar before both, so their menus lie above it.
        let mut planes = ui.children(root);
        if let Some(at) = planes.iter().position(|&n| n == bookmarks.bar) {
            planes.remove(at);
            let strip_at = planes.iter().position(|&n| n == tab_strip).unwrap_or(0);
            planes.insert(strip_at, bookmarks.bar);
            ui.set_children(root, &planes);
        }
        let mut chrome = Self {
            sidebar_header: header,
            lights: [bar_lights, bar_lights_right, sidebar_lights],
            lights_state: LightsState::default(),
            lights_look: (light_colors, layout.traffic_light_ring),
            lights_geometry: (
                layout.traffic_light_size,
                layout.traffic_light_glyph,
                layout.traffic_light_pill_padding,
                layout.traffic_light_hover_grow,
            ),
            lights_layout: layout.clone(),
            lights_dirty: true,
            bar_lights_inset: 0.0,
            toolbar_band,
            account,
            account_avatar,
            account_initials,
            account_picture,
            update_badge,
            account_name,
            now_playing,
            mode: Mode::Wide,
            docked: true,
            docked_open: layout.sidebar_visible,
            overlay_open: false,
            page_fullscreen: false,
            tabs_section_open: true,
            saved_section_open: true,
            sidebar,
            slide: Animated::new(0.0, Spring::SMOOTH),
            private_row: ui.parent(private_label).unwrap_or(sidebar),
            private_lock: private_lock.unwrap_or(sidebar),
            lock_hidden: vec![
                tab_capsule,
                address_slot,
                back,
                forward,
                home_button,
                share_button,
                extensions_button,
                new_tab_button,
                downloads,
            ],
            nav,
            window: Vec2::new(1280.0, 800.0),
            private_chevron,
            private_chevron_icon,
            private_section_open: true,
            items: Vec::new(),
            tab_options: TabOptions::default(),
            group_nodes: Vec::new(),
            group_markers: Vec::new(),
            hovered_row: None,
            hovered_close: None,
            destructive: config.appearance.destructive,
            private_mode: false,
            normal_count: 0,
            locked: false,
            private_hidden: false,
            sections,
            sections_viewport,
            sections_scroll: 0.0,
            panel,
            panel_title,
            panel_clear,
            panel_clear_label,
            panel_viewport,
            panel_search,
            panel_search_field,
            panel_empty: tr("Nothing here yet").into(),
            panel_scroll: 0.0,
            panel_list,
            panel_groups: Vec::new(),
            panel_foldable: None,
            panel_group_state: Default::default(),
            group_spring: Spring::SMOOTH,
            tab_group_label,
            tab_group_chevron,
            sidebar_tabs,
            sidebar_other,
            saved_chevron,
            saved_list,
            bar,
            bar_sidebar_button,
            back,
            new_tab: new_tab_button,
            forward,
            home_button,
            tab_capsule,
            address_slot,
            tab_strip,
            tab_bar: TabBarStyle::Compact,
            strip_k: Animated::new(1.0, Spring::SMOOTH),
            strip_placed: false,
            lone_tab: false,
            hide_lone_tab: layout.hide_single_tab_bar,
            presentation: false,
            presentation_k: Animated::new(0.0, Spring::SMOOTH),
            bar_top: 0.0,
            address_max: layout.address_max_width,
            strip_top: 0.0,
            bookmarks_top: 0.0,
            revealed: false,
            reveal_k: Animated::new(0.0, Spring::SMOOTH),
            address,
            address_close,
            address_label,
            address_field,
            reload_icon,
            page_menu,
            page_menu_bar,
            shield,
            share: share_button,
            extensions: extensions_button,
            extensions_shown: true,
            hidden_buttons: Vec::new(),
            shield_glyph,
            address_favicon,
            address_icon_override: None,
            audio_button,
            audio_icon,
            capture_button,
            capture_icon,
            capture_wanted: false,
            audio_wanted: false,
            playlist_wanted: false,
            translate_wanted: false,
            network_wanted: None,
            network_button,
            circuit_button,
            circuit_wanted: false,
            page_info_button,
            page_info_icon,
            page_info_wanted: false,
            network_icon,
            network_label,
            zoom_button,
            zoom_label,
            zoom_wanted: None,
            editing: false,
            playlist_button,
            playlist_icon,
            translate_button,
            translate_icon,
            actions,
            playlist_page: false,
            playlist_row,
            progress,
            pills: Vec::new(),
            overview,
            tab_count,
            tab_count_label,
            downloads,
            download_track,
            download_fill,
            download_state: None,
            tab_widths: TabWidths {
                pills: Vec::new(),
                width: Animated::new(layout.tab_width, Spring::SMOOTH),
                address_width: Animated::new(layout.tab_width, Spring::SMOOTH),
                compact_max: f32::INFINITY,
                editing_width: layout.compact_address_width,
                address_applied: -1.0,
                address_fit: None,
                ready: false,
                applied: -1.0,
                preferred: layout.tab_width,
                min: layout.tab_min_width,
                floor: layout.tab_icon_width,
                pinned: layout.pinned_tab_width,
                hideable: Vec::new(),
                labels_shown: true,
                reduce_motion: false,
                separators: Vec::new(),
                separator_hover: None,
                strip_area: (0.0, 0.0),
                strip_applied: (-1.0, -1.0),
                hold: None,
                hold_strip: 0.0,
                strip_extra: Animated::new(0.0, Spring::SMOOTH),
            },
            bookmarks,
        };
        chrome.apply_layout(ui, config, Vec2::new(1440.0, 900.0));
        chrome
    }

    /// The compact bar shows every tab, the open one with the address included, equally wide.
    /// Narrow windows and the locked view show the address alone instead.
    fn tiled(&self) -> bool {
        self.tab_bar == TabBarStyle::Compact
            && self.mode != Mode::Narrow
            && !self.locked
            && !self.playlist_page
    }

    fn sidebar_docked(&self, config: &Config) -> bool {
        match config.layout.sidebar {
            _ if config.layout.float_sidebar => false,
            SidebarMode::Docked => self.mode != Mode::Narrow,
            SidebarMode::Overlay => false,
            SidebarMode::Auto => self.mode == Mode::Wide,
        }
    }

    /// A floating sidebar lies over the bars (in small windows it covers the toolbar's left
    /// end, which must not draw over it); a docked one sits beside them, under their popovers.
    fn stack_sidebar(&self, ui: &mut Ui) {
        let Some(root) = ui.parent(self.sidebar) else { return };
        let mut order: Vec<NodeId> = ui.children(root).into_iter().filter(|&n| n != self.sidebar).collect();
        let bars = [self.bar, self.tab_strip, self.bookmarks.bar];
        let at = if self.docked {
            order.iter().position(|n| bars.contains(n)).unwrap_or(0)
        } else {
            order.iter().rposition(|n| bars.contains(n)).map_or(order.len(), |i| i + 1)
        };
        order.insert(at, self.sidebar);
        if order != ui.children(root) {
            ui.set_children(root, &order);
        }
    }

    /// How much of a docked sidebar is in view right now (logical px; follows its slide).
    fn docked_sidebar_width(&self, config: &Config) -> f32 {
        if !self.docked || self.page_fullscreen {
            return 0.0;
        }
        let width = config.layout.sidebar_width;
        // The docked card floats at the page margin from the window's edge: the page starts
        // that same margin after its right edge.
        (width + self.slide.value).clamp(0.0, width + config.effective_layout().page_margin)
    }

    /// The sidebar is sliding, or the chrome is moving for F11 fullscreen (the page and
    /// toolbar follow it every frame).
    pub fn is_sliding(&self) -> bool {
        !self.slide.is_settled(SLIDE_SETTLED) || !self.presentation_k.is_settled(PRESENTATION_SETTLED)
    }

    pub fn sidebar_open(&self) -> bool {
        if self.docked { self.docked_open } else { self.overlay_open }
    }

    /// The panels worth remembering: the docked sidebar and its sections (tabs, saved, private).
    pub fn panel_state(&self) -> (bool, bool, bool, bool) {
        (self.docked_open, self.tabs_section_open, self.saved_section_open, self.private_section_open)
    }

    /// Restores [`Self::panel_state`] (before the first frame: no slide, sections folded as saved).
    pub fn restore_panels(&mut self, ui: &mut Ui, saved: &axion_config::WindowState) {
        if let Some(open) = saved.sidebar_open {
            self.docked_open = open;
        }
        for (wanted, section, now) in [
            (saved.tabs_section_open, Section::Tabs, self.tabs_section_open),
            (saved.saved_section_open, Section::Saved, self.saved_section_open),
            (saved.private_section_open, Section::Private, self.private_section_open),
        ] {
            if wanted.is_some_and(|w| w != now) {
                self.toggle_section(ui, section);
            }
        }
    }

    pub fn toggle_sidebar(&mut self) {
        if self.docked {
            self.docked_open = !self.docked_open;
        } else {
            self.overlay_open = !self.overlay_open;
        }
    }

    /// Closes the floating sidebar (when the user goes back to the page). Returns whether it was open.
    pub fn dismiss_overlay(&mut self) -> bool {
        let was_open = !self.docked && self.overlay_open;
        self.overlay_open = false;
        was_open
    }

    /// Collapses or expands a sidebar section ("N Tabs", "Private" or "Saved").
    pub fn toggle_section(&mut self, ui: &mut Ui, section: Section) {
        let (open, chevron) = match section {
            Section::Tabs => {
                self.tabs_section_open = !self.tabs_section_open;
                (self.tabs_section_open, self.tab_group_chevron)
            }
            Section::Private => {
                self.private_section_open = !self.private_section_open;
                (self.private_section_open, self.private_chevron_icon)
            }
            Section::Saved => {
                self.saved_section_open = !self.saved_section_open;
                ui.set_visible(self.saved_list, self.saved_section_open);
                (self.saved_section_open, self.saved_chevron)
            }
        };
        self.update_tab_lists(ui);
        if let Some(w) = ui.widget_mut(chevron) {
            w.set_icon(if open { Icon::ChevronDown } else { Icon::ChevronRight });
        }
    }

    /// Shows a list (bookmarks, history) in place of the sidebar's sections. Rows send
    /// [`ChromeAction::OpenPanelItem`] with their index.
    /// `clear` is the label of the header's clear button (`None`: no button). `keep_scroll`
    /// keeps the list where it was (after deleting an entry).
    pub fn show_panel(
        &mut self,
        ui: &mut Ui,
        title: &str,
        items: &[PanelItem],
        favicons: &Favicons,
        clear: Option<&str>,
        keep_scroll: bool,
    ) {
        ui.set_text(self.panel_title, title);
        ui.set_visible(self.panel_clear, clear.is_some());
        self.set_panel_clear_label(ui, clear.unwrap_or_default());
        if !keep_scroll {
            self.set_panel_scroll(ui, 0.0);
        }
        ui.clear_children(self.panel_list);
        if items.is_empty() {
            let empty = ui.add_label(
                self.panel_list,
                &self.panel_empty.clone(),
                TextStyle::Body,
                Style { padding: padding(12.0, 12.0, 12.0, 12.0), ..Default::default() },
            );
            if let Some(w) = ui.widget_mut(empty) {
                w.set_paint(Paint::Secondary);
            }
        }
        self.panel_groups.clear();
        // `Some(collapse_older)`: headings fold their day; `None`: plain headings.
        let foldable = self.panel_foldable;
        let mut rows_parent = self.panel_list;
        for (i, item) in items.iter().enumerate() {
            if let Some(section) = &item.section {
                let top = if i == 0 { 4.0 } else { 10.0 };
                if let Some(collapse_older) = foldable {
                    let index = self.panel_groups.len();
                    let open = self
                        .panel_group_state
                        .get(section)
                        .copied()
                        .unwrap_or(!collapse_older || section == tr("Today"));
                    let heading = ui.add(
                        self.panel_list,
                        Widget::container()
                            .with_action(ChromeAction::ToggleGroup(index).id())
                            .with_radius(10.0),
                        Style { padding: padding(10.0, 10.0, top, 4.0), flex_shrink: 0.0, ..row(6.0) },
                    );
                    let label = ui.add_label(heading, section, TextStyle::BodyEmphasis, shrinking_label());
                    if let Some(w) = ui.widget_mut(label) {
                        w.set_paint(Paint::Secondary);
                    }
                    let mut glyph = Widget::icon(Icon::ChevronDown, 14.0).with_paint(Paint::Secondary);
                    glyph.rotation = if open { 0.0 } else { FOLDED_CHEVRON };
                    let chevron = ui.add(heading, glyph, Style::default());
                    let content = ui.add(
                        self.panel_list,
                        Widget::container().with_clip(),
                        Style {
                            flex_shrink: 0.0,
                            size: Size { width: percent(1.0), height: length(0.0) },
                            overflow: axion_ui::taffy::Point {
                                x: axion_ui::taffy::Overflow::Hidden,
                                y: axion_ui::taffy::Overflow::Hidden,
                            },
                            ..column(2.0)
                        },
                    );
                    let k = if open { 1.0 } else { 0.0 };
                    self.panel_groups.push(PanelGroup {
                        label: section.clone(),
                        chevron,
                        content,
                        open: Animated::new(k, self.group_spring),
                        full: 0.0,
                    });
                    rows_parent = content;
                } else {
                    let heading = ui.add_label(
                        self.panel_list,
                        section,
                        TextStyle::BodyEmphasis,
                        Style {
                            padding: padding(10.0, 10.0, if i == 0 { 4.0 } else { 14.0 }, 4.0),
                            flex_shrink: 0.0,
                            ..Default::default()
                        },
                    );
                    if let Some(w) = ui.widget_mut(heading) {
                        w.set_paint(Paint::Secondary);
                    }
                }
            }
            if foldable.is_some()
                && let Some(group) = self.panel_groups.last_mut()
            {
                let row_height =
                    PANEL_ROW_HEIGHT + if item.progress.is_some() { PANEL_PROGRESS_ROOM } else { 0.0 };
                group.full += row_height + if group.full > 0.0 { 2.0 } else { 0.0 };
            }
            let row_node = ui.add(
                rows_parent,
                Widget::container().with_action(ChromeAction::OpenPanelItem(i).id()).with_radius(14.0),
                Style {
                    size: Size {
                        width: auto(),
                        height: length(
                            PANEL_ROW_HEIGHT
                                + if item.progress.is_some() { PANEL_PROGRESS_ROOM } else { 0.0 },
                        ),
                    },
                    padding: padding(10.0, 10.0, 0.0, 0.0),
                    ..row(12.0)
                },
            );
            panel_row_icon(ui, row_node, item, 20.0, favicons);
            let text = ui.add(
                row_node,
                Widget::container(),
                Style {
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    min_size: Size { width: length(0.0), height: auto() },
                    ..column(0.0)
                },
            );
            let title =
                if item.title.trim().is_empty() { display_host(&item.url) } else { item.title.clone() };
            ui.add_label(text, &title, TextStyle::Body, shrinking_label());
            if let Some(progress) = item.progress {
                let track = ui.add(
                    text,
                    Widget::container()
                        .with_background(Background::Fill(Paint::Label, 0.12))
                        .with_radius(CAPSULE),
                    Style {
                        size: Size { width: percent(1.0), height: length(PANEL_PROGRESS_HEIGHT) },
                        margin: Rect {
                            left: length(0.0),
                            right: length(0.0),
                            top: length(3.0),
                            bottom: length(3.0),
                        },
                        flex_shrink: 0.0,
                        ..row(0.0)
                    },
                );
                ui.add(
                    track,
                    Widget::container()
                        .with_background(Background::Fill(Paint::Accent, 1.0))
                        .with_radius(CAPSULE),
                    Style {
                        size: Size { width: percent(progress.clamp(0.0, 1.0)), height: percent(1.0) },
                        ..Default::default()
                    },
                );
            }
            let detail = ui.add_label(text, &item.detail, TextStyle::Footnote, shrinking_label());
            if let Some(w) = ui.widget_mut(detail) {
                w.set_paint(Paint::Secondary);
            }
            for (k, &icon) in item.buttons.iter().take(PANEL_BUTTONS).enumerate() {
                let glyph = Widget::icon(icon, 15.0).with_paint(Paint::Accent);
                icon_button(ui, row_node, ChromeAction::PanelButton(i, k), glyph, 30.0);
            }
            if item.deletable {
                let glyph = Widget::icon(Icon::Close, 14.0).with_paint(Paint::Secondary);
                icon_button(ui, row_node, ChromeAction::DeletePanelItem(i), glyph, 30.0);
            }
        }
        for group in &self.panel_groups {
            let mut style = ui.style(group.content);
            style.size.height = length(group.full * group.open.value);
            ui.set_style(group.content, style);
            ui.set_visible(group.content, group.open.value > 0.0);
        }
        ui.set_visible(self.sections_viewport, false);
        ui.set_visible(self.panel, true);
    }

    /// Whether the next `show_panel` folds its sections: `Some(collapse_older)` makes each
    /// heading a button that folds its rows (a group starts folded unless it's "Today" and
    /// `collapse_older` is set; groups the user toggled keep their state while the panel
    /// stays open); `None` keeps plain headings (a search shows its matches unfolded).
    pub fn set_panel_groups(&mut self, foldable: Option<bool>) {
        self.panel_foldable = foldable;
    }

    /// A freshly opened panel forgets which groups were folded or opened.
    pub fn reset_panel_groups(&mut self) {
        self.panel_group_state.clear();
    }

    /// Folds or opens the panel's `index`th group; its rows and chevron move on springs.
    pub fn toggle_group(&mut self, index: usize) {
        let Some(group) = self.panel_groups.get_mut(index) else { return };
        let open = group.open.target < 0.5;
        group.open.target = if open { 1.0 } else { 0.0 };
        self.panel_group_state.insert(group.label.clone(), open);
    }

    /// Advances the folding groups' springs: the rows' height and the chevron's turn.
    fn animate_groups(&mut self, ui: &mut Ui, dt: f32) {
        let mut changed = false;
        for group in &mut self.panel_groups {
            if group.open.is_settled(0.002) {
                continue;
            }
            group.open.spring = self.group_spring;
            group.open.step(dt);
            let settled = group.open.is_settled(0.002);
            if settled {
                let target = group.open.target;
                group.open.snap(target);
            }
            // The overshoot of a spring may dip below 0 but a height can't.
            let k = group.open.value.max(0.0);
            let mut style = ui.style(group.content);
            style.size.height = length(group.full * k);
            ui.set_style(group.content, style);
            ui.set_visible(group.content, k > 0.0 || !settled);
            if let Some(w) = ui.widget_mut(group.chevron) {
                w.rotation = FOLDED_CHEVRON * (1.0 - group.open.value);
            }
            changed = true;
        }
        if changed {
            // Rows leaving the viewport must not leave the list scrolled past its end.
            let max = (ui.frame(self.panel_list).size.y - ui.frame(self.panel_viewport).size.y).max(0.0);
            if self.panel_scroll > max {
                self.set_panel_scroll(ui, max);
            }
        }
    }

    /// Shows the toolbar's download button with `progress` (0–1) on its bar, or hides it.
    /// `None` progress (size unknown) hides the bar.
    pub fn set_download_indicator(&mut self, ui: &mut Ui, shown: bool, progress: Option<f32>) {
        // Called every frame: only touch the tree on change (in 1 % steps).
        let state = (shown, progress.map(|p| (p.clamp(0.0, 1.0) * 100.0).round() as u8));
        if self.download_state == Some(state) {
            return;
        }
        self.download_state = Some(state);
        ui.set_visible(self.downloads, shown && !self.locked && !self.is_hidden("downloads"));
        ui.set_visible(self.download_track, progress.is_some());
        let mut style = ui.style(self.download_fill);
        style.size.width = percent(progress.unwrap_or(0.0).clamp(0.0, 1.0));
        ui.set_style(self.download_fill, style);
    }

    /// Shows or hides the panel's search row. Hiding it also empties the field.
    pub fn set_panel_searchable(&mut self, ui: &mut Ui, searchable: bool) {
        ui.set_visible(self.panel_search, searchable);
        if !searchable {
            ui.set_field_text(self.panel_search_field, "");
        }
    }

    pub fn panel_search_field(&self) -> NodeId {
        self.panel_search_field
    }

    /// What the panel says when it lists nothing (before `show_panel`).
    pub fn set_panel_empty_text(&mut self, text: String) {
        self.panel_empty = text;
    }

    pub fn set_panel_clear_label(&self, ui: &mut Ui, text: &str) {
        ui.set_text(self.panel_clear_label, text);
    }

    pub fn is_panel_open(&self, ui: &Ui) -> bool {
        ui.is_visible(self.panel) && ui.is_visible(self.sidebar)
    }

    /// Whether `p` (logical px) is over the panel's list.
    pub fn panel_contains(&self, ui: &Ui, p: Vec2) -> bool {
        self.is_panel_open(ui) && ui.frame(self.panel_viewport).contains(p)
    }

    /// Whether `p` (logical px) is over the sidebar's scrolling sections.
    pub fn sections_contains(&self, ui: &Ui, p: Vec2) -> bool {
        ui.is_visible(self.sidebar)
            && ui.is_visible(self.sections_viewport)
            && ui.frame(self.sections_viewport).contains(p)
    }

    /// Scrolls the sidebar's sections by `dy` logical px (wheel: positive scrolls up).
    pub fn scroll_sections(&mut self, ui: &mut Ui, dy: f32) {
        let max = (ui.frame(self.sections).size.y - ui.frame(self.sections_viewport).size.y).max(0.0);
        let scroll = (self.sections_scroll - dy).clamp(0.0, max);
        if scroll == self.sections_scroll {
            return;
        }
        self.sections_scroll = scroll;
        let mut style = ui.style(self.sections);
        style.margin = Rect {
            left: length(0.0),
            right: length(0.0),
            top: length(-self.sections_scroll),
            bottom: length(0.0),
        };
        ui.set_style(self.sections, style);
    }

    /// Scrolls the panel's list by `dy` logical px (wheel: positive scrolls up).
    pub fn scroll_panel(&mut self, ui: &mut Ui, dy: f32) {
        let max = (ui.frame(self.panel_list).size.y - ui.frame(self.panel_viewport).size.y).max(0.0);
        let scroll = (self.panel_scroll - dy).clamp(0.0, max);
        self.set_panel_scroll(ui, scroll);
    }

    fn set_panel_scroll(&mut self, ui: &mut Ui, scroll: f32) {
        self.panel_scroll = scroll;
        let mut style = ui.style(self.panel_list);
        style.margin =
            Rect { left: length(0.0), right: length(0.0), top: length(-scroll), bottom: length(0.0) };
        ui.set_style(self.panel_list, style);
    }

    pub fn close_panel(&mut self, ui: &mut Ui) {
        ui.set_visible(self.panel, false);
        ui.set_visible(self.sections_viewport, true);
    }

    /// Marks private mode in the sidebar, and whether a password lock exists (lock icon).
    /// The number of normal tabs, shown on "N Tabs" while private tabs are open.
    pub fn set_normal_count(&mut self, count: usize) {
        self.normal_count = count;
    }

    /// `hidden`: private tabs are locked away, so their titles are not listed and "Private"
    /// shows a lock; unlocked (or without a lock) it has a chevron that folds the list.
    pub fn set_private(&mut self, ui: &mut Ui, private: bool, has_lock: bool, hidden: bool) {
        self.private_mode = private;
        self.private_hidden = hidden;
        self.update_tab_lists(ui);
        if let Some(w) = ui.widget_mut(self.private_row) {
            w.background = if private { Background::Fill(Paint::Label, 0.08) } else { Background::None };
        }
        let locked = has_lock && hidden;
        ui.set_visible(self.private_lock, locked);
        ui.set_visible(self.private_chevron, !locked);
    }

    /// While private browsing is locked, tab titles and the address stay hidden.
    pub fn set_locked(&mut self, ui: &mut Ui, config: &Config, locked: bool) {
        self.locked = locked;
        // The address bar and the toolbar's page buttons go (or come back).
        self.apply_layout(ui, config, self.window);
        self.update_tab_lists(ui);
        for &pill in &self.pills {
            ui.set_visible(pill, !locked && self.mode != Mode::Narrow);
        }
        if locked {
            ui.set_text(self.address_label, tr("Private Browsing"));
        }
    }

    /// Whole-page fullscreen (F11) on or off: the bars slide up and fade, the sidebar slides
    /// away and the page grows to the whole window (or all of it comes back). Returns whether
    /// that changed; the caller relayouts (the sidebar's slide starts in `apply_layout`).
    pub fn set_presentation(&mut self, on: bool, config: &Config) -> bool {
        if on == self.presentation {
            return false;
        }
        self.presentation = on;
        let spring = chrome_spring(config);
        self.presentation_k.spring = spring;
        self.presentation_k.target = if on { 1.0 } else { 0.0 };
        // Leaving fullscreen brings everything back anyway; entering starts hidden.
        self.revealed = false;
        self.reveal_k.spring = spring;
        self.reveal_k.target = 0.0;
        if !on {
            self.reveal_k.snap(0.0);
        }
        true
    }

    /// F11 fullscreen: shows the bars over the page (`true`) or hides them again. Returns
    /// whether that changed. Outside F11 fullscreen (and in a video's fullscreen) it does
    /// nothing.
    pub fn set_fullscreen_reveal(&mut self, revealed: bool, config: &Config) -> bool {
        let revealed = revealed && self.presentation && !self.page_fullscreen;
        if revealed == self.revealed {
            return false;
        }
        self.revealed = revealed;
        self.reveal_k.spring = chrome_spring(config);
        self.reveal_k.target = if revealed { 1.0 } else { 0.0 };
        true
    }

    /// The bars are brought back over the F11 fullscreen page.
    pub fn fullscreen_revealed(&self) -> bool {
        self.revealed
    }

    /// The bottom edge (logical px) of the revealed bars (the lowest one shown), for hiding
    /// them again once the pointer leaves.
    pub fn revealed_bottom(&self, ui: &Ui) -> f32 {
        [self.bar, self.tab_strip, self.bookmarks.bar]
            .into_iter()
            .filter(|&n| ui.is_visible(n))
            .map(|n| {
                let f = ui.frame(n);
                f.origin.y + f.size.y
            })
            .fold(0.0, f32::max)
    }

    /// Whole-page fullscreen (F11) is on.
    pub fn presentation(&self) -> bool {
        self.presentation
    }

    /// Something is fullscreen — the whole page (F11) or an element of it (video): Axion's
    /// chrome is out of the way, so nothing but transient UI may cover the page.
    pub fn is_fullscreen(&self) -> bool {
        self.presentation || self.page_fullscreen
    }

    /// How far the chrome has given way to the page (0 shown … 1 page only).
    fn chrome_away(&self) -> f32 {
        if self.page_fullscreen { 1.0 } else { settled_value(&self.presentation_k) }
    }

    /// How far the bars are out of sight (0 shown … 1 gone): F11's transition, less a reveal.
    fn bars_away(&self) -> f32 {
        settled_value(&self.presentation_k) * (1.0 - settled_value(&self.reveal_k))
    }

    /// The separate tab row should be slid away (a lone tab, `layout.hide_single_tab_bar`).
    fn strip_wanted_away(&self) -> bool {
        self.hide_lone_tab && self.lone_tab
    }

    /// Points `strip_k` at the row's shown/away state; the first target is taken at once.
    fn retarget_strip(&mut self, config: &Config) {
        self.strip_k.spring = chrome_spring(config);
        self.aim_strip();
    }

    /// Sets `strip_k`'s target from the lone-tab state (the first one is taken at once).
    fn aim_strip(&mut self) {
        let target = if self.strip_wanted_away() { 0.0 } else { 1.0 };
        self.strip_k.target = target;
        if !self.strip_placed {
            self.strip_placed = true;
            self.strip_k.snap(target);
        }
    }

    /// The separate tab row is sliding in or away (the page follows it every frame).
    pub fn strip_moving(&self) -> bool {
        !self.strip_k.is_settled(PRESENTATION_SETTLED)
    }

    /// How much of the separate tab row is shown (0-1), exactly its target once settled.
    fn strip_shown(&self) -> f32 {
        settled_value(&self.strip_k)
    }

    /// The room the separate tab row (with its gap) takes under the toolbar, `shown` of it.
    fn strip_room(tab_bar: TabBarStyle, shown: f32) -> f32 {
        if tab_bar == TabBarStyle::Separate { (TAB_STRIP_HEIGHT + TAB_STRIP_GAP) * shown } else { 0.0 }
    }

    /// F11 fullscreen has fully hidden the bars (and they aren't being revealed).
    fn chrome_gone(&self) -> bool {
        self.presentation
            && self.presentation_k.is_settled(PRESENTATION_SETTLED)
            && self.reveal_k.target <= 0.0
            && self.reveal_k.is_settled(PRESENTATION_SETTLED)
    }

    /// The bars' state for [`bars_shown`].
    fn bars_state(&self) -> BarsState {
        BarsState {
            separate: self.tab_bar == TabBarStyle::Separate,
            bookmarks: self.bookmarks.shown,
            bare: self.locked || self.playlist_page,
            page_fullscreen: self.page_fullscreen,
            gone: self.chrome_gone(),
        }
    }

    /// Places the bar, the tab row and the bookmarks bar for the F11 transition: they slide
    /// up out of the window together and fade, and are gone once out of sight (no glass over
    /// the page). A no-op shift while not fullscreen.
    fn place_bars(&self, ui: &mut Ui) {
        let away = self.bars_away();
        // Far enough that the lowest of them (the bookmarks bar) leaves the window.
        let shift = away * (self.bookmarks_top + BOOKMARKS_BAR_HEIGHT + TAB_STRIP_GAP);
        let shown = bars_shown(self.bars_state());
        for (node, top, shown) in [
            (self.bar, self.bar_top, shown.bar),
            (self.tab_strip, self.strip_top, shown.tab_strip),
            (self.bookmarks.bar, self.bookmarks_top, shown.bookmarks),
        ] {
            let mut style = ui.style(node);
            let wanted = length(top - shift);
            if style.inset.top != wanted {
                style.inset.top = wanted;
                ui.set_style(node, style);
            }
            let strip = node == self.tab_strip;
            // The tab row fades as it slides away (a lone tab); it is gone once away.
            let fade = if strip { self.strip_shown().powi(2) } else { 1.0 };
            ui.set_opacity(node, (1.0 - away) * fade);
            ui.set_visible(node, shown && (!strip || self.strip_shown() > STRIP_GONE));
        }
        // Flat mode's toolbar surface follows the bars (its height follows the page's top).
        ui.set_opacity(self.toolbar_band, 1.0 - away);
    }

    /// Advances the sidebar's slide and the F11 fullscreen transition. Call every frame.
    pub fn animate_all(&mut self, ui: &mut Ui, dt: f32) {
        let moving = !self.presentation_k.is_settled(PRESENTATION_SETTLED)
            || !self.reveal_k.is_settled(PRESENTATION_SETTLED);
        if moving || self.presentation {
            self.presentation_k.step(dt);
            self.reveal_k.step(dt);
            self.place_bars(ui);
        }
        if self.strip_moving() {
            self.strip_k.step(dt);
            self.place_bars(ui);
        }
        self.animate(ui, dt);
    }

    /// Centres the address field (separate bar) or the tab capsule holding it (compact bar) on
    /// the toolbar's centre line, whatever the two button groups' widths: the item gets margins that leave
    /// exactly the symmetrical room (see `centred_margins`). Reads the groups' frames of the last
    /// layout, which do not depend on the item's own size, so it settles in one pass.
    ///
    /// The centre line is the toolbar's: the window's centre, or with a docked sidebar the centre
    /// of the area beside it (the page card's centre line, as in Safari). It follows the
    /// sidebar's slide, so there is no jump. Compact bar: the capsule of tabs (the address is
    /// the open tab) is the symmetric item, so the tabs fill the room both groups leave.
    fn centre_address(&self, ui: &mut Ui) {
        let bar = ui.frame(self.bar);
        if bar.size.x <= 0.0 {
            return;
        }
        let mut left = bar.origin.x;
        let mut right = bar.origin.x + bar.size.x;
        if ui.is_visible(self.nav) {
            let f = ui.frame(self.nav);
            left = f.origin.x + f.size.x + GROUP_GAP;
        }
        if ui.is_visible(self.actions) {
            right = ui.frame(self.actions).origin.x - GROUP_GAP;
        }
        let separate = self.tab_bar == TabBarStyle::Separate;
        let max = if separate { self.address_max } else { f32::INFINITY };
        let (ml, mr) = centred_margins(left, right, bar.origin.x + bar.size.x / 2.0, max);
        let node = if separate { self.address } else { self.tab_capsule };
        let mut style = ui.style(node);
        let (wl, wr) = (length(ml), length(mr));
        if style.margin.left != wl || style.margin.right != wr {
            style.margin.left = wl;
            style.margin.right = wr;
            ui.set_style(node, style);
        }
    }

    /// Keeps the loading line inside the address field. Its insets alone resolved against the
    /// field's unclamped width (the separate tab bar caps the field), so it ran past the end.
    fn fit_progress(&self, ui: &mut Ui) {
        let width = (ui.frame(self.address).size.x - 2.0 * PROGRESS_INSET).max(0.0);
        let mut style = ui.style(self.progress);
        let wanted = length(width);
        if style.size.width != wanted {
            style.size.width = wanted;
            style.inset.right = auto();
            ui.set_style(self.progress, style);
        }
    }

    /// Sizes each grouped tab's colour line to the tab as laid out: insets and percentages of
    /// an absolute child resolve against the tab's unsqueezed width.
    fn fit_group_markers(&self, ui: &mut Ui) {
        for &(marker, pill) in &self.group_markers {
            let width = ui.frame(pill).size.x;
            if width <= 1.0 {
                continue;
            }
            let wanted = length(width * GROUP_MARKER_SHARE);
            let mut style = ui.style(marker);
            if style.size.width != wanted {
                style.size.width = wanted;
                style.inset.left = length(width * (1.0 - GROUP_MARKER_SHARE) / 2.0);
                ui.set_style(marker, style);
            }
        }
    }

    /// Advances the sidebar's slide (and the tabs' widths, the bookmarks bar's fit). Call
    /// every frame.
    pub fn animate(&mut self, ui: &mut Ui, dt: f32) {
        self.animate_groups(ui, dt);
        self.now_playing.animate(ui, dt);
        self.animate_tab_widths(ui, dt);
        self.fit_bookmarks(ui);
        self.centre_address(ui);
        self.fit_progress(ui);
        self.fit_group_markers(ui);
        if self.slide.is_settled(SLIDE_SETTLED) {
            if self.slide.target < 0.0 && ui.is_visible(self.sidebar) {
                ui.set_visible(self.sidebar, false);
            }
            return;
        }
        self.slide.step(dt);
        let mut side = ui.style(self.sidebar);
        side.inset.left = length(self.slide.value);
        ui.set_style(self.sidebar, side);
    }

    /// Positions the toolbar and sidebar for the window size (logical px).
    pub fn apply_layout(&mut self, ui: &mut Ui, config: &Config, window: Vec2) {
        self.window = window;
        let layout_in_use = config.effective_layout();
        let l = &layout_in_use;
        self.mode = if window.x >= l.wide_from {
            Mode::Wide
        } else if window.x >= l.narrow_below {
            Mode::Regular
        } else {
            Mode::Narrow
        };
        self.address_max = l.address_max_width;
        self.docked = self.sidebar_docked(config);
        self.stack_sidebar(ui);
        let show_sidebar = self.sidebar_open() && !self.is_fullscreen();
        let m = l.margin;

        // Docked, the toolbar starts where the (possibly sliding) sidebar ends.
        let bar_left = if self.docked { self.docked_sidebar_width(config).max(0.0) + m } else { m };
        let mut bar_style = ui.style(self.bar);
        self.bar_top = m;
        bar_style.inset = Rect { left: length(bar_left), right: length(m), top: length(m), bottom: auto() };
        bar_style.display = if self.page_fullscreen { Display::None } else { Display::Flex };
        ui.set_style(self.bar, bar_style);

        // Separate tab bar: the address alone in the toolbar, the tabs in a row below.
        if self.tab_bar != l.tab_bar {
            self.tab_widths.ready = false;
        }
        self.tab_bar = l.tab_bar;
        self.hide_lone_tab = l.hide_single_tab_bar;
        self.destructive = config.appearance.destructive;
        self.retarget_strip(config);
        ui.set_visible(self.home_button, l.home_button);
        self.hidden_buttons.clone_from(&config.layout.hidden_toolbar_buttons);
        let separate = l.tab_bar == TabBarStyle::Separate;
        ui.set_visible(self.tab_capsule, !separate);
        ui.set_visible(self.address_slot, separate);
        let mut strip = ui.style(self.tab_strip);
        // Left and width follow the tabs (see `animate_tab_widths`).
        let area = (bar_left, (window.x - bar_left - m).max(0.0));
        if area != self.tab_widths.strip_area {
            self.tab_widths.strip_area = area;
            self.tab_widths.strip_applied = (-1.0, -1.0);
        }
        self.strip_top = m + l.bar_height + TAB_STRIP_GAP;
        strip.inset.top = length(self.strip_top);
        strip.inset.bottom = auto();
        strip.inset.right = auto();
        ui.set_style(self.tab_strip, strip);
        self.layout_bookmarks_bar(ui, config, bar_left, window.x);
        let widths = &mut self.tab_widths;
        widths.preferred = l.tab_width;
        widths.compact_max =
            if l.compact_tab_max_width > 0.0 { l.compact_tab_max_width } else { f32::INFINITY };
        widths.editing_width = l.compact_address_width;
        widths.address_width.spring = widths.width.spring;
        widths.address_applied = -1.0;
        widths.address_fit = None;
        widths.min = l.tab_min_width;
        widths.floor = l.tab_icon_width.min(l.tab_min_width);
        widths.pinned = l.pinned_tab_width;
        widths.reduce_motion = config.glass.reduce_motion;
        widths.width.spring = Spring::new(
            config.motion.smooth.response * config.motion.speed,
            config.glass.damping(config.motion.smooth.damping),
        );
        widths.address_width.spring = widths.width.spring;
        widths.strip_extra.spring = widths.width.spring;
        widths.applied = -1.0;
        let widths_floor = l.tab_icon_width.min(l.tab_min_width);
        let mut address = ui.style(self.address);
        if separate {
            // Not the tiled compact segment's fixed width (`animate_tab_widths`): it fills the
            // room between the groups, up to its maximum.
            address.flex_grow = 1.0;
            address.flex_basis = length(0.0);
            address.size.width = auto();
            address.max_size = Size { width: auto(), height: auto() };
            address.min_size = Size { width: length(0.0), height: auto() };
            // On its own between the groups it is as tall as the buttons' capsules.
            address.size.height = length(BAR_CAPSULE);
        } else {
            address.size.height = length(SEGMENT_HEIGHT);
            address.max_size = Size { width: auto(), height: auto() };
            if self.tiled() {
                // As wide as every other tab (`animate_tab_widths` sets the width).
                address.flex_grow = 0.0;
                address.flex_basis = auto();
                address.min_size = Size { width: length(widths_floor), height: auto() };
            } else {
                // Alone in the capsule (narrow window, locked): it takes the room.
                address.flex_grow = ACTIVE_SEGMENT_GROW;
                address.flex_basis = length(0.0);
                address.size.width = auto();
                address.min_size = Size { width: length(ACTIVE_SEGMENT_MIN), height: auto() };
            }
        }
        ui.set_style(self.address, address);

        // The sidebar slides in and out on a spring (see `animate`).
        let hidden_x = -(l.sidebar_width + SLIDE_OVERSHOOT);
        if show_sidebar && !ui.is_visible(self.sidebar) {
            self.slide.snap(hidden_x);
        }
        // A rounded glass card at a margin from the window's edges (docked: the page margin, so
        // it and the page card beside it share one gap).
        let gap = if self.docked { l.page_margin } else { l.margin };
        self.slide.target = if show_sidebar { gap } else { hidden_x };
        let motion = &config.motion;
        self.slide.spring = if config.glass.reduce_motion {
            Spring::new(0.2, 1.0)
        } else {
            Spring::new(motion.smooth.response * motion.speed, config.glass.damping(motion.smooth.damping))
        };
        self.group_spring = self.slide.spring;
        let mut side = ui.style(self.sidebar);
        side.size = Size { width: length(l.sidebar_width), height: auto() };
        side.inset =
            Rect { left: length(self.slide.value), right: auto(), top: length(gap), bottom: length(gap) };
        side.display =
            if show_sidebar || ui.is_visible(self.sidebar) { Display::Flex } else { Display::None };
        ui.set_style(self.sidebar, side);
        let flat = config.glass.is_flat();
        if let Some(w) = ui.widget_mut(self.sidebar) {
            // Docked it's a panel beside the page; floating it needs more separation.
            w.background =
                Background::Glass(if self.docked { GlassLevel::Regular } else { GlassLevel::Thick });
            // Flat: a docked sidebar is a full-height panel (square), a floating one a card.
            w.radius = if flat && self.docked { 0.0 } else { l.sidebar_corner_radius };
        }
        // Flat: the address field is a field sunk into the toolbar (separate bar) or a pill
        // raised from the tab capsule (compact).
        if let Some(w) = ui.widget_mut(self.address) {
            w.flat_role = if separate { FlatRole::Field } else { FlatRole::Raised };
        }

        // Locked private browsing and the Playlist page show no address bar, tab row or page
        // buttons: only the sidebar's button remains.
        let bare = self.locked || self.playlist_page;
        // Flat: the toolbar rows lie on one surface spanning the window beside a docked sidebar,
        // down to the page's top edge. Its groups are bare; with no toolbar the sidebar button
        // stands on a card of its own.
        let band_left = self.docked_sidebar_width(config).max(0.0);
        let band_height = self.page_rect(config, window).origin.y;
        let band = flat && !bare && !self.page_fullscreen && band_height > 0.0;
        ui.set_visible(self.toolbar_band, band);
        let mut band_style = ui.style(self.toolbar_band);
        band_style.inset = Rect { left: length(band_left), right: auto(), top: length(0.0), bottom: auto() };
        band_style.size =
            Size { width: length((window.x - band_left).max(0.0)), height: length(band_height) };
        ui.set_style(self.toolbar_band, band_style);
        for group in [self.nav, self.actions] {
            if let Some(w) = ui.widget_mut(group) {
                w.flat_role = if bare { FlatRole::Auto } else { FlatRole::Bare };
            }
        }
        let narrow = self.mode == Mode::Narrow || bare;
        // With the sidebar open, its own header holds the toggle (and the window buttons).
        ui.set_visible(self.bar_sidebar_button, !show_sidebar);
        self.layout_lights(ui, config, show_sidebar);
        ui.set_visible(self.forward, !narrow);
        for &pill in &self.pills {
            ui.set_visible(pill, !narrow);
        }
        ui.set_visible(self.overview, !narrow);
        // Compact bar: the page menu sits in the actions group, not in the (tab-wide) segment.
        let bar_menu = !separate && !narrow;
        ui.set_visible(self.page_menu_bar, bar_menu);
        ui.set_visible(self.page_menu, !bar_menu);
        ui.set_visible(self.tab_count, narrow);
        // With the sidebar open (its header holds the toggle) a locked bar's left group would
        // be an empty sliver.
        ui.set_visible(self.nav, !(bare && show_sidebar));
        ui.set_visible(self.actions, !self.playlist_page);
        if bare {
            // Locked private browsing shows no address bar, tab row or page buttons.
            for &node in &self.lock_hidden {
                ui.set_visible(node, false);
            }
            ui.set_visible(self.downloads, false);
        } else {
            // Unlocked again (or never locked): the page buttons the lock hid come back.
            ui.set_visible(self.back, true);
            ui.set_visible(self.share, !self.is_hidden("share"));
            ui.set_visible(self.new_tab, !self.is_hidden("new_tab"));
            ui.set_visible(self.extensions, self.extensions_shown && !self.is_hidden("extensions"));
            let downloads = self.download_state.is_some_and(|(shown, _)| shown);
            ui.set_visible(self.downloads, downloads && !self.is_hidden("downloads"));
        }
        // The bar, tab row and bookmarks bar: where F11 fullscreen has them now, and which
        // of them are shown at all (locked, fullscreen; see `bars_shown`).
        self.place_bars(ui);
    }

    /// Shows the window buttons where they belong and sizes them from the config: custom
    /// decorations only, never in fullscreen; on the left they sit in the sidebar's header
    /// while the sidebar is open (docked or floating) and in the toolbar otherwise, on the
    /// right always at the toolbar's end.
    fn layout_lights(&mut self, ui: &mut Ui, config: &Config, show_sidebar: bool) {
        let layout = &config.layout;
        if self.lights_layout != *layout {
            self.lights_layout = layout.clone();
        }
        let wanted = crate::window_frame::lights_wanted(config, self.is_fullscreen());
        let left = config.window.controls_side == ControlsSide::Left;
        let shown = [wanted && left && !show_sidebar, wanted && !left, wanted && left && show_sidebar];
        let beside = (layout.traffic_light_margin - GROUP_GAP).max(0.0);
        let look = (LightColors::from_config(config), layout.traffic_light_ring);
        let geometry = (
            layout.traffic_light_size,
            layout.traffic_light_glyph,
            layout.traffic_light_pill_padding,
            layout.traffic_light_hover_grow,
        );
        if geometry != self.lights_geometry {
            self.lights_geometry = geometry;
            self.lights_dirty = true;
        }
        if look != self.lights_look {
            self.lights_look = look;
            self.lights_dirty = true;
        }
        let hovered = self.lights_state.hovered();
        for (i, (set, shown)) in self.lights.iter().zip(shown).enumerate() {
            if ui.is_visible(set.group) != shown {
                self.lights_dirty = true;
            }
            ui.set_visible(set.group, shown);
            let mut style = ui.style(set.group);
            style.gap = Size { width: length(layout.traffic_light_gap), height: length(0.0) };
            style.padding = lights_padding(layout);
            style.margin = match i {
                0 => Rect { left: length(0.0), right: length(beside), top: length(0.0), bottom: length(0.0) },
                1 => Rect { left: length(beside), right: length(0.0), top: length(0.0), bottom: length(0.0) },
                // The sidebar's header pushes the toggle to the far end.
                _ => Rect { left: length(0.0), right: auto(), top: length(0.0), bottom: length(0.0) },
            };
            if style != ui.style(set.group) {
                ui.set_style(set.group, style);
            }
            for light in Light::ALL {
                let k = light.index();
                let m = light_metrics(layout, hovered == Some(light));
                apply_light_metrics(ui, set.discs[k], set.inners[k], set.glyphs[k], &m);
            }
        }
        self.bar_lights_inset = if shown[0] {
            crate::window_frame::lights_inset(
                layout.traffic_light_size,
                layout.traffic_light_gap,
                layout.traffic_light_pill_padding,
                layout.traffic_light_margin,
            )
        } else {
            0.0
        };
    }

    /// Whether a press at `p` on empty chrome moves the window: the toolbar's, the tab row's and
    /// the bookmarks bar's free space (gaps between and around their buttons and tabs), the
    /// margin above them and the sidebar's header. Buttons, tabs, fields and everything that
    /// lies above the bars (popovers, sheets) are not.
    pub fn is_drag_region(&self, ui: &Ui, config: &Config, p: Vec2) -> bool {
        if self.is_fullscreen() || p.y < 0.0 || p.y >= self.page_rect(config, self.window).origin.y {
            return false;
        }
        let Some(node) = ui.hit(p) else { return true };
        if ui.hit_action(p).is_some() {
            return false;
        }
        if ui.widget(node).is_some_and(|w| {
            matches!(
                w.kind,
                axion_ui::WidgetKind::TextField(_)
                    | axion_ui::WidgetKind::Toggle { .. }
                    | axion_ui::WidgetKind::Slider { .. }
                    | axion_ui::WidgetKind::Segmented { .. }
            )
        }) {
            return false;
        }
        if node == self.sidebar {
            return ui.frame(self.sidebar_header).contains(p);
        }
        // The padding of the capsule around the window buttons is free space like the header.
        if self.lights.iter().any(|set| set.group == node) {
            return true;
        }
        let bars = [self.bar, self.tab_strip, self.bookmarks.bar];
        let mut at = Some(node);
        while let Some(n) = at {
            // A popover is built inside the bar it flows out of, but floats above it.
            if ui.widget(n).is_some_and(|w| w.overlay) {
                return false;
            }
            if bars.contains(&n) {
                return true;
            }
            at = ui.parent(n);
        }
        false
    }

    /// The disc of `light` in the first set that is shown (capture aids).
    pub fn light_node(&self, light: Light) -> Option<NodeId> {
        self.lights.first().map(|set| set.discs[light.index()])
    }

    /// The light a node belongs to (the disc or its glyph), if any.
    fn light_at(&self, node: NodeId) -> Option<Light> {
        self.lights.iter().find_map(|set| {
            Light::ALL.into_iter().find(|l| {
                let i = l.index();
                set.discs[i] == node || set.inners[i] == node || set.glyphs[i] == node
            })
        })
    }

    /// Draws the window buttons for the pointer (`hovered`: the button under it, `pressed`: the
    /// held one), whether the window is in front and whether it is maximized. Call every frame.
    pub fn update_lights(
        &mut self,
        ui: &mut Ui,
        hovered: Option<NodeId>,
        pressed: Option<NodeId>,
        focused: bool,
        maximized: bool,
    ) {
        let mut state = self.lights_state;
        state.set_hovered(hovered.and_then(|n| self.light_at(n)));
        state.set_pressed(pressed.and_then(|n| self.light_at(n)));
        state.set_focused(focused);
        state.set_maximized(maximized);
        if state == self.lights_state && !self.lights_dirty {
            return;
        }
        self.lights_state = state;
        self.lights_dirty = false;
        for set in &self.lights {
            if let Some(w) = ui.widget_mut(set.group) {
                w.background =
                    Background::TintedGlass(GlassLevel::Thick, Paint::Fixed(self.lights_look.0.pill));
            }
            for light in Light::ALL {
                let look = state.look(light, &self.lights_look.0);
                let i = light.index();
                let (disc, inner, glyph) = (set.discs[i], set.inners[i], set.glyphs[i]);
                let m = light_metrics(&self.lights_layout, state.hovered() == Some(light));
                apply_light_metrics(ui, disc, inner, glyph, &m);
                if let Some(w) = ui.widget_mut(inner) {
                    w.background = Background::Fill(Paint::Fixed(look.color), 1.0);
                }
                if let Some(w) = ui.widget_mut(disc) {
                    w.background = Background::Fill(Paint::Fixed(look.ring), 1.0);
                    if light == Light::Zoom
                        && let Some(tooltip) = &mut w.tooltip
                    {
                        tooltip.label = if maximized { tr("Reduce Size") } else { tr("Maximize") }.to_owned();
                    }
                }
                if let Some(w) = ui.widget_mut(glyph) {
                    w.set_paint(Paint::Fixed(look.glyph_color));
                }
                ui.set_icon(glyph, look.glyph);
                ui.set_visible(glyph, look.glyph_shown);
            }
        }
    }

    /// The page's rectangle (logical px): below the toolbar, beside a docked sidebar, with a
    /// small margin to the window edges so its rounded corners read as a card.
    pub fn page_rect(&self, config: &Config, window: Vec2) -> Frame {
        self.card_rect(
            config,
            window,
            self.chrome_away(),
            self.docked_sidebar_width(config),
            self.strip_shown(),
        )
    }

    /// The page card for a docked sidebar `sidebar` wide, with the chrome `away` (0–1) gone
    /// (F11: the card's margins shrink away as the chrome leaves).
    fn card_rect(&self, config: &Config, window: Vec2, away: f32, sidebar: f32, strip: f32) -> Frame {
        if away >= 1.0 {
            return Frame { origin: Vec2::ZERO, size: window };
        }
        let layout_in_use = config.effective_layout();
        let l = &layout_in_use;
        // The page's left edge follows the sidebar as it slides.
        let left = sidebar + l.page_margin;
        let strip = Self::strip_room(l.tab_bar, strip) + self.bookmarks_room();
        let top = l.margin + l.bar_height + strip + l.margin / 2.0;
        let keep = 1.0 - away;
        let origin = Vec2::new(left, top) * keep;
        let size = window - origin - Vec2::splat(l.page_margin * keep);
        Frame { origin, size: size.max(Vec2::ONE) }
    }

    /// The page card's corner radius (logical px): square while fullscreen.
    pub fn page_corner_radius(&self, config: &Config) -> f32 {
        config.effective_layout().page_corner_radius * (1.0 - self.chrome_away())
    }

    /// The page's rectangle once the sidebar's slide and the F11 transition have settled (see
    /// [`Self::page_rect`]).
    pub fn settled_page_rect(&self, config: &Config, window: Vec2) -> Frame {
        if self.page_fullscreen || self.presentation {
            return Frame { origin: Vec2::ZERO, size: window };
        }
        let sidebar = if self.docked {
            let width = config.layout.sidebar_width;
            (width + self.slide.target).clamp(0.0, width + config.effective_layout().page_margin)
        } else {
            0.0
        };
        self.card_rect(config, window, 0.0, sidebar, self.strip_k.target)
    }

    /// The toolbar node: popovers that should flow out of the bar's glass live in it.
    pub fn bar_node(&self) -> NodeId {
        self.bar
    }

    /// The active tab segment's frame (logical px), for attaching the suggestion list.
    pub fn address_frame(&self, ui: &Ui) -> Frame {
        ui.frame(self.address)
    }

    /// The page menu button's frame (logical px), for anchoring the menu.
    pub fn page_menu_frame(&self, ui: &Ui) -> Frame {
        ui.frame(if ui.is_visible(self.page_menu_bar) { self.page_menu_bar } else { self.page_menu })
    }

    /// Shows the current account on the account button.
    pub fn set_account(
        &self,
        ui: &mut Ui,
        name: &str,
        initials: &str,
        color: Color,
        picture: Option<&crate::home::Image>,
    ) {
        ui.set_text(self.account_name, name);
        ui.set_text(self.account_initials, initials);
        ui.set_visible(self.account_initials, picture.is_none());
        ui.set_visible(self.account_picture, picture.is_some());
        if let Some(picture) = picture {
            ui.set_image(self.account_picture, Some(picture.clone()));
        }
        if let Some(w) = ui.widget_mut(self.account_avatar) {
            w.background = Background::Fill(Paint::Fixed(color), 1.0);
        }
    }

    /// Shows or hides the dot on the account button that says an update is available.
    pub fn set_update_badge(&self, ui: &mut Ui, shown: bool) {
        ui.set_visible(self.update_badge, shown);
    }

    /// The account button (logical px), where the account menu rises from.
    pub fn account_frame(&self, ui: &Ui) -> Frame {
        ui.frame(self.account)
    }

    /// The sidebar, the plane the account menu's glass belongs to.
    pub fn sidebar_node(&self) -> NodeId {
        self.sidebar
    }

    /// Shows the Now Playing card (`None` hides it).
    pub fn set_now_playing(&mut self, ui: &mut Ui, config: &Config, now: Option<&NowPlaying>) {
        self.now_playing.set(ui, config, now);
    }

    /// The card's artwork (see [`Art`]).
    pub fn set_now_playing_art(&mut self, ui: &mut Ui, art: Art) {
        self.now_playing.set_art(ui, art);
    }

    /// Lifts the card out of the account menu's way (logical px).
    pub fn now_playing_rest_frame(&self, ui: &Ui) -> Option<axion_compositor::Rect> {
        self.now_playing.rest_frame(ui)
    }

    pub fn set_now_playing_lift(&self, ui: &mut Ui, lift: f32) {
        self.now_playing.set_lift(ui, lift);
    }

    /// The Now Playing card's progress slider.
    pub fn now_playing_scrubber(&self) -> NodeId {
        self.now_playing.scrubber()
    }

    /// The progress slider moved: the second to seek to.
    pub fn now_playing_seek(&mut self, value: f32) -> Option<f64> {
        self.now_playing.seek_to(value)
    }

    /// The toolbar's download button (logical px), for anchoring the downloads popover.
    pub fn downloads_frame(&self, ui: &Ui) -> Frame {
        ui.frame(self.downloads)
    }

    /// Whether the user hid the toolbar button `name` (`layout.hidden_toolbar_buttons`).
    fn is_hidden(&self, name: &str) -> bool {
        self.hidden_buttons.iter().any(|b| b == name)
    }

    /// The toolbar button under `node` (a node of the toolbar, or one of its children).
    pub fn toolbar_button_at(&self, ui: &Ui, node: NodeId) -> Option<crate::context_registry::ToolbarButton> {
        use crate::context_registry::ToolbarButton;
        let buttons = [
            (self.share, ToolbarButton::Share),
            (self.new_tab, ToolbarButton::NewTab),
            (self.extensions, ToolbarButton::Extensions),
            (self.downloads, ToolbarButton::Downloads),
            (self.home_button, ToolbarButton::Home),
        ];
        let mut at = Some(node);
        while let Some(n) = at {
            if let Some((_, button)) = buttons.iter().find(|(b, _)| *b == n) {
                return Some(*button);
            }
            at = ui.parent(n);
        }
        None
    }

    /// Whether `node` lies in the toolbar (the bar), outside its address field.
    pub fn in_bar(&self, ui: &Ui, node: NodeId) -> bool {
        let mut at = Some(node);
        while let Some(n) = at {
            if n == self.address_slot || n == self.address_field {
                return false;
            }
            if n == self.bar {
                return true;
            }
            at = ui.parent(n);
        }
        false
    }

    /// Shows or hides the toolbar's extensions button (`extensions.enabled`).
    pub fn set_extensions_button(&mut self, ui: &mut Ui, shown: bool) {
        if self.extensions_shown != shown {
            self.extensions_shown = shown;
            ui.set_visible(self.extensions, shown && !self.locked && !self.is_hidden("extensions"));
        }
    }

    /// The toolbar's extensions button (logical px), for anchoring its popover.
    pub fn extensions_frame(&self, ui: &Ui) -> Frame {
        ui.frame(self.extensions)
    }

    /// The toolbar's share button (logical px), where toasts for it appear.
    pub fn share_frame(&self, ui: &Ui) -> Frame {
        ui.frame(self.share)
    }

    pub fn shield_frame(&self, ui: &Ui) -> Frame {
        ui.frame(self.shield)
    }

    /// The address field's speaker: shown while the active tab plays sound or is muted.
    /// The Playlist page opens or closes: the toolbar, address and tab row give way (or come
    /// back).
    pub fn set_playlist_page(&mut self, ui: &mut Ui, config: &Config, on: bool) {
        if self.playlist_page == on {
            return;
        }
        self.playlist_page = on;
        self.mark_playlist_row(ui);
        self.apply_layout(ui, config, self.window);
    }

    /// The selection highlight (the thin glass capsule) sits on the Playlist row while its
    /// page is up; the tab rows give theirs up (`sync_tabs`).
    fn mark_playlist_row(&mut self, ui: &mut Ui) {
        if let Some(row) = self.playlist_row
            && let Some(w) = ui.widget_mut(row)
        {
            w.background =
                if self.playlist_page { Background::Glass(GlassLevel::Thin) } else { Background::None };
        }
    }

    /// The Playlist button of the address field: hidden (`None`), or add (`Some(false)`) /
    /// already saved (`Some(true)`).
    pub fn set_playlist_button(&mut self, ui: &mut Ui, state: Option<bool>) {
        self.playlist_wanted = state.is_some();
        let room = self.extras_fit() && !(self.capture_wanted && self.tab_widths.address_fit.is_some());
        ui.set_visible(self.playlist_button, self.playlist_wanted && room);
        if let Some(added) = state {
            ui.set_icon(self.playlist_icon, if added { Icon::Playlist } else { Icon::PlaylistAdd });
            if let Some(w) = ui.widget_mut(self.playlist_icon) {
                w.set_paint(if added { Paint::Accent } else { Paint::Label });
            }
        }
    }

    /// The Translate button: hidden (`None`), or shown (`Some(active)`, lit while the page is
    /// translated).
    pub fn set_translate_button(&mut self, ui: &mut Ui, state: Option<bool>) {
        self.translate_wanted = state.is_some();
        ui.set_visible(self.translate_button, self.translate_wanted && self.extras_fit());
        if let (Some(active), Some(w)) = (state, ui.widget_mut(self.translate_icon)) {
            w.set_paint(if active { Paint::Accent } else { Paint::Label });
        }
    }

    /// The network chip: hidden (`None`), or shown with the route's state (green: connected,
    /// accent: connecting, red: down, grey: this site goes direct).
    pub fn set_network_chip(&mut self, ui: &mut Ui, chip: Option<crate::network::ChipState>, session: bool) {
        use crate::network::ChipState;
        self.network_wanted = chip;
        ui.set_visible(self.network_label, chip.is_some() && session);
        ui.set_visible(self.network_button, chip.is_some() && self.extras_fit());
        let Some(state) = chip else { return };
        ui.set_icon(
            self.network_icon,
            match state {
                ChipState::Down => Icon::WifiOff,
                ChipState::Bypassed => Icon::GlobeLock,
                ChipState::Up | ChipState::Connecting => Icon::Network,
            },
        );
        if let Some(w) = ui.widget_mut(self.network_icon) {
            w.set_paint(match state {
                ChipState::Up => Paint::Shield,
                ChipState::Connecting => Paint::Accent,
                ChipState::Down => Paint::Fixed(Color::rgb(0xE2453A)),
                ChipState::Bypassed => Paint::Secondary,
            });
        }
    }

    pub fn network_button_frame(&self, ui: &Ui) -> Frame {
        ui.frame(self.network_button)
    }

    /// The circuit button: shown for pages that go through Tor.
    pub fn set_circuit_button(&mut self, ui: &mut Ui, shown: bool) {
        self.circuit_wanted = shown;
        ui.set_visible(self.circuit_button, shown && self.extras_fit());
    }

    /// The lock of the page info popover: hidden (`None`), or shown with this glyph and colour
    /// (`None` colour: the default secondary).
    pub fn set_page_info(&mut self, ui: &mut Ui, look: Option<(Icon, Option<Color>)>) {
        self.page_info_wanted = look.is_some() && !self.locked;
        match self.tab_widths.address_fit {
            Some((fit, _, _)) => ui.set_visible(self.page_info_button, self.page_info_wanted && fit.shield),
            None => ui.set_visible(self.page_info_button, self.page_info_wanted),
        }
        if let Some((icon, color)) = look {
            ui.set_icon(self.page_info_icon, icon);
            if let Some(w) = ui.widget_mut(self.page_info_icon) {
                w.set_paint(color.map_or(Paint::Secondary, Paint::Fixed));
            }
        }
    }

    pub fn page_info_frame(&self, ui: &Ui) -> Frame {
        ui.frame(self.page_info_button)
    }

    pub fn circuit_button_frame(&self, ui: &Ui) -> Frame {
        ui.frame(self.circuit_button)
    }

    /// The speaker in the address field (the tab volume popover's anchor).
    pub fn audio_button_frame(&self, ui: &Ui) -> Frame {
        ui.frame(self.audio_button)
    }

    pub fn translate_button_frame(&self, ui: &Ui) -> Frame {
        ui.frame(self.translate_button)
    }

    /// Shows the page's zoom ("125%") in the address field, or hides it (`None`).
    pub fn set_zoom_indicator(&mut self, ui: &mut Ui, text: Option<String>) {
        if self.zoom_wanted == text {
            return;
        }
        if let Some(text) = &text {
            ui.set_text(self.zoom_label, text);
        }
        self.zoom_wanted = text;
        ui.set_visible(self.zoom_button, self.zoom_wanted.is_some() && self.extras_fit());
    }

    /// The Playlist button (logical px), for anchoring its popover.
    pub fn playlist_button_frame(&self, ui: &Ui) -> Frame {
        ui.frame(self.playlist_button)
    }

    /// The card the Playlist page fills: the whole window beside a docked sidebar, with the
    /// page card's margins.
    pub fn playlist_rect(&self, config: &Config, window: Vec2) -> Frame {
        let margin = config.effective_layout().page_margin;
        let origin = Vec2::new(self.docked_sidebar_width(config).max(0.0) + margin, margin);
        Frame { origin, size: (window - origin - Vec2::splat(margin)).max(Vec2::ONE) }
    }

    /// The sidebar's button when the sidebar is closed: the Playlist page keeps clear of it.
    pub fn sidebar_button_room(&self) -> f32 {
        self.bar_lights_inset + BUTTON + 2.0 * self.bar_top.max(8.0)
    }

    pub fn set_audio(&mut self, ui: &mut Ui, playing: bool, muted: bool) {
        self.audio_wanted = (playing || muted) && !self.locked;
        ui.set_visible(self.audio_button, self.audio_wanted && self.extras_fit());
        ui.set_icon(self.audio_icon, if muted { Icon::Muted } else { Icon::Volume });
    }

    /// The address field's recording indicator: shown while the active tab records. In a
    /// squeezed segment it takes the shield's place (see `apply_address_fit`).
    pub fn set_capture(&mut self, ui: &mut Ui, capture: crate::permissions::Capture) {
        let shown = crate::permission_prompt::capture_icon(capture).filter(|_| !self.locked);
        self.capture_wanted = shown.is_some();
        match self.tab_widths.address_fit {
            Some((fit, editing, tiled)) => self.apply_address_fit(ui, fit, editing, tiled),
            None => ui.set_visible(self.capture_button, self.capture_wanted),
        }
        if let Some((icon, color)) = shown {
            ui.set_icon(self.capture_icon, icon);
            if let Some(w) = ui.widget_mut(self.capture_icon) {
                w.set_paint(Paint::Fixed(color));
            }
        }
    }

    /// Where the recording indicator is (the capture popover's anchor).
    pub fn capture_frame(&self, ui: &Ui) -> Frame {
        ui.frame(self.capture_button)
    }

    /// Green while Shields protect the page, grey when they are off for its site.
    pub fn set_shield_active(&self, ui: &mut Ui, active: bool) {
        if let Some(w) = ui.widget_mut(self.shield_glyph) {
            w.set_paint(if active { Paint::Shield } else { Paint::Secondary });
        }
    }

    pub fn page_fullscreen(&self) -> bool {
        self.page_fullscreen
    }

    pub fn set_page_fullscreen(&mut self, fullscreen: bool) {
        self.page_fullscreen = fullscreen;
    }

    /// The normal and the private tabs' lists.
    fn group_lists(&self) -> (NodeId, NodeId) {
        if self.private_mode {
            (self.sidebar_other, self.sidebar_tabs)
        } else {
            (self.sidebar_tabs, self.sidebar_other)
        }
    }

    fn private_list_open(&self) -> bool {
        self.private_section_open && !self.private_hidden && !self.locked
    }

    /// Shows the normal tabs' list while "N Tabs" is expanded and the private one while
    /// "Private" is expanded and unlocked.
    fn update_tab_lists(&self, ui: &mut Ui) {
        let (normal, private) = self.group_lists();
        ui.set_visible(normal, self.tabs_section_open);
        ui.set_visible(private, self.private_list_open());
    }

    /// The tab item `node` is (a sidebar row, a bar segment, or the address segment that is the
    /// active tab in the compact bar), if it is one.
    pub fn tab_item(&self, node: NodeId) -> Option<TabItem> {
        self.items.iter().copied().find(|item| item.node == node)
    }

    /// The items of `surface`, in order.
    pub fn tab_items(&self, surface: Surface) -> Vec<TabItem> {
        self.items.iter().copied().filter(|i| i.surface == surface).collect()
    }

    /// A closing tab: takes its nodes out of the tree before `sync_tabs` rebuilds it, so they
    /// can shrink away as ghosts (see `tabclose`). Where a node cannot leave (the compact bar's
    /// open segment is the address), `node` is `None`. Only tabs that are shown are returned.
    pub fn detach_tab(&mut self, ui: &mut Ui, view: ViewId) -> Vec<DetachedTab> {
        let mut out = Vec::new();
        for item in self.items.clone().into_iter().filter(|i| i.view == view) {
            let Some(parent) = ui.parent(item.node) else { continue };
            // A hidden list or sidebar has no rows to show leaving.
            let shown = match item.surface {
                Surface::Sidebar => ui.is_visible(self.sidebar) && ui.is_visible(parent),
                Surface::Bar => ui.is_visible(item.node),
            };
            let frame =
                ui.widget(item.node).and_then(|w| w.visual_frame).unwrap_or_else(|| ui.frame(item.node));
            if !shown {
                continue;
            }
            if item.node == self.address {
                out.push(DetachedTab { surface: item.surface, node: None, frame });
                continue;
            }
            let rest: Vec<NodeId> = ui.children(parent).into_iter().filter(|&n| n != item.node).collect();
            ui.set_children(parent, &rest);
            self.pills.retain(|&p| p != item.node);
            out.push(DetachedTab { surface: item.surface, node: Some(item.node), frame });
        }
        out
    }

    /// Closing with the pointer on the tabs: they keep their widths while it stays there.
    pub fn hold_tab_widths(&mut self, ui: &Ui, pointer: Option<Vec2>) {
        if self.tab_widths.hold.is_some() || !self.tab_widths.ready {
            return;
        }
        let Some(area) = self.tab_hold_area(ui) else { return };
        if pointer.is_some_and(|p| area.contains(p)) {
            self.tab_widths.hold = Some(self.tab_widths.width.value);
            self.tab_widths.hold_strip = self.tab_widths.strip_applied.1.max(0.0);
        }
    }

    /// Whether the tabs keep their widths and the pointer has left the bar (or `force`): they
    /// are free again and spring to their widths. Returns whether they were held.
    pub fn release_tab_widths(&mut self, ui: &Ui, pointer: Option<Vec2>, force: bool) -> bool {
        if self.tab_widths.hold.is_none() {
            return false;
        }
        let inside = self.tab_hold_area(ui).is_some_and(|a| pointer.is_some_and(|p| a.contains(p)));
        if inside && !force {
            return false;
        }
        self.tab_widths.hold = None;
        true
    }

    pub fn tab_widths_held(&self) -> bool {
        self.tab_widths.hold.is_some()
    }

    /// Where the pointer keeps closed tabs' widths held: the tabs' row, a little beyond.
    fn tab_hold_area(&self, ui: &Ui) -> Option<Frame> {
        let node = if self.tab_bar == TabBarStyle::Separate { self.tab_strip } else { self.tab_capsule };
        if !ui.is_visible(node) {
            return None;
        }
        let f = ui.frame(node);
        let margin = TAB_HOLD_MARGIN;
        Some(Frame { origin: f.origin - Vec2::splat(margin), size: f.size + Vec2::splat(2.0 * margin) })
    }

    /// The sidebar's lists as laid out now (see [`SidebarLayout`]).
    pub fn sidebar_layout(&self, ui: &Ui) -> SidebarLayout {
        let rows = |private: bool| -> Vec<SidebarRow> {
            self.items
                .iter()
                .filter(|i| i.surface == Surface::Sidebar && i.private == private)
                .map(|i| SidebarRow { view: i.view, frame: ui.frame(i.node), index: i.index, group: i.group })
                .collect()
        };
        SidebarLayout {
            private_header: ui.frame(self.private_row),
            normal: rows(false),
            private: rows(true),
            headers: self
                .group_nodes
                .iter()
                .filter(|g| g.3)
                .map(|&(group, node, first, _)| SidebarHeader { group, frame: ui.frame(node), first })
                .collect(),
            normal_open: self.tabs_section_open,
            private_open: self.private_list_open(),
        }
    }

    /// While a tab is dragged: puts its row (or segment) at `target` (`(private, index)` among
    /// the other items; `None` leaves it where it was) and hides it, so the others make room.
    /// Cleared by the next `sync_tabs`.
    pub fn preview_drag(
        &mut self,
        ui: &mut Ui,
        view: ViewId,
        surface: Surface,
        target: Option<(bool, usize, Option<u32>)>,
    ) {
        let Some(source) = self.items.iter().copied().find(|i| i.view == view && i.surface == surface) else {
            return;
        };
        ui.set_opacity(source.node, 0.0);
        let Some((private, index, header)) = target else { return };
        // The place among the other tabs of the list it goes to: before the first shown tab
        // whose rank (its index among the others) reaches `index`, or right behind a header.
        let place = |ui: &Ui, order: &[NodeId], items: &[TabItem], same_list: bool| -> usize {
            if let Some(group) = header
                && let Some(&(_, node, _, _)) = self.group_nodes.iter().find(|g| g.0 == group && g.3)
                && let Some(at) = order.iter().position(|&n| n == node)
            {
                return at + 1;
            }
            let _ = ui;
            let before = items.iter().find(|i| {
                let rank = if same_list && source.index < i.index { i.index - 1 } else { i.index };
                rank >= index
            });
            before.and_then(|i| order.iter().position(|&n| n == i.node)).unwrap_or(order.len())
        };
        match surface {
            Surface::Sidebar => {
                let (normal, private_list) = self.group_lists();
                let into = if private { private_list } else { normal };
                let from = ui.parent(source.node).unwrap_or(into);
                if from != into {
                    let rest: Vec<NodeId> =
                        ui.children(from).into_iter().filter(|&n| n != source.node).collect();
                    ui.set_children(from, &rest);
                }
                let mut order: Vec<NodeId> =
                    ui.children(into).into_iter().filter(|&n| n != source.node).collect();
                let items: Vec<TabItem> = self
                    .items
                    .iter()
                    .copied()
                    .filter(|i| i.surface == Surface::Sidebar && i.private == private && i.view != view)
                    .collect();
                let at = place(ui, &order, &items, from == into);
                order.insert(at.min(order.len()), source.node);
                ui.set_children(into, &order);
            }
            Surface::Bar => {
                let Some(parent) = ui.parent(source.node) else { return };
                let mut order: Vec<NodeId> =
                    ui.children(parent).into_iter().filter(|&n| n != source.node).collect();
                let items: Vec<TabItem> = self
                    .items
                    .iter()
                    .copied()
                    .filter(|i| i.surface == Surface::Bar && i.view != view)
                    .collect();
                let at = place(ui, &order, &items, true);
                order.insert(at.min(order.len()), source.node);
                ui.set_children(parent, &order);
            }
        }
    }

    /// The nodes that move when tabs are reordered, keyed so they can be followed across the
    /// rebuilds of `sync_tabs`: tab rows by view, the sidebar's other rows by node.
    pub fn moving_nodes(&self, ui: &Ui) -> Vec<(MoveKey, NodeId)> {
        let mut out: Vec<(MoveKey, NodeId)> =
            self.items.iter().map(|i| (MoveKey::Tab(i.view, i.surface), i.node)).collect();
        out.extend(self.group_nodes.iter().map(|&(g, node, _, side)| (MoveKey::Group(g, side), node)));
        let lists = [self.sidebar_tabs, self.sidebar_other];
        for node in ui.children(self.sections) {
            if !lists.contains(&node) {
                out.push((MoveKey::Node(node), node));
            }
        }
        out
    }

    /// Lights the tab row under the pointer with a glass highlight (rows have no flat hover
    /// fill). Call every frame with the UI's hovered node.
    pub fn update_hover(&mut self, ui: &mut Ui, hovered: Option<NodeId>) {
        self.update_separators(ui, hovered);
        self.update_close_hover(ui, hovered);
        let row = hovered.filter(|&n| {
            self.items.iter().any(|i| i.node == n && i.surface == Surface::Sidebar)
                && ui.widget(n).is_some_and(|w| w.background != Background::Glass(GlassLevel::Thin))
        });
        if row == self.hovered_row {
            return;
        }
        if let Some(old) = self.hovered_row.take()
            && let Some(w) = ui.widget_mut(old)
            && w.background == Background::Glass(GlassLevel::Lens)
        {
            w.background = Background::None;
        }
        if let Some(new) = row
            && let Some(w) = ui.widget_mut(new)
        {
            w.background = Background::Glass(GlassLevel::Lens);
        }
        self.hovered_row = row;
    }

    /// Lights the dot of the tab close button under the pointer red: tinted glass in the
    /// destructive colour (a flat tint in flat mode), never a fill behind a glass button.
    fn update_close_hover(&mut self, ui: &mut Ui, hovered: Option<NodeId>) {
        let is_close = |ui: &Ui, n: NodeId| {
            ui.widget(n)
                .and_then(|w| w.action)
                .and_then(ChromeAction::from_id)
                .is_some_and(|a| matches!(a, ChromeAction::CloseTab(_)))
        };
        let now = hovered.filter(|&n| is_close(ui, n));
        if now == self.hovered_close {
            return;
        }
        if let Some(old) = self.hovered_close.take()
            && is_close(ui, old)
        {
            self.paint_close_dot(ui, old, false);
        }
        if let Some(new) = now {
            self.paint_close_dot(ui, new, true);
        }
        self.hovered_close = now;
    }

    /// The dot of close button `button` at rest, or lit red.
    fn paint_close_dot(&self, ui: &mut Ui, button: NodeId, lit: bool) {
        let Some(dot) = ui.children(button).first().copied() else { return };
        if let Some(w) = ui.widget_mut(dot) {
            w.background = if lit {
                Background::TintedGlass(GlassLevel::Thin, Paint::Fixed(self.destructive))
            } else {
                Background::Fill(Paint::Label, CLOSE_DOT_OPACITY)
            };
        }
        if let Some(cross) = ui.children(dot).first().copied()
            && let Some(w) = ui.widget_mut(cross)
        {
            w.set_paint(if lit { Paint::OnColor(self.destructive) } else { Paint::Surface });
        }
    }

    /// Rebuilds the tab segments and sidebar rows from the tab model. `other` is the group
    /// not shown (listed in the sidebar only).
    pub fn sync_tabs(&mut self, ui: &mut Ui, tabs: &Tabs, other: &Tabs, favicons: &Favicons) {
        // The rebuilt close buttons are at rest; the persistent one of the address is put back.
        if self.hovered_close.take() == Some(self.address_close) {
            self.paint_close_dot(ui, self.address_close, false);
        }
        for pill in std::mem::take(&mut self.pills) {
            ui.remove(pill);
        }
        self.items.clear();
        self.hovered_row = None;
        self.tab_widths.pills.clear();
        self.tab_widths.hideable.clear();
        self.tab_widths.labels_shown = true;
        self.tab_widths.applied = -1.0;
        self.tab_widths.address_fit = None;
        self.tab_widths.separators.clear();
        self.tab_widths.separator_hover = None;
        let narrow = self.mode == Mode::Narrow;
        let separate = self.tab_bar == TabBarStyle::Separate;
        self.lone_tab = lone_tab(tabs);
        self.aim_strip();
        let mut order = Vec::with_capacity(tabs.len());
        let private = self.private_mode;
        ui.set_opacity(self.address, 1.0);
        self.group_nodes.clear();
        self.group_markers.clear();
        let chips = self.tab_options.group_chips;
        let mut last_group: Option<u32> = None;
        for (i, tab) in tabs.all().iter().enumerate() {
            let active = i == tabs.active_index();
            // A tab group's chip stands before its first tab.
            if tab.group != last_group {
                last_group = tab.group;
                if chips
                    && (separate || !narrow)
                    && let Some(group) = tab.group.and_then(|id| tabs.group(id))
                {
                    let parent = if separate { self.tab_strip } else { self.tab_capsule };
                    let count = tabs.group_range(group.id).map_or(0, |r| r.len());
                    let chip = group_chip(ui, parent, group, count);
                    self.group_nodes.push((group.id, chip, i, false));
                    self.pills.push(chip);
                    order.push(chip);
                }
            }
            // Folded away in a collapsed group (the chip unfolds it).
            if chips && !tabs.is_shown(i) {
                continue;
            }
            if active && !separate {
                // Compact: the persistent address segment sits at the active tab's position.
                order.push(self.address);
                if !self.locked && !narrow {
                    let item = TabItem {
                        node: self.address,
                        view: tab.view,
                        private,
                        index: i,
                        surface: Surface::Bar,
                        group: tab.group,
                    };
                    self.items.push(item);
                }
                continue;
            }
            let parent = if separate { self.tab_strip } else { self.tab_capsule };
            let background = if active { Background::Glass(GlassLevel::Thin) } else { Background::None };
            let height = if separate { TAB_STRIP_HEIGHT - 2.0 * TAB_STRIP_PADDING } else { SEGMENT_HEIGHT };
            // Every tab is equally wide (see `animate_tab_widths`); pinned ones are just their
            // favicon.
            let width =
                if tab.pinned { self.tab_widths.pinned_side(height) } else { self.tab_widths.width.value };
            let pill = ui.add(
                parent,
                Widget::container()
                    .with_action(ChromeAction::SelectTab(i).id())
                    .with_radius(CAPSULE)
                    .with_background(background)
                    .pressed_whole()
                    .pressing_in_place(),
                Style {
                    flex_grow: 0.0,
                    flex_shrink: if tab.pinned { 0.0 } else { 1.0 },
                    min_size: Size { width: length(self.tab_widths.floor.min(width)), height: auto() },
                    size: Size { width: length(width), height: length(height) },
                    padding: if tab.pinned {
                        padding(0.0, 0.0, 0.0, 0.0)
                    } else {
                        padding(if active && separate { 6.0 } else { 14.0 }, 14.0, 0.0, 0.0)
                    },
                    justify_content: if separate || tab.pinned {
                        JustifyContent::CENTER
                    } else {
                        JustifyContent::START
                    },
                    ..row(9.0)
                },
            );
            if active && separate && !tab.pinned {
                let close = close_dot(ui, pill, ChromeAction::CloseTab(i), 24.0);
                self.tab_widths.hideable.push(close);
            }
            favicon_node(ui, pill, &tab.url, 16.0, favicons);
            if !tab.pinned {
                let style = if active { TextStyle::BodyEmphasis } else { TextStyle::Callout };
                let label = ui.add_label(pill, &tab.label(), style, shrinking_label());
                self.tab_widths.hideable.push(label);
            }
            // Pinned tabs are just their icon; a squeezed tab hides the dot with its title.
            if !tab.pinned
                && let Some(dot) = capture_dot(ui, pill, tab)
            {
                self.tab_widths.hideable.push(dot);
            }
            if !tab.pinned && self.tab_options.audio_indicator && (tab.playing_media || tab.muted) {
                let speaker = audio_button(ui, pill, tab, ChromeAction::MuteTabAt(i));
                self.tab_widths.hideable.push(speaker);
            }
            // The tab group's colour under the tab.
            if let Some(group) = tab.group.and_then(|id| tabs.group(id)) {
                let marker = ui.add(
                    pill,
                    Widget::container()
                        .with_background(Background::Fill(Paint::Fixed(group.color.color()), 1.0))
                        .with_radius(CAPSULE),
                    Style {
                        position: Position::Absolute,
                        inset: Rect {
                            left: length(0.0),
                            right: auto(),
                            top: length(height - GROUP_MARKER_HEIGHT - 1.0),
                            bottom: auto(),
                        },
                        size: Size { width: length(0.0), height: length(GROUP_MARKER_HEIGHT) },
                        ..Default::default()
                    },
                );
                self.group_markers.push((marker, pill));
            }
            if separate {
                // A hairline before every tab but the first (shown by `update_separators`).
                let separator = (!order.is_empty()).then(|| {
                    ui.add(
                        pill,
                        Widget::container()
                            .with_background(Background::Fill(Paint::Label, TAB_SEPARATOR_ALPHA)),
                        Style {
                            position: Position::Absolute,
                            inset: Rect {
                                left: length(-TAB_GAP / 2.0 - 0.5),
                                right: auto(),
                                top: length((height - TAB_SEPARATOR_HEIGHT) / 2.0),
                                bottom: auto(),
                            },
                            size: Size { width: length(1.0), height: length(TAB_SEPARATOR_HEIGHT) },
                            ..Default::default()
                        },
                    )
                });
                self.tab_widths.separators.push((pill, separator, active));
            }
            self.tab_widths.pills.push((pill, tab.pinned));
            ui.set_visible(pill, !narrow || separate);
            self.pills.push(pill);
            order.push(pill);
            if !self.locked && (separate || !narrow) {
                self.items.push(TabItem {
                    node: pill,
                    view: tab.view,
                    private,
                    index: i,
                    surface: Surface::Bar,
                    group: tab.group,
                });
            }
        }
        if separate {
            ui.set_children(self.tab_capsule, &[]);
            // The strip is also a plane for menus (tab context menus): their glass stays, after
            // the tabs.
            let menus = ui.children(self.tab_strip).into_iter().filter(|n| !order.contains(n));
            let children: Vec<NodeId> = order.iter().copied().chain(menus).collect();
            ui.set_children(self.tab_strip, &children);
            ui.set_children(self.address_slot, &[self.address]);
        } else {
            ui.set_children(self.address_slot, &[]);
            ui.set_children(self.tab_capsule, &order);
        }
        if let Some(w) = ui.widget_mut(self.address_close) {
            w.action = Some(ChromeAction::CloseTab(tabs.active_index()).id());
        }
        ui.set_visible(self.address_close, !separate);
        self.rebuild_address_favicon(ui, tabs.active().map(|t| t.url.as_str()), favicons);
        ui.set_visible(self.address_favicon, !self.locked);

        // Sidebar: each group's tabs are listed under its row: the normal ones under "N Tabs",
        // the private ones under "Private". Rows of the other group switch to it.
        let count = if self.private_mode { self.normal_count } else { tabs.len() };
        ui.set_text(self.tab_group_label, &tr_n("{n} Tab", "{n} Tabs", count));
        if let Some(header) = ui.parent(self.tab_group_label) {
            let (normal, private) = if self.private_mode {
                (self.sidebar_other, self.sidebar_tabs)
            } else {
                (self.sidebar_tabs, self.sidebar_other)
            };
            let mut order: Vec<NodeId> =
                ui.children(self.sections).into_iter().filter(|&n| n != normal && n != private).collect();
            if let Some(at) = order.iter().position(|&n| n == header) {
                order.insert(at + 1, normal);
            }
            if let Some(at) = order.iter().position(|&n| n == self.private_row) {
                order.insert(at + 1, private);
            }
            ui.set_children(self.sections, &order);
        }
        ui.clear_children(self.sidebar_tabs);
        // Locked private tabs aren't listed at all (not even hidden): nothing to drag or read.
        let hide_current = private && (self.private_hidden || self.locked);
        let hide_other = !private && self.private_hidden;
        if !hide_current {
            // While the Playlist page is up, the highlight is on its row instead.
            let highlight = !self.playlist_page;
            self.fill_sidebar_list(ui, self.sidebar_tabs, tabs, private, false, highlight, favicons);
        }
        ui.clear_children(self.sidebar_other);
        if !hide_other {
            self.fill_sidebar_list(ui, self.sidebar_other, other, !private, true, false, favicons);
        }
        self.update_tab_lists(ui);
        ui.set_text(self.tab_count_label, &count.to_string());
        self.sync_active(ui, tabs);
    }

    /// Lists `tabs` under `list`: a header before each tab group, the rows of the tabs not
    /// folded away in a collapsed group. `other`: the list of the group not shown.
    #[allow(clippy::too_many_arguments)]
    fn fill_sidebar_list(
        &mut self,
        ui: &mut Ui,
        list: NodeId,
        tabs: &Tabs,
        private: bool,
        other: bool,
        highlight_active: bool,
        favicons: &Favicons,
    ) {
        let mut last_group: Option<u32> = None;
        for (i, tab) in tabs.all().iter().enumerate() {
            if tab.group != last_group {
                last_group = tab.group;
                if let Some(group) = tab.group.and_then(|id| tabs.group(id)) {
                    let count = tabs.group_range(group.id).map_or(0, |r| r.len());
                    let header = group_header_row(ui, list, group, count);
                    self.group_nodes.push((group.id, header, i, true));
                }
            }
            if !tabs.is_shown(i) {
                continue;
            }
            let active = highlight_active && i == tabs.active_index();
            let (select, mute) = if other {
                (ChromeAction::SelectOtherTab(i), ChromeAction::MuteOtherTabAt(i))
            } else {
                (ChromeAction::SelectTab(i), ChromeAction::MuteTabAt(i))
            };
            let extras = RowExtras {
                mute: self.tab_options.audio_indicator.then_some(mute),
                group: tab.group.and_then(|id| tabs.group(id)).map(|g| g.color.color()),
            };
            let node = sidebar_tab_row(ui, list, tab, active, select, extras, favicons);
            self.items.push(TabItem {
                node,
                view: tab.view,
                private,
                index: i,
                surface: Surface::Sidebar,
                group: tab.group,
            });
        }
    }

    /// Capture aid: the first tab group's header (the sidebar's, else the bar's chip): its id,
    /// node and whether it is in the sidebar.
    pub fn first_group_header(&self) -> Option<(u32, NodeId, bool)> {
        let g = self.group_nodes.iter().find(|g| g.3).or_else(|| self.group_nodes.first())?;
        Some((g.0, g.1, g.3))
    }

    /// What the tab lists show (applied by the next `sync_tabs`).
    pub fn set_tab_options(&mut self, options: TabOptions) -> bool {
        std::mem::replace(&mut self.tab_options, options) != options
    }

    /// The tab group's header or chip at `node` or one of its parents: the group's id and the
    /// header's node.
    pub fn tab_group_at(&self, ui: &Ui, node: NodeId) -> Option<(u32, NodeId)> {
        let mut at = Some(node);
        while let Some(n) = at {
            if let Some(&(group, header, _, _)) = self.group_nodes.iter().find(|g| g.1 == n) {
                return Some((group, header));
            }
            at = ui.parent(n);
        }
        None
    }

    /// Updates the active segment (address, back/forward, reload/stop, progress).
    pub fn sync_active(&mut self, ui: &mut Ui, tabs: &Tabs) {
        let Some(tab) = tabs.active() else { return };
        let home = crate::home::is_home_url(&tab.url);
        let host = match () {
            _ if self.locked => tr("Private Browsing").to_owned(),
            _ if home => tr(crate::home::ADDRESS_PLACEHOLDER).to_owned(),
            _ => display_host(&tab.url),
        };
        ui.set_text(self.address_label, &host);
        // On the start page it reads like the field's placeholder: grey, the same words.
        if let Some(w) = ui.widget_mut(self.address_label) {
            w.set_paint(if home && !self.locked { Paint::Secondary } else { Paint::Label });
        }
        if ui.focused() != Some(self.address_field) {
            // The start page's address stays out of the field (typing starts fresh).
            ui.set_field_text(self.address_field, if home { "" } else { &tab.url });
        }
        if let Some(w) = ui.widget_mut(self.back) {
            w.enabled = tab.can_go_back;
        }
        if let Some(w) = ui.widget_mut(self.forward) {
            w.enabled = tab.can_go_forward;
        }
        if let Some(w) = ui.widget_mut(self.reload_icon) {
            w.set_icon(if tab.loading { Icon::Stop } else { Icon::Reload });
        }
        if let Some(button) = ui.parent(self.reload_icon) {
            let label = if tab.loading { tr("Stop Loading") } else { tr("Reload") };
            tip(ui, button, label, (!tab.loading).then_some(Action::Reload));
        }
        ui.set_progress(self.progress, if tab.loading { tab.progress.max(0.08) as f32 } else { 1.0 });
    }

    fn rebuild_address_favicon(&mut self, ui: &mut Ui, current: Option<&str>, favicons: &Favicons) {
        ui.clear_children(self.address_favicon);
        let url = match &self.address_icon_override {
            Some(Some(url)) => Some(url.as_str()),
            Some(None) => Some(""),
            None => current,
        };
        if let Some(url) = url {
            favicon_node(ui, self.address_favicon, url, ADDRESS_FAVICON, favicons);
        }
    }

    /// While typing a new address the favicon shows the typed/suggested site (`Some(Some(url))`,
    /// the globe if uncached; `Some(None)` = globe), else (`None`) the current page's. Rebuilds
    /// only on change.
    pub fn set_address_icon_override(
        &mut self,
        ui: &mut Ui,
        over: Option<Option<&str>>,
        current: Option<&str>,
        favicons: &Favicons,
    ) {
        let over = over.map(|o| o.map(str::to_owned));
        if over == self.address_icon_override {
            return;
        }
        self.address_icon_override = over;
        self.rebuild_address_favicon(ui, current, favicons);
    }

    /// Switches the active segment between showing the host and editing the full URL.
    pub fn set_editing(&mut self, ui: &mut Ui, editing: bool) -> Vec<UiEvent> {
        self.editing = editing;
        ui.set_visible(self.address_label, !editing);
        ui.set_visible(self.address_field, editing);
        // The compact segment grows to its editing width (see `animate_tab_widths`).
        self.tab_widths.address_fit = None;
        if editing { ui.focus(self.address_field) } else { ui.blur() }
    }
}

/// How [`Chrome::moving_nodes`] names a node across rebuilds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MoveKey {
    Tab(ViewId, Surface),
    /// A tab group's header (sidebar) or chip (bar): `true` for the sidebar header.
    Group(u32, bool),
    Node(NodeId),
}

/// One tab in a sidebar list: the active one is a thin glass capsule with a small close button
/// beside its favicon; the others light up with glass under the pointer (`update_hover`).
fn sidebar_tab_row(
    ui: &mut Ui,
    parent: NodeId,
    tab: &Tab,
    active: bool,
    select: ChromeAction,
    extras: RowExtras,
    favicons: &Favicons,
) -> NodeId {
    let background = if active { Background::Glass(GlassLevel::Thin) } else { Background::None };
    let row_node = ui.add(
        parent,
        Widget::container()
            .with_action(select.id())
            .with_radius(CAPSULE)
            .with_background(background)
            .without_feedback(),
        Style {
            size: Size { width: auto(), height: length(ROW_HEIGHT) },
            padding: padding(TAB_INDENT, 12.0, 0.0, 0.0),
            ..row(6.0)
        },
    );
    match select {
        ChromeAction::SelectTab(i) if active => {
            close_dot_sized(ui, row_node, ChromeAction::CloseTab(i), ROW_CLOSE_SLOT, ROW_CLOSE_DOT);
        }
        _ => {
            // The close button's room, so favicons and titles line up.
            ui.add(
                row_node,
                Widget::container(),
                Style { size: square(ROW_CLOSE_SLOT), flex_shrink: 0.0, ..row(0.0) },
            );
        }
    }
    favicon_node(ui, row_node, &tab.url, ROW_FAVICON, favicons);
    let style = if active { TextStyle::BodyEmphasis } else { TextStyle::Body };
    let label = ui.add_label(row_node, &tab.label(), style, shrinking_label());
    let mut layout = ui.style(label);
    layout.margin = Rect { left: length(6.0), right: length(0.0), top: length(0.0), bottom: length(0.0) };
    ui.set_style(label, layout);
    capture_dot(ui, row_node, tab);
    if let Some(mute) = extras.mute
        && (tab.playing_media || tab.muted)
    {
        audio_button(ui, row_node, tab, mute);
    }
    if tab.pinned {
        ui.add(row_node, Widget::icon(Icon::Pin, 14.0).with_paint(Paint::Secondary), Style::default());
    }
    // A tab group's colour: a bar along the row's left edge.
    if let Some(color) = extras.group {
        ui.add(
            row_node,
            Widget::container()
                .with_background(Background::Fill(Paint::Fixed(color), 1.0))
                .with_radius(CAPSULE),
            Style {
                position: Position::Absolute,
                inset: Rect {
                    left: length(GROUP_BAR_INSET),
                    right: auto(),
                    top: length(GROUP_BAR_MARGIN),
                    bottom: auto(),
                },
                size: Size {
                    width: length(GROUP_BAR_WIDTH),
                    height: length(ROW_HEIGHT - 2.0 * GROUP_BAR_MARGIN),
                },
                ..Default::default()
            },
        );
    }
    row_node
}

/// What a sidebar tab row shows besides the tab itself.
#[derive(Clone, Copy)]
struct RowExtras {
    /// The speaker's action (`None`: no speaker).
    mute: Option<ChromeAction>,
    /// The colour of the tab's group.
    group: Option<Color>,
}

/// The speaker of a tab that plays sound or is muted: a click mutes or unmutes it.
fn audio_button(ui: &mut Ui, parent: NodeId, tab: &Tab, action: ChromeAction) -> NodeId {
    let button = ui.add(
        parent,
        Widget::container().with_action(action.id()).with_radius(CAPSULE),
        Style {
            size: square(TAB_SPEAKER + 8.0),
            justify_content: JustifyContent::CENTER,
            flex_shrink: 0.0,
            ..row(0.0)
        },
    );
    let (icon, paint) =
        if tab.muted { (Icon::Muted, Paint::Secondary) } else { (Icon::Volume, Paint::Label) };
    ui.add(button, Widget::icon(icon, TAB_SPEAKER).with_paint(paint), Style::default());
    tip(ui, button, if tab.muted { tr("Unmute Tab") } else { tr("Mute Tab") }, None);
    button
}

/// A tab group's name as shown.
pub fn group_title(group: &crate::tabs::TabGroup) -> String {
    if group.name.trim().is_empty() { tr("Untitled Group").to_owned() } else { group.name.clone() }
}

/// A tab group's header in the sidebar's list: a chevron, the group's colour, its name and tab
/// count. A click folds or unfolds the group.
fn group_header_row(ui: &mut Ui, parent: NodeId, group: &crate::tabs::TabGroup, count: usize) -> NodeId {
    let row_node = ui.add(
        parent,
        Widget::container()
            .with_action(ChromeAction::ToggleTabGroup(group.id).id())
            .with_radius(CAPSULE)
            .without_feedback(),
        Style {
            size: Size { width: auto(), height: length(GROUP_HEADER_HEIGHT) },
            padding: padding(TAB_INDENT, 12.0, 0.0, 0.0),
            ..row(8.0)
        },
    );
    let chevron = if group.collapsed { Icon::ChevronRight } else { Icon::ChevronDown };
    ui.add(
        row_node,
        Widget::icon(chevron, 12.0).with_icon_weight(IconWeight::Bold).with_paint(Paint::Secondary),
        Style {
            margin: Rect { left: length(4.0), right: length(0.0), top: length(0.0), bottom: length(0.0) },
            ..Default::default()
        },
    );
    ui.add(
        row_node,
        Widget::container()
            .with_background(Background::Fill(Paint::Fixed(group.color.color()), 1.0))
            .with_radius(CAPSULE),
        Style { size: square(GROUP_DOT), flex_shrink: 0.0, ..Default::default() },
    );
    ui.add_label(row_node, &group_title(group), TextStyle::BodyEmphasis, shrinking_label());
    let counter = ui.add_label(row_node, &count.to_string(), TextStyle::Footnote, Style::default());
    if let Some(w) = ui.widget_mut(counter) {
        w.set_paint(Paint::Secondary);
    }
    row_node
}

/// A tab group's chip in the tab bar: its name on glass tinted with its colour. A click folds
/// or unfolds the group.
fn group_chip(ui: &mut Ui, parent: NodeId, group: &crate::tabs::TabGroup, count: usize) -> NodeId {
    let color = group.color.color();
    let chip = ui.add(
        parent,
        Widget::container()
            .with_action(ChromeAction::ToggleTabGroup(group.id).id())
            .with_radius(CAPSULE)
            .with_background(Background::TintedGlass(GlassLevel::Thin, Paint::Fixed(color))),
        Style {
            size: Size { width: auto(), height: length(GROUP_CHIP_HEIGHT) },
            max_size: Size { width: length(GROUP_CHIP_MAX_WIDTH), height: auto() },
            padding: padding(10.0, 10.0, 0.0, 0.0),
            ..row(4.0)
        },
    );
    let text =
        if group.collapsed { format!("{} \u{b7} {count}", group_title(group)) } else { group_title(group) };
    let label = ui.add_label(
        chip,
        &text,
        TextStyle::Footnote,
        Style {
            flex_shrink: 1.0,
            min_size: Size { width: length(0.0), height: auto() },
            ..Default::default()
        },
    );
    if let Some(w) = ui.widget_mut(label) {
        w.set_paint(Paint::OnColor(color));
    }
    chip
}

/// The recording indicator of a tab in the tab bar and the sidebar: a small dot after the
/// title in the colour of what it records (screen, camera, microphone), nothing while it
/// records nothing.
fn capture_dot(ui: &mut Ui, parent: NodeId, tab: &Tab) -> Option<NodeId> {
    let (_, color) = crate::permission_prompt::capture_icon(tab.capture)?;
    Some(ui.add(
        parent,
        Widget::container().with_background(Background::Fill(Paint::Fixed(color), 1.0)).with_radius(CAPSULE),
        Style { size: square(CAPTURE_DOT), flex_shrink: 0.0, ..Default::default() },
    ))
}

impl BookmarkRow {
    /// Puts the bar at `width` (at most `span`), centred in the span starting at `left`.
    fn place(&mut self, ui: &mut Ui, left: f32, span: f32, width: f32) {
        let width = width.min(span);
        let placed = (left + (span - width) / 2.0, width);
        if (placed.0 - self.applied.0).abs() < 0.05 && (placed.1 - self.applied.1).abs() < 0.05 {
            return;
        }
        self.applied = placed;
        let mut style = ui.style(self.bar);
        style.inset.left = length(placed.0);
        style.size.width = length(placed.1);
        ui.set_style(self.bar, style);
    }

    fn build(ui: &mut Ui, root: NodeId) -> Self {
        let bar = ui.add(
            root,
            Widget::container().with_background(Background::Glass(GlassLevel::Thin)).with_radius(CAPSULE),
            Style {
                position: Position::Absolute,
                size: Size { width: auto(), height: length(BOOKMARKS_BAR_HEIGHT) },
                padding: padding(BOOKMARKS_BAR_PADDING, BOOKMARKS_BAR_PADDING, 0.0, 0.0),
                ..row(BOOKMARK_GAP)
            },
        );
        // Items that don't fit are hidden (`fit_bookmarks`); the clip only covers the frame
        // before they are measured.
        let list = ui.add(
            bar,
            Widget::container().with_clip(),
            Style {
                // Always its natural width, so its items measure true; the bar is sized to the
                // ones that fit and hides the rest.
                flex_grow: 0.0,
                flex_shrink: 0.0,
                flex_basis: auto(),
                min_size: Size { width: length(0.0), height: auto() },
                size: Size { width: auto(), height: length(BOOKMARK_ITEM_HEIGHT) },
                overflow: axion_ui::taffy::Point {
                    x: axion_ui::taffy::Overflow::Hidden,
                    y: axion_ui::taffy::Overflow::Hidden,
                },
                ..row(BOOKMARK_GAP)
            },
        );
        let hint = ui.add_label(
            list,
            tr("Bookmarks you add appear here"),
            TextStyle::Footnote,
            Style { padding: padding(10.0, 10.0, 0.0, 0.0), ..Default::default() },
        );
        if let Some(w) = ui.widget_mut(hint) {
            w.set_paint(Paint::Secondary);
        }
        let glyph = Widget::icon(Icon::ChevronDown, 14.0).with_paint(Paint::Secondary);
        let (more, _) = icon_button(ui, bar, ChromeAction::BookmarksOverflow, glyph, BOOKMARK_ITEM_HEIGHT);
        ui.set_visible(more, false);
        ui.set_visible(bar, false);
        Self {
            bar,
            list,
            more,
            hint,
            items: Vec::new(),
            widths: None,
            fit: 0,
            signature: Vec::new(),
            shown: false,
            area: (0.0, 0.0),
            applied: (-1.0, -1.0),
        }
    }
}

impl TabWidths {
    /// A pinned tab's width: the configured one, or a square as high as the tab row.
    fn pinned_side(&self, row_height: f32) -> f32 {
        if self.pinned > 0.0 { self.pinned } else { row_height }
    }
}

impl Chrome {
    /// Springs the tabs' shared width towards what fits now (all tabs equally wide: the
    /// preferred width, or less when they don't fit), and gives it to every tab segment. In
    /// the compact bar the open segment (the address) is one of them; while the address is
    /// edited it springs wider and the others shrink equally (see `distribute_compact_widths`).
    fn animate_tab_widths(&mut self, ui: &mut Ui, dt: f32) {
        let separate = self.tab_bar == TabBarStyle::Separate;
        let tiled = self.tiled();
        let editing = self.editing && tiled;
        let (container, inner_padding, reserved) = if separate {
            (self.tab_strip, TAB_STRIP_PADDING, 0.0)
        } else if tiled {
            (self.tab_capsule, TAB_CAPSULE_PADDING, 0.0)
        } else {
            // Alone with the address (narrow, locked): it keeps at least its minimum.
            (self.tab_capsule, TAB_CAPSULE_PADDING, ACTIVE_SEGMENT_MIN + TAB_GAP)
        };
        // The separate strip shrinks to its tabs, so it measures its span, not itself.
        let outer = if separate { self.tab_widths.strip_area.1 } else { ui.frame(container).size.x };
        if outer <= 1.0 || !ui.is_visible(container) {
            return;
        }
        let height = if separate { TAB_STRIP_HEIGHT - 2.0 * TAB_STRIP_PADDING } else { SEGMENT_HEIGHT };
        let widths = &mut self.tab_widths;
        let pinned = widths.pills.iter().filter(|(_, pinned)| *pinned).count();
        let flexible = widths.pills.len() - pinned;
        let span = outer - 2.0 * inner_padding - reserved;
        let sizes = if tiled {
            let s = distribute_compact_widths(
                span,
                pinned,
                flexible,
                TAB_GAP,
                widths.compact_max,
                widths.floor,
                widths.pinned_side(height),
                editing.then_some(widths.editing_width),
            );
            widths.address_width.target = s.active;
            TabSizes { flexible: s.others, pinned: s.pinned }
        } else {
            let s = distribute_tab_widths(
                span,
                pinned,
                flexible,
                TAB_GAP,
                widths.preferred,
                widths.floor,
                widths.pinned_side(height),
            );
            widths.address_width.target = s.flexible;
            s
        };
        // Closing with the pointer in the bar: the tabs keep their widths until it leaves.
        let target = crate::tabclose::held_width(sizes.flexible, widths.hold);
        widths.width.target = target;
        if tiled && !editing {
            widths.address_width.target =
                crate::tabclose::held_width(widths.address_width.target, widths.hold);
        }
        if !widths.ready || widths.reduce_motion {
            widths.width.snap(target);
            let at = widths.address_width.target;
            widths.address_width.snap(at);
            widths.ready = true;
        } else {
            widths.width.step(dt);
            widths.address_width.step(dt);
        }
        let width = widths.width.value.max(0.0);
        if separate {
            // As wide as its tabs (and their gaps), centred in its span.
            let count = widths.pills.len();
            let gaps = count.saturating_sub(1) as f32 * TAB_GAP;
            let tabs = flexible as f32 * width + pinned as f32 * sizes.pinned + gaps;
            let (left, span) = widths.strip_area;
            let natural = (tabs + 2.0 * inner_padding).min(span);
            let held = if widths.hold.is_some() { widths.hold_strip.min(span) } else { 0.0 };
            widths.strip_extra.target = (held - natural).max(0.0);
            if widths.reduce_motion {
                let at = widths.strip_extra.target;
                widths.strip_extra.snap(at);
            } else {
                widths.strip_extra.step(dt);
            }
            let strip_width = (natural + widths.strip_extra.value.max(0.0)).min(span);
            let placed = (left + (span - strip_width) / 2.0, strip_width);
            if (placed.0 - widths.strip_applied.0).abs() > 0.05
                || (placed.1 - widths.strip_applied.1).abs() > 0.05
            {
                widths.strip_applied = placed;
                let mut style = ui.style(self.tab_strip);
                style.inset.left = length(placed.0);
                style.size.width = length(placed.1);
                ui.set_style(self.tab_strip, style);
            }
        }
        if tiled {
            let address_width = widths.address_width.value.max(0.0);
            if (address_width - widths.address_applied).abs() > 0.05 {
                widths.address_applied = address_width;
                tracing::debug!(
                    active = address_width,
                    others = widths.width.value,
                    tabs = widths.pills.len() + 1,
                    "compact tab widths"
                );
                let floor = widths.floor.min(address_width);
                let mut style = ui.style(self.address);
                style.size.width = length(address_width);
                style.min_size.width = length(floor);
                ui.set_style(self.address, style);
            }
        }
        let wanted = if tiled {
            let mut fit = address_fit(self.tab_widths.address_width.value);
            fit.text |= editing;
            fit
        } else {
            AddressFit::ALL
        };
        // Whether the field shows follows the editing state in every layout, not only in the
        // tiled compact bar (`editing` above only widens the tiled segment): the separate bar's
        // field was hidden again right after a click into it.
        let shown_editing = self.editing;
        if self.tab_widths.address_fit != Some((wanted, shown_editing, tiled)) {
            self.apply_address_fit(ui, wanted, shown_editing, tiled);
        }
        let widths = &mut self.tab_widths;
        // Narrower than `tab_min_width`: favicon only, centred.
        let labels = width >= widths.min - 0.5;
        if (width - widths.applied).abs() < 0.05 && labels == widths.labels_shown {
            return;
        }
        widths.applied = width;
        widths.labels_shown = labels;
        let floor = widths.floor;
        let pills = widths.pills.clone();
        let hideable = widths.hideable.clone();
        for &node in &hideable {
            ui.set_visible(node, labels);
        }
        for (pill, pinned) in pills {
            if pinned {
                continue;
            }
            let mut style = ui.style(pill);
            style.size.width = length(width);
            style.min_size.width = length(floor.min(width));
            if !labels {
                style.padding = padding(0.0, 0.0, 0.0, 0.0);
                style.justify_content = JustifyContent::CENTER;
            } else if !separate {
                style.padding = padding(14.0, 14.0, 0.0, 0.0);
                style.justify_content = JustifyContent::START;
            }
            ui.set_style(pill, style);
        }
    }

    /// Whether the speaker / Playlist buttons have room in the open segment.
    fn extras_fit(&self) -> bool {
        self.tab_widths.address_fit.is_none_or(|(fit, _, _)| fit.extras)
    }

    /// Shows the parts of the open segment that fit (see [`address_fit`]); when only the icon
    /// does, it is centred.
    fn apply_address_fit(&mut self, ui: &mut Ui, fit: AddressFit, editing: bool, tiled: bool) {
        self.tab_widths.address_fit = Some((fit, editing, tiled));
        let separate = self.tab_bar == TabBarStyle::Separate;
        ui.set_visible(self.address_close, !separate && fit.close);
        // Recording is shown even in a squeezed segment: the indicator takes the shield's
        // place when the extras don't fit, and the Playlist button's room when they do.
        let capture = self.capture_wanted && fit.shield;
        ui.set_visible(self.shield, fit.shield && !(capture && !fit.extras));
        ui.set_visible(self.capture_button, capture);
        ui.set_visible(self.page_info_button, self.page_info_wanted && fit.shield);
        if let Some(reload) = ui.parent(self.reload_icon) {
            ui.set_visible(reload, fit.reload);
        }
        ui.set_visible(self.address_label, !editing && fit.text);
        ui.set_visible(self.address_field, editing);
        ui.set_visible(self.audio_button, self.audio_wanted && fit.extras);
        ui.set_visible(self.playlist_button, self.playlist_wanted && fit.extras && !capture);
        ui.set_visible(self.translate_button, self.translate_wanted && fit.extras && !capture);
        ui.set_visible(self.network_button, self.network_wanted.is_some() && fit.extras && !capture);
        ui.set_visible(self.circuit_button, self.circuit_wanted && fit.extras && !capture);
        ui.set_visible(self.zoom_button, self.zoom_wanted.is_some() && fit.extras);
        let icon_only = !fit.text;
        let mut style = ui.style(self.address);
        style.padding =
            if icon_only { padding(0.0, 0.0, 0.0, 0.0) } else { padding(ADDRESS_PAD, ADDRESS_PAD, 0.0, 0.0) };
        style.justify_content = if icon_only { JustifyContent::CENTER } else { JustifyContent::START };
        ui.set_style(self.address, style);
    }

    /// The separate tab bar's hairlines: between two tabs, except next to the open tab and
    /// the one under the pointer (their highlight separates them already).
    fn update_separators(&mut self, ui: &mut Ui, hovered: Option<NodeId>) {
        let widths = &mut self.tab_widths;
        if widths.separator_hover == Some(hovered) {
            return;
        }
        widths.separator_hover = Some(hovered);
        // The hovered tab (or its close button).
        let hovered_pill = hovered.and_then(|n| {
            widths.separators.iter().position(|&(pill, _, _)| pill == n || ui.parent(n) == Some(pill))
        });
        let separators = &widths.separators;
        let lit =
            |i: usize| separators.get(i).is_some_and(|&(_, _, active)| active) || hovered_pill == Some(i);
        for (i, &(_, separator, _)) in separators.iter().enumerate() {
            if let Some(separator) = separator {
                ui.set_visible(separator, i > 0 && !lit(i) && !lit(i - 1));
            }
        }
    }

    /// The tab item at `node` or one of its parents (a click on a tab's close or reload button
    /// is a click on the tab), if any.
    pub fn tab_at(&self, ui: &Ui, node: NodeId) -> Option<TabItem> {
        let mut at = Some(node);
        while let Some(n) = at {
            if let Some(item) = self.tab_item(n) {
                return Some(item);
            }
            at = ui.parent(n);
        }
        None
    }

    /// The sidebar group header ("N Tabs" or "Private") at `node` or one of its parents:
    /// `Some(private)`, with the header's node.
    pub fn group_header_at(&self, ui: &Ui, node: NodeId) -> Option<(bool, NodeId)> {
        let normal = ui.parent(self.tab_group_label)?;
        let mut at = Some(node);
        while let Some(n) = at {
            if n == normal {
                return Some((false, n));
            }
            if n == self.private_row {
                return Some((true, n));
            }
            at = ui.parent(n);
        }
        None
    }

    /// Whether `node` is inside the sidebar (a tab group's header, not its chip in the bar).
    pub fn sidebar_contains(&self, ui: &Ui, node: NodeId) -> bool {
        let mut at = Some(node);
        while let Some(n) = at {
            if n == self.sidebar {
                return true;
            }
            at = ui.parent(n);
        }
        false
    }

    /// The plane a tab item lies in (its context menu flows out of it there).
    pub fn tab_plane(&self, item: &TabItem) -> NodeId {
        match item.surface {
            Surface::Sidebar => self.sidebar,
            Surface::Bar if self.tab_bar == TabBarStyle::Separate => self.tab_strip,
            Surface::Bar => self.bar,
        }
    }

    /// Whether `node` is the address field's slot of the separate tab bar (or inside it).
    pub fn address_slot_contains(&self, ui: &Ui, node: NodeId) -> bool {
        if self.tab_bar != TabBarStyle::Separate {
            return false;
        }
        let mut at = Some(node);
        while let Some(n) = at {
            if n == self.address {
                return true;
            }
            at = ui.parent(n);
        }
        false
    }

    /// The separate tab bar's row (a plane of its own).
    pub fn tab_strip_node(&self) -> NodeId {
        self.tab_strip
    }

    // ---- bookmarks bar ----

    fn layout_bookmarks_bar(&mut self, ui: &mut Ui, config: &Config, left: f32, window_width: f32) {
        let layout_in_use = config.effective_layout();
        let l = &layout_in_use;
        let m = l.margin;
        let strip = Self::strip_room(l.tab_bar, self.strip_shown());
        let bar = self.bookmarks.bar;
        let mut style = ui.style(bar);
        // Left and width follow the items (see `fit_bookmarks`); the top follows F11's
        // transition (`place_bars`).
        self.bookmarks_top = m + l.bar_height + strip + TAB_STRIP_GAP;
        style.inset.top = length(self.bookmarks_top);
        style.inset.bottom = auto();
        style.inset.right = auto();
        ui.set_style(bar, style);
        let area = (left, (window_width - left - m).max(0.0));
        if area != self.bookmarks.area {
            self.bookmarks.area = area;
            self.bookmarks.applied = (-1.0, -1.0);
            self.bookmarks.fit = usize::MAX;
        }
    }

    /// The height the bookmarks bar takes from the page (with its gap), 0 while hidden.
    fn bookmarks_room(&self) -> f32 {
        if self.bookmarks.shown && !self.page_fullscreen { BOOKMARKS_BAR_HEIGHT + TAB_STRIP_GAP } else { 0.0 }
    }

    /// Shows or hides the bookmarks bar. Returns whether that changed (the page then needs a
    /// new size: it never lies under the bar).
    pub fn set_bookmarks_bar_shown(&mut self, ui: &mut Ui, shown: bool) -> bool {
        if self.bookmarks.shown == shown {
            return false;
        }
        self.bookmarks.shown = shown;
        ui.set_visible(self.bookmarks.bar, bars_shown(self.bars_state()).bookmarks);
        true
    }

    /// The bookmarks bar's plane (its menus lie in it).
    pub fn bookmarks_bar_node(&self) -> NodeId {
        self.bookmarks.bar
    }

    /// Fills the bookmarks bar with `items` (url, title); rebuilt only when they (or their
    /// favicons) changed.
    pub fn set_bookmarks(&mut self, ui: &mut Ui, items: &[(String, String)], favicons: &Favicons) {
        let signature: Vec<(String, String, bool)> = items
            .iter()
            .map(|(url, title)| (url.clone(), title.clone(), favicons.get(url).is_some()))
            .collect();
        if signature == self.bookmarks.signature {
            return;
        }
        self.bookmarks.signature = signature;
        for node in std::mem::take(&mut self.bookmarks.items) {
            ui.remove(node);
        }
        for (i, (url, title)) in items.iter().enumerate() {
            let item = ui.add(
                self.bookmarks.list,
                Widget::container().with_action(ChromeAction::OpenBookmark(i).id()).with_radius(CAPSULE),
                Style {
                    flex_shrink: 0.0,
                    max_size: Size { width: length(BOOKMARK_MAX_WIDTH), height: auto() },
                    size: Size { width: auto(), height: length(BOOKMARK_ITEM_HEIGHT) },
                    padding: padding(8.0, 10.0, 0.0, 0.0),
                    ..row(6.0)
                },
            );
            favicon_node(ui, item, url, BOOKMARK_FAVICON, favicons);
            let text = if title.trim().is_empty() { display_host(url) } else { title.clone() };
            ui.add_label(item, &text, TextStyle::Footnote, shrinking_label());
            self.bookmarks.items.push(item);
        }
        ui.set_visible(self.bookmarks.hint, items.is_empty());
        ui.set_visible(self.bookmarks.more, false);
        self.bookmarks.widths = None;
        self.bookmarks.fit = items.len();
    }

    /// Hides the bookmarks that don't fit (they are listed in the chevron's menu). Measures
    /// the items once after they were laid out.
    fn fit_bookmarks(&mut self, ui: &mut Ui) {
        let b = &mut self.bookmarks;
        if !b.shown || !ui.is_visible(b.bar) {
            return;
        }
        // The bar spans the whole width.
        let (left, span) = b.area;
        b.place(ui, left, span, span);
        if b.items.is_empty() {
            return;
        }
        if b.widths.is_none() {
            let widths: Vec<f32> = b.items.iter().map(|&n| ui.frame(n).size.x).collect();
            if widths.iter().any(|&w| w <= 0.0) {
                // Not laid out yet.
                return;
            }
            b.widths = Some(widths);
            b.fit = usize::MAX;
        }
        let Some(widths) = b.widths.clone() else { return };
        let available = span - 2.0 * BOOKMARKS_BAR_PADDING;
        let fit = bookmarks_that_fit(&widths, BOOKMARK_GAP, available, BOOKMARK_ITEM_HEIGHT);
        if fit == b.fit {
            return;
        }
        b.fit = fit;
        for (i, &node) in b.items.iter().enumerate() {
            ui.set_visible(node, i < fit);
        }
        ui.set_visible(b.more, fit < b.items.len());
    }

    /// The bookmarks (indices) that don't fit into the bar.
    pub fn bookmarks_overflow(&self) -> std::ops::Range<usize> {
        self.bookmarks.fit.min(self.bookmarks.items.len())..self.bookmarks.items.len()
    }

    /// The bookmarks bar's chevron (logical px), where the overflow menu flows out of.
    pub fn bookmarks_more_frame(&self, ui: &Ui) -> Frame {
        ui.frame(self.bookmarks.more)
    }

    /// Bookmark `i` of the bar (logical px).
    pub fn bookmark_frame(&self, ui: &Ui, i: usize) -> Option<Frame> {
        self.bookmarks.items.get(i).map(|&n| ui.frame(n))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axion_ui::{UiEvent, UiInput};

    #[test]
    fn address_centres_on_the_window_with_uneven_groups() {
        let width = |(l, r): (f32, f32), left: f32, right: f32| right - left - l - r;
        let centre = |(l, _): (f32, f32), left: f32, w: f32| left + l + w / 2.0;
        // Left-heavy and right-heavy groups (spans of different edges).
        for (left, right) in [(200.0, 1200.0), (100.0, 1250.0), (300.0, 900.0)] {
            let m = centred_margins(left, right, 700.0, 680.0);
            let w = width(m, left, right);
            assert!((centre(m, left, w) - 700.0).abs() < 1e-3, "{left} {right}");
            assert!(w <= 680.0 + 1e-3);
            assert!(w <= 2.0 * (700.0 - left).min(right - 700.0) + 1e-3);
        }
        // Narrow window: shrinks symmetrically, still centred.
        let m = centred_margins(220.0, 560.0, 400.0, 680.0);
        let w = width(m, 220.0, 560.0);
        assert!((w - 320.0).abs() < 1e-3 && (centre(m, 220.0, w) - 400.0).abs() < 1e-3);
        // Docked sidebar open: the centre stays on the window, the field shrinks.
        let m = centred_margins(380.0, 1300.0, 700.0, 680.0);
        let w = width(m, 380.0, 1300.0);
        assert!((w - 640.0).abs() < 1e-3 && (centre(m, 380.0, w) - 700.0).abs() < 1e-3);
        // Hidden buttons: the full maximum, centred.
        let m = centred_margins(0.0, 1400.0, 700.0, 680.0);
        assert!((width(m, 0.0, 1400.0) - 680.0).abs() < 1e-3);
        // A wide group on the right (controls on the right) limits the width.
        let m = centred_margins(150.0, 900.0, 700.0, 680.0);
        assert!((width(m, 150.0, 900.0) - 400.0).abs() < 1e-3);
        // No room at all: collapses, never negative.
        let m = centred_margins(800.0, 900.0, 700.0, 680.0);
        assert!(m.0 >= 0.0 && m.1 >= 0.0);
    }

    #[test]
    fn tabs_share_the_width_equally() {
        // Few tabs: each at the preferred width (left-aligned, not stretched).
        assert_eq!(equal_tab_width(1000.0, 2, 4.0, 220.0, 72.0), 220.0);
        // Many: they shrink equally to fill the row …
        let w = equal_tab_width(1000.0, 8, 4.0, 220.0, 72.0);
        assert!((w * 8.0 + 7.0 * 4.0 - 1000.0).abs() < 0.01, "{w}");
        // … down to the floor.
        assert_eq!(equal_tab_width(1000.0, 40, 4.0, 220.0, 72.0), 72.0);
        assert_eq!(equal_tab_width(1000.0, 0, 4.0, 220.0, 72.0), 220.0);
    }

    #[test]
    fn distribution_keeps_pinned_square_and_flexible_equal() {
        // Two pinned (36 px) and three unpinned tabs in a roomy row: preferred width, pinned fixed.
        let s = distribute_tab_widths(2000.0, 2, 3, 4.0, 220.0, 36.0, 36.0);
        assert_eq!(s, TabSizes { flexible: 220.0, pinned: 36.0 });
        // Tight: the unpinned ones shrink together to fill what the pinned ones leave.
        let s = distribute_tab_widths(500.0, 2, 4, 4.0, 220.0, 36.0, 36.0);
        let left = 500.0 - 2.0 * (36.0 + 4.0);
        assert!((s.flexible * 4.0 + 3.0 * 4.0 - left).abs() < 0.01, "{s:?}");
        assert_eq!(s.pinned, 36.0);
        // Never under the icon-only floor.
        assert_eq!(distribute_tab_widths(100.0, 1, 11, 4.0, 220.0, 36.0, 36.0).flexible, 36.0);
        // The active tab is not in the count: one fewer flexible tab means wider ones.
        let with = distribute_tab_widths(600.0, 0, 5, 4.0, 220.0, 36.0, 36.0).flexible;
        let without = distribute_tab_widths(600.0, 0, 4, 4.0, 220.0, 36.0, 36.0).flexible;
        assert!(without > with);
        // No unpinned tabs at all: nothing to size.
        assert_eq!(distribute_tab_widths(600.0, 3, 0, 4.0, 220.0, 36.0, 36.0).flexible, 220.0);
    }

    #[test]
    fn bookmarks_overflow_behind_the_chevron() {
        let widths = [100.0, 100.0, 100.0];
        assert_eq!(bookmarks_that_fit(&widths, 2.0, 304.0, 26.0), 3);
        // One doesn't fit: room for the chevron is kept.
        assert_eq!(bookmarks_that_fit(&widths, 2.0, 300.0, 26.0), 2);
        assert_eq!(bookmarks_that_fit(&widths, 2.0, 150.0, 26.0), 1);
        assert_eq!(bookmarks_that_fit(&widths, 2.0, 50.0, 26.0), 0);
        assert_eq!(bookmarks_that_fit(&[], 2.0, 50.0, 26.0), 0);
    }

    /// The Now Playing card's previous / play-pause / next buttons: a real press and release at the
    /// centre of each (through the UI's hit-testing) must come out as exactly that button's action,
    /// not be taken by the card's own "show the tab" area, and must not start a tab drag.
    #[test]
    fn now_playing_buttons_dispatch_their_own_actions() {
        let config = Config::default();
        let mut ui = Ui::new(axion_ui::Theme::new(&config, false), 1.0);
        let mut chrome = Chrome::build(&mut ui, &config);
        let window = Vec2::new(1400.0, 900.0);
        ui.set_viewport(window, 1.0);
        chrome.apply_layout(&mut ui, &config, window);
        let card = NowPlaying {
            title: "Song".into(),
            subtitle: "example.com".into(),
            playing: true,
            time: 10.0,
            duration: 200.0,
            live: false,
            can_prev: true,
            can_next: true,
        };
        chrome.set_now_playing(&mut ui, &config, Some(&card));
        for _ in 0..240 {
            chrome.animate(&mut ui, 1.0 / 60.0);
            ui.layout();
        }
        let [previous, toggle, next] = chrome.now_playing.buttons();
        let expected = [
            (previous, ChromeAction::NowPlayingPrevious),
            (toggle, ChromeAction::NowPlayingToggle),
            (next, ChromeAction::NowPlayingNext),
        ];
        for (node, action) in expected {
            let frame = ui.frame(node);
            assert!(frame.size.x > 1.0 && frame.size.y > 1.0, "{action:?}: the button has a size");
            let centre = frame.origin + frame.size / 2.0;
            assert!(ui.is_visible(node), "{action:?}: visible");
            let _ = ui.handle(UiInput::PointerMove(centre));
            let (consumed, down) = ui.handle(UiInput::PointerDown);
            assert!(down.is_empty(), "{action:?}: nothing fires on the press");
            assert!(consumed, "{action:?}: the press is the UI's");
            // The press is on a button, never on a tab (the browser starts a tab drag only then).
            let pressed = ui.pressed_action().expect("the press holds a button");
            assert_eq!(pressed, node, "{action:?}: the card's own click area did not take the press");
            assert!(chrome.tab_item(pressed).is_none(), "{action:?}: not a tab");
            let (_, up) = ui.handle(UiInput::PointerUp);
            let clicked: Vec<_> = up
                .iter()
                .filter_map(|e| match e {
                    UiEvent::Clicked { action, node: n } => Some((ChromeAction::from_id(*action), *n)),
                    _ => None,
                })
                .collect();
            assert_eq!(clicked, vec![(Some(action), node)], "{action:?}: exactly its own click");
        }
        // The card's header still shows the tab.
        let header_click = {
            let title = ui.frame(chrome.now_playing.title_node());
            let _ = ui.handle(UiInput::PointerMove(title.origin + Vec2::new(4.0, title.size.y / 2.0)));
            let _ = ui.handle(UiInput::PointerDown);
            ui.handle(UiInput::PointerUp).1
        };
        assert!(header_click.iter().any(|e| matches!(
            e,
            UiEvent::Clicked { action, .. } if ChromeAction::from_id(*action) == Some(ChromeAction::NowPlaying)
        )));
    }

    /// Regression: leaving the locked private view must bring the whole toolbar back (the lock
    /// hid back, share, new tab and downloads, and nothing showed them again).
    #[test]
    fn unlocking_restores_the_toolbar() {
        // The capsule belongs to the compact tab bar, which is no longer the default.
        let mut config = Config::default();
        config.layout.tab_bar = TabBarStyle::Compact;
        let mut ui = Ui::new(axion_ui::Theme::new(&config, false), 1.0);
        let mut chrome = Chrome::build(&mut ui, &config);
        let window = Vec2::new(1400.0, 900.0);
        chrome.set_download_indicator(&mut ui, true, Some(0.5));
        for round in 0..2 {
            chrome.apply_layout(&mut ui, &config, window);
            let all = [chrome.back, chrome.forward, chrome.share, chrome.new_tab, chrome.downloads];
            assert!(all.iter().all(|&n| ui.is_visible(n)), "round {round}: normal toolbar");
            chrome.set_locked(&mut ui, &config, true);
            assert!(all.iter().all(|&n| !ui.is_visible(n)), "round {round}: locked toolbar");
            assert!(!ui.is_visible(chrome.tab_capsule) && !ui.is_visible(chrome.address_slot));
            assert!(!ui.is_visible(chrome.overview) && ui.is_visible(chrome.tab_count));
            // A relayout while locked keeps it hidden.
            chrome.apply_layout(&mut ui, &config, window);
            assert!(all.iter().all(|&n| !ui.is_visible(n)));
            chrome.set_locked(&mut ui, &config, false);
            assert!(all.iter().all(|&n| ui.is_visible(n)), "round {round}: unlocked toolbar");
            assert!(ui.is_visible(chrome.tab_capsule));
        }
    }

    #[test]
    fn fullscreen_hides_every_bar() {
        let all =
            BarsState { separate: true, bookmarks: true, bare: false, page_fullscreen: false, gone: false };
        assert_eq!(bars_shown(all), BarsShown { bar: true, tab_strip: true, bookmarks: true });
        // F11 once the bars are out of sight, and a video's fullscreen: nothing.
        let none = BarsShown { bar: false, tab_strip: false, bookmarks: false };
        assert_eq!(bars_shown(BarsState { gone: true, ..all }), none);
        assert_eq!(bars_shown(BarsState { page_fullscreen: true, ..all }), none);
        // Locked: the bar only (its sidebar button).
        let bare = bars_shown(BarsState { bare: true, ..all });
        assert_eq!(bare, BarsShown { bar: true, tab_strip: false, bookmarks: false });
        // Compact tab bar, bookmarks bar off.
        let compact = bars_shown(BarsState { separate: false, bookmarks: false, ..all });
        assert_eq!(compact, BarsShown { bar: true, tab_strip: false, bookmarks: false });
    }

    /// Regression: F11 fullscreen hid the toolbar and tab row but left the bookmarks bar (and
    /// flat mode's toolbar surface) over the page. Steps the chrome as the browser does while
    /// it moves: every bar gone, the page edge to edge with square corners; revealing brings
    /// the bars over the page without resizing it; leaving fullscreen restores everything.
    #[test]
    fn f11_fullscreen_hides_and_restores_all_chrome() {
        for flat in [false, true] {
            let mut config = Config::default();
            config.layout.tab_bar = TabBarStyle::Separate;
            if flat {
                config.glass.style = axion_config::GlassStyle::Flat;
            }
            let mut ui = Ui::new(axion_ui::Theme::new(&config, false), 1.0);
            let mut chrome = Chrome::build(&mut ui, &config);
            let window = Vec2::new(1400.0, 900.0);
            chrome.apply_layout(&mut ui, &config, window);
            chrome.set_bookmarks_bar_shown(&mut ui, true);
            chrome.apply_layout(&mut ui, &config, window);
            ui.layout();
            let bars = [chrome.bar, chrome.tab_strip, chrome.bookmarks.bar];
            let run = |chrome: &mut Chrome, ui: &mut Ui| {
                for _ in 0..600 {
                    chrome.animate_all(ui, 1.0 / 60.0);
                    chrome.apply_layout(ui, &config, window);
                    ui.layout();
                }
            };
            // The sidebar's first slide in.
            run(&mut chrome, &mut ui);
            let normal = chrome.page_rect(&config, window);
            assert!(bars.iter().all(|&n| shown(&ui, n)), "flat {flat}: bars before");
            assert_eq!(ui.is_visible(chrome.toolbar_band), flat);
            assert!(normal.origin.y > 0.0);
            assert_eq!(chrome.page_corner_radius(&config), config.effective_layout().page_corner_radius);
            assert_eq!(flat, config.effective_layout().page_corner_radius == 0.0);

            assert!(chrome.set_presentation(true, &config));
            run(&mut chrome, &mut ui);
            for &n in &bars {
                assert!(!shown(&ui, n), "flat {flat}: {n:?} gone in fullscreen");
            }
            assert!(!ui.is_visible(chrome.toolbar_band), "flat {flat}: no toolbar surface");
            assert!(!shown(&ui, chrome.sidebar), "flat {flat}: sidebar away");
            let full = chrome.page_rect(&config, window);
            assert_eq!((full.origin, full.size), (Vec2::ZERO, window), "flat {flat}: edge to edge");
            assert_eq!(chrome.page_corner_radius(&config), 0.0);

            // The pointer at the top edge: the bars come back over the page.
            assert!(chrome.set_fullscreen_reveal(true, &config));
            run(&mut chrome, &mut ui);
            assert!(bars.iter().all(|&n| shown(&ui, n)), "flat {flat}: revealed");
            assert!(ui.frame(chrome.bookmarks.bar).origin.y > 0.0, "flat {flat}: in the window");
            let still = chrome.page_rect(&config, window);
            assert_eq!((still.origin, still.size), (Vec2::ZERO, window), "flat {flat}: page keeps its size");
            assert!(chrome.revealed_bottom(&ui) > ui.frame(chrome.bar).origin.y);
            assert!(chrome.set_fullscreen_reveal(false, &config));
            run(&mut chrome, &mut ui);
            assert!(bars.iter().all(|&n| !shown(&ui, n)), "flat {flat}: hidden again");

            assert!(chrome.set_presentation(false, &config));
            run(&mut chrome, &mut ui);
            assert!(bars.iter().all(|&n| shown(&ui, n)), "flat {flat}: bars restored");
            assert_eq!(ui.is_visible(chrome.toolbar_band), flat);
            let back = chrome.page_rect(&config, window);
            // (The sidebar's slide settles within a fraction of a pixel.)
            assert!((back.origin - normal.origin).length() < 0.1, "flat {flat}: {back:?} vs {normal:?}");
            assert!((back.size - normal.size).length() < 0.1);
            assert_eq!(chrome.page_corner_radius(&config), config.effective_layout().page_corner_radius);
            // Revealing outside fullscreen does nothing.
            assert!(!chrome.set_fullscreen_reveal(true, &config));

            // A video's fullscreen: no bookmarks bar either.
            chrome.set_page_fullscreen(true);
            chrome.apply_layout(&mut ui, &config, window);
            assert!(bars.iter().all(|&n| !shown(&ui, n)), "flat {flat}: page fullscreen");
            chrome.set_bookmarks_bar_shown(&mut ui, false);
            chrome.set_bookmarks_bar_shown(&mut ui, true);
            assert!(!shown(&ui, chrome.bookmarks.bar), "flat {flat}: stays hidden when toggled");
            chrome.set_page_fullscreen(false);
            chrome.apply_layout(&mut ui, &config, window);
            assert!(bars.iter().all(|&n| shown(&ui, n)), "flat {flat}: after the video");
        }
    }

    /// The separate tab row slides away with one lone tab and comes back with a second tab, a
    /// pinned or a grouped one; the page follows it; the key turns it off; flat mode and Reduce
    /// Motion get there too.
    /// "Hide Button" (`layout.hidden_toolbar_buttons`) takes the share, new tab, extensions and
    /// downloads buttons out of the toolbar, and clearing the list brings them back.
    #[test]
    fn hidden_toolbar_buttons_leave_and_return() {
        let mut config = Config::default();
        let mut ui = Ui::new(axion_ui::Theme::new(&config, false), 1.0);
        let mut chrome = Chrome::build(&mut ui, &config);
        let window = Vec2::new(1400.0, 900.0);
        chrome.set_download_indicator(&mut ui, true, None);
        chrome.apply_layout(&mut ui, &config, window);
        let buttons = [
            ("share", chrome.share),
            ("new_tab", chrome.new_tab),
            ("extensions", chrome.extensions),
            ("downloads", chrome.downloads),
        ];
        for (name, node) in buttons {
            assert!(ui.is_visible(node), "{name} shown by default");
        }
        for (hidden, node) in buttons {
            config.layout.hidden_toolbar_buttons = vec![hidden.to_owned()];
            chrome.apply_layout(&mut ui, &config, window);
            for (name, other) in buttons {
                assert_eq!(ui.is_visible(other), name != hidden, "{name} with {hidden} hidden");
            }
            // The indicator's updates never bring a hidden button back.
            chrome.set_download_indicator(&mut ui, true, Some(0.5));
            chrome.set_extensions_button(&mut ui, true);
            assert!(!ui.is_visible(node), "{hidden} stays hidden");
        }
        config.layout.hidden_toolbar_buttons.clear();
        chrome.apply_layout(&mut ui, &config, window);
        assert!(buttons.iter().all(|&(_, node)| ui.is_visible(node)));
    }

    #[test]
    fn the_tab_row_hides_with_a_lone_tab() {
        let (device, queue) = wgpu::Device::noop(&wgpu::DeviceDescriptor::default());
        let favicons = Favicons::new(device, queue, None);
        let window = Vec2::new(1400.0, 900.0);
        let tabs_of = |n: u32, pinned: bool, group: Option<u32>| {
            let mut tabs = Tabs::default();
            for i in 0..n {
                let mut tab = Tab::new(ViewId(i), &format!("https://t{i}.example"));
                tab.pinned = pinned;
                tab.group = group;
                tabs.insert(tab, i == 0);
            }
            tabs
        };
        assert!(lone_tab(&tabs_of(1, false, None)));
        assert!(!lone_tab(&tabs_of(0, false, None)));
        assert!(!lone_tab(&tabs_of(2, false, None)));
        assert!(!lone_tab(&tabs_of(1, true, None)), "a pinned tab keeps the row");
        assert!(!lone_tab(&tabs_of(1, false, Some(1))), "a grouped tab keeps the row");
        // (The sidebar's slide settles within a fraction of a pixel.)
        let near =
            |a: Frame, b: Frame| (a.origin - b.origin).length() < 0.1 && (a.size - b.size).length() < 0.1;
        for (flat, reduce) in [(false, false), (true, false), (false, true)] {
            let mut config = Config::default();
            config.layout.tab_bar = TabBarStyle::Separate;
            config.glass.reduce_motion = reduce;
            if flat {
                config.glass.style = axion_config::GlassStyle::Flat;
            }
            let case = format!("flat {flat}, reduce motion {reduce}");
            let mut ui = Ui::new(axion_ui::Theme::new(&config, false), 1.0);
            ui.set_viewport(window, 1.0);
            let mut chrome = Chrome::build(&mut ui, &config);
            let other = Tabs::default();
            let settle = |chrome: &mut Chrome, ui: &mut Ui, config: &Config| {
                for _ in 0..300 {
                    chrome.animate_all(ui, 1.0 / 60.0);
                    chrome.apply_layout(ui, config, window);
                    ui.layout();
                }
            };
            chrome.apply_layout(&mut ui, &config, window);
            chrome.sync_tabs(&mut ui, &tabs_of(3, false, None), &other, &favicons);
            settle(&mut chrome, &mut ui, &config);
            let with_row = chrome.page_rect(&config, window);
            assert!(shown(&ui, chrome.tab_strip), "{case}: three tabs show the row");

            // Down to one tab: the row slides away over several frames, the page grows into it.
            chrome.sync_tabs(&mut ui, &tabs_of(1, false, None), &other, &favicons);
            assert!(chrome.strip_moving(), "{case}: animated, not at once");
            let mut heights = Vec::new();
            for _ in 0..300 {
                chrome.animate_all(&mut ui, 1.0 / 60.0);
                chrome.apply_layout(&mut ui, &config, window);
                heights.push(chrome.page_rect(&config, window).size.y);
            }
            assert!(heights.windows(2).any(|w| w[1] > w[0] + 0.5), "{case}: grows frame by frame");
            ui.layout();
            assert!(!chrome.strip_moving());
            assert!(!shown(&ui, chrome.tab_strip), "{case}: the row is gone");
            let alone = chrome.page_rect(&config, window);
            let gained = alone.size.y - with_row.size.y;
            assert!(
                (gained - (TAB_STRIP_HEIGHT + TAB_STRIP_GAP)).abs() < 0.01
                    && alone.origin.y < with_row.origin.y,
                "{case}: the page gained the row's room ({gained})"
            );
            assert!(near(alone, chrome.settled_page_rect(&config, window)));

            // A second tab, or a pinned one: back.
            for tabs in [tabs_of(2, false, None), tabs_of(1, true, None)] {
                chrome.sync_tabs(&mut ui, &tabs, &other, &favicons);
                settle(&mut chrome, &mut ui, &config);
                assert!(shown(&ui, chrome.tab_strip), "{case}: the row is back");
                assert!(near(chrome.page_rect(&config, window), with_row), "{case}: page as before");
                chrome.sync_tabs(&mut ui, &tabs_of(1, false, None), &other, &favicons);
                settle(&mut chrome, &mut ui, &config);
                assert!(!shown(&ui, chrome.tab_strip));
            }

            // Switched off: the row stays with a lone tab.
            config.layout.hide_single_tab_bar = false;
            chrome.apply_layout(&mut ui, &config, window);
            settle(&mut chrome, &mut ui, &config);
            assert!(shown(&ui, chrome.tab_strip), "{case}: the key keeps the row");
            assert!(near(chrome.page_rect(&config, window), with_row), "{case}: page as before");
        }
    }

    /// Whether `node` and every parent of it are displayed.
    fn shown(ui: &Ui, node: NodeId) -> bool {
        let mut at = Some(node);
        while let Some(n) = at {
            if !ui.is_visible(n) {
                return false;
            }
            at = ui.parent(n);
        }
        true
    }

    /// Regression: after switching the tab bar live (Settings > Appearance), typing into the
    /// address showed nothing: the separate bar's field was hidden again by the compact
    /// segment's fit logic right after the click into it.
    #[test]
    fn address_field_shows_while_editing_in_every_tab_bar() {
        let (device, queue) = wgpu::Device::noop(&wgpu::DeviceDescriptor::default());
        let favicons = Favicons::new(device, queue, None);
        let window = Vec2::new(1400.0, 900.0);
        for count in [1, 3] {
            for start in [TabBarStyle::Compact, TabBarStyle::Separate] {
                let mut config = Config::default();
                config.layout.tab_bar = start;
                let mut ui = Ui::new(axion_ui::Theme::new(&config, false), 1.0);
                ui.set_viewport(window, 1.0);
                let mut chrome = Chrome::build(&mut ui, &config);
                let mut tabs = Tabs::default();
                for i in 0..count {
                    tabs.insert(Tab::new(ViewId(i), &format!("https://t{i}.example")), i == 0);
                }
                let other = Tabs::default();
                let other_style =
                    if start == TabBarStyle::Compact { TabBarStyle::Separate } else { TabBarStyle::Compact };
                for (step, style) in [start, other_style, start].into_iter().enumerate() {
                    let case = format!("{count} tabs, {start:?} start, step {step} ({style:?})");
                    config.layout.tab_bar = style;
                    // What a settings change does: relayout, then the tabs again.
                    chrome.apply_layout(&mut ui, &config, window);
                    chrome.sync_tabs(&mut ui, &tabs, &other, &favicons);
                    let settle = |chrome: &mut Chrome, ui: &mut Ui| {
                        for _ in 0..90 {
                            ui.layout();
                            chrome.animate_all(ui, 1.0 / 60.0);
                        }
                        ui.layout();
                    };
                    settle(&mut chrome, &mut ui);
                    let _ = chrome.set_editing(&mut ui, true);
                    settle(&mut chrome, &mut ui);
                    assert_eq!(ui.focused(), Some(chrome.address_field), "{case}: focus");
                    assert!(shown(&ui, chrome.address_field), "{case}: field shown");
                    assert!(!ui.is_visible(chrome.address_label), "{case}: label hidden");
                    let field = ui.frame(chrome.address_field);
                    let segment = ui.frame(chrome.address);
                    assert!(field.size.x > 40.0 && field.size.y > 0.0, "{case}: field {field:?}");
                    assert!(
                        field.origin.x >= segment.origin.x - 0.5
                            && field.origin.x + field.size.x <= segment.origin.x + segment.size.x + 0.5,
                        "{case}: field {field:?} outside its segment {segment:?}"
                    );
                    let _ = chrome.set_editing(&mut ui, false);
                    settle(&mut chrome, &mut ui);
                    assert!(!ui.is_visible(chrome.address_field), "{case}: field hidden after editing");
                }
            }
        }
    }

    #[test]
    fn compact_tabs_are_equal_including_the_open_one() {
        // Three tabs (the open one among them) in 900 px: all the same width.
        let s = distribute_compact_widths(900.0, 0, 2, 4.0, f32::INFINITY, 36.0, 36.0, None);
        assert_eq!(s.active, s.others);
        assert!((3.0 * s.active + 8.0 - 900.0).abs() < 0.01);
        // A cap applies to all of them.
        let s = distribute_compact_widths(900.0, 0, 2, 4.0, 220.0, 36.0, 36.0, None);
        assert_eq!((s.active, s.others), (220.0, 220.0));
        // Many tabs bottom out at the floor, the open one too.
        let s = distribute_compact_widths(300.0, 0, 11, 4.0, f32::INFINITY, 36.0, 36.0, None);
        assert_eq!((s.active, s.others), (36.0, 36.0));
        // Pinned tabs keep their square and take their share of the span.
        let s = distribute_compact_widths(600.0, 2, 3, 4.0, f32::INFINITY, 36.0, 36.0, None);
        assert_eq!(s.pinned, 36.0);
        assert!((s.active * 4.0 + 3.0 * 4.0 + 2.0 * 40.0 - 600.0).abs() < 0.01);
        // A lone tab fills the span.
        assert_eq!(
            distribute_compact_widths(700.0, 0, 0, 4.0, f32::INFINITY, 36.0, 36.0, None).active,
            700.0
        );
    }

    #[test]
    fn editing_expands_the_open_tab_and_shrinks_the_others_equally() {
        let rest = distribute_compact_widths(900.0, 0, 4, 4.0, f32::INFINITY, 36.0, 36.0, None);
        let s = distribute_compact_widths(900.0, 0, 4, 4.0, f32::INFINITY, 36.0, 36.0, Some(480.0));
        assert_eq!(s.active, 480.0);
        assert!(s.others < rest.others);
        // Everything still adds up to the span.
        assert!((s.active + 4.0 * s.others + 4.0 * 4.0 - 900.0).abs() < 0.01);
        // Never narrower than at rest (few tabs: the resting width already exceeds it).
        let s = distribute_compact_widths(900.0, 0, 1, 4.0, f32::INFINITY, 36.0, 36.0, Some(480.0));
        assert_eq!(s.active, s.others.max(s.active));
        assert!(s.active >= 480.0);
        let alone = distribute_compact_widths(900.0, 0, 0, 4.0, f32::INFINITY, 36.0, 36.0, Some(480.0));
        assert_eq!(alone.active, 900.0);
    }

    #[test]
    fn editing_width_is_clamped_to_the_span() {
        // 12 tabs in 500 px: the others keep the icon floor, the open tab gets the rest.
        let s = distribute_compact_widths(500.0, 0, 11, 4.0, f32::INFINITY, 36.0, 36.0, Some(480.0));
        assert_eq!(s.others, 36.0);
        assert!(s.active <= 500.0 - 11.0 * (36.0 + 4.0));
        assert!(s.active >= 36.0);
        // A huge wish never exceeds the span.
        let s = distribute_compact_widths(400.0, 1, 2, 4.0, f32::INFINITY, 36.0, 36.0, Some(5000.0));
        assert!(s.active + 2.0 * s.others + 3.0 * 4.0 + 36.0 <= 400.0 + 0.01);
        // No room at all: nothing shrinks below the floor, the open tab keeps its resting width.
        let s = distribute_compact_widths(100.0, 0, 11, 4.0, f32::INFINITY, 36.0, 36.0, Some(480.0));
        assert_eq!((s.active, s.others), (36.0, 36.0));
    }

    #[test]
    fn address_segment_drops_parts_from_the_right() {
        assert_eq!(address_fit(500.0), AddressFit::ALL);
        let at = |w| address_fit(w);
        assert!(at(260.0).close && at(260.0).reload && !at(260.0).extras);
        assert!(!at(150.0).close && at(150.0).shield && !at(150.0).reload && at(150.0).text);
        assert!(!at(90.0).shield && at(90.0).text);
        let icon = at(36.0);
        assert!(!icon.text && !icon.shield && !icon.reload && !icon.close);
        // Monotonic: a wider segment never shows less.
        let mut last = 0;
        for w in 20..600 {
            let f = at(w as f32);
            let n = [f.text, f.shield, f.reload, f.close, f.extras].iter().filter(|b| **b).count();
            assert!(n >= last, "width {w}");
            last = n;
        }
    }

    #[test]
    fn window_button_actions_round_trip() {
        for action in [ChromeAction::WindowClose, ChromeAction::WindowMinimize, ChromeAction::WindowZoom] {
            assert_eq!(ChromeAction::from_id(action.id()), Some(action));
        }
    }

    /// A chrome laid out in a 1400 x 900 window, the sidebar slide settled.
    fn settled_chrome(config: &Config, open: bool, fullscreen: bool) -> (Ui, Chrome) {
        let window = Vec2::new(1400.0, 900.0);
        let mut ui = Ui::new(axion_ui::Theme::new(config, false), 1.0);
        let mut chrome = Chrome::build(&mut ui, config);
        chrome.docked_open = open;
        if fullscreen {
            chrome.set_page_fullscreen(true);
        }
        ui.set_viewport(window, 1.0);
        for _ in 0..600 {
            chrome.animate_all(&mut ui, 1.0 / 60.0);
            chrome.apply_layout(&mut ui, config, window);
            ui.layout();
        }
        (ui, chrome)
    }

    /// Which row of window buttons is shown: in the toolbar while the sidebar is closed, in the
    /// sidebar's header while it is open, at the toolbar's right end on that side; never with
    /// the desktop's frame or in fullscreen. They never overlap the toolbar group beside them.
    #[test]
    fn window_buttons_sit_where_the_layout_wants_them() {
        use axion_config::WindowDecorations;
        let shown_sets = |config: &Config, open: bool, fullscreen: bool| -> [bool; 3] {
            let (ui, chrome) = settled_chrome(config, open, fullscreen);
            let first = ui.frame(chrome.lights[0].group);
            if ui.is_visible(chrome.lights[0].group) {
                let nav_left = ui.frame(chrome.nav).origin.x;
                assert!(
                    first.origin.x + first.size.x <= nav_left,
                    "the buttons stay left of the toolbar group"
                );
                let l = &config.layout;
                let width = crate::window_frame::lights_width(
                    l.traffic_light_size,
                    l.traffic_light_gap,
                    l.traffic_light_pill_padding,
                );
                assert_eq!(first.size.x, width);
            }
            [0, 1, 2].map(|i| ui.is_visible(chrome.lights[i].group))
        };
        let mut config = Config::default();
        assert_eq!(shown_sets(&config, true, false), [false, false, true], "docked sidebar open");
        assert_eq!(shown_sets(&config, false, false), [true, false, false], "sidebar closed");
        config.window.controls_side = ControlsSide::Right;
        assert_eq!(shown_sets(&config, true, false), [false, true, false]);
        assert_eq!(shown_sets(&config, false, false), [false, true, false]);
        config.window.controls_side = ControlsSide::Left;
        assert_eq!(shown_sets(&config, false, true), [false, false, false], "fullscreen");
        config.window.decorations = WindowDecorations::System;
        assert_eq!(shown_sets(&config, false, false), [false, false, false], "the desktop's frame");
        assert_eq!(shown_sets(&config, true, false), [false, false, false]);
    }

    /// The window buttons follow the pointer (glyphs), the window's focus (grey) and its
    /// maximized state (the zoom button's glyph), and every button is a flat disc, never glass.
    #[test]
    fn window_buttons_look_follows_the_state() {
        let config = Config::default();
        let (mut ui, mut chrome) = settled_chrome(&config, true, false);
        let (close, zoom) = (chrome.lights[2].discs[0], chrome.lights[2].discs[2]);
        let tint = |ui: &Ui, node: NodeId| match ui.widget(node).map(|w| w.background) {
            Some(Background::Fill(Paint::Fixed(c), _)) => c,
            other => panic!("not a flat fill: {other:?}"),
        };
        let disc_colour = |ui: &Ui, chrome: &Chrome, i: usize| tint(ui, chrome.lights[2].inners[i]);
        // Flat discs with a ring, no glass anywhere in a button.
        for i in 0..3 {
            let (ring, inner) = (chrome.lights[2].discs[i], chrome.lights[2].inners[i]);
            assert!(matches!(ui.widget(ring).map(|w| w.background), Some(Background::Fill(..))));
            assert!(matches!(ui.widget(inner).map(|w| w.background), Some(Background::Fill(..))));
            assert_eq!(ui.frame(ring).size.x, config.layout.traffic_light_size);
        }
        let red = config.window.light_close;
        assert_eq!(disc_colour(&ui, &chrome, 0), red);
        assert_eq!(
            tint(&ui, close),
            crate::window_frame::LightsState::default()
                .look(Light::Close, &LightColors::from_config(&config))
                .ring
        );
        chrome.update_lights(&mut ui, None, None, true, false);
        assert!(!ui.is_visible(chrome.lights[2].glyphs[0]));
        // The three sit in one glass capsule (a flat card in flat mode).
        assert!(matches!(
            ui.widget(chrome.lights[2].group).map(|w| w.background),
            Some(Background::TintedGlass(..))
        ));
        let resting = ui.frame(chrome.lights[2].discs[2]);
        let neighbour = ui.frame(chrome.lights[2].discs[1]);
        chrome.update_lights(&mut ui, Some(zoom), None, true, false);
        assert!((0..3).all(|i| ui.is_visible(chrome.lights[2].glyphs[i])), "glyphs show on all three");
        ui.layout();
        // The hovered one grows about its centre; its neighbours do not move.
        let grown = ui.frame(chrome.lights[2].discs[2]);
        assert!(grown.size.x > resting.size.x, "the hovered button grows");
        assert!((grown.center() - resting.center()).abs().max_element() < 0.01, "about its centre");
        assert_eq!(ui.frame(chrome.lights[2].discs[1]), neighbour);
        // The glyph box sits exactly in the middle of its disc, on both axes.
        for i in 0..3 {
            let disc = ui.frame(chrome.lights[2].discs[i]).center();
            let glyph = ui.frame(chrome.lights[2].glyphs[i]).center();
            assert!((disc - glyph).abs().max_element() < 0.01, "glyph {i} off centre: {disc:?} vs {glyph:?}");
        }
        chrome.update_lights(&mut ui, None, None, false, false);
        assert!(!ui.is_visible(chrome.lights[2].glyphs[0]));
        assert_eq!(
            disc_colour(&ui, &chrome, 0),
            config.window.light_unfocused,
            "grey while the window is behind"
        );
        chrome.update_lights(&mut ui, None, Some(close), true, false);
        assert!(disc_colour(&ui, &chrome, 0).r < red.r, "darker while held");
        chrome.update_lights(&mut ui, None, None, true, false);
        assert_eq!(disc_colour(&ui, &chrome, 0), red);
        chrome.update_lights(&mut ui, Some(zoom), None, true, true);
        let icon = match ui.widget(chrome.lights[2].glyphs[2]).map(|w| &w.kind) {
            Some(axion_ui::WidgetKind::Icon { icon, .. }) => *icon,
            _ => panic!("not an icon"),
        };
        assert_eq!(icon, Icon::RestoreArrows);
        let label = ui.widget(zoom).and_then(|w| w.tooltip.as_ref()).map(|t| t.label.clone());
        assert_eq!(label.as_deref(), Some("Reduce Size"));
    }

    /// Free toolbar space moves the window; buttons, tabs and the address do not.
    #[test]
    fn only_free_toolbar_space_drags_the_window() {
        let config = Config::default();
        let window = Vec2::new(1400.0, 900.0);
        let (ui, mut chrome) = settled_chrome(&config, true, false);
        let centre = |n: NodeId| ui.frame(n).center();
        let page = chrome.page_rect(&config, window);
        assert!(chrome.is_drag_region(&ui, &config, Vec2::new(700.0, 2.0)), "the margin above the bar");
        assert!(!chrome.is_drag_region(&ui, &config, page.center()), "the page");
        assert!(!chrome.is_drag_region(&ui, &config, Vec2::new(700.0, -1.0)));
        assert!(!chrome.is_drag_region(&ui, &config, centre(chrome.share)), "a button");
        assert!(!chrome.is_drag_region(&ui, &config, centre(chrome.lights[2].discs[0])), "a window button");
        // The gap between two toolbar groups does.
        let nav = ui.frame(chrome.nav);
        let gap = Vec2::new(nav.origin.x + nav.size.x + 2.0, nav.center().y);
        assert!(chrome.is_drag_region(&ui, &config, gap), "between groups");
        // The sidebar's header is free space; its rows are not.
        let header = ui.frame(chrome.sidebar_header);
        assert!(chrome.is_drag_region(&ui, &config, header.center() + Vec2::new(20.0, 0.0)));
        let below = Vec2::new(header.center().x, header.origin.y + header.size.y + 80.0);
        assert!(!chrome.is_drag_region(&ui, &config, below));
        // Never in fullscreen.
        chrome.set_page_fullscreen(true);
        assert!(!chrome.is_drag_region(&ui, &config, Vec2::new(700.0, 2.0)));
    }

    #[test]
    fn bookmark_actions_round_trip() {
        for action in
            [ChromeAction::OpenBookmark(0), ChromeAction::OpenBookmark(42), ChromeAction::BookmarksOverflow]
        {
            assert_eq!(ChromeAction::from_id(action.id()), Some(action));
        }
    }

    #[test]
    fn tab_group_and_speaker_actions_round_trip() {
        for action in [
            ChromeAction::MuteTabAt(0),
            ChromeAction::MuteTabAt(57),
            ChromeAction::MuteOtherTabAt(3),
            ChromeAction::ToggleTabGroup(1),
            ChromeAction::ToggleTabGroup(4242),
        ] {
            assert_eq!(ChromeAction::from_id(action.id()), Some(action));
        }
    }
}

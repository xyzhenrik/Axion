//! The browser chrome:
//!
//! - a toolbar: a slot the kit fills (window buttons, sidebar toggle, back and forward; see
//!   `browser::screens::toolbar`), the home button, one capsule holding all tabs as equal segments — the active tab is the light pill
//!   with close, Shields, address, reload and page menu — and actions (share, new tab, tab
//!   overview);
//! - a full-height sidebar: a header slot the kit fills (window buttons, sidebar toggle), the tab list, Private, and a "Saved" section with
//!   bookmarks, reading list and history; Now Playing and the account button sit at its
//!   bottom. Docked in wide windows, floating otherwise.

use axion_compositor::{Icon, IconWeight, Rect as Frame};
use axion_config::{Action, Color, Config, SidebarMode, TabBarStyle};
use axion_i18n::{tr, tr_n};
use axion_ui::taffy::prelude::*;
use axion_ui::{
    ActionId, Background, CAPSULE, Paint, SurfaceLevel, TextStyle, Ui, Widget,
};
use glam::Vec2;

use axion_engine::ViewId;

use crate::favicons::{Favicons, favicon_node, favicon_or};
use crate::tabs::{Tab, Tabs};
use crate::url::display_host;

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
const TAB_STRIP_GAP: f32 = 8.0;
/// The tab close button's dot at rest: the label colour at this opacity.
const CLOSE_DOT_OPACITY: f32 = 0.85;
const PANEL_PROGRESS_HEIGHT: f32 = 4.0;
/// Extra height of a panel row with a progress bar.
const PANEL_PROGRESS_ROOM: f32 = 12.0;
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
const GROUP_BAR_WIDTH: f32 = 3.0;
const GROUP_BAR_INSET: f32 = 4.0;
const GROUP_BAR_MARGIN: f32 = 10.0;
const GROUP_HEADER_HEIGHT: f32 = 34.0;
const GROUP_DOT: f32 = 10.0;
/// What a click in the chrome means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChromeAction {
    ToggleTabsSection,
    ToggleSavedSection,
    Private,
    Bookmarks,
    ReadingList,
    History,
    ClosePanel,
    /// The Now Playing card: open its tab.
    NowPlaying,
    /// The bookmarks bar's chevron: the bookmarks that don't fit, as a menu.
    BookmarksOverflow,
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
    /// The sidebar's lists (both groups: drops can move a tab to the other group). The tab
    /// bar's tabs are on the kit (`browser::screens::tab_bar`), which drags them itself.
    Sidebar,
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
    const SIMPLE: [ChromeAction; 19] = [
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
        ChromeAction::ClearPanel,
        ChromeAction::Downloads,
        ChromeAction::Passwords,
        ChromeAction::Account,
        ChromeAction::CollapseTabs,
        ChromeAction::CollapsePrivate,
        ChromeAction::BookmarksOverflow,
        ChromeAction::Playlist,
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
/// container whose height is 0 or `full`.
struct PanelGroup {
    label: String,
    chevron: NodeId,
    content: NodeId,
    open: bool,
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

/// Gap between the toolbar groups (wide enough that they don't flow together at rest).
const GROUP_GAP: f32 = 14.0;
const ROW_HEIGHT: f32 = 42.0;
const PANEL_SEARCH_HEIGHT: f32 = 36.0;
const PANEL_ROW_HEIGHT: f32 = 52.0;
/// Extra distance the sidebar slides past the window edge, so its shadow leaves too.
const SLIDE_OVERSHOOT: f32 = 24.0;
/// Indentation of tab rows under "N Tabs".
const TAB_INDENT: f32 = 10.0;
/// A tab row's close button: a small dot beside the favicon (its slot is kept on every row so
/// titles line up).
const ROW_CLOSE_SLOT: f32 = 20.0;
const ROW_CLOSE_DOT: f32 = 16.0;
const ROW_FAVICON: f32 = 20.0;
/// The chevron buttons of "N Tabs" and "Private".
const CHEVRON_BUTTON: f32 = 28.0;

/// The places in the old chrome that kit screens fill (see `browser::screens`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KitSlot {
    /// The toolbar row: window buttons, sidebar toggle, back and forward, the address field,
    /// the buttons and (compact tab bar) the tabs.
    Toolbar,
    /// The separate tab bar under the toolbar.
    TabBar,
    /// The sidebar's header: window buttons and the sidebar toggle.
    SidebarHeader,
}

/// Which kit controls the chrome's layout wants shown (set by `Chrome::apply_layout`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KitBar {
    /// The window buttons at the toolbar's left end (custom decorations, sidebar closed).
    pub lights: bool,
    /// The toolbar's sidebar toggle (sidebar closed).
    pub sidebar_toggle: bool,
    pub back: bool,
    pub forward: bool,
    /// The window buttons in the sidebar's header (custom decorations, sidebar open).
    pub sidebar_lights: bool,
    /// The sidebar floats over the toolbar's left end (the toolbar's kit content stays away).
    pub sidebar_floating: bool,
    /// Locked private browsing or the Playlist page: no address field, tabs or page buttons.
    pub bare: bool,
    /// The Playlist page is up: only the sidebar toggle remains.
    pub playlist_page: bool,
    /// A narrow window (`layout.narrow_below`): the compact bar shows only the selected tab.
    pub narrow: bool,
}

pub struct Chrome {
    /// The sidebar's top row (the kit fills it: window buttons, sidebar toggle).
    sidebar_header: NodeId,
    /// Room in the sidebar's header for the kit's window buttons and sidebar toggle.
    sidebar_slot: NodeId,
    /// The toolbar row the kit fills (`browser::screens::toolbar`).
    toolbar_slot: NodeId,
    kit_bar: KitBar,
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
    /// The sidebar's left edge: its gap to the window, or out of sight.
    slide: f32,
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
    tab_group_label: NodeId,
    tab_group_chevron: NodeId,
    /// The current group's tabs, under its row.
    sidebar_tabs: NodeId,
    /// The other group's tabs, under its row (normal tabs under "N Tabs" in private browsing).
    sidebar_other: NodeId,
    saved_chevron: NodeId,
    saved_list: NodeId,

    bar: NodeId,
    /// The separate tab bar's slot (the kit draws its tabs, `browser::screens::tab_bar`).
    tab_strip: NodeId,
    /// Its height (`controls.tab_bar.strip_height`).
    strip_height: f32,
    tab_bar: TabBarStyle,
    /// Whether the separate tab row is shown (not a lone tab).
    strip_k: f32,
    /// The tab row came or went: the page's rectangle changed (see `take_layout_changed`).
    layout_changed: bool,
    /// Exactly one tab is open and it is neither pinned nor in a group (see `sync_tabs`).
    lone_tab: bool,
    /// `layout.hide_single_tab_bar`.
    hide_lone_tab: bool,
    /// Whole-page fullscreen (F11): all of the chrome gives way to the page …
    presentation: bool,
    /// The bar's resting top inset (logical px), for the fullscreen transition.
    bar_top: f32,
    /// The separate tab row's and the bookmarks bar's resting top insets (logical px).
    strip_top: f32,
    bookmarks_top: f32,
    /// F11 fullscreen: the pointer at the window's top edge brings the bars back over the
    /// page for a while (`layout.fullscreen_reveal_chrome`) …
    revealed: bool,
    /// The Playlist page is up: the toolbar shows only the sidebar button.
    playlist_page: bool,
    /// The sidebar's Playlist row, which holds the selection highlight while the page is up.
    playlist_row: Option<NodeId>,
    bookmarks: BookmarkRow,
    /// The window size of the last `apply_layout`.
    window: Vec2,
}

/// The bookmarks bar: favicons and titles on a capsule, what doesn't fit behind a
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

        // ---- the toolbar surface (first, so everything lies above it) ----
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
            Widget::container().with_background(Background::Surface(SurfaceLevel::Regular)),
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
        // The kit draws the window buttons and the sidebar toggle here.
        let sidebar_slot = ui.add(
            header,
            Widget::container(),
            Style { flex_grow: 1.0, size: Size { width: auto(), height: percent(1.0) }, ..row(0.0) },
        );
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
        // thin capsule lying on the sidebar. The account menu opens below it.
        let account = ui.add(
            footer,
            Widget::container()
                .with_background(Background::Surface(SurfaceLevel::Thin))
                .with_action(ChromeAction::Account.id())
                .with_radius(CAPSULE),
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
                .with_radius(CAPSULE),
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
        // The kit draws the whole toolbar row (`browser::screens::toolbar`) and the separate tab
        // bar (`browser::screens::tab_bar`) into these slots; they stay planes for the popovers
        // that open below them.
        let bar = ui.add(
            root,
            Widget::container(),
            Style {
                position: Position::Absolute,
                size: Size { width: auto(), height: length(layout.bar_height) },
                ..row(0.0)
            },
        );
        let toolbar_slot = ui.add(
            bar,
            Widget::container(),
            Style {
                flex_grow: 1.0,
                flex_basis: length(0.0),
                min_size: Size { width: length(0.0), height: auto() },
                size: Size { width: auto(), height: length(layout.bar_height) },
                ..row(0.0)
            },
        );
        // Separate tab bar: the row of tabs under the toolbar.
        let tab_strip = ui.add(
            root,
            Widget::container(),
            Style {
                position: Position::Absolute,
                size: Size { width: auto(), height: length(config.controls.tab_bar.strip_height) },
                ..row(0.0)
            },
        );
        ui.set_visible(tab_strip, false);
        let bookmarks = BookmarkRow::build(ui, root);

        // The tab row is drawn before the toolbar, so the toolbar's popovers (page menu,
        // Shields) lie above it.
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
            sidebar_slot,
            toolbar_slot,
            kit_bar: KitBar::default(),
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
            slide: 0.0,
            private_row: ui.parent(private_label).unwrap_or(sidebar),
            private_lock: private_lock.unwrap_or(sidebar),
            window: Vec2::new(1280.0, 800.0),
            private_chevron,
            private_chevron_icon,
            private_section_open: true,
            items: Vec::new(),
            tab_options: TabOptions::default(),
            group_nodes: Vec::new(),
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
            tab_group_label,
            tab_group_chevron,
            sidebar_tabs,
            sidebar_other,
            saved_chevron,
            saved_list,
            bar,
            tab_strip,
            strip_height: config.controls.tab_bar.strip_height,
            tab_bar: TabBarStyle::Compact,
            strip_k: 1.0,
            layout_changed: false,
            lone_tab: false,
            hide_lone_tab: layout.hide_single_tab_bar,
            presentation: false,
            bar_top: 0.0,
            strip_top: 0.0,
            bookmarks_top: 0.0,
            revealed: false,
            playlist_page: false,
            playlist_row,
            bookmarks,
        };
        chrome.apply_layout(ui, config, Vec2::new(1440.0, 900.0));
        chrome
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
        (width + self.slide).clamp(0.0, width + config.layout.page_margin)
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
                    self.panel_groups.push(PanelGroup {
                        label: section.clone(),
                        chevron,
                        content,
                        open,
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
            style.size.height = length(if group.open { group.full } else { 0.0 });
            ui.set_style(group.content, style);
            ui.set_visible(group.content, group.open);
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

    /// Folds or opens the panel's `index`th group.
    pub fn toggle_group(&mut self, index: usize) {
        let Some(group) = self.panel_groups.get_mut(index) else { return };
        group.open = !group.open;
        self.panel_group_state.insert(group.label.clone(), group.open);
    }

    /// Applies the folding groups' state: the rows' height and the chevron's turn.
    fn apply_groups(&mut self, ui: &mut Ui) {
        let mut changed = false;
        for group in &mut self.panel_groups {
            let height = length(if group.open { group.full } else { 0.0 });
            let mut style = ui.style(group.content);
            if style.size.height == height && ui.is_visible(group.content) == group.open {
                continue;
            }
            style.size.height = height;
            ui.set_style(group.content, style);
            ui.set_visible(group.content, group.open);
            if let Some(w) = ui.widget_mut(group.chevron) {
                w.rotation = if group.open { 0.0 } else { FOLDED_CHEVRON };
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
    }

    /// Whole-page fullscreen (F11) on or off: the bars and the sidebar go and the page takes the
    /// whole window (or all of it comes back). Returns whether that changed; the caller
    /// relayouts.
    pub fn set_presentation(&mut self, on: bool) -> bool {
        if on == self.presentation {
            return false;
        }
        self.presentation = on;
        // Leaving fullscreen brings everything back anyway; entering starts hidden.
        self.revealed = false;
        true
    }

    /// F11 fullscreen: shows the bars over the page (`true`) or hides them again. Returns
    /// whether that changed. Outside F11 fullscreen (and in a video's fullscreen) it does
    /// nothing.
    pub fn set_fullscreen_reveal(&mut self, revealed: bool) -> bool {
        let revealed = revealed && self.presentation && !self.page_fullscreen;
        if revealed == self.revealed {
            return false;
        }
        self.revealed = revealed;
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

    /// How far the chrome has given way to the page (0 shown, 1 page only).
    fn chrome_away(&self) -> f32 {
        if self.page_fullscreen || self.presentation { 1.0 } else { 0.0 }
    }

    /// 1 while F11 fullscreen has the bars out of sight, 0 while they show.
    fn bars_away(&self) -> f32 {
        if self.chrome_gone() { 1.0 } else { 0.0 }
    }

    /// The separate tab row should be slid away (a lone tab, `layout.hide_single_tab_bar`).
    fn strip_wanted_away(&self) -> bool {
        self.hide_lone_tab && self.lone_tab
    }

    /// Shows or removes the separate tab row by the lone-tab state.
    fn aim_strip(&mut self) {
        let target = if self.strip_wanted_away() { 0.0 } else { 1.0 };
        self.layout_changed |= self.strip_k != target;
        self.strip_k = target;
    }

    /// Whether the tab row came or went since the last call (the page's rectangle changed).
    pub fn take_layout_changed(&mut self) -> bool {
        std::mem::take(&mut self.layout_changed)
    }

    /// The room the separate tab row (with its gap) takes under the toolbar, `shown` of it.
    fn strip_room(tab_bar: TabBarStyle, strip_height: f32, shown: f32) -> f32 {
        if tab_bar == TabBarStyle::Separate { strip_height * shown } else { 0.0 }
    }

    /// F11 fullscreen has hidden the bars (and they aren't being revealed).
    fn chrome_gone(&self) -> bool {
        self.presentation && !self.revealed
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

    /// Places the bar, the tab row and the bookmarks bar; in F11 fullscreen they are gone unless
    /// revealed.
    fn place_bars(&self, ui: &mut Ui) {
        let shift = self.bars_away() * (self.bookmarks_top + BOOKMARKS_BAR_HEIGHT + TAB_STRIP_GAP);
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
            ui.set_visible(node, shown && (!strip || self.strip_k > 0.0));
        }
    }

    /// Keeps the parts that follow the layout in place (bars, folding groups, tab widths, the
    /// bookmarks bar's fit). Call every frame.
    pub fn update(&mut self, ui: &mut Ui) {
        self.place_bars(ui);
        self.apply_groups(ui);
        self.fit_bookmarks(ui);
    }

    /// Positions the toolbar and sidebar for the window size (logical px).
    pub fn apply_layout(&mut self, ui: &mut Ui, config: &Config, window: Vec2) {
        self.window = window;
        let l = &config.layout;
        self.mode = if window.x >= l.wide_from {
            Mode::Wide
        } else if window.x >= l.narrow_below {
            Mode::Regular
        } else {
            Mode::Narrow
        };
        self.docked = self.sidebar_docked(config);
        self.stack_sidebar(ui);
        let show_sidebar = self.sidebar_open() && !self.is_fullscreen();
        let m = l.margin;

        // Docked, the toolbar starts where the (possibly sliding) sidebar ends. It spans the
        // window's top edge to edge (the kit keeps its controls `margin` from the ends).
        let bar_left = if self.docked { self.docked_sidebar_width(config).max(0.0) } else { 0.0 };
        let mut bar_style = ui.style(self.bar);
        self.bar_top = 0.0;
        bar_style.inset = Rect { left: length(bar_left), right: length(0.0), top: length(0.0), bottom: auto() };
        bar_style.display = if self.page_fullscreen { Display::None } else { Display::Flex };
        ui.set_style(self.bar, bar_style);

        // Separate tab bar: the address alone in the toolbar, the tabs in a strip right below.
        self.tab_bar = l.tab_bar;
        self.hide_lone_tab = l.hide_single_tab_bar;
        self.destructive = config.appearance.destructive;
        self.strip_height = config.controls.tab_bar.strip_height;
        self.aim_strip();
        let mut strip = ui.style(self.tab_strip);
        self.strip_top = l.bar_height;
        strip.inset =
            Rect { left: length(bar_left), right: length(0.0), top: length(self.strip_top), bottom: auto() };
        strip.size.height = length(self.strip_height);
        ui.set_style(self.tab_strip, strip);
        self.layout_bookmarks_bar(ui, config, bar_left + m, window.x);

        let hidden_x = -(l.sidebar_width + SLIDE_OVERSHOOT);
        // A card at a margin from the window's edges (docked: the page margin).
        let gap = if self.docked { l.page_margin } else { l.margin };
        self.slide = if show_sidebar { gap } else { hidden_x };
        let mut side = ui.style(self.sidebar);
        side.size = Size { width: length(l.sidebar_width), height: auto() };
        side.inset = Rect { left: length(self.slide), right: auto(), top: length(gap), bottom: length(gap) };
        side.display = if show_sidebar { Display::Flex } else { Display::None };
        ui.set_style(self.sidebar, side);
        if let Some(w) = ui.widget_mut(self.sidebar) {
            // Docked it's a panel beside the page; floating it needs more separation.
            w.background =
                Background::Surface(if self.docked { SurfaceLevel::Regular } else { SurfaceLevel::Thick });
            // A docked sidebar is a full-height panel (square), a floating one a card.
            w.radius = if self.docked { 0.0 } else { l.sidebar_corner_radius };
        }
        // Locked private browsing and the Playlist page show no address bar, tab row or page
        // buttons: only the sidebar's button remains.
        let bare = self.locked || self.playlist_page;
        // the toolbar rows lie on one surface spanning the window beside a docked sidebar,
        // down to the page's top edge. Its groups are bare; with no toolbar the sidebar button
        // stands on a card of its own.
        let band_left = self.docked_sidebar_width(config).max(0.0);
        let band_height = self.page_rect(config, window).origin.y;
        let band = !bare && !self.is_fullscreen() && band_height > 0.0;
        ui.set_visible(self.toolbar_band, band);
        let mut band_style = ui.style(self.toolbar_band);
        band_style.inset = Rect { left: length(band_left), right: auto(), top: length(0.0), bottom: auto() };
        band_style.size =
            Size { width: length((window.x - band_left).max(0.0)), height: length(band_height) };
        ui.set_style(self.toolbar_band, band_style);
        // With the sidebar open, its own header holds the toggle and the window buttons.
        let lights = crate::window_frame::lights_wanted(config, self.is_fullscreen());
        self.kit_bar = KitBar {
            lights: lights && !show_sidebar,
            sidebar_toggle: !show_sidebar,
            back: !bare,
            forward: !bare,
            bare,
            playlist_page: self.playlist_page,
            narrow: self.mode == Mode::Narrow,
            sidebar_lights: lights && show_sidebar,
            sidebar_floating: show_sidebar && !self.docked,
        };
        ui.set_visible(self.toolbar_slot, true);
        // The bar, tab row and bookmarks bar: where F11 fullscreen has them now, and which
        // of them are shown at all (locked, fullscreen; see `bars_shown`).
        self.place_bars(ui);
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
        let bars = [self.toolbar_band, self.bar, self.tab_strip, self.bookmarks.bar];
        let mut at = Some(node);
        while let Some(n) = at {
            // A popover is built inside the bar it opens below, but floats above it.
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

    /// The page's rectangle (logical px): below the toolbar, beside a docked sidebar, with a
    /// small margin to the window edges so its rounded corners read as a card.
    pub fn page_rect(&self, config: &Config, window: Vec2) -> Frame {
        self.card_rect(config, window, self.chrome_away(), self.docked_sidebar_width(config), self.strip_k)
    }

    /// The page card for a docked sidebar `sidebar` wide, with the chrome `away` (0–1) gone
    /// (F11: the card's margins shrink away as the chrome leaves).
    fn card_rect(&self, config: &Config, window: Vec2, away: f32, sidebar: f32, strip: f32) -> Frame {
        if away >= 1.0 {
            return Frame { origin: Vec2::ZERO, size: window };
        }
        let l = &config.layout;
        // The page's left edge follows the sidebar as it slides.
        let left = sidebar + l.page_margin;
        let strip = Self::strip_room(l.tab_bar, self.strip_height, strip) + self.bookmarks_room();
        let top = l.bar_height + strip;
        let keep = 1.0 - away;
        let origin = Vec2::new(left, top) * keep;
        let size = window - origin - Vec2::splat(l.page_margin * keep);
        Frame { origin, size: size.max(Vec2::ONE) }
    }

    /// The page card's corner radius (logical px): square while fullscreen.
    pub fn page_corner_radius(&self, config: &Config) -> f32 {
        config.layout.page_corner_radius * (1.0 - self.chrome_away())
    }

    /// The toolbar node: popovers that should opens below the bar live in it.
    pub fn bar_node(&self) -> NodeId {
        self.bar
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

    /// The sidebar, the plane the account menu belongs to.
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

    /// The selection highlight (the thin capsule) sits on the Playlist row while its
    /// page is up; the tab rows give theirs up (`sync_tabs`).
    fn mark_playlist_row(&mut self, ui: &mut Ui) {
        if let Some(row) = self.playlist_row
            && let Some(w) = ui.widget_mut(row)
        {
            w.background =
                if self.playlist_page { Background::Surface(SurfaceLevel::Thin) } else { Background::None };
        }
    }

    /// The card the Playlist page fills: the whole window beside a docked sidebar, with the
    /// page card's margins.
    pub fn playlist_rect(&self, config: &Config, window: Vec2) -> Frame {
        let margin = config.layout.page_margin;
        let origin = Vec2::new(self.docked_sidebar_width(config).max(0.0) + margin, margin);
        Frame { origin, size: (window - origin - Vec2::splat(margin)).max(Vec2::ONE) }
    }

    /// What the kit draws at the toolbar's left end and in the sidebar's header (see
    /// `browser::screens`).
    pub fn kit_bar(&self) -> KitBar {
        self.kit_bar
    }

    /// The planes the kit's chrome lies on: the kit draws above them and below every plane
    /// stacked after the last of them (see `browser::screens`).
    pub fn kit_anchor_planes(&self) -> [NodeId; 5] {
        [self.toolbar_band, self.sidebar, self.bar, self.tab_strip, self.bookmarks.bar]
    }

    /// Where `slot` is (logical px), while it is shown.
    pub fn kit_slot(&self, ui: &Ui, slot: KitSlot) -> Option<Frame> {
        let node = match slot {
            KitSlot::Toolbar => self.toolbar_slot,
            KitSlot::TabBar => self.tab_strip,
            KitSlot::SidebarHeader => self.sidebar_slot,
        };
        let mut at = Some(node);
        while let Some(n) = at {
            if !ui.is_visible(n) {
                return None;
            }
            at = ui.parent(n);
        }
        let frame = ui.frame(node);
        (frame.size.y > 0.0).then_some(frame)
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
        }
    }

    /// Rebuilds the tab segments and sidebar rows from the tab model. `other` is the group
    /// not shown (listed in the sidebar only).
    pub fn sync_tabs(&mut self, ui: &mut Ui, tabs: &Tabs, other: &Tabs, favicons: &Favicons) {
        self.items.clear();
        self.lone_tab = lone_tab(tabs);
        self.aim_strip();
        let private = self.private_mode;
        self.group_nodes.clear();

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

}

/// One tab in a sidebar list: the active one is a thin capsule with a small close button
/// beside its favicon; the others are plain.
fn sidebar_tab_row(
    ui: &mut Ui,
    parent: NodeId,
    tab: &Tab,
    active: bool,
    select: ChromeAction,
    extras: RowExtras,
    favicons: &Favicons,
) -> NodeId {
    let background = if active { Background::Surface(SurfaceLevel::Thin) } else { Background::None };
    let row_node = ui.add(
        parent,
        Widget::container().with_action(select.id()).with_radius(CAPSULE).with_background(background),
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
        Widget::container().with_action(ChromeAction::ToggleTabGroup(group.id).id()).with_radius(CAPSULE),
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
            Widget::container().with_background(Background::Surface(SurfaceLevel::Thin)).with_radius(CAPSULE),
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

impl Chrome {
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

    /// The plane a tab item lies in (its context menu opens below it there).
    pub fn tab_plane(&self, item: &TabItem) -> NodeId {
        match item.surface {
            Surface::Sidebar => self.sidebar,
        }
    }

    /// The separate tab bar's row (a plane of its own).
    pub fn tab_strip_node(&self) -> NodeId {
        self.tab_strip
    }

    // ---- bookmarks bar ----

    fn layout_bookmarks_bar(&mut self, ui: &mut Ui, config: &Config, left: f32, window_width: f32) {
        let l = &config.layout;
        let m = l.margin;
        let strip = Self::strip_room(l.tab_bar, self.strip_height, self.strip_k);
        let bar = self.bookmarks.bar;
        let mut style = ui.style(bar);
        // Left and width follow the items (see `fit_bookmarks`); the top follows F11's
        // transition (`place_bars`).
        self.bookmarks_top = l.bar_height + strip + TAB_STRIP_GAP;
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

    /// The bookmarks bar's chevron (logical px), where the overflow menu opens below.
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
        chrome.update(&mut ui);
        ui.layout();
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
            let all = [chrome.share, chrome.new_tab, chrome.downloads];
            assert!(all.iter().all(|&n| ui.is_visible(n)), "round {round}: normal toolbar");
            assert!(chrome.kit_bar().back && chrome.kit_bar().forward);
            chrome.set_locked(&mut ui, &config, true);
            assert!(!chrome.kit_bar().back && !chrome.kit_bar().forward, "locked: no back or forward");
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
    /// the toolbar's surface) over the page. Every bar gone, the page edge to edge with square corners; revealing brings
    /// the bars over the page without resizing it; leaving fullscreen restores everything.
    #[test]
    fn f11_fullscreen_hides_and_restores_all_chrome() {
        {
            let mut config = Config::default();
            config.layout.tab_bar = TabBarStyle::Separate;
            let mut ui = Ui::new(axion_ui::Theme::new(&config, false), 1.0);
            let mut chrome = Chrome::build(&mut ui, &config);
            let window = Vec2::new(1400.0, 900.0);
            chrome.apply_layout(&mut ui, &config, window);
            chrome.set_bookmarks_bar_shown(&mut ui, true);
            chrome.apply_layout(&mut ui, &config, window);
            ui.layout();
            let bars = [chrome.bar, chrome.tab_strip, chrome.bookmarks.bar];
            let run = |chrome: &mut Chrome, ui: &mut Ui| {
                for _ in 0..3 {
                    chrome.update(ui);
                    chrome.apply_layout(ui, &config, window);
                    ui.layout();
                }
            };
            run(&mut chrome, &mut ui);
            let normal = chrome.page_rect(&config, window);
            assert!(bars.iter().all(|&n| shown(&ui, n)), "bars before");
            assert!(ui.is_visible(chrome.toolbar_band));
            assert!(normal.origin.y > 0.0);
            assert_eq!(chrome.page_corner_radius(&config), config.layout.page_corner_radius);

            assert!(chrome.set_presentation(true));
            run(&mut chrome, &mut ui);
            for &n in &bars {
                assert!(!shown(&ui, n), "{n:?} gone in fullscreen");
            }
            assert!(!ui.is_visible(chrome.toolbar_band), "no toolbar surface");
            assert!(!shown(&ui, chrome.sidebar), "sidebar away");
            let full = chrome.page_rect(&config, window);
            assert_eq!((full.origin, full.size), (Vec2::ZERO, window), "edge to edge");
            assert_eq!(chrome.page_corner_radius(&config), 0.0);

            // The pointer at the top edge: the bars come back over the page.
            assert!(chrome.set_fullscreen_reveal(true));
            run(&mut chrome, &mut ui);
            assert!(bars.iter().all(|&n| shown(&ui, n)), "revealed");
            assert!(ui.frame(chrome.bookmarks.bar).origin.y > 0.0, "in the window");
            let still = chrome.page_rect(&config, window);
            assert_eq!((still.origin, still.size), (Vec2::ZERO, window), "page keeps its size");
            assert!(chrome.revealed_bottom(&ui) > ui.frame(chrome.bar).origin.y);
            assert!(chrome.set_fullscreen_reveal(false));
            run(&mut chrome, &mut ui);
            assert!(bars.iter().all(|&n| !shown(&ui, n)), "hidden again");

            assert!(chrome.set_presentation(false));
            run(&mut chrome, &mut ui);
            assert!(bars.iter().all(|&n| shown(&ui, n)), "bars restored");
            assert!(ui.is_visible(chrome.toolbar_band));
            let back = chrome.page_rect(&config, window);
            assert!((back.origin - normal.origin).length() < 0.1, "{back:?} vs {normal:?}");
            assert!((back.size - normal.size).length() < 0.1);
            assert_eq!(chrome.page_corner_radius(&config), config.layout.page_corner_radius);
            // Revealing outside fullscreen does nothing.
            assert!(!chrome.set_fullscreen_reveal(true));

            // A video's fullscreen: no bookmarks bar either.
            chrome.set_page_fullscreen(true);
            chrome.apply_layout(&mut ui, &config, window);
            assert!(bars.iter().all(|&n| !shown(&ui, n)), "page fullscreen");
            chrome.set_bookmarks_bar_shown(&mut ui, false);
            chrome.set_bookmarks_bar_shown(&mut ui, true);
            assert!(!shown(&ui, chrome.bookmarks.bar), "stays hidden when toggled");
            chrome.set_page_fullscreen(false);
            chrome.apply_layout(&mut ui, &config, window);
            assert!(bars.iter().all(|&n| shown(&ui, n)), "after the video");
        }
    }

    /// The separate tab row goes with one lone tab and comes back with a second tab, a
    /// pinned or a grouped one; the page follows it; the key turns it off; and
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
        let near =
            |a: Frame, b: Frame| (a.origin - b.origin).length() < 0.1 && (a.size - b.size).length() < 0.1;
        {
            let mut config = Config::default();
            config.layout.tab_bar = TabBarStyle::Separate;
            let case = "lone tab";
            let mut ui = Ui::new(axion_ui::Theme::new(&config, false), 1.0);
            ui.set_viewport(window, 1.0);
            let mut chrome = Chrome::build(&mut ui, &config);
            let other = Tabs::default();
            let settle = |chrome: &mut Chrome, ui: &mut Ui, config: &Config| {
                for _ in 0..3 {
                    chrome.update(ui);
                    chrome.apply_layout(ui, config, window);
                    ui.layout();
                }
            };
            chrome.apply_layout(&mut ui, &config, window);
            chrome.sync_tabs(&mut ui, &tabs_of(3, false, None), &other, &favicons);
            settle(&mut chrome, &mut ui, &config);
            let with_row = chrome.page_rect(&config, window);
            assert!(shown(&ui, chrome.tab_strip), "{case}: three tabs show the row");

            // Down to one tab: the row goes at once, the page grows into it.
            chrome.sync_tabs(&mut ui, &tabs_of(1, false, None), &other, &favicons);
            assert!(chrome.take_layout_changed(), "{case}: the page's rectangle changed");
            settle(&mut chrome, &mut ui, &config);
            assert!(!shown(&ui, chrome.tab_strip), "{case}: the row is gone");
            let alone = chrome.page_rect(&config, window);
            let gained = alone.size.y - with_row.size.y;
            assert!(
                (gained - (TAB_STRIP_HEIGHT + TAB_STRIP_GAP)).abs() < 0.01
                    && alone.origin.y < with_row.origin.y,
                "{case}: the page gained the row's room ({gained})"
            );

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
                        for _ in 0..3 {
                            ui.layout();
                            chrome.update(ui);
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

    /// A chrome laid out in a 1400 x 900 window.
    fn laid_out_chrome(config: &Config, open: bool, fullscreen: bool) -> (Ui, Chrome) {
        let window = Vec2::new(1400.0, 900.0);
        let mut ui = Ui::new(axion_ui::Theme::new(config, false), 1.0);
        let mut chrome = Chrome::build(&mut ui, config);
        chrome.docked_open = open;
        if fullscreen {
            chrome.set_page_fullscreen(true);
        }
        ui.set_viewport(window, 1.0);
        for _ in 0..3 {
            chrome.update(&mut ui);
            chrome.apply_layout(&mut ui, config, window);
            ui.layout();
        }
        (ui, chrome)
    }

    /// Where the kit's window buttons go: in the toolbar while the sidebar is closed, in the
    /// sidebar's header while it is open; never with the desktop's frame or in fullscreen. The
    /// toolbar's slot is as wide as the kit says and keeps the home group after it.
    #[test]
    fn kit_slots_follow_the_layout() {
        use axion_config::WindowDecorations;
        let bar = |config: &Config, open: bool, fullscreen: bool| {
            let (ui, chrome) = laid_out_chrome(config, open, fullscreen);
            let kit = chrome.kit_bar();
            let slots =
                (chrome.kit_slot(&ui, KitSlot::Toolbar), chrome.kit_slot(&ui, KitSlot::SidebarHeader));
            (kit, slots.0.is_some(), slots.1.is_some())
        };
        let mut config = Config::default();
        let (kit, toolbar, header) = bar(&config, true, false);
        assert!(kit.sidebar_lights && !kit.lights && !kit.sidebar_toggle && kit.back, "docked sidebar open");
        assert!(toolbar && header);
        let (kit, toolbar, header) = bar(&config, false, false);
        assert!(kit.lights && kit.sidebar_toggle && !kit.sidebar_lights, "sidebar closed");
        assert!(toolbar && !header);
        let (kit, toolbar, header) = bar(&config, false, true);
        assert!(!kit.lights && !kit.sidebar_lights, "fullscreen");
        assert!(!toolbar && !header, "page fullscreen: no bar, no kit in it");
        config.window.decorations = WindowDecorations::System;
        let (kit, ..) = bar(&config, false, false);
        assert!(!kit.lights && !kit.sidebar_lights, "the desktop's frame");

        // The slot takes the kit's width; the home group follows it.
        config = Config::default();
        config.layout.home_button = true;
        let (mut ui, mut chrome) = laid_out_chrome(&config, false, false);
        assert!(chrome.set_kit_slot_width(&mut ui, 150.0));
        assert!(!chrome.set_kit_slot_width(&mut ui, 150.0), "unchanged");
        ui.layout();
        let slot = chrome.kit_slot(&ui, KitSlot::Toolbar).expect("toolbar slot");
        assert_eq!(slot.size.x, 150.0);
        assert!(ui.frame(chrome.nav).origin.x >= slot.origin.x + slot.size.x, "home after the slot");
    }

    /// Free toolbar space moves the window; buttons, tabs and the address do not.
    #[test]
    fn only_free_toolbar_space_drags_the_window() {
        let config = Config::default();
        let window = Vec2::new(1400.0, 900.0);
        let (ui, mut chrome) = laid_out_chrome(&config, true, false);
        let centre = |n: NodeId| ui.frame(n).center();
        let page = chrome.page_rect(&config, window);
        assert!(chrome.is_drag_region(&ui, &config, Vec2::new(700.0, 2.0)), "the margin above the bar");
        assert!(!chrome.is_drag_region(&ui, &config, page.center()), "the page");
        assert!(!chrome.is_drag_region(&ui, &config, Vec2::new(700.0, -1.0)));
        assert!(!chrome.is_drag_region(&ui, &config, centre(chrome.share)), "a button");
        // The gap after the kit's slot does (the kit's buttons are routed before this check).
        let slot = chrome.kit_slot(&ui, KitSlot::Toolbar).expect("toolbar slot");
        let gap = Vec2::new(slot.origin.x + slot.size.x + 2.0, slot.center().y);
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

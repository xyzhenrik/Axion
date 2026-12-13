//! The browser chrome:
//!
//! - a toolbar: a slot the kit fills (window buttons, sidebar toggle, back and forward; see
//!   `browser::screens::toolbar`), the home button, one capsule holding all tabs as equal segments - the active tab is the light pill
//!   with close, Shields, address, reload and page menu - and actions (share, new tab, tab
//!   overview);
//! - a full-height sidebar: a header slot the kit fills (window buttons, sidebar toggle), the tab list, Private, and a "Saved" section with
//!   bookmarks, reading list and history; Now Playing and the account button sit at its
//!   bottom. Docked in wide windows, floating otherwise.

use axion_compositor::{Icon, Rect as Frame};
use axion_config::{Color, Config, SidebarMode, TabBarStyle};
use axion_i18n::tr;
use axion_ui::taffy::prelude::*;
use axion_ui::{ActionId, Background, CAPSULE, Paint, SurfaceLevel, TextStyle, Ui, Widget};
use glam::Vec2;

use axion_engine::ViewId;

use crate::favicons::{Favicons, favicon_node, favicon_or};
use crate::tabs::Tabs;
use crate::url::display_host;

pub use crate::now_playing::NowPlaying;
pub use crate::now_playing::{Art, NowPlayingCard};

const TAB_STRIP_GAP: f32 = 8.0;
/// The row's reveal this close to its target counts as there.
const STRIP_SETTLE: f32 = 2e-3;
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

const ROW_HEIGHT: f32 = 42.0;
const PANEL_SEARCH_HEIGHT: f32 = 36.0;
/// Room between the sidebar's edges and its list panel or Now Playing card.
const PANEL_PADDING: f32 = 14.0;
const PANEL_ROW_HEIGHT: f32 = 52.0;
/// Extra distance the sidebar slides past the window edge, so its shadow leaves too.
const SLIDE_OVERSHOOT: f32 = 24.0;

/// The places in the old chrome that kit screens fill (see `browser::screens`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KitSlot {
    /// The toolbar row: window buttons, sidebar toggle, back and forward, the address field,
    /// the buttons and (compact tab bar) the tabs.
    Toolbar,
    /// The separate tab bar under the toolbar.
    TabBar,
    /// The sidebar's header: window buttons, New Tab Group and the sidebar toggle.
    SidebarHeader,
    /// The sidebar's body: the tab sets, Saved (hidden while a list panel is open).
    SidebarBody,
    /// The account row at the sidebar's bottom.
    SidebarAccount,
}

/// What the sidebar's account row shows.
#[derive(Clone, Debug, PartialEq)]
pub struct AccountLook {
    pub name: String,
    pub initials: String,
    pub color: Color,
    /// The profile picture (shown instead of the initials).
    pub picture: Option<crate::home::Image>,
    /// An update is available (a dot on the avatar).
    pub update: bool,
}

impl Default for AccountLook {
    fn default() -> Self {
        Self {
            name: String::new(),
            initials: String::new(),
            color: Color::rgb(0x8E8E93),
            picture: None,
            update: false,
        }
    }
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
    /// The sidebar's parts the kit fills (`browser::screens::sidebar`): its header (window
    /// buttons, New Tab Group, the toggle), its body (the tab sets and Saved) and the account
    /// row at its bottom.
    sidebar_header: NodeId,
    sidebar_body: NodeId,
    account_slot: NodeId,
    /// The plane of the menus that rise from the sidebar's rows (above the kit).
    sidebar_menus: NodeId,
    /// How far the sidebar is shown (0 hidden, 1 in place): the kit's `motion.layout` spring
    /// (see [`Chrome::set_sidebar_reveal`]).
    sidebar_reveal: f32,
    /// What the account row shows (see [`Chrome::set_account`]).
    account: AccountLook,
    /// Where the kit laid out the account row (logical px), for the account menu.
    account_frame: Frame,
    /// The toolbar row the kit fills (`browser::screens::toolbar`).
    toolbar_slot: NodeId,
    kit_bar: KitBar,
    /// Flat mode: the one surface the toolbar rows lie on (and its bottom rule).
    toolbar_band: NodeId,
    /// The browser paints the bars' surface itself (the page's tint as a gradient,
    /// `appearance.tint_mode = top`): the band draws no fill of its own; see
    /// [`Chrome::set_bar_painted`].
    bar_painted: bool,
    now_playing: NowPlayingCard,
    mode: Mode,
    docked: bool,
    /// Sidebar shown while docked (remembered across resizes).
    docked_open: bool,
    /// Floating sidebar shown (narrower windows); closes when the page is used.
    overlay_open: bool,
    page_fullscreen: bool,

    sidebar: NodeId,
    /// The sidebar's left edge: its gap to the window, or out of sight (follows the reveal).
    slide: f32,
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
    /// A lock is set (the private tabs can be locked).
    private_lock: bool,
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
    /// What the open panel lists (its title), for the kit's selection.
    panel_title_text: String,

    bar: NodeId,
    /// The separate tab bar's slot (the kit draws its tabs, `browser::screens::tab_bar`).
    tab_strip: NodeId,
    /// Its height (`controls.tab_bar.strip_height`).
    strip_height: f32,
    tab_bar: TabBarStyle,
    /// How far the separate tab row is in (0 gone, 1 shown): it follows the kit's spring
    /// towards `strip_target` ([`Chrome::set_strip_reveal`]).
    strip_k: f32,
    /// Whether the separate tab row should show (the separate style, not a lone tab): 1 or 0.
    /// With the compact style it is 0 and the row slides away (the style switch animates).
    strip_target: f32,
    /// The first layout was applied: the row starts where the style puts it, without sliding.
    layout_applied: bool,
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
    /// The Playlist page is up: the toolbar shows only the sidebar button (and the sidebar's
    /// Playlist row holds the selection).
    playlist_page: bool,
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
        // The kit draws the sidebar's header and rows (`browser::screens::sidebar`) on this
        // plane. It keeps the sidebar's place (sliding with the kit's spring), its background
        // and what still lives in the old UI: a list panel (bookmarks, reading list) in its
        // body and the Now Playing card above the account row.
        let sidebar = ui.add(
            root,
            Widget::container(),
            Style {
                position: Position::Absolute,
                flex_direction: FlexDirection::Column,
                ..Default::default()
            },
        );
        let sidebar_header = ui.add(
            sidebar,
            Widget::container(),
            Style {
                size: Size { width: auto(), height: length(layout.bar_height) },
                flex_shrink: 0.0,
                ..row(0.0)
            },
        );
        let sidebar_body = ui.add(
            sidebar,
            Widget::container(),
            Style {
                flex_grow: 1.0,
                flex_basis: length(0.0),
                min_size: Size { width: auto(), height: length(0.0) },
                flex_direction: FlexDirection::Column,
                ..Default::default()
            },
        );
        let panel = ui.add(
            sidebar_body,
            Widget::container(),
            Style {
                flex_grow: 1.0,
                flex_basis: length(0.0),
                min_size: Size { width: auto(), height: length(0.0) },
                padding: padding(PANEL_PADDING, PANEL_PADDING, 0.0, 0.0),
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
        // Now Playing (while a tab plays media), above the account row.
        let footer = ui.add(
            sidebar,
            Widget::container(),
            Style {
                flex_shrink: 0.0,
                padding: padding(PANEL_PADDING, PANEL_PADDING, 0.0, 0.0),
                ..column(0.0)
            },
        );
        let now_playing = NowPlayingCard::build(ui, footer, config);
        // The kit's account row.
        let account_slot = ui.add(
            sidebar,
            Widget::container(),
            Style {
                size: Size { width: auto(), height: length(config.controls.sidebar.account_height) },
                flex_shrink: 0.0,
                ..row(0.0)
            },
        );
        // Menus that rise from the sidebar's rows (the account menu, a row's context menu)
        // lie above the kit, in a plane of their own (stacked after every anchor plane, see
        // `restack_sidebar_menus`).
        let sidebar_menus =
            ui.add(root, Widget::container(), Style { position: Position::Absolute, ..Default::default() });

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
        // The sidebar's menus lie above every anchor plane (and so above the kit).
        let mut planes = ui.children(root);
        planes.retain(|&n| n != sidebar_menus);
        planes.push(sidebar_menus);
        ui.set_children(root, &planes);
        let mut chrome = Self {
            sidebar_header,
            sidebar_body,
            account_slot,
            sidebar_menus,
            sidebar_reveal: if layout.sidebar_visible { 1.0 } else { 0.0 },
            account: AccountLook::default(),
            account_frame: Frame::new(0.0, 0.0, 0.0, 0.0),
            toolbar_slot,
            kit_bar: KitBar::default(),
            toolbar_band,
            bar_painted: false,
            now_playing,
            mode: Mode::Wide,
            docked: true,
            docked_open: layout.sidebar_visible,
            overlay_open: false,
            page_fullscreen: false,
            sidebar,
            slide: 0.0,
            window: Vec2::new(1280.0, 800.0),
            items: Vec::new(),
            tab_options: TabOptions::default(),
            group_nodes: Vec::new(),
            destructive: config.appearance.destructive,
            private_mode: false,
            normal_count: 0,
            locked: false,
            private_hidden: false,
            private_lock: false,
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
            panel_title_text: String::new(),
            bar,
            tab_strip,
            strip_height: config.controls.tab_bar.strip_height,
            tab_bar: TabBarStyle::Compact,
            strip_k: 1.0,
            layout_applied: false,
            strip_target: 1.0,
            layout_changed: false,
            lone_tab: false,
            hide_lone_tab: layout.hide_single_tab_bar,
            presentation: false,
            bar_top: 0.0,
            strip_top: 0.0,
            bookmarks_top: 0.0,
            revealed: false,
            playlist_page: false,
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
        self.restack_sidebar_menus(ui);
    }

    /// How much of a docked sidebar is in view right now (logical px; follows its slide).
    fn docked_sidebar_width(&self, config: &Config) -> f32 {
        if !self.docked || self.page_fullscreen {
            return 0.0;
        }
        let width = config.layout.sidebar_width;
        // The docked sidebar sits at the page margin from the window's edge: the page starts
        // that same margin after its right edge.
        (width + self.slide).clamp(0.0, width + config.layout.page_margin)
    }

    pub fn sidebar_open(&self) -> bool {
        if self.docked { self.docked_open } else { self.overlay_open }
    }

    /// The panel worth remembering: whether the docked sidebar is open.
    pub fn panel_state(&self) -> bool {
        self.docked_open
    }

    /// Restores [`Self::panel_state`] (before the first frame: no slide).
    pub fn restore_panels(&mut self, _ui: &mut Ui, saved: &axion_config::WindowState) {
        if let Some(open) = saved.sidebar_open {
            self.docked_open = open;
            self.sidebar_reveal = if open { 1.0 } else { 0.0 };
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
        title.clone_into(&mut self.panel_title_text);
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
        self.panel_title_text.clear();
    }

    /// The number of normal tabs while private tabs are shown (the narrow bar's count).
    pub fn set_normal_count(&mut self, count: usize) {
        self.normal_count = count;
    }

    /// Private browsing is shown (`private`), a password lock exists, and private tab titles
    /// are hidden (locked): the kit's sidebar reads it (`private_state`).
    pub fn set_private(&mut self, _ui: &mut Ui, private: bool, has_lock: bool, hidden: bool) {
        self.private_mode = private;
        self.private_hidden = hidden;
        self.private_lock = has_lock;
    }

    /// While private browsing is locked, tab titles and the address stay hidden.
    pub fn set_locked(&mut self, ui: &mut Ui, config: &Config, locked: bool) {
        self.locked = locked;
        // The address bar and the toolbar's page buttons go (or come back).
        self.apply_layout(ui, config, self.window);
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

    /// Something is fullscreen - the whole page (F11) or an element of it (video): Axion's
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

    /// Aims the separate tab row at shown or gone by the lone-tab state; it slides there with
    /// the kit's spring ([`Chrome::set_strip_reveal`]).
    fn aim_strip(&mut self) {
        let wanted = self.tab_bar == TabBarStyle::Separate && !self.strip_wanted_away();
        self.strip_target = if wanted { 1.0 } else { 0.0 };
    }

    /// Whether the separate tab row is heading in (true) or out.
    pub fn strip_aimed_in(&self) -> bool {
        self.strip_target > 0.5
    }

    /// The kit's spring has the separate tab row `reveal` of the way in: the page gives it that
    /// much of its room. Returns whether that changed (the caller lays out again; pages follow
    /// as on a window resize).
    pub fn set_strip_reveal(&mut self, reveal: f32) -> bool {
        let mut reveal = reveal.clamp(0.0, 1.0);
        // The last sliver lands exactly: the row's height at rest is the layout's value.
        if (reveal - self.strip_target).abs() < STRIP_SETTLE {
            reveal = self.strip_target;
        }
        if (reveal - self.strip_k).abs() < 1e-4 {
            return false;
        }
        self.strip_k = reveal;
        self.layout_changed = true;
        true
    }

    /// The page's rectangle once the tab row has finished coming or going: what a page view
    /// is sized to while the row animates, so a view is resized once per change and not once
    /// per frame (the compositor shows the last frame clipped in the animated [`page_rect`]).
    pub fn final_page_rect(&self, config: &Config, window: Vec2) -> Frame {
        self.card_rect(
            config,
            window,
            self.chrome_away(),
            self.docked_sidebar_width(config),
            self.strip_target,
        )
    }

    /// Whether the tab row came or went since the last call (the page's rectangle changed).
    pub fn take_layout_changed(&mut self) -> bool {
        std::mem::take(&mut self.layout_changed)
    }

    /// The room the separate tab row (with its gap) takes under the toolbar, `shown` of it (the
    /// compact style has it at 0 once it has slid away).
    fn strip_room(strip_height: f32, shown: f32) -> f32 {
        strip_height * shown
    }

    /// F11 fullscreen has hidden the bars (and they aren't being revealed).
    fn chrome_gone(&self) -> bool {
        self.presentation && !self.revealed
    }

    /// The bars' state for [`bars_shown`].
    fn bars_state(&self) -> BarsState {
        BarsState {
            // The row also shows while it slides away after a switch to the compact style.
            separate: self.tab_bar == TabBarStyle::Separate || self.strip_k > 0.0,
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
        let show_sidebar = self.sidebar_shown();
        // The sidebar slides with the kit's spring (`set_sidebar_reveal`): docked it is flush
        // with the window's edge, floating it is a card at the margin whose shadow leaves too.
        let gap = if self.docked { l.page_margin } else { l.margin };
        let hidden_x = if self.docked { gap - l.sidebar_width } else { -(l.sidebar_width + SLIDE_OVERSHOOT) };
        let reveal = if self.is_fullscreen() { 0.0 } else { self.sidebar_reveal };
        self.slide = hidden_x + (gap - hidden_x) * reveal;
        let m = l.margin;

        // Docked, the toolbar starts where the (possibly sliding) sidebar ends. It spans the
        // window's top edge to edge (the kit keeps its controls `margin` from the ends).
        let bar_left = if self.docked { self.docked_sidebar_width(config).max(0.0) } else { 0.0 };
        let mut bar_style = ui.style(self.bar);
        self.bar_top = 0.0;
        bar_style.inset =
            Rect { left: length(bar_left), right: length(0.0), top: length(0.0), bottom: auto() };
        bar_style.display = if self.page_fullscreen { Display::None } else { Display::Flex };
        ui.set_style(self.bar, bar_style);

        // Separate tab bar: the address alone in the toolbar, the tabs in a strip right below.
        self.tab_bar = l.tab_bar;
        self.hide_lone_tab = l.hide_single_tab_bar;
        self.destructive = config.appearance.destructive;
        self.strip_height = config.controls.tab_bar.strip_height;
        self.aim_strip();
        if !self.layout_applied {
            // The first layout: the row is where the style puts it (nothing to slide from).
            self.layout_applied = true;
            self.strip_k = self.strip_target;
        }
        let mut strip = ui.style(self.tab_strip);
        self.strip_top = l.bar_height;
        strip.inset =
            Rect { left: length(bar_left), right: length(0.0), top: length(self.strip_top), bottom: auto() };
        strip.size.height = length(self.strip_height);
        ui.set_style(self.tab_strip, strip);
        self.layout_bookmarks_bar(ui, config, bar_left + m, window.x);

        let mut side = ui.style(self.sidebar);
        side.size = Size { width: length(l.sidebar_width), height: auto() };
        side.inset = Rect { left: length(self.slide), right: auto(), top: length(gap), bottom: length(gap) };
        side.display = if reveal > 0.0 { Display::Flex } else { Display::None };
        ui.set_style(self.sidebar, side);
        self.sync_sidebar_background(ui, config);
        self.sync_bar_backgrounds(ui, config);
        if let Some(w) = ui.widget_mut(self.sidebar) {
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
        // With the sidebar open, its own header holds the toggle and the window buttons (at the
        // left; buttons at the right stay at the toolbar's right end).
        let lights = crate::window_frame::lights_wanted(config, self.is_fullscreen());
        let right = config.window.controls_side == axion_config::ControlsSide::Right;
        self.kit_bar = KitBar {
            lights: lights && (right || !show_sidebar),
            sidebar_toggle: !show_sidebar,
            back: !bare,
            forward: !bare,
            bare,
            playlist_page: self.playlist_page,
            narrow: self.mode == Mode::Narrow,
            sidebar_lights: lights && show_sidebar && !right,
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
        let strip = Self::strip_room(self.strip_height, strip) + self.bookmarks_room();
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

    /// Shows the current account on the sidebar's account row (the kit's).
    pub fn set_account(
        &mut self,
        _ui: &mut Ui,
        name: &str,
        initials: &str,
        color: Color,
        picture: Option<&crate::home::Image>,
    ) {
        self.account = AccountLook {
            name: name.to_owned(),
            initials: initials.to_owned(),
            color,
            picture: picture.cloned(),
            update: self.account.update,
        };
    }

    /// Shows or hides the dot on the account row's avatar that says an update is available.
    pub fn set_update_badge(&mut self, _ui: &mut Ui, shown: bool) {
        self.account.update = shown;
    }

    /// The account row (logical px), where the account menu rises from.
    pub fn account_frame(&self, _ui: &Ui) -> Frame {
        self.account_frame
    }

    /// The sidebar's plane (its place on screen; the kit draws its rows).
    pub fn sidebar_node(&self) -> NodeId {
        self.sidebar
    }

    /// Shows the Now Playing card (`None` hides it).
    pub fn set_now_playing(
        &mut self,
        ui: &mut Ui,
        config: &Config,
        now: Option<&NowPlaying>,
        window_height: f32,
    ) {
        self.now_playing.set(ui, config, now, window_height);
    }

    /// The card's artwork (see [`Art`]).
    pub fn set_now_playing_art(&mut self, art: Art) {
        self.now_playing.set_art(art);
    }

    /// The Now Playing card (the kit draws it).
    pub fn now_playing(&self) -> &NowPlayingCard {
        &self.now_playing
    }

    pub fn now_playing_mut(&mut self) -> &mut NowPlayingCard {
        &mut self.now_playing
    }

    /// The timeline moved: the second to seek to.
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
        self.apply_layout(ui, config, self.window);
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
            KitSlot::SidebarHeader => self.sidebar_header,
            // An open list panel fills the body instead.
            KitSlot::SidebarBody if ui.is_visible(self.panel) => return None,
            KitSlot::SidebarBody => self.sidebar_body,
            KitSlot::SidebarAccount => self.account_slot,
        };
        let mut at = Some(node);
        while let Some(n) = at {
            if !ui.is_visible(n) {
                return None;
            }
            at = ui.parent(n);
        }
        let mut frame = ui.frame(node);
        // The kit draws the toolbar and tab bar above every plane, so under a floating sidebar
        // (which lies over the strip's left end) it would show through: it starts at the
        // sidebar's right edge instead (page area only).
        if matches!(slot, KitSlot::TabBar | KitSlot::Toolbar) && !self.docked && ui.is_visible(self.sidebar) {
            let side = ui.frame(self.sidebar);
            let edge = side.origin.x + side.size.x;
            if side.size.x > 0.0 && edge > frame.origin.x {
                let cut = (edge - frame.origin.x).min(frame.size.x);
                frame.origin.x += cut;
                frame.size.x -= cut;
            }
        }
        (frame.size.y > 0.0 && frame.size.x > 0.0).then_some(frame)
    }

    /// Keeps the sidebar's menu plane above every anchor plane (after a restack).
    pub fn restack_sidebar_menus(&self, ui: &mut Ui) {
        let root = ui.root();
        let mut planes = ui.children(root);
        let Some(from) = planes.iter().position(|&n| n == self.sidebar_menus) else { return };
        let anchors = self.kit_anchor_planes();
        let last = planes.iter().rposition(|n| anchors.contains(n)).unwrap_or(0);
        if from > last {
            return;
        }
        planes.remove(from);
        planes.insert(last, self.sidebar_menus);
        ui.set_children(root, &planes);
    }

    /// Private browsing's state for the sidebar: shown, a lock is set, titles hidden.
    pub fn private_state(&self) -> (bool, bool, bool) {
        (self.private_mode, self.private_lock, self.private_hidden || self.locked)
    }

    /// The Playlist page is up (the sidebar's Playlist row is selected).
    pub fn playlist_page_shown(&self) -> bool {
        self.playlist_page
    }

    /// The title of the open list panel (Bookmarks, Reading List …), if one is open.
    pub fn open_panel_title(&self, ui: &Ui) -> Option<&str> {
        self.is_panel_open(ui).then_some(self.panel_title_text.as_str())
    }

    /// What the account row shows.
    pub fn account_look(&self) -> &AccountLook {
        &self.account
    }

    /// Whether the sidebar is wanted on screen now (its spring heads there): open and nothing
    /// fullscreen.
    pub fn sidebar_shown(&self) -> bool {
        self.sidebar_open() && !self.is_fullscreen()
    }

    /// Golden Gate's sidebar background in the scheme the chrome is drawn in (the kit's rows
    /// lie on it). Cheap; call whenever the scheme may have changed.
    pub fn sync_sidebar_background(&self, ui: &mut Ui, config: &Config) {
        let colors = if ui.theme().dark { &config.theme.dark } else { &config.theme.light };
        let background = Background::Fill(Paint::Fixed(colors.sidebar_background), 1.0);
        if let Some(w) = ui.widget_mut(self.sidebar)
            && w.background != background
        {
            w.background = background;
        }
    }

    /// Whether the browser paints the bars' surface itself (the page's tint as a gradient under
    /// the band; the band then draws no fill). Returns whether it changed (then call
    /// [`Chrome::sync_bar_backgrounds`]).
    pub fn set_bar_painted(&mut self, painted: bool) -> bool {
        let changed = self.bar_painted != painted;
        self.bar_painted = painted;
        changed
    }

    /// The colour the toolbar and tab bar lie on: `theme.*.toolbar_background` (the page's tint,
    /// when shown, is painted under the band by the browser: whatever draws on the bars is
    /// translucent or glass, so the tab bar's `controls.tab_bar.bar_fill_*` shade follows it).
    pub fn bar_surface(&self, config: &Config, dark: bool) -> axion_config::Color {
        let colors = if dark { &config.theme.dark } else { &config.theme.light };
        colors.toolbar_background
    }

    /// Where the toolbar surface lies (logical px), while it is shown.
    pub fn bar_band(&self, ui: &Ui) -> Option<Frame> {
        ui.is_visible(self.toolbar_band)
            .then(|| ui.frame(self.toolbar_band))
            .filter(|f| f.size.x > 0.0 && f.size.y > 0.0)
    }

    /// The toolbar surface's colour ([`Chrome::bar_surface`]) in the scheme the chrome is drawn
    /// in (the tab bar shades its row on it, `controls.tab_bar.bar_fill_*`), or none while the
    /// browser paints it ([`Chrome::set_bar_painted`]). Cheap.
    pub fn sync_bar_backgrounds(&self, ui: &mut Ui, config: &Config) {
        let background = if self.bar_painted {
            Background::None
        } else {
            Background::Fill(Paint::Fixed(self.bar_surface(config, ui.theme().dark)), 1.0)
        };
        if let Some(w) = ui.widget_mut(self.toolbar_band)
            && w.background != background
        {
            w.background = background;
        }
    }

    /// Where the kit laid out the account row (logical px), for the account menu.
    pub fn set_account_frame(&mut self, frame: Frame) {
        self.account_frame = frame;
    }

    /// The kit's spring has the sidebar `reveal` of the way in (0 hidden, 1 in place): it
    /// slides, and a docked one takes that much room from the page. Returns whether that
    /// changed (the caller lays out again; pages follow as on a window resize).
    pub fn set_sidebar_reveal(&mut self, reveal: f32) -> bool {
        let reveal = reveal.clamp(0.0, 1.0);
        if (reveal - self.sidebar_reveal).abs() < 1e-4 {
            return false;
        }
        self.sidebar_reveal = reveal;
        true
    }

    pub fn page_fullscreen(&self) -> bool {
        self.page_fullscreen
    }

    pub fn set_page_fullscreen(&mut self, fullscreen: bool) {
        self.page_fullscreen = fullscreen;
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

    /// The sidebar's lists as laid out now (see [`SidebarLayout`]): none in the old UI any more
    /// (the kit draws the sidebar's tab rows), so a tab dropped on the sidebar goes to the end
    /// of the shown (normal) tabs.
    pub fn sidebar_layout(&self, _ui: &Ui) -> SidebarLayout {
        SidebarLayout { private_header: Frame::new(0.0, f32::MAX, 0.0, 0.0), ..SidebarLayout::default() }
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
        // The sidebar's rows and the tab bar are the kit's: an old item only fades.
        let _ = target;
        if let Some(source) = self.items.iter().copied().find(|i| i.view == view && i.surface == surface) {
            ui.set_opacity(source.node, 0.0);
        }
    }

    /// Keeps the lone-tab state (the separate tab row hides with one tab). `_other` is the
    /// group not shown (the kit's sidebar lists it, see `browser::screens::sidebar`); the tab
    /// bar is the kit's too (`browser::screens::tab_bar`).
    pub fn sync_tabs(&mut self, _ui: &mut Ui, tabs: &Tabs, _other: &Tabs, _favicons: &Favicons) {
        self.items.clear();
        self.lone_tab = lone_tab(tabs);
        self.aim_strip();
        self.group_nodes.clear();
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

/// A tab group's name as shown.
pub fn group_title(group: &crate::tabs::TabGroup) -> String {
    if group.name.trim().is_empty() { tr("Untitled Group").to_owned() } else { group.name.clone() }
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

    // ---- bookmarks bar ----

    fn layout_bookmarks_bar(&mut self, ui: &mut Ui, config: &Config, left: f32, window_width: f32) {
        let l = &config.layout;
        let m = l.margin;
        let strip = Self::strip_room(self.strip_height, self.strip_k);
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

    /// Regression: leaving the locked private view must bring the whole toolbar back (the kit
    /// shows the page buttons, the address and the tabs again).
    #[test]
    fn unlocking_restores_the_toolbar() {
        let config = Config::default();
        let mut ui = Ui::new(axion_ui::Theme::new(&config, false), 1.0);
        let mut chrome = Chrome::build(&mut ui, &config);
        let window = Vec2::new(1400.0, 900.0);
        for round in 0..2 {
            chrome.apply_layout(&mut ui, &config, window);
            let kit = chrome.kit_bar();
            assert!(kit.back && kit.forward && !kit.bare, "round {round}: normal toolbar");
            chrome.set_locked(&mut ui, &config, true);
            let kit = chrome.kit_bar();
            assert!(!kit.back && !kit.forward && kit.bare, "round {round}: locked toolbar");
            // A relayout while locked keeps it bare.
            chrome.apply_layout(&mut ui, &config, window);
            assert!(chrome.kit_bar().bare);
            chrome.set_locked(&mut ui, &config, false);
            assert!(!chrome.kit_bar().bare && chrome.kit_bar().back, "round {round}: unlocked toolbar");
        }
    }

    /// At the smallest window (`window.min_width` x `window.min_height`) the chrome's pieces
    /// still lie apart: the toolbar slot, the tab strip (separate bar) and the page never
    /// overlap, with the sidebar closed or open (a floating card over the page at that width).
    #[test]
    fn the_chrome_lays_out_without_overlap_at_the_smallest_window() {
        let overlap = |a: Frame, b: Frame| {
            a.origin.x < b.origin.x + b.size.x - 0.5
                && b.origin.x < a.origin.x + a.size.x - 0.5
                && a.origin.y < b.origin.y + b.size.y - 0.5
                && b.origin.y < a.origin.y + a.size.y - 0.5
        };
        for style in [TabBarStyle::Separate, TabBarStyle::Compact] {
            for open in [false, true] {
                let mut config = Config::default();
                config.layout.tab_bar = style;
                let min = crate::window_frame::min_inner_size(&config.window);
                let window = Vec2::new(min.0 as f32, min.1 as f32);
                let mut ui = Ui::new(axion_ui::Theme::new(&config, false), 1.0);
                let mut chrome = Chrome::build(&mut ui, &config);
                if open {
                    chrome.toggle_sidebar();
                }
                for _ in 0..4 {
                    chrome.update(&mut ui);
                    chrome.apply_layout(&mut ui, &config, window);
                    ui.layout();
                }
                let page = chrome.page_rect(&config, window);
                let name = format!("{style:?}, sidebar open: {open}");
                // Everything lies inside the window, and the page is not squeezed to nothing.
                assert!(page.size.x >= 200.0 && page.size.y >= 200.0, "{name}: page {page:?}");
                assert!(page.origin.x + page.size.x <= window.x + 0.5, "{name}: page past the window");
                assert!(page.origin.y + page.size.y <= window.y + 0.5, "{name}: page below the window");
                let toolbar = chrome.kit_slot(&ui, KitSlot::Toolbar);
                let strip = chrome.kit_slot(&ui, KitSlot::TabBar);
                for (piece, frame) in [("toolbar", toolbar), ("tab strip", strip)] {
                    let Some(frame) = frame else { continue };
                    assert!(frame.size.x > 0.0, "{name}: {piece} has no width");
                    assert!(
                        frame.origin.x + frame.size.x <= window.x + 0.5,
                        "{name}: {piece} {frame:?} sticks out of the window"
                    );
                    assert!(!overlap(frame, page), "{name}: {piece} {frame:?} overlaps the page {page:?}");
                }
                if let (Some(t), Some(s)) = (toolbar, strip) {
                    assert!(!overlap(t, s), "{name}: toolbar {t:?} and tab strip {s:?} overlap");
                }
                // The window buttons (left) fit in the toolbar's row, before its content starts.
                let lights_end = config.layout.traffic_light_center_x
                    - config.layout.traffic_light_size / 2.0
                    + 3.0 * config.layout.traffic_light_size
                    + 2.0 * config.layout.traffic_light_gap;
                assert!(lights_end < window.x / 2.0, "{name}: the window buttons take over half the width");
            }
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

    /// While the tab row slides in or out the page rectangle follows it frame by frame, but
    /// the size pages are given (`final_page_rect`) is the final one from the first frame, and
    /// the last sliver lands exactly on the layout's value.
    #[test]
    fn the_page_is_sized_once_while_the_row_slides() {
        let (device, queue) = wgpu::Device::noop(&wgpu::DeviceDescriptor::default());
        let favicons = Favicons::new(device, queue, None);
        let window = Vec2::new(1400.0, 900.0);
        let tabs_of = |n: u32| {
            let mut tabs = Tabs::default();
            for i in 0..n {
                tabs.insert(crate::tabs::Tab::new(ViewId(i), &format!("https://t{i}.example")), i == 0);
            }
            tabs
        };
        let mut config = Config::default();
        config.layout.tab_bar = TabBarStyle::Separate;
        let mut ui = Ui::new(axion_ui::Theme::new(&config, false), 1.0);
        ui.set_viewport(window, 1.0);
        let mut chrome = Chrome::build(&mut ui, &config);
        let other = Tabs::default();
        chrome.apply_layout(&mut ui, &config, window);
        chrome.sync_tabs(&mut ui, &tabs_of(3), &other, &favicons);
        chrome.set_strip_reveal(1.0);
        let with_row = chrome.page_rect(&config, window);
        assert_eq!(chrome.final_page_rect(&config, window), with_row, "at rest they agree");

        // Down to one tab: the row slides out over twenty frames (an eased curve).
        chrome.sync_tabs(&mut ui, &tabs_of(1), &other, &favicons);
        let alone = chrome.final_page_rect(&config, window);
        assert!(alone.size.y > with_row.size.y, "the final rectangle is the grown one at once");
        let mut last = with_row.size.y;
        let mut sized = std::collections::HashSet::new();
        for step in 0..=20 {
            let t = step as f32 / 20.0;
            chrome.set_strip_reveal(1.0 - t * t * (3.0 - 2.0 * t));
            let (page, fin) = (chrome.page_rect(&config, window), chrome.final_page_rect(&config, window));
            assert!(
                page.size.y >= last - 1e-3,
                "step {step}: the page only grows ({last} to {})",
                page.size.y
            );
            last = page.size.y;
            sized.insert((fin.size.x.to_bits(), fin.size.y.to_bits()));
        }
        assert_eq!(sized.len(), 1, "pages are asked for one size during the slide");
        assert_eq!(chrome.page_rect(&config, window), alone, "it lands exactly on the layout's value");
        // And back: monotone the other way, exact again.
        chrome.sync_tabs(&mut ui, &tabs_of(2), &other, &favicons);
        let mut last = alone.size.y;
        for step in 0..=20 {
            let t = step as f32 / 20.0;
            chrome.set_strip_reveal(t * t * (3.0 - 2.0 * t));
            let page = chrome.page_rect(&config, window);
            assert!(page.size.y <= last + 1e-3, "step {step}: the page only shrinks");
            last = page.size.y;
        }
        assert_eq!(chrome.page_rect(&config, window), with_row);
        // A reveal within the settle band of its target is the target itself.
        chrome.set_strip_reveal(0.9995);
        assert_eq!(chrome.page_rect(&config, window), with_row);
    }

    #[test]
    fn the_tab_row_hides_with_a_lone_tab() {
        let (device, queue) = wgpu::Device::noop(&wgpu::DeviceDescriptor::default());
        let favicons = Favicons::new(device, queue, None);
        let window = Vec2::new(1400.0, 900.0);
        let tabs_of = |n: u32, pinned: bool, group: Option<u32>| {
            let mut tabs = Tabs::default();
            for i in 0..n {
                let mut tab = crate::tabs::Tab::new(ViewId(i), &format!("https://t{i}.example"));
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
            // The kit's spring has the row where it is heading (it slides there).
            let settle = |chrome: &mut Chrome, ui: &mut Ui, config: &Config| {
                for _ in 0..3 {
                    chrome.set_strip_reveal(if chrome.strip_aimed_in() { 1.0 } else { 0.0 });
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

            // Down to one tab: the row goes, the page grows into it.
            chrome.take_layout_changed();
            chrome.sync_tabs(&mut ui, &tabs_of(1, false, None), &other, &favicons);
            settle(&mut chrome, &mut ui, &config);
            assert!(chrome.take_layout_changed(), "{case}: the page's rectangle changed");
            assert!(!shown(&ui, chrome.tab_strip), "{case}: the row is gone");
            let alone = chrome.page_rect(&config, window);
            let gained = alone.size.y - with_row.size.y;
            assert!(
                (gained - config.controls.tab_bar.strip_height).abs() < 0.01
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

    /// A chrome laid out in a 1400 x 900 window.
    fn laid_out_chrome(config: &Config, open: bool, fullscreen: bool) -> (Ui, Chrome) {
        let window = Vec2::new(1400.0, 900.0);
        let mut ui = Ui::new(axion_ui::Theme::new(config, false), 1.0);
        let mut chrome = Chrome::build(&mut ui, config);
        chrome.docked_open = open;
        // The kit's spring at rest where it heads.
        chrome.set_sidebar_reveal(if open { 1.0 } else { 0.0 });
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
    /// toolbar's slot spans the bar beside a docked sidebar; the tab bar's lies right under it.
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

        // The toolbar slot spans the bar: the window's width with the sidebar closed, the rest
        // beside the docked one; the strip (with tabs) starts at its bottom.
        config = Config::default();
        let (ui, chrome) = laid_out_chrome(&config, false, false);
        let slot = chrome.kit_slot(&ui, KitSlot::Toolbar).expect("toolbar slot");
        assert_eq!((slot.origin.x, slot.size.x, slot.size.y), (0.0, 1400.0, config.layout.bar_height));
        let (ui, chrome) = laid_out_chrome(&config, true, false);
        let slot = chrome.kit_slot(&ui, KitSlot::Toolbar).expect("toolbar slot");
        let sidebar = ui.frame(chrome.sidebar_node());
        assert!((slot.origin.x - (sidebar.origin.x + sidebar.size.x)).abs() < 0.5, "{slot:?}");
        assert!((slot.origin.x + slot.size.x - 1400.0).abs() < 0.5);
    }

    /// The kit's spring slides the docked sidebar: the page and the toolbar follow its edge,
    /// and the sidebar stays laid out until it is all the way out.
    #[test]
    fn the_page_follows_the_sliding_sidebar() {
        let config = Config::default();
        let window = Vec2::new(1400.0, 900.0);
        let width = config.layout.sidebar_width;
        let (mut ui, mut chrome) = laid_out_chrome(&config, true, false);
        assert_eq!(chrome.page_rect(&config, window).origin.x, width);
        chrome.toggle_sidebar();
        assert!(!chrome.sidebar_shown());
        for k in [0.5, 0.0] {
            assert!(chrome.set_sidebar_reveal(k));
            chrome.apply_layout(&mut ui, &config, window);
            ui.layout();
            let page = chrome.page_rect(&config, window);
            assert!((page.origin.x - width * k).abs() < 0.01, "reveal {k}: page at {}", page.origin.x);
            let sidebar = ui.frame(chrome.sidebar);
            assert!((sidebar.origin.x + sidebar.size.x - width * k).abs() < 0.01 || k == 0.0);
            assert_eq!(ui.style(chrome.sidebar).display == Display::None, k == 0.0);
        }
        assert!(!chrome.set_sidebar_reveal(0.0), "unchanged");
    }

    /// Switching the tab bar layout on a live chrome (Settings, the welcome tour) lays everything
    /// out again at once and as a fresh chrome would: the strip exists exactly in the Separate
    /// layout, below the toolbar and above the page, and the page's top follows.
    #[test]
    fn a_live_tab_bar_switch_lays_out_like_a_fresh_chrome() {
        let window = Vec2::new(1280.0, 800.0);
        // The kit's spring has brought the tab row where the style wants it.
        let settle = |chrome: &mut Chrome, ui: &mut Ui, config: &Config| {
            for _ in 0..3 {
                chrome.set_strip_reveal(if chrome.strip_aimed_in() { 1.0 } else { 0.0 });
                chrome.update(ui);
                chrome.apply_layout(ui, config, window);
                ui.layout();
            }
        };
        let mut config = Config::default();
        config.layout.tab_bar = TabBarStyle::Separate;
        let mut ui = Ui::new(axion_ui::Theme::new(&config, false), 1.0);
        let mut chrome = Chrome::build(&mut ui, &config);
        ui.set_viewport(window, 1.0);
        settle(&mut chrome, &mut ui, &config);
        let order = [
            TabBarStyle::Compact,
            TabBarStyle::Separate,
            TabBarStyle::Compact,
            TabBarStyle::Compact,
            TabBarStyle::Separate,
        ];
        for tab_bar in order {
            config.layout.tab_bar = tab_bar;
            settle(&mut chrome, &mut ui, &config);
            let mut fresh_ui = Ui::new(axion_ui::Theme::new(&config, false), 1.0);
            let mut fresh = Chrome::build(&mut fresh_ui, &config);
            fresh_ui.set_viewport(window, 1.0);
            settle(&mut fresh, &mut fresh_ui, &config);
            let case = format!("{tab_bar:?}");
            assert_eq!(chrome.page_rect(&config, window), fresh.page_rect(&config, window), "{case}: page");
            assert_eq!(
                chrome.kit_slot(&ui, KitSlot::Toolbar),
                fresh.kit_slot(&fresh_ui, KitSlot::Toolbar),
                "{case}: toolbar"
            );
            let strip = chrome.kit_slot(&ui, KitSlot::TabBar);
            assert_eq!(strip, fresh.kit_slot(&fresh_ui, KitSlot::TabBar), "{case}: strip");
            assert_eq!(strip.is_some(), tab_bar == TabBarStyle::Separate, "{case}: strip present once");
            if let (Some(t), Some(s)) = (chrome.kit_slot(&ui, KitSlot::Toolbar), strip) {
                let page = chrome.page_rect(&config, window);
                assert!(t.origin.y + t.size.y <= s.origin.y + 0.5, "{case}: strip below the toolbar");
                assert!(s.origin.y + s.size.y <= page.origin.y + 0.5, "{case}: page below the strip");
            }
        }
    }

    /// Switching between the separate and the compact tab bar slides the strip: the page's
    /// final rectangle is the new layout's at once (one resize), the animated one follows the
    /// strip monotonically and lands exactly, the strip stays until it is gone, and a switch
    /// back mid-flight turns around from where the strip is.
    #[test]
    fn the_style_switch_slides_the_strip_and_the_page_in_step() {
        let window = Vec2::new(1280.0, 800.0);
        let mut config = Config::default();
        config.layout.tab_bar = TabBarStyle::Separate;
        let mut ui = Ui::new(axion_ui::Theme::new(&config, false), 1.0);
        let mut chrome = Chrome::build(&mut ui, &config);
        ui.set_viewport(window, 1.0);
        let step = |chrome: &mut Chrome, ui: &mut Ui, config: &Config, reveal: Option<f32>| {
            if let Some(k) = reveal {
                chrome.set_strip_reveal(k);
            }
            chrome.update(ui);
            chrome.apply_layout(ui, config, window);
            ui.layout();
        };
        for _ in 0..3 {
            step(&mut chrome, &mut ui, &config, Some(1.0));
        }
        let separate = chrome.page_rect(&config, window);
        assert!(chrome.strip_aimed_in());
        assert!(chrome.kit_slot(&ui, KitSlot::TabBar).is_some());
        // To compact: the final rectangle is the grown one at once; the strip is still there.
        config.layout.tab_bar = TabBarStyle::Compact;
        step(&mut chrome, &mut ui, &config, None);
        assert!(!chrome.strip_aimed_in(), "heading out");
        let fin = chrome.final_page_rect(&config, window);
        assert!(fin.size.y > separate.size.y, "the page grows into the strip's room");
        assert_eq!(chrome.page_rect(&config, window), separate, "but only as the strip slides");
        assert!(chrome.kit_slot(&ui, KitSlot::TabBar).is_some(), "the strip stays while it slides");
        let mut last = separate.size.y;
        let mut finals = std::collections::HashSet::new();
        for i in 0..=20 {
            let t = i as f32 / 20.0;
            step(&mut chrome, &mut ui, &config, Some(1.0 - t * t * (3.0 - 2.0 * t)));
            let page = chrome.page_rect(&config, window);
            assert!(page.size.y >= last - 1e-3, "step {i}: the page only grows");
            last = page.size.y;
            let f = chrome.final_page_rect(&config, window);
            finals.insert((f.size.x.to_bits(), f.size.y.to_bits()));
            if i < 20 {
                assert!(chrome.kit_slot(&ui, KitSlot::TabBar).is_some(), "step {i}: strip still there");
            }
        }
        assert_eq!(finals.len(), 1, "pages are asked for one size during the whole switch");
        assert!(chrome.kit_slot(&ui, KitSlot::TabBar).is_none(), "gone at the end");
        let mut fresh_ui = Ui::new(axion_ui::Theme::new(&config, false), 1.0);
        let mut fresh = Chrome::build(&mut fresh_ui, &config);
        fresh_ui.set_viewport(window, 1.0);
        for _ in 0..3 {
            fresh.update(&mut fresh_ui);
            fresh.apply_layout(&mut fresh_ui, &config, window);
            fresh_ui.layout();
        }
        assert_eq!(chrome.page_rect(&config, window), fresh.page_rect(&config, window), "exactly compact");
        assert_eq!(fresh.page_rect(&config, window), fin);
        // Back to separate, reversed half way.
        config.layout.tab_bar = TabBarStyle::Separate;
        step(&mut chrome, &mut ui, &config, None);
        assert!(chrome.strip_aimed_in());
        let mut at = 0.0;
        for i in 0..=10 {
            at = i as f32 / 20.0;
            step(&mut chrome, &mut ui, &config, Some(at));
        }
        let turned = chrome.page_rect(&config, window).size.y;
        assert!(turned < fin.size.y && turned > separate.size.y, "in flight: {turned}");
        config.layout.tab_bar = TabBarStyle::Compact;
        step(&mut chrome, &mut ui, &config, None);
        assert!(!chrome.strip_aimed_in());
        assert_eq!(chrome.page_rect(&config, window).size.y, turned, "the reversal does not jump");
        for i in 0..=20 {
            step(&mut chrome, &mut ui, &config, Some(at * (1.0 - i as f32 / 20.0)));
        }
        assert_eq!(chrome.page_rect(&config, window), fin, "back to compact exactly");
        // A window started compact has no strip and does not slide anything in.
        assert!(fresh.kit_slot(&fresh_ui, KitSlot::TabBar).is_none());
    }

    /// Toolbar, tab bar, page and sidebar never overlap: Separate and Compact, the sidebar open,
    /// closed and mid-slide, docked and floating (the window's width decides), fullscreen,
    /// 800 to 1920 px wide.
    #[test]
    fn bars_page_and_sidebar_never_overlap() {
        let disjoint = |a: Frame, b: Frame| {
            a.origin.x + a.size.x <= b.origin.x + 0.5
                || b.origin.x + b.size.x <= a.origin.x + 0.5
                || a.origin.y + a.size.y <= b.origin.y + 0.5
                || b.origin.y + b.size.y <= a.origin.y + 0.5
        };
        let inside = |inner: Frame, outer: Frame| {
            inner.origin.x >= outer.origin.x - 0.01
                && inner.origin.y >= outer.origin.y - 0.01
                && inner.origin.x + inner.size.x <= outer.origin.x + outer.size.x + 0.01
                && inner.origin.y + inner.size.y <= outer.origin.y + outer.size.y + 0.01
        };
        for tab_bar in [TabBarStyle::Separate, TabBarStyle::Compact] {
            for width in [800.0_f32, 900.0, 1024.0, 1200.0, 1279.0, 1280.0, 1400.0, 1920.0] {
                for (open, reveal) in [(false, 0.0), (true, 0.3), (true, 0.6), (true, 1.0), (false, 0.5)] {
                    for fullscreen in [false, true] {
                        let mut config = Config::default();
                        config.layout.tab_bar = tab_bar;
                        let window = Vec2::new(width, 800.0);
                        let case = format!("{tab_bar:?} {width} open={open} reveal={reveal} fs={fullscreen}");
                        let mut ui = Ui::new(axion_ui::Theme::new(&config, false), 1.0);
                        let mut chrome = Chrome::build(&mut ui, &config);
                        chrome.docked_open = open;
                        chrome.overlay_open = open;
                        chrome.set_sidebar_reveal(reveal);
                        chrome.set_page_fullscreen(fullscreen);
                        ui.set_viewport(window, 1.0);
                        for _ in 0..3 {
                            chrome.update(&mut ui);
                            chrome.apply_layout(&mut ui, &config, window);
                            ui.layout();
                        }
                        let page = chrome.page_rect(&config, window);
                        let toolbar = chrome.kit_slot(&ui, KitSlot::Toolbar);
                        let strip = chrome.kit_slot(&ui, KitSlot::TabBar);
                        let side_shown = ui.is_visible(chrome.sidebar);
                        let side = ui.frame(chrome.sidebar);
                        if let (Some(t), Some(s)) = (toolbar, strip) {
                            assert!(disjoint(t, s), "{case}: toolbar {t:?} / tab bar {s:?}");
                        }
                        if !fullscreen {
                            if let Some(s) = strip {
                                assert!(disjoint(s, page), "{case}: tab bar {s:?} / page {page:?}");
                            }
                            if let Some(t) = toolbar {
                                assert!(disjoint(t, page), "{case}: toolbar {t:?} / page {page:?}");
                            }
                        }
                        if side_shown && side.size.x > 0.0 {
                            // The sidebar's header and body lie inside it.
                            for slot in [KitSlot::SidebarHeader, KitSlot::SidebarBody] {
                                if let Some(f) = chrome.kit_slot(&ui, slot) {
                                    assert!(inside(f, side), "{case}: {slot:?} {f:?} outside {side:?}");
                                }
                            }
                            // What the kit draws above the planes never lies over the sidebar.
                            if let Some(s) = strip {
                                assert!(disjoint(s, side), "{case}: tab bar {s:?} / sidebar {side:?}");
                            }
                            if let Some(t) = toolbar {
                                assert!(disjoint(t, side), "{case}: toolbar {t:?} / sidebar {side:?}");
                            }
                            if chrome.docked && !fullscreen {
                                assert!(disjoint(page, side), "{case}: page {page:?} / sidebar {side:?}");
                                // Docked: a flush, full-height column.
                                assert!(
                                    side.origin.y.abs() < 0.01
                                        && (side.size.y - window.y).abs() < 0.01
                                        && side.origin.x <= 0.01,
                                    "{case}: docked sidebar {side:?} is not edge to edge"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    /// Free toolbar space moves the window; buttons, tabs and the address do not.
    #[test]
    fn only_free_toolbar_space_drags_the_window() {
        let config = Config::default();
        let window = Vec2::new(1400.0, 900.0);
        let (ui, mut chrome) = laid_out_chrome(&config, true, false);
        let page = chrome.page_rect(&config, window);
        assert!(chrome.is_drag_region(&ui, &config, Vec2::new(700.0, 2.0)), "the margin above the bar");
        assert!(!chrome.is_drag_region(&ui, &config, page.center()), "the page");
        assert!(!chrome.is_drag_region(&ui, &config, Vec2::new(700.0, -1.0)));
        // The bar's slot is free space for the old UI: the kit's widgets in it take their
        // presses before this check (`Browser::mouse_button`).
        let slot = chrome.kit_slot(&ui, KitSlot::Toolbar).expect("toolbar slot");
        assert!(chrome.is_drag_region(&ui, &config, slot.center()), "the toolbar row");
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

//! The sidebar (E3, spec §3.12/§4.4, safari-chrome.md §7): Golden Gate's edge-to-edge pane,
//! drawn by the kit in the slots of the old sidebar plane (`Chrome::kit_slot`):
//!
//! - **Header** (`KitSlot::SidebarHeader`): the window buttons (custom decorations), then New
//!   Tab Group and the sidebar toggle at the right end.
//! - **Body** (`KitSlot::SidebarBody`, gone while a list panel fills it): the tab sets, like
//!   Safari's: "N Tabs" (the tabs outside every group) and, under "Tab Groups", each group
//!   (decision 4: a set of its own), with the plain tab-group glyph. The shown group's row is
//!   in the accent colour on a faint accent wash. A group's tabs are listed under its row,
//!   indented, while it is unfolded. Every set row ("N Tabs", each group and Private) has a
//!   chevron at its right end that folds and unfolds its list (shown on hover, and always while
//!   folded, like Safari's); the fold is remembered per set (a group's in the session, "N Tabs"
//!   in the meta table). A click on a row shows that set and unfolds it; a click on the shown
//!   set's row does nothing (Private included). Under "Quick Access": Bookmarks, Reading List,
//!   History, Playlist, Downloads and Passwords (decision 5). Private browsing has its own
//!   window; a window that still holds private tabs lists them as one more set.
//! - **Account** (`KitSlot::SidebarAccount`): avatar and name; opens the account menu.
//!
//! The old plane keeps the sidebar's background, the list panels and the Now Playing card
//! (above the account row). The sidebar slides in and out with `motion.layout`: [`view`]
//! springs `REVEAL` towards the open state, and the browser hands the value to the old layout
//! after each kit frame ([`reveal`], `Chrome::set_sidebar_reveal`), so the page and the
//! toolbar follow the sidebar's edge.

use std::collections::HashSet;
use std::hash::{Hash, Hasher};

use axion_compositor::Rect as Frame;
use axion_config::{Action, Color, Config};
use axion_engine::ViewId;
use axion_i18n::{tr, tr_n};
use axion_kit::{
    Align, ColorRole, Corner, Icon, Ink, Level, MotionToken, PaintOp, Role, Sense, TextRole, Ui, Weight, rgba,
};

use super::{Browser, Msg as ScreenMsg, WindowView, window_buttons};
use crate::chrome::{AccountLook, Chrome, ChromeAction, KitSlot};

/// The key of the sidebar's reveal spring (0 hidden, 1 in place).
const REVEAL: &str = "sidebar-reveal";
/// The key path of the account row, for the account menu's anchor.
const ACCOUNT_ROW: &str = "sidebar-account/row-0";

/// What the sidebar's rows send.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    /// Shows a tab set: `None` the tabs outside every group, else a group's.
    ShowSet(Option<u32>),
    /// Shows the window's private tabs; a no-op while they are shown (the normal set's or a
    /// group's row leaves them).
    TogglePrivate,
    /// A private tab of the set that is not shown: enters private browsing with it selected.
    SelectPrivateTab(ViewId),
    SelectTab(ViewId),
    /// A tab of a set that is not shown: shows the set with that tab selected.
    SelectTabIn(Option<u32>, ViewId),
    /// Folds or unfolds a set's tabs.
    ToggleFold(Fold),
    CloseTab(ViewId),
    MuteTab(ViewId),
    /// A tab of the shown set is dragged: `start` and `pos` the pointer's press and place,
    /// `origin` the row's top-left (window pt), `index` its drop place among the set's other
    /// tabs.
    DragTab {
        view: ViewId,
        start: [f32; 2],
        pos: [f32; 2],
        origin: [f32; 2],
        index: usize,
        released: bool,
    },
    /// A right click on a tab's row (its rectangle, logical px).
    TabMenu(ViewId, Frame),
    /// A right click on a set's row: `None` "N Tabs", else a group's.
    SetMenu(Option<u32>, Frame),
    /// A right click on the Private row (at the pointer): its menu.
    PrivateMenu([f32; 2]),
    NewGroup,
    /// One of the Saved rows, the account row: what the old chrome's button did.
    Entry(ChromeAction),
}

/// A tab of the list being dragged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Dragging {
    pub view: ViewId,
    /// Where the pointer was pressed and is now (window pt).
    pub start: [f32; 2],
    pub pos: [f32; 2],
    /// The pointer's place on the row when the drag began (pt from its top-left).
    pub grab: [f32; 2],
}

/// A tab set whose list can be folded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fold {
    /// "N Tabs": the tabs outside every group.
    Normal,
    Group(u32),
    /// The window's private tabs.
    Private,
}

/// A tab set's row.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SetRow {
    /// `None`: the tabs outside every group.
    pub id: Option<u32>,
    pub name: String,
    pub color: Option<Color>,
    /// The group's icon (the tabs outside every group: the overview's pages).
    pub icon: Icon,
    pub current: bool,
    /// The set's tabs are listed under its row.
    pub expanded: bool,
    /// Its tabs (listed while `expanded`).
    pub tabs: Vec<TabRow>,
}

/// A tab's row (the shown set's tabs).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TabRow {
    /// The set the tab is in.
    pub set: Option<u32>,
    /// A private tab.
    pub private: bool,
    /// The tab is of the shown set (it can be closed and muted from here).
    pub live: bool,
    pub view: ViewId,
    pub title: String,
    /// The site icon's image id (see [`register_images`]).
    pub icon: Option<u64>,
    /// The glyph shown while the tab has no site icon (the crossed-out globe on the error page).
    pub fallback: Icon,
    pub active: bool,
    pub pinned: bool,
    pub playing: bool,
    pub muted: bool,
}

/// The Saved rows that can be selected (their list or page is up).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Saved {
    Bookmarks,
    ReadingList,
    History,
    Playlist,
    Downloads,
}

/// What the sidebar shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    /// The slots (pt), while the sidebar is laid out.
    pub header: Option<Frame>,
    pub body: Option<Frame>,
    pub account_slot: Option<Frame>,
    /// Heading in (true) or out: the spring's target.
    pub open: bool,
    pub lights: bool,
    /// A private window: only its private tabs, no groups.
    pub private_window: bool,
    /// The groups' rows (and the tabs outside every group first).
    pub sets: Vec<SetRow>,
    /// The window's private tabs as a set of their own, while it has some.
    pub private_set: bool,
    /// The private set's tabs are listed under its row (it is not folded).
    pub private_expanded: bool,
    /// The private tabs (listed while `private_expanded`; not while they are locked away).
    pub private_tabs: Vec<TabRow>,
    /// Private tabs are shown.
    pub private_shown: bool,
    /// Private tabs are locked away (their titles are not listed).
    pub private_locked: bool,
    /// The shown set's tabs.
    pub tabs: Vec<TabRow>,
    pub audio_indicator: bool,
    pub saved: Option<Saved>,
    pub account: AccountRow,
    /// A tab of the shown set being dragged: it floats at the pointer, its row stays as a
    /// faint placeholder.
    pub drag: Option<Dragging>,
    /// A floating sidebar over the Playlist page: the page is a kit screen and lies over the
    /// old plane that is the card's ground, so the kit lays the card under its rows (place,
    /// corner radius).
    pub card: Option<(Frame, f32)>,
}

/// The account row's look.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct AccountRow {
    pub name: String,
    pub initials: String,
    pub color: Option<Color>,
    /// The profile picture's image id.
    pub picture: Option<u64>,
    pub update: bool,
}

pub(crate) fn state(b: &Browser) -> State {
    let mut s = State::new(&b.chrome, &b.ui, &b.config);
    s.private_window = b.private_window;
    let (private_shown, _, private_locked) = b.chrome.private_state();
    s.private_shown = private_shown;
    s.private_locked = private_locked;
    let normal = b.group(false);
    let private = b.group(true);
    let playlist = b.chrome.playlist_page_shown();
    if !b.private_window {
        let shown = normal.current_set().filter(|_| !private_shown);
        let count = |set: Option<u32>| normal.set_tabs(set).len();
        let rows = |set: Option<u32>, current: bool| {
            let tabs = normal.set_tabs(set);
            let selected = normal.set_active_index(set);
            tabs.iter()
                .enumerate()
                .map(|(i, t)| tab_row_of(b, t, set, current, current && i == selected && !playlist))
                .collect::<Vec<_>>()
        };
        let none_current = !private_shown && shown.is_none();
        let none_expanded = !normal.ungrouped_collapsed;
        s.sets.push(SetRow {
            id: None,
            name: tr_n("{n} Tab", "{n} Tabs", count(None)),
            color: None,
            icon: Icon::TabOverview,
            current: none_current,
            expanded: none_expanded,
            tabs: if none_expanded { rows(None, none_current) } else { Vec::new() },
        });
        for g in normal.groups() {
            let current = shown == Some(g.id);
            let expanded = !g.collapsed;
            s.sets.push(SetRow {
                id: Some(g.id),
                name: crate::chrome::group_title(g),
                color: Some(g.color.color()),
                icon: g.icon.icon(),
                current,
                expanded,
                tabs: if expanded { rows(Some(g.id), current) } else { Vec::new() },
            });
        }
        s.private_set = private_section_visible(shown.is_none(), private_shown);
    }
    s.private_expanded = !private.ungrouped_collapsed;
    if s.private_expanded && !private_locked {
        s.private_tabs = private
            .all()
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let active = private_shown && i == private.active_index() && !playlist;
                TabRow { private: true, ..tab_row_of(b, t, None, private_shown, active) }
            })
            .collect();
    }
    let shown_tabs = if private_shown { private } else { normal };
    if !(private_shown && private_locked) {
        s.tabs = shown_tabs
            .all()
            .iter()
            .enumerate()
            .map(|(i, t)| tab_row_of(b, t, None, true, i == shown_tabs.active_index() && !playlist))
            .collect();
    }
    s.audio_indicator = b.config.tabs.show_audio_indicator;
    s.saved = if playlist {
        Some(Saved::Playlist)
    } else {
        match b.chrome.open_panel_title(&b.ui) {
            Some(t) if t == tr("Bookmarks") => Some(Saved::Bookmarks),
            Some(t) if t == tr("Reading List") => Some(Saved::ReadingList),
            Some(t) if t == tr("History") => Some(Saved::History),
            Some(t) if t == tr("Downloads") => Some(Saved::Downloads),
            _ => None,
        }
    };
    // A list panel (bookmarks, history, ...) is drawn by the old chrome, under the kit: a card
    // above it would hide the list.
    if matches!(s.saved, Some(Saved::Bookmarks | Saved::ReadingList | Saved::History | Saved::Downloads)) {
        s.card = None;
    }
    s.account = account_row(b.chrome.account_look());
    s.drag = b.sidebar_drag;
    s
}

/// Whether the "Private" section is listed under the normal tabs: with the default tab set
/// (the tabs outside every group) shown, or while private tabs are shown. Tab groups are sets of
/// their own, private is not part of them, so a shown group hides it.
fn private_section_visible(default_set_shown: bool, private_shown: bool) -> bool {
    default_set_shown || private_shown
}

/// One tab's row; `live`: of the shown set, `active`: its selected tab.
fn tab_row_of(b: &Browser, t: &crate::tabs::Tab, set: Option<u32>, live: bool, active: bool) -> TabRow {
    TabRow {
        set,
        private: false,
        live,
        view: t.view,
        title: t.label(),
        icon: t.icon_page().and_then(|u| b.favicons.get(u)).map(|(view, _)| image_id(&view)),
        fallback: t.fallback_icon(),
        active,
        pinned: t.pinned,
        playing: t.playing_media,
        muted: t.muted,
    }
}

fn account_row(look: &AccountLook) -> AccountRow {
    AccountRow {
        name: look.name.clone(),
        initials: look.initials.clone(),
        color: Some(look.color),
        picture: look.picture.as_ref().map(|(view, _)| image_id(view)),
        update: look.update,
    }
}

impl State {
    /// The layout part, from the old chrome's slots.
    pub(crate) fn new(chrome: &Chrome, ui: &axion_ui::Ui, config: &Config) -> Self {
        let header = chrome.kit_slot(ui, KitSlot::SidebarHeader);
        let layout = &config.layout;
        Self {
            header,
            body: chrome.kit_slot(ui, KitSlot::SidebarBody),
            account_slot: chrome.kit_slot(ui, KitSlot::SidebarAccount),
            open: chrome.sidebar_shown(),
            lights: chrome.kit_bar().sidebar_lights,
            // A floating sidebar lies over the page: over the kit's own pages (the playlist, the
            // start page) it needs a backing of its own, above their content.
            card: chrome
                .kit_bar()
                .sidebar_floating
                .then(|| (ui.frame(chrome.sidebar_node()), layout.sidebar_corner_radius)),
            ..Self::default()
        }
    }
}

/// The id a texture is registered under with the kit's compositor (`Prim::Image`).
pub(crate) fn image_id(view: &wgpu::TextureView) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    view.hash(&mut h);
    h.finish()
}

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &State, window: &WindowView, under_modal: bool) {
    // A full-window modal panel (Settings, Passwords, the tour) lies on the chrome's glass level
    // with its dim: the floating sidebar steps down to it (built before the panel, so the dim and
    // the panel cover it) instead of floating above the scrim.
    let (card_level, header_level) =
        if under_modal { (Level::CHROME, Level::CHROME) } else { (Level::FLOATING, Level::FLOATING_TOP) };
    // The spring the sidebar slides with (read back by `reveal`).
    ui.animated(REVEAL, if s.open { 1.0 } else { 0.0 }, MotionToken::Sidebar);
    // Floating: the card and everything on it draw above the page's kit content (whose glass
    // lies at the chrome level).
    let floating = s.card.is_some();
    if let Some((card, radius)) = s.card {
        ui.element("sidebar-card")
            .at([card.origin.x, card.origin.y])
            .width(card.size.x)
            .height(card.size.y)
            .corner(Corner::Radius(radius))
            .fill(ColorRole::SidebarBackground)
            .layer(card_level);
    }
    if let Some(header) = s.header {
        header_row(ui, s, header, window, floating.then_some(header_level));
    }
    if let Some(body) = s.body {
        let column = ui
            .column("sidebar-body", |ui| {
                ui.scroll_view("list", |ui| body_rows(ui, s))
                    .bottom_fade(ColorRole::SidebarBackground)
                    .grow(1.0);
            })
            .a11y_label(tr("Sidebar"))
            .at([body.origin.x, body.origin.y])
            .width(body.size.x)
            .height(body.size.y);
        if floating {
            column.layer(card_level);
        }
    }
    if let (Some(d), Some(body)) = (s.drag, s.body)
        && let Some(tab) = s.tabs.iter().find(|t| t.view == d.view)
    {
        lifted_row(ui, tab, [d.pos[0] - d.grab[0], d.pos[1] - d.grab[1]], body.size.x);
    }
    if let Some(slot) = s.account_slot {
        // A column, so the row spans the sidebar like the others (its hover fill too).
        let column = ui
            .column("sidebar-account", |ui| account(ui, &s.account))
            .at([slot.origin.x, slot.origin.y])
            .width(slot.size.x)
            .height(slot.size.y)
            .justify(axion_kit::Justify::Center);
        if floating {
            column.layer(card_level);
        }
    }
}

fn header_row(
    ui: &mut Ui<ScreenMsg>,
    s: &State,
    header: Frame,
    window: &WindowView,
    floating: Option<Level>,
) {
    // The buttons fade out as the sidebar slides away (the toolbar's toggle fades in) instead of
    // sliding over the window buttons.
    let mut fade = super::sidebar_chrome_fade(ui, "header-fade", if s.open { 1.0 } else { 0.0 });
    // They show only where they do not lie over the window buttons (pinned in the corner): a
    // sidebar that is mostly out has them clear of the buttons, a faint copy over the buttons
    // would smear them.
    if s.lights {
        let layout = &ui.theme().layout;
        let lights_end = layout.traffic_light_center_x - 0.5 * layout.traffic_light_size
            + 3.0 * layout.traffic_light_size
            + 2.0 * layout.traffic_light_gap
            + layout.traffic_light_margin;
        let span = 2.0 * layout.toolbar_cell_width + 3.0 * layout.capsule_gap;
        let range = ui.theme().theme.motion.sidebar_chrome_clear.max(1e-3);
        let clear = ((header.origin.x + header.size.x - span - lights_end) / range).clamp(0.0, 1.0);
        fade *= clear * clear * (3.0 - 2.0 * clear);
    }
    let gap = ui.theme().layout.capsule_gap;
    let inset = ui.theme().theme.controls.sidebar.selection_inset;
    let row = ui
        .row("sidebar", |ui| {
            ui.spacer();
            if !s.private_window {
                ui.toolbar_button("new-group", Icon::NewTabGroup)
                    .tooltip(tr("New Tab Group"))
                    .opacity(fade)
                    .on_click(ScreenMsg::Sidebar(Msg::NewGroup));
            }
            ui.toolbar_button("toggle", Icon::Sidebar)
                .tooltip(tr("Hide Sidebar"))
                .opacity(fade)
                .on_click(ScreenMsg::Run(Action::ToggleSidebar));
            ui.element("end").width((inset - gap).max(0.0)).height(0.0);
            if s.lights {
                // Pinned to the window's corner (outside the row), last so that they are above
                // the buttons: they stay where they are while the sidebar slides, and the
                // toolbar takes them over once it has gone.
                window_buttons(ui, window, true);
            }
        })
        .at([header.origin.x, header.origin.y])
        .width(header.size.x)
        .height(header.size.y)
        .gap(gap)
        .align(Align::Center)
        // Its buttons' glass shows the sidebar, never the page beside it.
        .backdrop_clip();
    if let Some(level) = floating {
        row.layer(level);
    }
}

/// The tab sets with the shown set's tabs, then Saved.
fn body_rows(ui: &mut Ui<ScreenMsg>, s: &State) {
    let hues = ui.theme().theme.colors.hues;
    let width = s.body.map_or(0.0, |b| b.size.x);
    let tabs = |ui: &mut Ui<ScreenMsg>, rows: &[TabRow]| {
        for tab in rows {
            tab_row(ui, tab, s, width);
        }
    };
    if s.private_window {
        ui.sidebar_section("private", |ui| {
            let name = tr("Private Browsing");
            let spec = SetSpec::new(name)
                .lead(Lead::Glyph(Icon::Hand, hues.purple))
                .current(true)
                .fold(Some((Fold::Private, s.private_expanded)));
            set_row(ui, ("private", 0), spec, width);
            if s.private_expanded {
                tabs(ui, &s.tabs);
            }
        });
    } else {
        ui.sidebar_section("tabs", |ui| {
            if let Some(set) = s.sets.first() {
                let spec = SetSpec::new(&set.name)
                    .lead(Lead::Tinted(set.icon))
                    .current(set.current)
                    .fold(Some((Fold::Normal, set.expanded)));
                let r = set_row(ui, ("set", 0), spec, width);
                set_clicks(ui, r, None);
                if set.expanded {
                    tabs(ui, &set.tabs);
                }
            }
        });
        if s.private_set {
            ui.sidebar_section("private", |ui| {
                let name = tr("Private");
                let spec = SetSpec::new(name)
                    .lead(Lead::Glyph(Icon::Hand, hues.purple))
                    .current(s.private_shown)
                    .fold(Some((Fold::Private, s.private_expanded)));
                let r = set_row(ui, ("private", 0), spec, width);
                if r.clicked() {
                    ui.send(ScreenMsg::Sidebar(Msg::TogglePrivate));
                }
                if let Some(p) = r.context_click() {
                    ui.send(ScreenMsg::Sidebar(Msg::PrivateMenu(p)));
                }
                if s.private_expanded {
                    tabs(ui, &s.private_tabs);
                }
            });
        }
        let groups = &s.sets[s.sets.len().min(1)..];
        if !groups.is_empty() {
            ui.sidebar_section("groups", |ui| {
                for set in groups {
                    let key = ("set", u64::from(set.id.unwrap_or(0)) + 1);
                    let spec = SetSpec::new(&set.name)
                        .lead(Lead::Tinted(set.icon))
                        .current(set.current)
                        .tint(set.color)
                        .fold(Some((set.id.map_or(Fold::Normal, Fold::Group), set.expanded)));
                    let r = set_row(ui, key, spec, width);
                    set_clicks(ui, r, set.id);
                    if set.expanded {
                        tabs(ui, &set.tabs);
                    }
                }
            })
            .header(tr("Tab Groups"));
        }
    }
    ui.sidebar_section("saved", |ui| {
        let entries = [
            (Saved::Bookmarks, ChromeAction::Bookmarks, Icon::BookOpen, hues.blue, tr("Bookmarks")),
            (Saved::ReadingList, ChromeAction::ReadingList, Icon::Glasses, hues.purple, tr("Reading List")),
            (Saved::History, ChromeAction::History, Icon::History, hues.pink, tr("History")),
            (Saved::Playlist, ChromeAction::Playlist, Icon::Playlist, hues.red, tr("Playlist")),
            (Saved::Downloads, ChromeAction::Downloads, Icon::DownloadSimple, hues.orange, tr("Downloads")),
        ];
        for (saved, action, icon, color, name) in entries {
            let selected = s.saved == Some(saved);
            let r =
                item_row(ui, ("saved", saved as u64), Lead::Glyph(icon, color), name, 0.0, selected, false);
            if r.clicked() {
                ui.send(ScreenMsg::Sidebar(Msg::Entry(action)));
            }
        }
        let r = item_row(
            ui,
            ("saved", 9),
            Lead::Glyph(Icon::Key, hues.yellow),
            tr("Passwords"),
            0.0,
            false,
            false,
        );
        if r.clicked() {
            ui.send(ScreenMsg::Sidebar(Msg::Entry(ChromeAction::Passwords)));
        }
        let r = item_row(
            ui,
            ("saved", 10),
            Lead::Glyph(Icon::Gear, hues.green),
            tr("Settings"),
            0.0,
            false,
            false,
        );
        if r.clicked() {
            ui.send(ScreenMsg::Run(Action::OpenSettings));
        }
    })
    .header(tr("Quick Access"));
}

fn set_clicks(ui: &mut Ui<ScreenMsg>, r: axion_kit::Response, set: Option<u32>) {
    if r.clicked() {
        ui.send(ScreenMsg::Sidebar(Msg::ShowSet(set)));
    }
    if r.context_click().is_some() {
        ui.send(ScreenMsg::Sidebar(Msg::SetMenu(set, frame(r.rect))));
    }
}

fn frame(r: axion_kit::Rect) -> Frame {
    Frame::new(r.x, r.y, r.w, r.h)
}

/// What a row starts with.
#[derive(Clone, Copy)]
enum Lead<'a> {
    /// A glyph in a colour (Golden Gate's coloured sidebar icons).
    Glyph(Icon, Color),
    /// A glyph in the label colour (accent on the shown row), like Safari's group rows.
    Tinted(Icon),
    /// A site icon (a globe until it is known).
    Site(Option<u64>, Icon),
    /// The account's avatar.
    Avatar(&'a AccountRow),
}

/// What a set's row shows.
struct SetSpec<'a> {
    lead: Lead<'a>,
    name: &'a str,
    /// The shown set: accent glyph and text on a faint accent wash.
    current: bool,
    /// The colour of the shown row's accent (a tab group's own); `None`: the accent colour.
    tint: Option<Color>,
    /// The set and whether it is unfolded: a chevron folds or unfolds it (on hover, and always
    /// while folded, like Safari's).
    fold: Option<(Fold, bool)>,
}

impl<'a> SetSpec<'a> {
    fn new(name: &'a str) -> Self {
        Self { lead: Lead::Tinted(Icon::TabGroup), name, current: false, tint: None, fold: None }
    }

    fn lead(mut self, lead: Lead<'a>) -> Self {
        self.lead = lead;
        self
    }

    fn tint(mut self, tint: Option<Color>) -> Self {
        self.tint = tint;
        self
    }

    fn current(mut self, current: bool) -> Self {
        self.current = current;
        self
    }

    fn fold(mut self, fold: Option<(Fold, bool)>) -> Self {
        self.fold = fold;
        self
    }
}

/// A set's row: its glyph, name (accent while shown) and its fold chevron; a
/// long name ends in "…" within the row (`width` pt) and shows whole in a tooltip.
fn set_row(
    ui: &mut Ui<ScreenMsg>,
    key: (&'static str, u64),
    set: SetSpec<'_>,
    width: f32,
) -> axion_kit::Response {
    let id = ui.parent_key().child(&key);
    let hovered = row_hovered(ui, id, "fold");
    let fold = set.fold.filter(|&(_, open)| hovered || !open);
    let room = label_room(ui, width, 0.0, usize::from(fold.is_some()));
    let cut = ui.measure_text(set.name, TextRole::Chrome, set.current, None)[0] > room;
    let spec = RowSpec {
        lead: set.lead,
        label: set.name,
        indent: 0.0,
        selected: false,
        emphasized: set.current,
        tooltip: cut,
        accent: set.current,
        tint: set.tint,
        room: Some(room),
    };
    row_with(ui, key, spec, None, |ui| {
        if let Some((which, open)) = fold {
            let (icon, tip) = if open {
                (Icon::ChevronDown, tr("Hide Tabs"))
            } else {
                (Icon::ChevronRight, tr("Show Tabs"))
            };
            glyph_button(ui, "fold", icon, tip, Msg::ToggleFold(which));
        }
    })
}

/// Whether the row `id` shows its hover buttons: the pointer is over it, or on its hover button
/// `button` while that is pressed (a press shows hover on the pressed widget only, so the row
/// loses it; dropping the button then would lose the click with it).
fn row_hovered(ui: &Ui<ScreenMsg>, id: axion_kit::KeyId, button: &str) -> bool {
    let pressed = ui.state(id.child(&"cell").child(&button)).is_some_and(|st| st.is_pressed());
    pressed || ui.state(id).is_some_and(|st| st.is_hovered())
}

/// The room (pt) a row `width` wide leaves its label: less the highlight's inset and padding,
/// the indent, the lead glyph, `trailing` glyphs and the badge, each
/// with the gap before it.
fn label_room(ui: &mut Ui<ScreenMsg>, width: f32, indent: f32, trailing: usize) -> f32 {
    let t = ui.theme().theme.controls.sidebar.clone();
    let glyphs = (1 + trailing) as f32 * (t.icon_tile_size + t.icon_gap);
    (width - 2.0 * (t.selection_inset + t.item_padding) - indent - glyphs).max(0.0)
}

/// A Saved row.
#[allow(clippy::too_many_arguments)]
fn item_row(
    ui: &mut Ui<ScreenMsg>,
    key: (&'static str, u64),
    lead: Lead,
    label: &str,
    indent: f32,
    selected: bool,
    emphasized: bool,
) -> axion_kit::Response {
    let emphasized = emphasized || selected;
    row(
        ui,
        key,
        RowSpec {
            lead,
            label,
            indent,
            selected,
            emphasized,
            tooltip: false,
            accent: false,
            tint: None,
            room: None,
        },
    )
}

/// A tab of the shown set: indented under its set's row, the active one selected (grey, Safari),
/// a close button at the left on hover (in the site icon's place), a speaker while it plays
/// or is muted; the whole title in a tooltip when the row (`width` pt) cuts it.
fn tab_row(ui: &mut Ui<ScreenMsg>, tab: &TabRow, s: &State, width: f32) {
    let tokens = ui.theme().theme.controls.sidebar.clone();
    let speaker = s.audio_indicator && (tab.playing || tab.muted) && tab.live;
    let trailing_icons = usize::from(tab.pinned) + usize::from(speaker);
    let room = label_room(ui, width, tokens.child_indent, trailing_icons);
    let cut = ui.measure_text(&tab.title, TextRole::Chrome, tab.active, None)[0] > room;
    let key = ("tab", tab.view.0 as u64);
    let id = ui.parent_key().child(&key);
    let hovered = row_hovered(ui, id, "close");
    let view = tab.view;
    let spec = RowSpec {
        lead: Lead::Site(tab.icon, tab.fallback),
        label: &tab.title,
        indent: tokens.child_indent,
        selected: tab.active,
        emphasized: tab.active,
        tooltip: cut,
        accent: false,
        tint: None,
        room: Some(room),
    };
    let trailing = |ui: &mut Ui<ScreenMsg>| {
        if tab.pinned {
            glyph(ui, "pin", Icon::PushPin, None);
        }
        if speaker {
            let icon = if tab.muted { Icon::Muted } else { Icon::Volume };
            let tip = if tab.muted { tr("Unmute Tab") } else { tr("Mute Tab") };
            glyph_button(ui, "speaker", icon, tip, Msg::MuteTab(view));
        }
    };
    let dragged = s.drag.is_some_and(|d| d.view == view);
    let close = (hovered && tab.live && !dragged).then_some(Msg::CloseTab(view));
    let parent = ui.parent_key();
    let r = row_with_sense(
        ui,
        key,
        spec,
        close,
        trailing,
        if tab.live { Sense::DRAG } else { Sense::CLICK },
        dragged,
    );
    if let Some(d) = r.drag().filter(|d| d.active) {
        let index = drop_index(ui, s, parent, view, d.pos[1]);
        ui.send(ScreenMsg::Sidebar(Msg::DragTab {
            view,
            start: d.start,
            pos: d.pos,
            origin: [r.rect.x, r.rect.y],
            index,
            released: d.released,
        }));
    } else if r.clicked() {
        let msg = match (tab.live, tab.private) {
            (true, _) => Msg::SelectTab(view),
            (false, true) => Msg::SelectPrivateTab(view),
            (false, false) => Msg::SelectTabIn(tab.set, view),
        };
        ui.send(ScreenMsg::Sidebar(msg));
    }
    if tab.live && r.context_click().is_some() {
        ui.send(ScreenMsg::Sidebar(Msg::TabMenu(view, frame(r.rect))));
    }
    // A middle click closes the tab, as in the tab bar.
    if tab.live && r.middle_click().is_some() {
        ui.send(ScreenMsg::Sidebar(Msg::CloseTab(view)));
    }
}

/// Where tab `view`, dragged to `y` (window pt), would drop among the shown set's other tabs
/// (rows under `parent`, as laid out last).
fn drop_index(ui: &Ui<ScreenMsg>, s: &State, parent: axion_kit::KeyId, view: ViewId, y: f32) -> usize {
    s.tabs
        .iter()
        .filter(|t| t.view != view)
        .filter_map(|t| ui.rect_of(parent.child(&("tab", t.view.0 as u64))))
        .filter(|r| r.y + r.h / 2.0 < y)
        .count()
}

/// The dragged tab's row, lifted off the list: floating glass at `at` (window pt), as wide as
/// the rows' highlight.
fn lifted_row(ui: &mut Ui<ScreenMsg>, tab: &TabRow, at: [f32; 2], width: f32) {
    let tokens = ui.theme().theme.controls.sidebar.clone();
    let height = (tokens.selection_height - tokens.row_gap).max(0.0);
    let inner = (width - 2.0 * tokens.selection_inset).max(0.0);
    let room = label_room(ui, width, 0.0, 0);
    let title = super::tab_bar::ellipsized(ui, &tab.title, TextRole::Chrome, tab.active, room);
    ui.row("sidebar-lifted", |ui| {
        match tab.icon {
            Some(image) => {
                let size = tokens.favicon_size;
                let side = tokens.icon_tile_size;
                let radius = ui.theme().theme.controls.tab_bar.favicon_radius;
                let mut b = ui
                    .element("icon")
                    .width(side)
                    .shrink(0.0)
                    .height(side)
                    .align(Align::Center)
                    .justify(axion_kit::Justify::Center);
                let node = b.node();
                b.ui().with_parent(node, |ui| {
                    let mut img = ui.element("image").width(size).height(size).corner(Corner::Radius(radius));
                    let n = img.node();
                    img.ui().paint(n, PaintOp::Image { id: image, opacity: 1.0 });
                });
            }
            None => glyph(ui, "icon", Icon::Globe, None),
        }
        let label = ui.label(&title).text_role(TextRole::Chrome);
        drop(if tab.active { label.emphasized() } else { label });
    })
    .at([at[0] + tokens.selection_inset, at[1] + 0.5 * tokens.row_gap])
    .width(inner)
    .height(height)
    .padding_x(tokens.item_padding)
    .gap(tokens.icon_gap)
    .align(Align::Center)
    .corner(Corner::Radius(tokens.selection_radius))
    .glass(axion_kit::Level::FLOATING);
}

/// How little of the selection's grey counts as gone.
const SELECT_GONE: f32 = 0.004;

/// The inset (pt, all sides) that makes a selection fill `h` tall show `select` (0 to 1) of
/// itself: scaled from `from` (at 0) to 1 (at 1) about its centre.
fn select_inset(h: f32, select: f32, from: f32) -> f32 {
    let scale = from + (1.0 - from) * select.clamp(0.0, 1.0);
    0.5 * h * (1.0 - scale)
}

/// What a sidebar row shows.
struct RowSpec<'a> {
    lead: Lead<'a>,
    label: &'a str,
    /// Extra room before the content (a set's tabs).
    indent: f32,
    /// The grey selection (Safari's sidebar).
    selected: bool,
    emphasized: bool,
    /// The whole label in a tooltip (tab titles the row cuts).
    tooltip: bool,
    /// The shown set's row: accent glyph and text, a faint accent wash.
    accent: bool,
    /// The colour of that accent (a tab group's own colour); `None`: the accent colour.
    tint: Option<Color>,
    /// The label's room (pt): a longer one is cut with "…" (`None`: clipped at the row's end).
    room: Option<f32>,
}

fn row(ui: &mut Ui<ScreenMsg>, key: (&'static str, u64), spec: RowSpec<'_>) -> axion_kit::Response {
    row_with(ui, key, spec, None, |_| {})
}

/// One sidebar row (spec §3.12): `selection_height` tall, the highlight inset from the sidebar's sides, a hover
/// fill, the grey selection, a glyph or site icon, the label (one line, clipped) and what
/// `trailing` adds at the right. `close`: a close button over the lead (hovered tab rows).
fn row_with(
    ui: &mut Ui<ScreenMsg>,
    key: (&'static str, u64),
    spec: RowSpec<'_>,
    close: Option<Msg>,
    trailing: impl FnOnce(&mut Ui<ScreenMsg>),
) -> axion_kit::Response {
    row_with_sense(ui, key, spec, close, trailing, Sense::CLICK, false)
}

/// [`row_with`] taking `sense` (a tab's row drags); `placeholder`: the row of a tab that is
/// dragged, faint where it was.
fn row_with_sense(
    ui: &mut Ui<ScreenMsg>,
    key: (&'static str, u64),
    spec: RowSpec<'_>,
    close: Option<Msg>,
    trailing: impl FnOnce(&mut Ui<ScreenMsg>),
    sense: Sense,
    placeholder: bool,
) -> axion_kit::Response {
    let tokens = ui.theme().theme.controls.sidebar.clone();
    let colors = ui.theme().theme.colors;
    let height = tokens.medium.height.max(tokens.selection_height);
    let line = ui.theme().text_style(TextRole::Chrome).leading;
    // The accent of the shown set: the app accent, or a tab group's own colour.
    let accent = spec.tint.map_or(Ink::from(ColorRole::Accent), |c| Ink::Rgba(rgba(c)));
    let fill = if spec.accent && !spec.selected { Some(accent.opacity(tokens.current_wash)) } else { None };
    let side = tokens.icon_tile_size;
    let label = match spec.room {
        Some(room) => super::tab_bar::ellipsized(ui, spec.label, TextRole::Chrome, spec.emphasized, room),
        None => spec.label.to_owned(),
    };
    let is_tab = key.0 == "tab";
    let tooltip = spec.tooltip.then(|| spec.label.to_owned());
    let row = ui
        .row(key, |ui| {
            // The grey selection does not travel from row to row: the old one fades out where it
            // is, the new one fades and scales in on its row (`motion.tab_select_*`).
            let (target, token) = if spec.selected {
                (1.0, MotionToken::TabSelectIn)
            } else {
                (0.0, MotionToken::TabSelectOut)
            };
            let select = ui.animated("select", target, token).clamp(0.0, 1.0);
            let select_from = ui.theme().theme.motion.tab_select_scale_from;
            // The indent goes before the highlight: a set's tab rows have the set row's shape,
            // their left edge moved in by the indent.
            if spec.indent > 0.0 {
                ui.element("indent").width(spec.indent).height(0.0).shrink(0.0);
            }
            let mut cell = ui.row("cell", |ui| {
                match (close, spec.lead) {
                    (Some(msg), _) => {
                        glyph_button(ui, "close", Icon::X, tr("Close Tab"), msg);
                    }
                    (None, Lead::Glyph(icon, color)) => glyph(ui, "icon", icon, Some(color)),
                    (None, Lead::Tinted(icon)) => {
                        let ink = if spec.accent { accent } else { Ink::from(ColorRole::Label) };
                        glyph_ink(ui, "icon", icon, ink);
                    }
                    (None, Lead::Site(Some(image), _)) => {
                        let size = tokens.favicon_size;
                        let radius = ui.theme().theme.controls.tab_bar.favicon_radius;
                        // The site icon centred in the glyph column (both ways).
                        let mut b = ui
                            .element("icon")
                            .width(side)
                            .shrink(0.0)
                            .height(side)
                            .align(Align::Center)
                            .justify(axion_kit::Justify::Center);
                        let node = b.node();
                        b.ui().with_parent(node, |ui| {
                            let mut img =
                                ui.element("image").width(size).height(size).corner(Corner::Radius(radius));
                            let n = img.node();
                            img.ui().paint(n, PaintOp::Image { id: image, opacity: 1.0 });
                        });
                    }
                    (None, Lead::Site(None, fallback)) => glyph(ui, "icon", fallback, None),
                    (None, Lead::Avatar(a)) => avatar(ui, a),
                }
                // One line: a long title is cut at the row's end (the kit wraps text).
                ui.row("text", |ui| {
                    let label = ui.label(&label).text_role(TextRole::Chrome);
                    let label = if spec.accent { label.ink(accent) } else { label };
                    drop(if spec.emphasized { label.emphasized() } else { label });
                })
                .grow(1.0)
                .shrink(1.0)
                .min_width(0.0)
                .height(line)
                .clip();
                trailing(ui);
            });
            let node = cell.node();
            if let Some(color) = fill {
                cell.ui().paint(node, PaintOp::Fill { color, inset: 0.0 });
            }
            if select > SELECT_GONE {
                // Fading in it also grows from `tab_select_scale_from` about the row's centre.
                let color = Ink::Rgba(rgba(colors.sidebar_selection)).opacity(select);
                let h = (tokens.selection_height.min(height) - tokens.row_gap).max(0.0);
                let inset = select_inset(h, select, select_from);
                cell.ui().paint(node, PaintOp::Fill { color, inset });
            }
            // Hover: the shine (not on the selection, which has its own fill); the cell takes
            // the hover so the light stays inside its rounded shape.
            if !spec.selected {
                cell = cell.sense(Sense::HOVER).shine(axion_kit::Shine::Own);
            }
            cell.grow(1.0)
                .shrink(1.0)
                .min_width(0.0)
                .height((tokens.selection_height.min(height) - tokens.row_gap).max(0.0))
                .padding_x(tokens.item_padding)
                .gap(tokens.icon_gap)
                .align(Align::Center)
                .corner(Corner::Radius(tokens.selection_radius));
        })
        .height(height)
        .min_width(0.0)
        .padding_x(tokens.selection_inset)
        .align(Align::Center)
        .sense(sense)
        // Keyboard users reach every row with Tab (Space or Return opens it); screen readers
        // read a tab's row as a tab of the list, with its whole title.
        .focusable()
        .role(if is_tab { Role::Tab } else { Role::Button })
        .a11y_label(spec.label);
    let row = if spec.selected || is_tab { row.a11y_selected(spec.selected) } else { row };
    let row = if placeholder { row.opacity(tokens.drag_placeholder_opacity) } else { row };
    match tooltip {
        Some(text) => row.tooltip(&text).response(),
        None => row.response(),
    }
}

/// A glyph in the row's icon column (`color`: Golden Gate's coloured icons, else secondary).
fn glyph(ui: &mut Ui<ScreenMsg>, key: &'static str, icon: Icon, color: Option<Color>) {
    let color = match color {
        Some(c) => Ink::Rgba(rgba(c)),
        None => Ink::from(ColorRole::SecondaryLabel),
    };
    glyph_ink(ui, key, icon, color);
}

/// A glyph in the row's icon column in `color`.
fn glyph_ink(ui: &mut Ui<ScreenMsg>, key: &'static str, icon: Icon, color: Ink) {
    let tokens = ui.theme().theme.controls.sidebar.clone();
    let side = tokens.icon_tile_size;
    let mut b = ui.element(key).width(side).height(side).shrink(0.0);
    let node = b.node();
    b.ui().paint(
        node,
        PaintOp::Icon { icon, weight: Weight::Regular, size: side * tokens.icon_glyph_share, color },
    );
}

/// A small borderless glyph button inside a row (close, speaker).
fn glyph_button(ui: &mut Ui<ScreenMsg>, key: &'static str, icon: Icon, tip: &str, msg: Msg) {
    let tokens = ui.theme().theme.controls.sidebar.clone();
    let side = tokens.icon_tile_size;
    let mut b = ui
        .element(key)
        .width(side)
        .height(side)
        .shrink(0.0)
        .sense(Sense::CLICK)
        .circle()
        .tooltip(tip)
        .on_click(ScreenMsg::Sidebar(msg));
    let node = b.node();
    let color = Ink::from(ColorRole::SecondaryLabel);
    b.ui().paint(
        node,
        PaintOp::Icon { icon, weight: Weight::Bold, size: side * tokens.icon_glyph_share * 0.8, color },
    );
}

/// The account row: the avatar (picture, or initials on the account's colour, with a dot while
/// an update waits), the name, and the up-down chevron of a menu.
fn account(ui: &mut Ui<ScreenMsg>, a: &AccountRow) {
    let spec = RowSpec {
        lead: Lead::Avatar(a),
        label: &a.name,
        indent: 0.0,
        selected: false,
        emphasized: true,
        tooltip: false,
        accent: false,
        tint: None,
        room: None,
    };
    let r = row_with(ui, ("row", 0), spec, None, |ui| glyph(ui, "chevron", Icon::CaretUpDown, None));
    if r.clicked() {
        ui.send(ScreenMsg::Sidebar(Msg::Entry(ChromeAction::Account)));
    }
}

/// The account's avatar in a row's icon column.
fn avatar(ui: &mut Ui<ScreenMsg>, a: &AccountRow) {
    let tokens = ui.theme().theme.controls.sidebar.clone();
    let colors = ui.theme().theme.colors;
    let size = tokens.avatar_size;
    let badge = tokens.badge_size;
    let mut b = ui.element("avatar").width(size).shrink(0.0).height(size).circle();
    let node = b.node();
    let ui = b.ui();
    match a.picture {
        Some(id) => ui.paint(node, PaintOp::Image { id, opacity: 1.0 }),
        None => {
            let fill = a.color.map_or(Ink::from(ColorRole::Accent), |c| Ink::Rgba(rgba(c)));
            ui.paint(node, PaintOp::Fill { color: fill, inset: 0.0 });
            ui.with_parent(node, |ui| {
                ui.row("initials", |ui| {
                    ui.label(&a.initials)
                        .text_role(TextRole::Subheadline)
                        .emphasized()
                        .color(ColorRole::OnAccent);
                })
                .width(size)
                .height(size)
                .align(Align::Center)
                .justify(axion_kit::Justify::Center);
            });
        }
    }
    if a.update {
        // A red dot at the avatar's top right corner.
        ui.with_parent(node, |ui| {
            let mut dot = ui.element("update").width(badge).height(badge).at([size - badge, 0.0]).circle();
            let n = dot.node();
            dot.ui().paint(n, PaintOp::Fill { color: Ink::Rgba(rgba(colors.hues.red)), inset: 0.0 });
        });
    }
}

/// The sidebar's spring as of the last kit frame (0 hidden, 1 in place), if it was built.
pub(crate) fn reveal(ui: &Ui<ScreenMsg>) -> Option<f32> {
    ui.state(Ui::<ScreenMsg>::key_for(REVEAL)).map(|s| s.value.value())
}

/// The account row's rectangle (pt) as laid out, if shown.
pub(crate) fn account_rect(ui: &Ui<ScreenMsg>) -> Option<Frame> {
    let key = Ui::<ScreenMsg>::key_for(ACCOUNT_ROW);
    ui.key_path(key)?;
    ui.rect_of(key).map(frame)
}

/// Registers the site icons and the account picture the sidebar shows with the kit's
/// compositor (images are drawn by id); drops the ones it no longer shows. Returns whether
/// any changed (the next frame redraws).
pub(crate) fn register_images(b: &mut Browser) -> bool {
    let mut wanted: Vec<(u64, wgpu::TextureView)> = Vec::new();
    let (private_shown, _, _) = b.chrome.private_state();
    let tabs = b.group(private_shown);
    let normal = b.group(false);
    let sets = std::iter::once(None).chain(normal.groups().iter().map(|g| Some(g.id)));
    let others = sets.filter(|_| !private_shown && !b.private_window).flat_map(|set| normal.set_tabs(set));
    for t in tabs.all().iter().chain(others) {
        if let Some((view, _)) = t.icon_page().and_then(|u| b.favicons.get(u)) {
            wanted.push((image_id(&view), view));
        }
    }
    if let Some((view, _)) = &b.chrome.account_look().picture {
        wanted.push((image_id(view), view.clone()));
    }
    let ids: HashSet<u64> = wanted.iter().map(|(id, _)| *id).collect();
    let mut changed = false;
    for (id, view) in wanted {
        if b.sidebar_images.insert(id) {
            let srgb = view.texture().format().is_srgb();
            b.kit.set_image(id, view, srgb);
            changed = true;
        }
    }
    let gone: Vec<u64> = b.sidebar_images.difference(&ids).copied().collect();
    for id in gone {
        b.sidebar_images.remove(&id);
        b.kit.remove_image(id);
        changed = true;
    }
    changed
}

impl Browser {
    /// New Private Tab: the homepage in a new tab of the window's private set (created with the
    /// tab), shown and selected. In a private window it is an ordinary new tab.
    pub(crate) fn new_private_tab(&mut self) {
        if self.private_locked() {
            self.show_unlock_alert();
            return;
        }
        let home = self.config.general.effective_homepage().to_owned();
        self.open_private_tab(&home);
        if let Some(view) = self.group(true).all().last().map(|t| t.view) {
            self.sidebar_message(Msg::SelectPrivateTab(view));
            self.edit_address();
        }
    }

    pub(super) fn sidebar_message(&mut self, msg: Msg) {
        match msg {
            Msg::ShowSet(set) => self.show_tab_set(set),
            // Already inside the private set: its row does nothing (another set's row leaves it).
            Msg::TogglePrivate if self.private_mode => {}
            Msg::TogglePrivate | Msg::SelectPrivateTab(_) if self.is_locked() => self.show_unlock_alert(),
            Msg::TogglePrivate => self.toggle_private_mode(),
            Msg::SelectPrivateTab(view) => {
                if !self.private_mode {
                    self.toggle_private_mode();
                }
                self.show_view(view);
            }
            Msg::SelectTab(view) => self.show_view(view),
            Msg::SelectTabIn(set, view) => self.show_tab_set_with(set, Some(view)),
            Msg::ToggleFold(fold) => self.toggle_fold(fold),
            Msg::CloseTab(view) => self.close_tab_in(self.private_mode, view),
            Msg::DragTab { view, start, pos, origin, index, released } => {
                self.sidebar_tab_drag(view, start.into(), pos.into(), origin.into(), index, released);
            }
            Msg::MuteTab(view) => {
                if let Some(muted) = self.tabs.all().iter().find(|t| t.view == view).map(|t| !t.muted) {
                    self.set_tab_muted(view, muted);
                }
            }
            Msg::TabMenu(view, anchor) => self.open_sidebar_tab_menu(view, anchor),
            Msg::PrivateMenu(p) => {
                self.open_registry_menu(
                    crate::context_registry::Target::PrivateSet,
                    glam::Vec2::new(p[0], p[1]),
                );
            }
            Msg::SetMenu(None, anchor) => self.open_group_menu(false, anchor),
            Msg::SetMenu(Some(id), anchor) => self.open_tab_group_menu_at(id, anchor, true),
            Msg::NewGroup => self.open_group_sheet(crate::group_sheet::GroupSheetPurpose::New(None)),
            Msg::Entry(action) => {
                let events = vec![axion_ui::UiEvent::Clicked {
                    action: action.id(),
                    node: self.chrome.sidebar_node(),
                }];
                self.handle_ui_events(events);
            }
        }
    }

    /// A tab of the sidebar's list is dragged (or let go): it reorders within the shown set.
    fn sidebar_tab_drag(
        &mut self,
        view: ViewId,
        start: glam::Vec2,
        pos: glam::Vec2,
        origin: glam::Vec2,
        index: usize,
        released: bool,
    ) {
        if self.bar_drag_out == Some(view) {
            // The drag was cancelled (Escape): the release is not a drop.
            if released {
                self.bar_drag_out = None;
            }
            return;
        }
        if self.is_locked() {
            self.sidebar_drag = None;
            return;
        }
        let grab = self.sidebar_drag.filter(|d| d.view == view).map_or(start - origin, |d| d.grab.into());
        let drag = Dragging { view, start: start.into(), pos: pos.into(), grab: grab.into() };
        if !released {
            if self.sidebar_drag.is_none() {
                tracing::debug!(?view, "tab drag started (sidebar)");
            }
            self.sidebar_drag = Some(drag);
            return;
        }
        self.sidebar_drag = None;
        self.tabs_changed = true;
        if let Some(from) = self.tabs.index_of(view)
            && self.tabs.move_tab(from, index)
        {
            tracing::info!(from, to = index, "tab moved (sidebar)");
        }
    }

    /// Folds or unfolds a set's tab list (kept in the session, the private set's for the window).
    pub(in crate::browser) fn toggle_fold(&mut self, fold: Fold) {
        match fold {
            Fold::Normal => {
                let tabs = self.group_mut(false);
                tabs.ungrouped_collapsed = !tabs.ungrouped_collapsed;
            }
            Fold::Private => {
                let tabs = self.group_mut(true);
                tabs.ungrouped_collapsed = !tabs.ungrouped_collapsed;
            }
            Fold::Group(id) => {
                if let Some(g) = self.group_mut(false).group_mut(id) {
                    g.collapsed = !g.collapsed;
                }
            }
        }
        self.tabs_changed = true;
    }

    /// After a kit frame: the sidebar's spring moves the old layout (and the pages, as on a
    /// window resize), the account menu's anchor follows its row, and the images it shows
    /// are registered. Returns whether the old UI was laid out again.
    pub(super) fn sidebar_after_kit(&mut self) -> bool {
        self.chrome.sync_sidebar_background(&mut self.ui, &self.config);
        if let Some(rect) = account_rect(self.kit.ui()) {
            self.chrome.set_account_frame(rect);
        }
        if register_images(self) {
            self.idle_redraw_at = None;
        }
        let Some(k) = reveal(self.kit.ui()) else { return false };
        if !self.chrome.set_sidebar_reveal(k) {
            return false;
        }
        self.update_layout();
        true
    }

    /// Scrolls the sidebar's list by `dy` pt (capture aid; wheels scroll it in the kit).
    pub(in crate::browser) fn scroll_sidebar_by(&mut self, dy: f32) {
        self.kit.scroll(Some(glam::Vec2::new(0.0, -dy)));
    }
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Scheme};
    use axion_kit::controls::window_buttons::WindowButtonColors;
    use axion_kit::{FrameInfo, KitTheme};
    use glam::Vec2;

    use super::*;

    fn tab(view: u64, title: &str, active: bool) -> TabRow {
        TabRow {
            set: None,
            private: false,
            live: true,
            view: ViewId(view as _),
            title: title.into(),
            icon: None,
            fallback: Icon::Globe,
            active,
            pinned: false,
            playing: false,
            muted: false,
        }
    }

    fn state(width: f32, tabs: usize, groups: usize) -> State {
        let rows: Vec<TabRow> = (0..tabs).map(|i| tab(i as u64 + 1, "(100) YouTube", i == 0)).collect();
        let mut sets = vec![SetRow {
            id: None,
            name: format!("{tabs} Tabs"),
            color: None,
            icon: Icon::TabOverview,
            current: true,
            expanded: true,
            tabs: rows.clone(),
        }];
        for g in 0..groups {
            let id = g as u32 + 1;
            sets.push(SetRow {
                id: Some(id),
                name: format!("Group {g}"),
                color: Some(Color::rgb(0x34C759)),
                icon: Icon::TabGroup,
                current: false,
                expanded: g == 0,
                tabs: vec![
                    TabRow { set: Some(id), live: false, ..tab(100 + 2 * g as u64, "A tab", false) },
                    TabRow { set: Some(id), live: false, ..tab(101 + 2 * g as u64, "B tab", false) },
                ],
            });
        }
        State {
            header: Some(Frame::new(0.0, 0.0, width, 60.0)),
            body: Some(Frame::new(0.0, 60.0, width, 600.0)),
            account_slot: Some(Frame::new(0.0, 700.0, width, 52.0)),
            open: true,
            lights: true,
            sets,
            tabs: rows,
            account: AccountRow { name: "Henrik".into(), initials: "H".into(), ..AccountRow::default() },
            ..State::default()
        }
    }

    fn build(s: &State, scheme: Scheme) -> Ui<ScreenMsg> {
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&Config::default(), scheme));
        let window = WindowView {
            size: Vec2::new(1000.0, 760.0),
            fullscreen: false,
            button_colors: WindowButtonColors::from_config(&Config::default().window),
        };
        let info = FrameInfo { viewport: [1000.0, 760.0], scale: 1.0, time: 0.0 };
        ui.frame(info, |ui| view(ui, s, &window, false));
        ui.frame(FrameInfo { time: 0.1, ..info }, |ui| view(ui, s, &window, false));
        ui
    }

    fn rect(ui: &Ui<ScreenMsg>, path: &str) -> axion_kit::Rect {
        ui.rect_of(Ui::<ScreenMsg>::key_for(path)).unwrap_or_else(|| panic!("{path} laid out"))
    }

    /// The rows' highlight cells (path, rect) in the body, top to bottom.
    fn cells(ui: &Ui<ScreenMsg>) -> Vec<(String, axion_kit::Rect)> {
        let mut cells: Vec<_> = ui
            .key_paths()
            .into_iter()
            .filter(|p| p.starts_with("sidebar-body/") && p.ends_with("/cell"))
            .map(|p| {
                let r = rect(ui, &p);
                (p, r)
            })
            .collect();
        cells.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
        cells
    }

    /// Every row's highlight is inset equally from both sides of the sidebar (a set's tab rows
    /// start one indent further in: the same shape, moved), as tall as the others, a row pitch
    /// apart with a gap between neighbouring fills; the glyph columns of set, tab and Saved rows
    /// line up (tabs one indent in), under the section headers' text.
    #[test]
    fn rows_are_inset_equally_and_line_up() {
        let t = Config::default().controls.sidebar;
        for (width, tabs, groups) in [(272.0, 1, 0), (272.0, 12, 2), (240.0, 3, 1), (320.0, 1, 3)] {
            for scheme in [Scheme::Dark, Scheme::Light] {
                let ui = build(&state(width, tabs, groups), scheme);
                let case = format!("{width} pt, {tabs} tabs, {groups} groups, {scheme:?}");
                let cells = cells(&ui);
                assert!(cells.len() > tabs + 6, "{case}: {}", cells.len());
                let indent_of = |path: &str| if path.contains("/tab-") { t.child_indent } else { 0.0 };
                for (path, c) in &cells {
                    let offset = c.x - t.selection_inset;
                    assert_eq!(offset, indent_of(path), "{case}: {path} left inset");
                    assert_eq!(width - (c.x + c.w), t.selection_inset, "{case}: {path} right inset");
                    assert_eq!(c.h, t.selection_height - t.row_gap, "{case}: {path} height");
                }
                for pair in cells.windows(2) {
                    let ((a, ra), (b, rb)) = (&pair[0], &pair[1]);
                    let gap = rb.y - (ra.y + ra.h);
                    assert!(gap >= t.row_gap - 0.01, "{case}: {a} and {b} touch ({gap})");
                }
                let set_icon = rect(&ui, "sidebar-body/list/viewport/content/tabs/set-0/cell/icon");
                for (path, _) in &cells {
                    let icon = rect(&ui, &format!("{path}/icon"));
                    let cell = rect(&ui, path);
                    let set_cell = rect(&ui, "sidebar-body/list/viewport/content/tabs/set-0/cell");
                    assert_eq!(
                        icon.x - cell.x,
                        set_icon.x - set_cell.x,
                        "{case}: {path} padding as the set's"
                    );
                    assert_eq!(icon.x, set_icon.x + indent_of(path), "{case}: {path} icon column");
                    let text = rect(&ui, &format!("{path}/text"));
                    assert_eq!(text.x, icon.x + icon.w + t.icon_gap, "{case}: {path} text column");
                    assert!(text.x + text.w <= width - t.selection_inset, "{case}: {path} text inside");
                }
                let header = rect(&ui, "sidebar-body/list/viewport/content/saved/header/label#1");
                assert_eq!(header.x, set_icon.x, "{case}: section headers over the glyph column");
            }
        }
    }

    /// Every set row folds: the chevron shows on a folded row without hovering (Safari's) and is
    /// hidden on an unfolded one until it is hovered; the private row has one too.
    #[test]
    fn every_set_row_has_a_fold_chevron_while_folded() {
        let folds = |ui: &Ui<ScreenMsg>| -> Vec<String> {
            let mut v: Vec<String> = ui.key_paths().into_iter().filter(|p| p.ends_with("/fold")).collect();
            v.sort();
            v
        };
        let mut s = state(272.0, 2, 1);
        s.private_set = true;
        s.private_expanded = true;
        assert!(folds(&build(&s, Scheme::Light)).is_empty(), "unfolded rows show no chevron at rest");
        s.sets[0].expanded = false;
        s.sets[1].expanded = false;
        s.private_expanded = false;
        let ui = build(&s, Scheme::Light);
        let folds = folds(&ui);
        assert_eq!(folds.len(), 3, "{folds:?}");
        assert!(folds.iter().any(|p| p.contains("/private-0/")), "{folds:?}");
        // The chevron sits at the row's right end.
        let cell = rect(&ui, "sidebar-body/list/viewport/content/tabs/set-0/cell");
        let chevron = rect(&ui, folds.iter().find(|p| p.contains("/tabs/set-0/")).expect("normal set's"));
        assert!(chevron.x > cell.x + cell.w / 2.0 && chevron.x + chevron.w <= cell.x + cell.w);
        // A folded set lists no tabs.
        assert!(!ui.key_paths().iter().any(|p| p.contains("/tab-1/")));
    }

    /// A real click (hover, press, release, each in its own frame as the browser feeds them) at
    /// the centre of `path`; returns the messages of every frame.
    fn click(ui: &mut Ui<ScreenMsg>, s: &State, path: &str, t0: f32) -> Vec<ScreenMsg> {
        use axion_kit::{InputEvent, PointerButton};
        let window = WindowView {
            size: Vec2::new(1000.0, 760.0),
            fullscreen: false,
            button_colors: WindowButtonColors::from_config(&Config::default().window),
        };
        let info = |t: f32| FrameInfo { viewport: [1000.0, 760.0], scale: 1.0, time: t };
        let mut out = Vec::new();
        let mut frame = |ui: &mut Ui<ScreenMsg>, t: f32| {
            ui.frame(info(t), |ui| view(ui, s, &window, false));
            out.extend(ui.drain_messages());
        };
        // The pointer comes in over the row first (its hover buttons appear).
        let row = path.rsplit_once("/cell").map_or(path, |(row, _)| row);
        let r = rect(ui, row);
        ui.push_input(InputEvent::PointerMoved([r.x + 4.0, r.y + r.h / 2.0]));
        frame(ui, t0);
        frame(ui, t0 + 0.05);
        let r = rect(ui, path);
        let p = [r.x + r.w / 2.0, r.y + r.h / 2.0];
        ui.push_input(InputEvent::PointerMoved(p));
        frame(ui, t0 + 0.1);
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        frame(ui, t0 + 0.15);
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        frame(ui, t0 + 0.2);
        frame(ui, t0 + 0.25);
        out
    }

    /// The close button a tab row shows on hover and the fold chevrons of the set rows (folded
    /// and unfolded, the private one too) take a click: the press must not take the row's hover
    /// (and with it the button) away before the release.
    #[test]
    fn hover_buttons_of_the_rows_take_clicks() {
        let mut s = state(272.0, 3, 1);
        s.private_set = true;
        s.private_expanded = true;
        let mut ui = build(&s, Scheme::Light);
        let tabs = "sidebar-body/list/viewport/content/tabs";
        let msgs = click(&mut ui, &s, &format!("{tabs}/tab-2/cell/close"), 1.0);
        assert!(msgs.contains(&ScreenMsg::Sidebar(Msg::CloseTab(ViewId(2)))), "{msgs:?}");
        assert!(!msgs.iter().any(|m| matches!(m, ScreenMsg::Sidebar(Msg::SelectTab(_)))), "{msgs:?}");
        // Unfolded set rows: the chevron shows on hover.
        let msgs = click(&mut ui, &s, &format!("{tabs}/set-0/cell/fold"), 2.0);
        assert!(msgs.contains(&ScreenMsg::Sidebar(Msg::ToggleFold(Fold::Normal))), "{msgs:?}");
        assert!(!msgs.iter().any(|m| matches!(m, ScreenMsg::Sidebar(Msg::ShowSet(_)))), "{msgs:?}");
        let groups = "sidebar-body/list/viewport/content/groups";
        let msgs = click(&mut ui, &s, &format!("{groups}/set-2/cell/fold"), 3.0);
        assert!(msgs.contains(&ScreenMsg::Sidebar(Msg::ToggleFold(Fold::Group(1)))), "{msgs:?}");
        let msgs = click(&mut ui, &s, "sidebar-body/list/viewport/content/private/private-0/cell/fold", 4.0);
        assert!(msgs.contains(&ScreenMsg::Sidebar(Msg::ToggleFold(Fold::Private))), "{msgs:?}");
        // Folded rows: the chevron is always there.
        s.sets[0].expanded = false;
        s.sets[0].tabs.clear();
        let mut ui = build(&s, Scheme::Dark);
        let msgs = click(&mut ui, &s, &format!("{tabs}/set-0/cell/fold"), 5.0);
        assert!(msgs.contains(&ScreenMsg::Sidebar(Msg::ToggleFold(Fold::Normal))), "{msgs:?}");
    }

    /// "Private" sits right under the normal tabs (not among the tab groups), with the default set
    /// shown or while private tabs are shown; a shown tab group hides it.
    #[test]
    fn private_section_follows_the_shown_set() {
        assert!(private_section_visible(true, false));
        assert!(private_section_visible(false, true));
        assert!(!private_section_visible(false, false));
        let mut s = state(272.0, 2, 2);
        s.private_set = true;
        s.private_expanded = true;
        let ui = build(&s, Scheme::Light);
        let tabs = rect(&ui, "sidebar-body/list/viewport/content/tabs/set-0");
        let private = rect(&ui, "sidebar-body/list/viewport/content/private/private-0");
        let group = rect(&ui, "sidebar-body/list/viewport/content/groups/set-2");
        assert!(tabs.y < private.y && private.y < group.y, "{tabs:?} {private:?} {group:?}");
        s.private_set = false;
        let ui = build(&s, Scheme::Light);
        assert!(!ui.key_paths().iter().any(|p| p.contains("/private-0")));
    }

    /// The window buttons sit where the toolbar has them with the sidebar closed
    /// (`layout.traffic_light_center_x`); the header's buttons end at the rows' inset.
    #[test]
    fn header_keeps_the_window_buttons_in_place() {
        let config = Config::default();
        let l = &config.layout;
        let ui = build(&state(272.0, 1, 0), Scheme::Dark);
        let lights = rect(&ui, "sidebar/lights");
        assert_eq!(lights.x, l.traffic_light_center_x - l.traffic_light_size / 2.0);
        assert_eq!(lights.y + lights.h / 2.0, l.traffic_light_center_y);
        let toggle = rect(&ui, "sidebar/toggle");
        assert_eq!(272.0 - (toggle.x + toggle.w), config.controls.sidebar.selection_inset);
        assert_eq!(toggle.y + toggle.h / 2.0, 30.0, "centred in the header");
    }

    /// The account row spans the sidebar like the other rows.
    #[test]
    fn account_row_spans_the_sidebar() {
        let t = Config::default().controls.sidebar;
        let ui = build(&state(272.0, 1, 0), Scheme::Light);
        let cell = rect(&ui, "sidebar-account/row-0/cell");
        assert_eq!((cell.x, cell.w), (t.selection_inset, 272.0 - 2.0 * t.selection_inset));
        let slot = rect(&ui, "sidebar-account");
        assert_eq!(cell.y + cell.h / 2.0, slot.y + slot.h / 2.0, "centred in its slot");
    }

    /// A click on the account row (the footer switcher) sends the account entry.
    #[test]
    fn a_click_on_the_account_row_sends_the_account_action() {
        let s = state(272.0, 1, 0);
        let mut ui = build(&s, Scheme::Light);
        let window = WindowView {
            size: Vec2::new(1000.0, 760.0),
            fullscreen: false,
            button_colors: WindowButtonColors::from_config(&Config::default().window),
        };
        let c = rect(&ui, "sidebar-account/row-0").center();
        for (pressed, time) in [(true, 0.2), (false, 0.3)] {
            ui.push_input(axion_kit::InputEvent::PointerMoved(c));
            ui.push_input(axion_kit::InputEvent::PointerButton {
                button: axion_kit::PointerButton::Primary,
                pressed,
            });
            let info = FrameInfo { viewport: [1000.0, 760.0], scale: 1.0, time };
            ui.frame(info, |ui| view(ui, &s, &window, false));
        }
        assert!(
            ui.drain_messages().any(|m| matches!(m, ScreenMsg::Sidebar(Msg::Entry(ChromeAction::Account))))
        );
    }

    /// The floating sidebar's card lies on the floating glass level; under a full-window modal
    /// panel (Settings, Passwords, the tour: chrome level, with their scrim) it steps down to the
    /// chrome level so the scrim covers it.
    #[test]
    fn the_floating_card_steps_below_a_modal_panels_scrim() {
        let mut s = state(272.0, 2, 0);
        s.card = Some((Frame::new(10.0, 10.0, 272.0, 700.0), 26.0));
        let window = WindowView {
            size: Vec2::new(1000.0, 760.0),
            fullscreen: false,
            button_colors: WindowButtonColors::from_config(&Config::default().window),
        };
        let levels = |under_modal: bool| {
            let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Dark));
            let info = FrameInfo { viewport: [1000.0, 760.0], scale: 1.0, time: 0.0 };
            for t in 0..2 {
                ui.frame(FrameInfo { time: 0.1 * t as f32, ..info }, |ui| view(ui, &s, &window, under_modal));
            }
            let card = rect(&ui, "sidebar-card");
            let list = ui.draw_list();
            let on = |l: Level| {
                list.layer(l).prims.iter().any(|p| match p {
                    axion_kit::Prim::Rect { rect, .. } => (rect.w - card.w).abs() < 1.0,
                    _ => false,
                })
            };
            (on(Level::FLOATING), on(Level::CHROME))
        };
        assert_eq!(levels(false), (true, false), "floating above the chrome");
        assert_eq!(levels(true), (false, true), "under the modal panel's scrim");
    }

    /// Site icons are centred in the glyph column; long titles end in "…" inside the row.
    #[test]
    fn site_icons_centre_and_long_titles_are_cut() {
        let mut s = state(272.0, 2, 0);
        let long = "A very long page title that never fits into the sidebar row at all";
        s.sets[0].tabs[0].icon = Some(7);
        s.sets[0].tabs[1].title = long.into();
        let ui = build(&s, Scheme::Dark);
        let tabs = "sidebar-body/list/viewport/content/tabs";
        let tile = rect(&ui, &format!("{tabs}/tab-1/cell/icon"));
        let image = rect(&ui, &format!("{tabs}/tab-1/cell/icon/image"));
        assert_eq!(image.center(), tile.center());
        let text = rect(&ui, &format!("{tabs}/tab-2/cell/text"));
        let label = rect(&ui, &format!("{tabs}/tab-2/cell/text/label#1"));
        assert!(label.w <= text.w + 0.5, "the cut title fits: {label:?} in {text:?}");
        assert!(label.w > text.w - 20.0, "and uses the room: {label:?} in {text:?}");
    }
}

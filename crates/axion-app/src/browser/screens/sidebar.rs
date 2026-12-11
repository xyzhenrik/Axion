//! The sidebar (E3, spec §3.12/§4.4, safari-chrome.md §7): Golden Gate's edge-to-edge pane,
//! drawn by the kit in the slots of the old sidebar plane (`Chrome::kit_slot`):
//!
//! - **Header** (`KitSlot::SidebarHeader`): the window buttons (custom decorations), then New
//!   Tab Group and the sidebar toggle at the right end.
//! - **Body** (`KitSlot::SidebarBody`, gone while a list panel fills it): the tab sets, like
//!   Safari's: "N Tabs" (the tabs outside every group) and, under "Tab Groups", each group
//!   (decision 4: a set of its own). The shown set's tabs are listed under its row, indented;
//!   a click on another set's row shows that set. Under "Saved": Bookmarks, Reading List,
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
    Align, ColorRole, Corner, Icon, Ink, MotionToken, PaintOp, Sense, TextRole, Ui, Weight, rgba,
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
    /// Shows the window's private tabs (or the normal ones again).
    TogglePrivate,
    SelectTab(ViewId),
    CloseTab(ViewId),
    MuteTab(ViewId),
    /// A right click on a tab's row (its rectangle, logical px).
    TabMenu(ViewId, Frame),
    /// A right click on a set's row: `None` "N Tabs", else a group's.
    SetMenu(Option<u32>, Frame),
    NewGroup,
    /// One of the Saved rows, the account row: what the old chrome's button did.
    Entry(ChromeAction),
}

/// A tab set's row.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SetRow {
    /// `None`: the tabs outside every group.
    pub id: Option<u32>,
    pub name: String,
    pub color: Option<Color>,
    pub count: usize,
    pub current: bool,
}

/// A tab's row (the shown set's tabs).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TabRow {
    pub view: ViewId,
    pub title: String,
    /// The site icon's image id (see [`register_images`]).
    pub icon: Option<u64>,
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
    /// Room before the window buttons (see `toolbar::State::lights_lead`).
    pub lights_lead: f32,
    /// A private window: only its private tabs, no groups.
    pub private_window: bool,
    /// The groups' rows (and the tabs outside every group first).
    pub sets: Vec<SetRow>,
    /// The window's private tabs as a set of their own (`Some(count)`), while it has some.
    pub private_set: Option<usize>,
    /// Private tabs are shown.
    pub private_shown: bool,
    /// Private tabs are locked away (their titles are not listed).
    pub private_locked: bool,
    /// The shown set's tabs.
    pub tabs: Vec<TabRow>,
    pub audio_indicator: bool,
    pub saved: Option<Saved>,
    pub account: AccountRow,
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
    if !b.private_window {
        let shown = normal.current_set().filter(|_| !private_shown);
        let count = |set: Option<u32>| normal.set_tabs(set).len();
        s.sets.push(SetRow {
            id: None,
            name: tr_n("{n} Tab", "{n} Tabs", count(None)),
            color: None,
            count: count(None),
            current: !private_shown && shown.is_none(),
        });
        for g in normal.groups() {
            s.sets.push(SetRow {
                id: Some(g.id),
                name: crate::chrome::group_title(g),
                color: Some(g.color.color()),
                count: count(Some(g.id)),
                current: shown == Some(g.id),
            });
        }
        s.private_set = (!private.is_empty() || private_shown).then_some(private.len());
    }
    let shown_tabs = if private_shown { private } else { normal };
    let playlist = b.chrome.playlist_page_shown();
    if !(private_shown && private_locked) {
        s.tabs = shown_tabs
            .all()
            .iter()
            .enumerate()
            .map(|(i, t)| TabRow {
                view: t.view,
                title: t.label(),
                icon: b.favicons.get(&t.url).map(|(view, _)| image_id(&view)),
                active: i == shown_tabs.active_index() && !playlist,
                pinned: t.pinned,
                playing: t.playing_media,
                muted: t.muted,
            })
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
    s.account = account_row(b.chrome.account_look());
    s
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
        let first_left = layout.traffic_light_center_x - layout.traffic_light_size / 2.0;
        Self {
            header,
            body: chrome.kit_slot(ui, KitSlot::SidebarBody),
            account_slot: chrome.kit_slot(ui, KitSlot::SidebarAccount),
            open: chrome.sidebar_shown(),
            lights: chrome.kit_bar().sidebar_lights,
            lights_lead: header.map_or(0.0, |h| (first_left - h.origin.x).max(0.0)),
            ..Self::default()
        }
    }
}

/// The id a texture is registered under with the kit's compositor (`Prim::Image`).
fn image_id(view: &wgpu::TextureView) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    view.hash(&mut h);
    h.finish()
}

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &State, window: &WindowView) {
    // The spring the sidebar slides with (read back by `reveal`).
    ui.animated(REVEAL, if s.open { 1.0 } else { 0.0 }, MotionToken::Layout);
    if let Some(header) = s.header {
        header_row(ui, s, header, window);
    }
    if let Some(body) = s.body {
        ui.column("sidebar-body", |ui| {
            ui.scroll_view("list", |ui| body_rows(ui, s)).grow(1.0);
        })
        .at([body.origin.x, body.origin.y])
        .width(body.size.x)
        .height(body.size.y);
    }
    if let Some(slot) = s.account_slot {
        ui.row("sidebar-account", |ui| account(ui, &s.account))
            .at([slot.origin.x, slot.origin.y])
            .width(slot.size.x)
            .height(slot.size.y)
            .align(Align::Center);
    }
}

fn header_row(ui: &mut Ui<ScreenMsg>, s: &State, header: Frame, window: &WindowView) {
    let gap = ui.theme().layout.capsule_gap;
    let inset = ui.theme().theme.controls.sidebar.selection_inset;
    ui.row("sidebar", |ui| {
        if s.lights {
            if s.lights_lead > 0.0 {
                ui.element("lights-lead").width(s.lights_lead).height(0.0);
            }
            window_buttons(ui, window);
        }
        ui.spacer();
        if !s.private_window {
            ui.toolbar_button("new-group", Icon::Plus)
                .tooltip(tr("New Tab Group"))
                .on_click(ScreenMsg::Sidebar(Msg::NewGroup));
        }
        ui.toolbar_button("toggle", Icon::Sidebar)
            .tooltip(tr("Hide Sidebar"))
            .on_click(ScreenMsg::Run(Action::ToggleSidebar));
        ui.element("end").width((inset - gap).max(0.0)).height(0.0);
    })
    .at([header.origin.x, header.origin.y])
    .width(header.size.x)
    .height(header.size.y)
    .gap(gap)
    .align(Align::Center);
}

/// The tab sets with the shown set's tabs, then Saved.
fn body_rows(ui: &mut Ui<ScreenMsg>, s: &State) {
    let hues = ui.theme().theme.colors.hues;
    let label = ui.theme().theme.colors.secondary_label;
    let accent = ui.theme().theme.accent;
    let width = s.body.map_or(0.0, |b| b.size.x);
    let tabs = |ui: &mut Ui<ScreenMsg>| {
        for tab in &s.tabs {
            tab_row(ui, tab, s.audio_indicator, width);
        }
    };
    if s.private_window {
        ui.sidebar_section("private", |ui| {
            let count = s.tabs.len();
            let name = tr("Private Browsing");
            set_row(ui, ("private", 0), Lead::Glyph(Icon::Hand, hues.purple), name, Some(count), true);
            tabs(ui);
        });
    } else {
        ui.sidebar_section("tabs", |ui| {
            if let Some(set) = s.sets.first() {
                let lead = Lead::Glyph(Icon::TabOverview, accent);
                let r = set_row(ui, ("set", 0), lead, &set.name, None, set.current);
                set_clicks(ui, r, None);
                if set.current {
                    tabs(ui);
                }
            }
        });
        let groups = &s.sets[s.sets.len().min(1)..];
        if !groups.is_empty() || s.private_set.is_some() {
            ui.sidebar_section("groups", |ui| {
                for set in groups {
                    let color = set.color.unwrap_or(accent);
                    let key = ("set", u64::from(set.id.unwrap_or(0)) + 1);
                    let r = set_row(
                        ui,
                        key,
                        Lead::Glyph(Icon::TabGroup, color),
                        &set.name,
                        Some(set.count),
                        set.current,
                    );
                    set_clicks(ui, r, set.id);
                    if set.current {
                        tabs(ui);
                    }
                }
                if let Some(count) = s.private_set {
                    let lead = Lead::Glyph(Icon::Hand, hues.purple);
                    let r = set_row(ui, ("private", 0), lead, tr("Private"), Some(count), s.private_shown);
                    if r.clicked() {
                        ui.send(ScreenMsg::Sidebar(Msg::TogglePrivate));
                    }
                    if s.private_shown {
                        tabs(ui);
                    }
                }
            })
            .header(tr("Tab Groups"));
        }
    }
    ui.sidebar_section("saved", |ui| {
        let entries = [
            (Saved::Bookmarks, ChromeAction::Bookmarks, Icon::BookOpen, hues.blue, tr("Bookmarks")),
            (Saved::ReadingList, ChromeAction::ReadingList, Icon::Glasses, hues.indigo, tr("Reading List")),
            (Saved::History, ChromeAction::History, Icon::History, hues.orange, tr("History")),
            (Saved::Playlist, ChromeAction::Playlist, Icon::Playlist, hues.pink, tr("Playlist")),
            (Saved::Downloads, ChromeAction::Downloads, Icon::DownloadSimple, hues.green, tr("Downloads")),
        ];
        for (saved, action, icon, color, name) in entries {
            let selected = s.saved == Some(saved);
            let r =
                item_row(ui, ("saved", saved as u64), Lead::Glyph(icon, color), name, 0.0, selected, false);
            if r.clicked() {
                ui.send(ScreenMsg::Sidebar(Msg::Entry(action)));
            }
        }
        let r = item_row(ui, ("saved", 9), Lead::Glyph(Icon::Key, label), tr("Passwords"), 0.0, false, false);
        if r.clicked() {
            ui.send(ScreenMsg::Sidebar(Msg::Entry(ChromeAction::Passwords)));
        }
    })
    .header(tr("Saved"));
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
    /// A site icon (a globe until it is known).
    Site(Option<u64>),
    /// The account's avatar.
    Avatar(&'a AccountRow),
}

/// A set's row: its glyph, name (semibold while shown) and its tab count.
fn set_row(
    ui: &mut Ui<ScreenMsg>,
    key: (&'static str, u64),
    lead: Lead,
    name: &str,
    count: Option<usize>,
    current: bool,
) -> axion_kit::Response {
    let badge = count.map(|n| n.to_string());
    let spec = RowSpec {
        lead,
        label: name,
        indent: 0.0,
        selected: false,
        emphasized: current,
        badge,
        tooltip: false,
    };
    row(ui, key, spec)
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
    row(ui, key, RowSpec { lead, label, indent, selected, emphasized, badge: None, tooltip: false })
}

/// A tab of the shown set: indented under its set's row, the active one selected (grey, Safari),
/// a close button at the left on hover (in the site icon's place), a speaker while it plays
/// or is muted; the whole title in a tooltip when the row (`width` pt) cuts it.
fn tab_row(ui: &mut Ui<ScreenMsg>, tab: &TabRow, audio: bool, width: f32) {
    let tokens = ui.theme().theme.controls.sidebar.clone();
    let speaker = audio && (tab.playing || tab.muted);
    let trailing_icons = usize::from(tab.pinned) + usize::from(speaker);
    let room = width
        - 2.0 * (tokens.selection_inset + tokens.item_padding)
        - tokens.child_indent
        - (1 + trailing_icons) as f32 * (tokens.icon_tile_size + tokens.icon_gap);
    let cut = ui.measure_text(&tab.title, TextRole::Chrome, tab.active, None)[0] > room;
    let key = ("tab", tab.view.0 as u64);
    let id = ui.parent_key().child(&key);
    let hovered = ui.state(id).is_some_and(|st| st.is_hovered());
    let view = tab.view;
    let spec = RowSpec {
        lead: Lead::Site(tab.icon),
        label: &tab.title,
        indent: tokens.child_indent,
        selected: tab.active,
        emphasized: tab.active,
        badge: None,
        tooltip: cut,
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
    let r = row_with(ui, key, spec, hovered.then_some(Msg::CloseTab(view)), trailing);
    if r.clicked() {
        ui.send(ScreenMsg::Sidebar(Msg::SelectTab(view)));
    }
    if r.context_click().is_some() {
        ui.send(ScreenMsg::Sidebar(Msg::TabMenu(view, frame(r.rect))));
    }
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
    badge: Option<String>,
    /// The whole label in a tooltip (tab titles the row cuts).
    tooltip: bool,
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
    let tokens = ui.theme().theme.controls.sidebar.clone();
    let colors = ui.theme().theme.colors;
    let id = ui.parent_key().child(&key);
    let hover = ui.state(id).map_or(0.0, |st| st.hover());
    let pressed = ui.state(id).map_or(0.0, |st| st.press());
    let height = tokens.medium.height.max(tokens.selection_height);
    let line = ui.theme().text_style(TextRole::Chrome).leading;
    let fill = if spec.selected {
        Some(Ink::Rgba(rgba(colors.sidebar_selection)))
    } else if hover > 0.0 {
        Some(Ink::Rgba(rgba(colors.sidebar_hover)).opacity(hover))
    } else {
        None
    };
    let press = pressed.clamp(0.0, 1.0) * tokens.press_fill;
    let side = tokens.icon_tile_size;
    let label = spec.label.to_owned();
    let tooltip = spec.tooltip.then(|| label.clone());
    let row = ui
        .row(key, |ui| {
            let mut cell = ui.row("cell", |ui| {
                if spec.indent > 0.0 {
                    ui.element("indent").width(spec.indent).height(0.0).shrink(0.0);
                }
                match (close, spec.lead) {
                    (Some(msg), _) => {
                        glyph_button(ui, "close", Icon::X, tr("Close Tab"), msg);
                    }
                    (None, Lead::Glyph(icon, color)) => glyph(ui, "icon", icon, Some(color)),
                    (None, Lead::Site(Some(image))) => {
                        let size = tokens.favicon_size;
                        let radius = ui.theme().theme.controls.tab_bar.favicon_radius;
                        let mut b =
                            ui.element("icon").width(side).shrink(0.0).height(side).align(Align::Center);
                        let node = b.node();
                        b.ui().with_parent(node, |ui| {
                            let mut img =
                                ui.element("image").width(size).height(size).corner(Corner::Radius(radius));
                            let n = img.node();
                            img.ui().paint(n, PaintOp::Image { id: image, opacity: 1.0 });
                        });
                    }
                    (None, Lead::Site(None)) => glyph(ui, "icon", Icon::Globe, None),
                    (None, Lead::Avatar(a)) => avatar(ui, a),
                }
                // One line: a long title is cut at the row's end (the kit wraps text).
                ui.row("text", |ui| {
                    let label = ui.label(&label).text_role(TextRole::Chrome);
                    drop(if spec.emphasized { label.emphasized() } else { label });
                })
                .grow(1.0)
                .shrink(1.0)
                .min_width(0.0)
                .height(line)
                .clip();
                if let Some(badge) = &spec.badge {
                    ui.label(badge).text_role(TextRole::Chrome).secondary();
                }
                trailing(ui);
            });
            let node = cell.node();
            if let Some(color) = fill {
                cell.ui().paint(node, PaintOp::Fill { color, inset: 0.0 });
            }
            if press > 0.0 {
                cell.ui().paint(
                    node,
                    PaintOp::Fill { color: Ink::from(ColorRole::Label).opacity(press), inset: 0.0 },
                );
            }
            cell.grow(1.0)
                .shrink(1.0)
                .min_width(0.0)
                .height(tokens.selection_height.min(height))
                .padding_x(tokens.item_padding)
                .gap(tokens.icon_gap)
                .align(Align::Center)
                .corner(Corner::Radius(tokens.selection_radius));
        })
        .height(height)
        .min_width(0.0)
        .padding_x(tokens.selection_inset)
        .align(Align::Center)
        .sense(Sense::CLICK);
    match tooltip {
        Some(text) => row.tooltip(&text).response(),
        None => row.response(),
    }
}

/// A glyph in the row's icon column (`color`: Golden Gate's coloured icons, else secondary).
fn glyph(ui: &mut Ui<ScreenMsg>, key: &'static str, icon: Icon, color: Option<Color>) {
    let tokens = ui.theme().theme.controls.sidebar.clone();
    let side = tokens.icon_tile_size;
    let color = match color {
        Some(c) => Ink::Rgba(rgba(c)),
        None => Ink::from(ColorRole::SecondaryLabel),
    };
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
        badge: None,
        tooltip: false,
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
    for t in tabs.all() {
        if let Some((view, _)) = b.favicons.get(&t.url) {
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
    pub(super) fn sidebar_message(&mut self, msg: Msg) {
        match msg {
            Msg::ShowSet(set) => self.show_tab_set(set),
            Msg::TogglePrivate if self.private_mode => self.show_tab_set(self.tabs.current_set()),
            Msg::TogglePrivate if self.is_locked() => self.show_unlock_alert(),
            Msg::TogglePrivate => self.toggle_private_mode(),
            Msg::SelectTab(view) => self.show_view(view),
            Msg::CloseTab(view) => self.close_tab_in(self.private_mode, view),
            Msg::MuteTab(view) => {
                if let Some(muted) = self.tabs.all().iter().find(|t| t.view == view).map(|t| !t.muted) {
                    self.set_tab_muted(view, muted);
                }
            }
            Msg::TabMenu(view, anchor) => self.open_sidebar_tab_menu(view, anchor),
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

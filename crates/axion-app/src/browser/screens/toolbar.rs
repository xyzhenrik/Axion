//! The toolbar on the kit (E1; design spec §4.1–4.2, safari-chrome §2–3), filling the toolbar
//! row's slot (`Chrome::kit_slot(KitSlot::Toolbar)`), edge to edge beside a docked sidebar.
//!
//! Safari's Separate layout, left to right: the window buttons (sidebar closed), the
//! [sidebar | ⌄] capsule (the chevron opens the tab group menu), the [‹ | ›] capsule (Home
//! after them when `layout.home_button`), Shields in the privacy-report slot, the Smart Search
//! field centred on the toolbar, the extensions capsule, and the right capsule [Downloads (while
//! there are any) · Share · New Tab · Tab Overview]. What does not fit moves into the "»" menu
//! at the right end (extensions, then Share, then New Tab) before the field shrinks below
//! `layout.address_min_width`.
//!
//! In the Compact layout the tabs take the field's place (`super::tab_bar::compact`): the
//! selected tab *is* the field. The field's key is `toolbar/content/address` in both.
//!
//! Editing the address: the bound text lives in [`ToolbarUi::address`]; the kit field edits it
//! (focus, selection, clipboard, IME). The browser reads what was typed after each kit frame
//! ([`Browser::address_changed`]): inline completion, suggestions (a kit panel under the field,
//! ↑/↓ move its highlight), Return goes.

use axion_compositor::Rect as Frame;
use axion_config::{Action, Color, Config, TabBarStyle};
use axion_i18n::{tr, tr_n};
use axion_kit::controls::editor;
use axion_kit::{Align, ColorRole, Icon, Ink, KeyId, Level, PaintOp, Sense, TextRole, Ui, Weight, rgba};
use glam::Vec2;

use super::tab_bar;
use super::{Browser, Msg as ScreenMsg, WindowView, area, window_buttons};
use crate::chrome::{Chrome, KitSlot};
use crate::context_registry::{Target as MenuTarget, ToolbarButton};
use crate::suggestions::Kind;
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
    Capture,
    Playlist,
    Network,
    Circuit,
    ZoomReset,
    /// The tab group menu's "New Tab Group" (`true`: with the shown tab).
    NewTabGroup(bool),
    /// The tab group menu: shows this tab set (`None`: the tabs outside every group).
    ShowTabSet(Option<u32>),
    /// A right click on a toolbar button at this point ("Hide Button").
    ButtonMenu(ToolbarButton, [f32; 2]),
    /// A right click on the network indicator.
    NetworkMenu([f32; 2]),
    /// A right click on the idle address field: the shown tab's menu.
    AddressMenu,
    /// The edited field's "Paste and Go".
    PasteAndGo,
    /// The profile button (or its "»" entry): the account menu.
    Profile,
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

/// One suggestion row as shown.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    pub kind: Kind,
    pub title: String,
    pub url: String,
    pub favicon: Option<u64>,
}

/// The address field as shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Address {
    /// The page's address (empty for the start page).
    pub url: String,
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
    pub rows: Vec<Row>,
    pub selected: Option<usize>,
}

/// The profile button's account (Safari's profile menu: avatar, name, chevron).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Profile {
    pub name: String,
    pub initials: String,
    pub color: Color,
    /// The profile picture's kit image id (the initials show without).
    pub picture: Option<u64>,
    /// The name's width (pt, cut at `layout.profile_name_max_width`), measured by [`view`].
    pub name_w: f32,
}

/// A tab group in the chevron's menu.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Group {
    pub id: u32,
    pub name: String,
}

/// What the toolbar shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    /// The slot (pt), while the toolbar shows one.
    pub slot: Option<Frame>,
    pub lights: bool,
    pub sidebar_toggle: bool,
    pub back: bool,
    pub forward: bool,
    pub home: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    /// Locked private browsing or the Playlist page: no field, no page buttons.
    pub bare: bool,
    pub playlist_page: bool,
    pub compact: bool,
    pub address: Address,
    pub shield_active: bool,
    pub extensions: bool,
    pub downloads: Option<Option<f32>>,
    pub share: bool,
    pub new_tab: bool,
    /// The tab group menu.
    pub tab_count: usize,
    pub groups: Vec<Group>,
    /// The tab set shown (`None`: the tabs outside every group).
    pub current_set: Option<u32>,
    pub can_group: bool,
    pub metrics: Metrics,
    /// The profile button, while it is shown.
    pub profile: Option<Profile>,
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
    pub lights_width: f32,
    pub lights_margin: f32,
    pub address_max: f32,
    pub address_min: f32,
    /// The profile button: avatar size, the widest the name gets, the capsule's height.
    pub profile_avatar: f32,
    pub profile_name_max: f32,
    pub capsule_height: f32,
}

pub(crate) fn state(b: &Browser) -> State {
    let tab = b.tabs.active();
    let history = (tab.is_some_and(|t| t.can_go_back), tab.is_some_and(|t| t.can_go_forward));
    let mut s = State::new(&b.chrome, &b.ui, &b.config, history);
    let t = &b.toolbar_ui;
    s.shield_active = t.shield_active;
    let multiple = b.accounts.all().len() > 1;
    if !s.bare && (b.config.layout.show_profile_button || multiple) {
        let look = b.chrome.account_look();
        s.profile = Some(Profile {
            name: look.name.clone(),
            initials: look.initials.clone(),
            color: look.color,
            picture: look.picture.as_ref().map(|(view, _)| super::sidebar::image_id(view)),
            name_w: 0.0,
        });
    }
    s.extensions = t.extensions && !hidden(&b.config, ToolbarButton::Extensions);
    s.downloads = t.downloads.filter(|_| !hidden(&b.config, ToolbarButton::Downloads));
    s.tab_count = b.tabs.set_tabs(None).len();
    s.current_set = b.tabs.current_set();
    s.groups = if b.private_mode {
        Vec::new()
    } else {
        b.tabs.groups().iter().map(|g| Group { id: g.id, name: crate::chrome::group_title(g) }).collect()
    };
    s.can_group = !b.private_mode && tab.is_some_and(|t| !t.pinned);
    let url = tab.map(|t| t.url.as_str()).unwrap_or_default();
    let home = crate::home::is_home_url(url) || url == "about:blank";
    let favicon_url = match &t.icon_override {
        Some(over) => over.as_deref(),
        None => Some(url),
    };
    s.address = Address {
        url: if home { String::new() } else { url.to_owned() },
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
        rows: b
            .suggestions
            .items()
            .iter()
            .map(|r| Row {
                kind: r.kind.clone(),
                title: r.title.clone(),
                url: r.url.clone(),
                favicon: (r.kind != Kind::Search).then(|| b.kit_favicon(&r.url)).flatten(),
            })
            .collect(),
        selected: b.suggestions.selected_index(),
    };
    s
}

/// Whether the user hid `button` (`layout.hidden_toolbar_buttons`).
fn hidden(config: &Config, button: ToolbarButton) -> bool {
    button.config_name().is_some_and(|name| config.layout.hidden_toolbar_buttons.iter().any(|b| b == name))
}

impl State {
    /// From the old chrome's layout and the shown tab's history (`can go back, forward`).
    pub(crate) fn new(chrome: &Chrome, ui: &axion_ui::Ui, config: &Config, history: (bool, bool)) -> Self {
        let bar = chrome.kit_bar();
        let layout = &config.layout;
        // A floating sidebar lies over the toolbar's left end.
        let slot = chrome.kit_slot(ui, KitSlot::Toolbar).filter(|_| !bar.sidebar_floating);
        let first_left = layout.traffic_light_center_x - layout.traffic_light_size / 2.0;
        Self {
            slot,
            lights: bar.lights,
            sidebar_toggle: bar.sidebar_toggle,
            back: bar.back,
            forward: bar.forward,
            home: layout.home_button && !bar.bare,
            can_go_back: history.0,
            can_go_forward: history.1,
            bare: bar.bare,
            playlist_page: bar.playlist_page,
            compact: layout.tab_bar == TabBarStyle::Compact,
            share: !hidden(config, ToolbarButton::Share),
            new_tab: !hidden(config, ToolbarButton::NewTab),
            metrics: Metrics {
                gap: layout.capsule_gap,
                inset: layout.margin,
                cell: layout.toolbar_cell_width,
                lights_lead: slot.map_or(0.0, |s| (first_left - s.origin.x).max(0.0)),
                lights_width: 3.0 * layout.traffic_light_size + 2.0 * layout.traffic_light_gap,
                lights_margin: layout.traffic_light_margin,
                address_max: layout.address_max_width,
                address_min: layout.address_min_width,
                profile_avatar: layout.profile_avatar_size,
                profile_name_max: layout.profile_name_max_width,
                capsule_height: layout.capsule_height,
            },
            ..Self::default()
        }
    }
}

/// The right-hand items that move into the "»" menu when the field would get too narrow, in
/// the order they go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Overflow {
    /// The profile button lost its name (the first thing to go).
    pub profile_name: bool,
    /// The profile button moved into the menu (the last).
    pub profile: bool,
    pub extensions: bool,
    pub share: bool,
    pub new_tab: bool,
}

impl Overflow {
    fn any(self) -> bool {
        self.profile || self.extensions || self.share || self.new_tab
    }
}

/// Where the toolbar's parts go (pt from the slot's left edge), computed from the metrics so
/// the field centres in one pass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Plan {
    /// End of the left groups (with their trailing gap).
    pub left: f32,
    /// Start of the right groups (with their leading gap).
    pub right: f32,
    /// The field (Separate) or the tabs (Compact): left edge and width.
    pub field_x: f32,
    pub field_w: f32,
    pub overflow: Overflow,
    /// Cells of the right capsule.
    pub right_cells: usize,
}

impl State {
    /// The profile button's width (pt) with or without its name (the name's room is
    /// `profile.name_w`, at most `profile_name_max`).
    fn profile_width(&self, with_name: bool) -> f32 {
        let (Some(p), m) = (&self.profile, &self.metrics) else { return 0.0 };
        let pad = 0.5 * (m.capsule_height - m.profile_avatar).max(0.0);
        let mut w = 2.0 * pad + m.profile_avatar + pad + 0.5 * m.profile_avatar;
        if with_name && p.name_w > 0.0 {
            w += pad + p.name_w.min(m.profile_name_max);
        }
        w
    }

    fn left_width(&self, overflow: Overflow) -> f32 {
        let m = &self.metrics;
        let mut x = if self.lights { m.lights_lead + m.lights_width + m.lights_margin } else { m.inset };
        if self.sidebar_toggle {
            x += 2.0 * m.cell + m.gap;
        }
        if self.profile.is_some() && !overflow.profile {
            x += self.profile_width(!overflow.profile_name) + m.gap;
        }
        if self.back {
            let cells = 1 + usize::from(self.forward) + usize::from(self.home);
            x += cells as f32 * m.cell + m.gap;
        }
        if !self.bare {
            // Shields, in the privacy report's slot.
            x += m.cell + m.gap;
        }
        x
    }

    /// Cells of the right capsule with `overflow` applied.
    fn right_cells(&self, overflow: Overflow) -> usize {
        if self.playlist_page {
            return 0;
        }
        if self.bare {
            return 1;
        }
        usize::from(self.downloads.is_some())
            + usize::from(self.share && !overflow.share)
            + usize::from(self.new_tab && !overflow.new_tab)
            + 1
    }

    fn right_width(&self, overflow: Overflow) -> f32 {
        let m = &self.metrics;
        let cells = self.right_cells(overflow);
        let mut w = m.inset + cells as f32 * m.cell;
        if cells > 0 {
            w += m.gap;
        }
        if self.extensions && !overflow.extensions && !self.bare {
            w += m.cell + m.gap;
        }
        if overflow.any() {
            w += m.cell + m.gap;
        }
        w
    }

    /// Lays the row out for a slot `width` wide whose centre line is `centre` (pt from the
    /// slot's left edge).
    pub(crate) fn plan(&self, width: f32, centre: f32) -> Plan {
        let m = &self.metrics;
        let mut overflow = Overflow::default();
        // The profile's name goes first, then the right-hand buttons, the profile button last.
        let name = Overflow { profile_name: true, ..overflow };
        let steps = [
            name,
            Overflow { extensions: true, ..name },
            Overflow { extensions: true, share: true, ..name },
            Overflow { extensions: true, share: true, new_tab: true, ..name },
            Overflow { profile: true, extensions: true, share: true, new_tab: true, profile_name: true },
        ];
        let room = |o: Overflow| width - self.right_width(o) - self.left_width(o);
        let wanted = if self.compact { 2.0 * m.address_min } else { m.address_min };
        for step in steps {
            if self.bare || room(overflow) >= wanted {
                break;
            }
            overflow = step;
        }
        let left = self.left_width(overflow);
        let right = width - self.right_width(overflow);
        let (field_x, field_w) = if self.compact {
            (left, (right - left).max(0.0))
        } else {
            centred(left, right, centre, m.address_max, m.address_min)
        };
        Plan { left, right, field_x, field_w, overflow, right_cells: self.right_cells(overflow) }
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
    if let Some(p) = &mut s.profile {
        let max = s.metrics.profile_name_max;
        p.name_w = ui.measure_text(&p.name, TextRole::Chrome, false, None)[0].ceil().min(max);
    }
    // The centre line: the window's, or beside a docked sidebar the content area's (Safari).
    let centre = slot.size.x / 2.0;
    let plan = s.plan(slot.size.x, centre);
    let m = s.metrics;
    area(ui, "toolbar", slot, Some(slot.size.x), |ui| {
        // Free space is the window's: a press there moves it (`Chrome::is_drag_region`).
        ui.row("content", |ui| {
            // ---- left ----
            if s.lights {
                if m.lights_lead > 0.0 {
                    ui.element("lights-lead").width(m.lights_lead).height(0.0);
                }
                window_buttons(ui, window);
                ui.element("lights-gap").width(m.lights_margin).height(0.0);
            } else {
                ui.element("lead").width(m.inset).height(0.0);
            }
            if s.sidebar_toggle {
                sidebar_group(ui, s);
                ui.element("sidebar-gap").width(m.gap).height(0.0);
            }
            if let Some(p) = s.profile.as_ref().filter(|_| !plan.overflow.profile) {
                profile_button(ui, p, &m, !plan.overflow.profile_name);
                ui.element("profile-gap").width(m.gap).height(0.0);
            }
            if s.back {
                ui.glass_group("nav", |ui| {
                    ui.toolbar_button("back", Icon::ChevronLeft)
                        .enabled(s.can_go_back)
                        .tooltip(tr("Back"))
                        .on_click(ScreenMsg::Run(Action::Back));
                    if s.forward {
                        ui.toolbar_button("forward", Icon::ChevronRight)
                            .enabled(s.can_go_forward)
                            .tooltip(tr("Forward"))
                            .on_click(ScreenMsg::Run(Action::Forward));
                    }
                    if s.home {
                        let r = ui.toolbar_button("home", Icon::House).tooltip(tr("Home")).response();
                        button_events(ui, &r, ToolbarButton::Home, Msg::Home);
                    }
                })
                .dividers();
                ui.element("nav-gap").width(m.gap).height(0.0);
            }
            if !s.bare {
                let ink = if s.shield_active {
                    Ink::Rgba(shield_green())
                } else {
                    ColorRole::SecondaryLabel.into()
                };
                // Half filled while Shields protect the page, an outline when they are off.
                let icon = if s.shield_active { Icon::ShieldHalf } else { Icon::Shield };
                ui.toolbar_button("shields", icon)
                    .ink(ink)
                    .tooltip(tr("Shields"))
                    .on_click(ScreenMsg::Toolbar(Msg::Shields));
            }
            // ---- the field (or the compact tabs) ----
            let before = (plan.field_x - plan.left).max(0.0) + if s.bare { 0.0 } else { m.gap };
            ui.element("field-lead").width(before).height(0.0);
            if !s.bare {
                if s.compact {
                    tab_bar::compact(ui, tabs, &mut s.address, plan.field_w);
                } else {
                    address(ui, &mut s.address, plan.field_w, None);
                }
            }
            ui.spacer();
            // ---- right ----
            if s.extensions && !plan.overflow.extensions && !s.bare {
                let r =
                    ui.toolbar_button("extensions", Icon::PuzzlePiece).tooltip(tr("Extensions")).response();
                button_events(ui, &r, ToolbarButton::Extensions, Msg::Extensions);
                ui.element("extensions-gap").width(m.gap).height(0.0);
            }
            if plan.right_cells > 0 {
                ui.glass_group("actions", |ui| right_capsule(ui, s, plan.overflow));
            }
            if plan.overflow.any() && !s.bare {
                ui.element("overflow-gap").width(m.gap).height(0.0);
                overflow_menu(ui, s, plan.overflow);
            }
            ui.element("trail").width(m.inset).height(0.0);
        })
        .width(slot.size.x)
        .height(slot.size.y);
    });
}

/// Shields' green (the old chrome's `Paint::Shield`).
fn shield_green() -> [f32; 4] {
    axion_kit::rgba(Color::rgb(0x34C759))
}

/// [sidebar | ⌄]: the toggle and the tab group menu.
fn sidebar_group(ui: &mut Ui<ScreenMsg>, s: &State) {
    let mut chevron = None;
    ui.glass_group("side", |ui| {
        ui.toolbar_button("sidebar", Icon::Sidebar)
            .tooltip(tr("Show Sidebar"))
            .on_click(ScreenMsg::Run(Action::ToggleSidebar));
        if !s.bare {
            chevron =
                Some(ui.toolbar_button("groups", Icon::ChevronDown).tooltip(tr("Tab Groups")).response());
        }
    });
    let Some(chevron) = chevron else { return };
    ui.menu_for("group-menu", &chevron, |m| {
        // Safari: the tabs outside every group, the groups (tab sets), then new ones.
        let label = tr_n("{n} Tab", "{n} Tabs", s.tab_count);
        m.item(&label).checked(s.current_set.is_none()).on_click(ScreenMsg::Toolbar(Msg::ShowTabSet(None)));
        for g in &s.groups {
            m.item(&g.name)
                .checked(s.current_set == Some(g.id))
                .on_click(ScreenMsg::Toolbar(Msg::ShowTabSet(Some(g.id))));
        }
        m.separator();
        m.item(tr("New Tab Group")).on_click(ScreenMsg::Toolbar(Msg::NewTabGroup(false)));
        m.item(tr("New Tab Group with This Tab"))
            .enabled(s.can_group)
            .on_click(ScreenMsg::Toolbar(Msg::NewTabGroup(true)));
        m.separator();
        m.item(tr("New Window")).on_click(ScreenMsg::Run(Action::NewWindow));
        m.item(tr("New private window")).on_click(ScreenMsg::Run(Action::NewPrivateWindow));
    });
}

/// The profile button: a glass capsule [avatar, name, chevron] that opens the account menu
/// (Safari's profile button). Without `with_name` only the avatar and the chevron show.
fn profile_button(ui: &mut Ui<ScreenMsg>, p: &Profile, m: &Metrics, with_name: bool) {
    let size = m.profile_avatar;
    let pad = 0.5 * (m.capsule_height - size).max(0.0);
    let name_w = if with_name && p.name_w > 0.0 { Some(p.name_w.min(m.profile_name_max)) } else { None };
    ui.element("profile")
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
        .tooltip(tr("Profile"))
        .on_click(ScreenMsg::Toolbar(Msg::Profile))
        .children(|ui| {
            let mut avatar = ui.element("avatar").width(size).height(size).shrink(0.0).circle();
            let node = avatar.node();
            let ui = avatar.ui();
            match p.picture {
                Some(id) => ui.paint(node, PaintOp::Image { id, opacity: 1.0 }),
                None => {
                    ui.paint(node, PaintOp::Fill { color: Ink::Rgba(rgba(p.color)), inset: 0.0 });
                    ui.with_parent(node, |ui| {
                        ui.row("initials", |ui| {
                            ui.label(&p.initials)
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
            if let Some(w) = name_w {
                ui.label(&p.name).text_role(TextRole::Chrome).width(w).clip();
            }
            let side = 0.5 * size;
            let mut chevron = ui.element("chevron").width(side).height(side).shrink(0.0);
            let node = chevron.node();
            chevron.ui().paint(
                node,
                PaintOp::Icon {
                    icon: Icon::ChevronDown,
                    weight: Weight::Bold,
                    size: side,
                    color: ColorRole::SecondaryLabel.into(),
                },
            );
        });
}

/// [Downloads · Share · New Tab · Tab Overview] (locked: the overview only).
fn right_capsule(ui: &mut Ui<ScreenMsg>, s: &State, overflow: Overflow) {
    if s.playlist_page {
        return;
    }
    if !s.bare {
        if let Some(progress) = s.downloads {
            let r = ui
                .toolbar_button("downloads", Icon::DownloadCircle)
                .progress(progress)
                .tooltip(tr("Downloads"))
                .response();
            button_events(ui, &r, ToolbarButton::Downloads, Msg::Downloads);
        }
        if s.share && !overflow.share {
            let r = ui.toolbar_button("share", Icon::Share).tooltip(tr("Share")).response();
            button_events(ui, &r, ToolbarButton::Share, Msg::Share);
        }
        if s.new_tab && !overflow.new_tab {
            let r = ui.toolbar_button("new-tab", Icon::Plus).tooltip(tr("New Tab")).response();
            if r.clicked() {
                ui.send(ScreenMsg::Run(Action::NewTab));
            }
            if let Some(p) = r.context_click() {
                ui.send(ScreenMsg::Toolbar(Msg::ButtonMenu(ToolbarButton::NewTab, p)));
            }
        }
    }
    ui.toolbar_button("overview", Icon::TabOverview)
        .tooltip(tr("Show Tab Overview"))
        .on_click(ScreenMsg::Run(Action::TabOverview));
}

/// The "»" button and its menu: the items that did not fit.
fn overflow_menu(ui: &mut Ui<ScreenMsg>, s: &State, overflow: Overflow) {
    let r =
        ui.toolbar_button("overflow", Icon::ChevronDoubleRight).tooltip(tr("More Toolbar Items")).response();
    ui.menu_for("overflow-menu", &r, |m| {
        if overflow.profile
            && let Some(p) = &s.profile
        {
            m.item(&p.name).on_click(ScreenMsg::Toolbar(Msg::Profile));
        }
        if overflow.extensions && s.extensions {
            m.item(tr("Extensions")).on_click(ScreenMsg::Toolbar(Msg::Extensions));
        }
        if overflow.share && s.share {
            m.item(tr("Share")).on_click(ScreenMsg::Toolbar(Msg::Share));
        }
        if overflow.new_tab && s.new_tab {
            m.item(tr("New Tab")).on_click(ScreenMsg::Run(Action::NewTab));
        }
    });
}

/// A click sends `msg`; a right click the button's menu ("Hide Button").
fn button_events(ui: &mut Ui<ScreenMsg>, r: &axion_kit::Response, button: ToolbarButton, msg: Msg) {
    if r.clicked() {
        ui.send(ScreenMsg::Toolbar(msg));
    }
    if let Some(p) = r.context_click() {
        ui.send(ScreenMsg::Toolbar(Msg::ButtonMenu(button, p)));
    }
}

/// The Smart Search field, `width` wide (compact: the selected tab, `favicon` before its
/// domain).
pub(crate) fn address(ui: &mut Ui<ScreenMsg>, a: &mut Address, width: f32, favicon: Option<u64>) {
    let rows = a.rows.clone();
    let selected = a.selected;
    let indicators = Indicators::of(a);
    let field = ui
        .address_field("address", &mut a.text)
        .url(&a.url)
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
    // The panel only while there is something to suggest.
    let field = if rows.is_empty() {
        field
    } else {
        field.suggestions(move |ui| suggestion_rows(ui, &rows, selected))
    };
    let field = if a.not_secure { field.not_secure(tr("Not Secure")) } else { field };
    let r = field.response();
    if r.focused {
        ui.context_menu("address-menu", &r, |m| {
            m.item(tr("Paste and Go")).on_click(ScreenMsg::Toolbar(Msg::PasteAndGo));
        });
    } else if r.context_click().is_some() {
        ui.send(ScreenMsg::Toolbar(Msg::AddressMenu));
    }
}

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
        }
    }

    fn build(self, ui: &mut Ui<ScreenMsg>) -> usize {
        use crate::network::ChipState;
        let mut n = 0;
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
        if let Some(saved) = self.playlist {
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
        if let Some(muted) = self.audio {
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

/// The suggestions panel's rows: the highlighted one (↑/↓) in the accent.
fn suggestion_rows(ui: &mut Ui<ScreenMsg>, rows: &[Row], selected: Option<usize>) {
    let menu = ui.theme().theme.controls.menu.clone();
    let corner = axion_kit::Corner::Radius(menu.highlight_radius);
    let inset = menu.highlight_inset;
    let icon_size = ui.theme().theme.controls.tab_bar.favicon_size;
    ui.element("top").height(inset);
    for (i, row) in rows.iter().enumerate() {
        let on = selected == Some(i);
        let r = ui
            .row(("row", i), |ui| {
                let icon = match row.kind {
                    Kind::Search => Some(Icon::MagnifyingGlass),
                    _ if row.favicon.is_none() => Some(Icon::Globe),
                    _ => None,
                };
                let color = if on { ColorRole::OnAccent } else { ColorRole::SecondaryLabel };
                match (icon, row.favicon) {
                    (Some(icon), _) => drop(ui.icon(icon).color(color)),
                    (None, Some(id)) => {
                        let n = ui.element("favicon").width(icon_size).height(icon_size).node();
                        ui.paint(n, axion_kit::PaintOp::Image { id, opacity: 1.0 });
                    }
                    (None, None) => {}
                }
                let title = if row.title.is_empty() { row.url.as_str() } else { row.title.as_str() };
                let host = (row.kind != Kind::Search && !row.title.is_empty())
                    .then(|| axion_kit::controls::address_field::display_host(&row.url).to_owned());
                // One line, clipped where the panel ends.
                ui.row("text", |ui| {
                    ui.label(title)
                        .color(if on { ColorRole::OnAccent } else { ColorRole::Label })
                        .shrink(0.0);
                    if let Some(host) = &host {
                        ui.label(&format!("— {host}"))
                            .text_role(TextRole::Footnote)
                            .color(if on { ColorRole::OnAccent } else { ColorRole::SecondaryLabel })
                            .shrink(0.0);
                    }
                })
                .gap(8.0)
                .shrink(1.0)
                .min_width(0.0)
                .clip();
            })
            .height(28.0)
            .gap(8.0)
            .padding_x(10.0)
            .sense(Sense::CLICK)
            .corner(corner);
        let r = if on { r.fill(ColorRole::Accent) } else { r };
        if r.clicked() {
            ui.send(ScreenMsg::Toolbar(Msg::Suggestion(i)));
        }
    }
    ui.element("bottom").height(inset);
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
                if let Some(url) = self.suggestions.get(i).map(|s| s.url.clone()) {
                    self.navigate_to(url);
                }
            }
            Msg::PageMenu => self.open_page_menu(),
            Msg::ReloadOrStop => {
                if let Some(tab) = self.tabs.active() {
                    let (view, loading) = (tab.view, tab.loading);
                    if loading { self.engine.stop(view) } else { self.engine.reload(view, false) }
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
            Msg::Capture => self.toggle_capture_popover(),
            Msg::Playlist => self.toggle_playlist_popover(),
            Msg::Network => self.toggle_network_popover(),
            Msg::Circuit => self.toggle_circuit_popover(),
            Msg::ZoomReset => self.run(Action::ZoomReset),
            Msg::NewTabGroup(with_tab) => {
                let view = if with_tab { self.active_view() } else { None };
                self.open_group_sheet(crate::group_sheet::GroupSheetPurpose::New(view));
            }
            Msg::ShowTabSet(set) => self.show_tab_set(set),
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
            Msg::Profile => {
                // The menu rises from the button, or from "»" while the button is in there.
                let anchor = self
                    .kit_frame_of("toolbar/content/profile")
                    .unwrap_or_else(|| self.toolbar_frame("overflow"));
                self.chrome.set_account_frame(anchor);
                self.toggle_account_menu();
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
        let paths = [
            format!("toolbar/content/{name}"),
            format!("toolbar/content/actions/{name}"),
            format!("toolbar/content/address/{name}"),
            format!("toolbar/content/nav/{name}"),
        ];
        paths.iter().find_map(|p| self.kit_frame_of(p)).unwrap_or_else(|| self.address_frame())
    }

    /// The room the toolbar's sidebar toggle needs at the window's left (the Playlist page
    /// keeps clear of it).
    pub(crate) fn sidebar_button_room(&self) -> f32 {
        let toggle = self.kit_frame_of("toolbar/content/side");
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
        match self.suggestions.selected().map(|s| s.url.clone()) {
            Some(url) => self.navigate_to(url),
            None => self.navigate_from_address(&text),
        }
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
        let typed = self.toolbar_ui.address.clone();
        // Only while typing at the end of the text.
        if editor::selection_of(Self::address_key()) != Some((typed.len(), None)) {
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
        if self.toolbar_ui.address != typed || editor::selection_of(key) != Some((typed.len(), None)) {
            return;
        }
        if completion.len() > typed.len() && completion.starts_with(typed) {
            editor::set_text_selecting(key, completion, typed.len()..completion.len());
            self.toolbar_ui.address = completion.to_owned();
            self.kit.invalidate();
        }
    }

    /// What the user typed in the address bar, without an inline completion.
    pub(crate) fn typed_address(&self) -> String {
        let text = &self.toolbar_ui.address;
        match editor::selection_of(Self::address_key()) {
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
        let answers = self.suggest_worker.as_ref().map(crate::suggest_worker::SuggestWorker::poll);
        if !typed {
            self.completion_wanted = None;
            if self.suggestions.is_visible() || !self.suggestions.query().is_empty() {
                self.suggestions.hide();
            }
            self.toolbar_ui.icon_override = None;
            return;
        }
        let newest = self.suggest_generation;
        for answer in answers.unwrap_or_default().into_iter().filter(|a| a.generation == newest) {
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
        if text != self.suggestions.query()
            && let Some(worker) = &self.suggest_worker
        {
            self.suggest_generation += 1;
            asked = worker.send(crate::suggest_worker::Request {
                generation: self.suggest_generation,
                text: text.clone(),
                search_url: search_url.clone(),
                now: super::unix_now(),
                complete: self.completion_wanted.as_deref() == Some(text.as_str()),
            });
            if !asked {
                // The worker is gone (it could not open the database): looked up here from now on.
                self.suggest_worker = None;
            }
        }
        let store = self.store.as_ref();
        let previous = if asked { self.suggestions.items().to_vec() } else { Vec::new() };
        self.suggestions.update(&text, || {
            if asked {
                crate::suggestions::provisional(&text, &search_url, &previous)
            } else {
                crate::suggestions::suggest(&text, store, &search_url, super::unix_now())
            }
        });
        self.toolbar_ui.icon_override = Some(self.suggestions.typing_icon_url().map(str::to_owned));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(compact: bool) -> State {
        State {
            slot: Some(Frame::new(0.0, 0.0, 1440.0, 52.0)),
            lights: true,
            sidebar_toggle: true,
            back: true,
            forward: true,
            compact,
            share: true,
            new_tab: true,
            extensions: true,
            metrics: Metrics {
                gap: 8.0,
                inset: 8.0,
                cell: 36.0,
                lights_lead: 19.0,
                lights_width: 60.0,
                lights_margin: 14.0,
                address_max: 640.0,
                address_min: 200.0,
                profile_avatar: 24.0,
                profile_name_max: 100.0,
                capsule_height: 36.0,
            },
            ..State::default()
        }
    }

    fn with_profile(name_w: f32) -> State {
        State {
            profile: Some(Profile {
                name: "School".into(),
                initials: "S".into(),
                color: Color::rgb(0x34C759),
                picture: None,
                name_w,
            }),
            ..state(false)
        }
    }

    #[test]
    fn the_profile_button_takes_room_before_the_back_buttons() {
        let plain = state(false).plan(1440.0, 720.0);
        let s = with_profile(60.0);
        let plan = s.plan(1440.0, 720.0);
        // Padding 6 both sides, avatar 24, chevron 12, gaps 6, name 60, plus the capsule gap.
        assert_eq!(plan.left - plain.left, 6.0 + 24.0 + 6.0 + 12.0 + 6.0 + 6.0 + 60.0 + 8.0);
        assert_eq!(plan.overflow, Overflow::default());
    }

    #[test]
    fn narrow_windows_drop_the_profile_name_first_and_its_button_last() {
        let s = with_profile(60.0);
        let first = |w: f32| s.plan(w, w / 2.0).overflow;
        let narrow = (700..1440).rev().find(|w| first(*w as f32).profile_name).expect("the name goes");
        let o = first(narrow as f32);
        assert!(!o.extensions && !o.profile, "only the name went at {narrow}: {o:?}");
        let tiny = s.plan(560.0, 280.0);
        assert!(tiny.overflow.profile && tiny.overflow.new_tab, "{:?}", tiny.overflow);
    }

    #[test]
    fn the_field_centres_on_the_toolbar() {
        let s = state(false);
        let plan = s.plan(1440.0, 720.0);
        assert_eq!(plan.field_w, 640.0);
        assert_eq!(plan.field_x + plan.field_w / 2.0, 720.0);
        assert!(!plan.overflow.any());
        assert_eq!(plan.right_cells, 3, "share, new tab, overview");
    }

    #[test]
    fn narrow_windows_move_buttons_into_the_overflow_menu_first() {
        let s = state(false);
        let plan = s.plan(560.0, 280.0);
        assert!(plan.overflow.extensions, "{plan:?}");
        assert!(plan.field_w >= s.metrics.address_min || plan.overflow.new_tab, "{plan:?}");
        assert!(plan.field_x >= plan.left && plan.field_x + plan.field_w <= plan.right + 0.01, "{plan:?}");
        // Wide windows keep everything.
        assert!(!s.plan(1000.0, 500.0).overflow.any());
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
            rows: vec![Row {
                kind: Kind::Search,
                title: "x".into(),
                url: "https://s/?q=x".into(),
                favicon: None,
            }],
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

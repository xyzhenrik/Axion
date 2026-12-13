//! The tab bars on the kit (E2; design spec §4.3, safari-chrome §4–5).
//!
//! - **Separate** (the default): a strip under the toolbar (`Chrome::kit_slot(KitSlot::TabBar)`,
//!   hidden with a lone tab) that is its own bar (Safari): a shade over the window colour edge
//!   to edge with a hairline above and below (`controls.tab_bar.bar_*`). The tabs share the
//!   width equally and are flat, a hairline between neighbours (gone next to the selected and
//!   the hovered tab); only the selected tab is a glass pill (chrome level, a solid card in
//!   Flat mode) inset in its cell. Favicon and title are centred as a group.
//! - **Compact**: the tabs sit in the toolbar row ([`compact`], built by the toolbar), the
//!   selected one *is* the address field (the glass element there) and is wider (`layout.tab_width`, growing to
//!   `layout.compact_address_width` while edited).
//!
//! Both: the close button appears at a tab's left on hover (Alt-click closes the others; in
//! a tab too narrow to centre its title between the buttons' room, in the icon's place), a
//! speaker at its right while it plays; pinned tabs are favicon squares at the left. Below
//! `layout.tab_min_width` tabs show their icon only (unless `layout.always_show_tab_titles`);
//! below `layout.tab_icon_width` the row scrolls sideways (wheel or touchpad).
//!
//! Dragging a tab (macOS): it lifts off the bar as floating glass at its own size and follows
//! the pointer sideways; the others keep their order and a gap the dragged tab's width opens
//! where it would land, moving on only once the tab's leading edge passes a neighbour's
//! midpoint (with `drag_hysteresis`, [`landing_slot`]). Let go, the tab slides into the gap and
//! everything settles with `motion.reorder`. A drop among the pinned tabs pins, out of them
//! unpins; Esc puts it back; dragged out of the window the tab becomes a system drag (another
//! window or a new one, `Browser::drag_tab_out`).

use axion_compositor::Rect as Frame;
use axion_config::{Config, TabBarStyle};
use axion_engine::ViewId;
use axion_i18n::tr;
use axion_kit::controls::common::interaction;
use axion_kit::{ColorRole, Corner, Icon, Ink, Level, PaintOp, Response, Sense, Ui};
use axion_ui::taffy;

use super::toolbar::{self, Address};
use super::{Browser, Msg as ScreenMsg, WindowView};
use crate::chrome::{KitSlot, SidebarRow};
use crate::tabdrag::{Target, Zone, bar_target_at, drag_zone, landing_slot};

/// The tab bar's own messages.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    Select(ViewId),
    /// The close button; `width`: the tabs' width then (held while the pointer stays).
    Close(ViewId, f32),
    /// Alt-click on a close button.
    CloseOthers(ViewId),
    Mute(ViewId),
    /// A right click: the tab's menu under its frame.
    Menu(ViewId, Frame),
    ToggleGroup(u32),
    GroupMenu(u32, Frame),
    /// A tab is dragged: how far from where it was pressed, and where it would drop (its
    /// landing slot among the other tabs, and the index and tab group that means); `start`
    /// and `pos` the pointer's press and place, `origin` the tab's top-left (window pt).
    Drag {
        view: ViewId,
        dx: f32,
        start: [f32; 2],
        pos: [f32; 2],
        origin: [f32; 2],
        landing: Landing,
        released: bool,
    },
    /// The pointer left the strip: closed tabs' widths are free again.
    ReleaseHold,
    /// The tab let go has started sliding into its place (`false`) or is there (`true`).
    Settled(bool),
}

/// One tab as shown.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Tab {
    pub view: ViewId,
    pub index: usize,
    pub title: String,
    pub favicon: Option<u64>,
    pub active: bool,
    pub pinned: bool,
    /// Plays sound (`Some(muted)`), when the indicator is wanted.
    pub audio: Option<bool>,
    /// Records (microphone, camera, screen): the indicator's colour.
    pub recording: Option<[f32; 4]>,
    pub group: Option<u32>,
    pub group_color: Option<[f32; 4]>,
}

/// A tab group's chip before its first tab (`tabs.group_chips_in_bar`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Chip {
    pub id: u32,
    pub name: String,
    pub color: [f32; 4],
    /// Index (in [`State::tabs`]) of the first tab after it.
    pub before: usize,
}

/// A drag in progress.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Dragging {
    pub view: ViewId,
    pub dx: f32,
    /// The landing slot shown last (the gap's place among the other tabs).
    pub slot: usize,
    /// Where the pointer was pressed and is now (window pt).
    pub start: [f32; 2],
    pub pos: [f32; 2],
    /// The pointer's place on the tab when the drag began (pt from its top-left).
    pub grab: [f32; 2],
    /// Pulled off the strip (`tabs.tear_off_distance`): it floats at the pointer and the
    /// others close the gap; let go, it opens in a window of its own.
    pub torn: bool,
}

/// Where a dragged tab would land: the gap's slot among the other tabs (see
/// [`landing_slot`]) and the drop target that is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Landing {
    pub slot: usize,
    pub target: (usize, Option<u32>),
}

/// A tab of another window hovering over this strip (see `crate::window_registry`): a gap opens
/// where it would be adopted and its pill shows there.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct External {
    /// The pointer's place along the strip (window pt).
    pub x: f32,
    pub title: String,
}

/// The tab bar's widths (pt), from `[layout]` and `controls.tab_bar`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    pub min: f32,
    pub icon: f32,
    pub pinned: f32,
    pub always_titles: bool,
    pub compact_active: f32,
    pub compact_editing: f32,
    pub compact_max: f32,
}

/// What the tab bar shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    /// The separate strip's slot (pt), while it is shown.
    pub slot: Option<Frame>,
    pub tabs: Vec<Tab>,
    pub chips: Vec<Chip>,
    pub private: bool,
    /// A narrow window: the compact bar shows the selected tab only.
    pub narrow: bool,
    pub editing: bool,
    pub drag: Option<Dragging>,
    /// The tab let go, sliding into its place (lifted until it is there); `true`: let go
    /// just now (its slide starts with this frame).
    pub settling: Option<(ViewId, bool)>,
    /// Closed with the pointer on the tabs: they keep this width until it leaves.
    pub hold: Option<f32>,
    /// The strip's shade when the page's colour tints the bar (`None`: the scheme's,
    /// `controls.tab_bar.bar_fill_*`).
    pub bar_fill: Option<[f32; 4]>,
    /// The separate strip is heading in (not a lone tab).
    pub strip_in: bool,
    /// The torn tab's window shows and follows the pointer: no floating copy here.
    pub tear_window: bool,
    /// A tab of another window is over the strip.
    pub external: Option<External>,
    /// The layout style is the compact one (the target of a switch that may still be sliding).
    pub compact_style: bool,
    pub metrics: Metrics,
}

pub(crate) fn state(b: &Browser) -> State {
    let config = &b.config;
    let bar = b.chrome.kit_bar();
    // The strip is there while it is shown, also while it slides away after a switch to the
    // compact style.
    let slot = b.chrome.kit_slot(&b.ui, KitSlot::TabBar);
    if bar.bare {
        return State::default();
    }
    let tabs = &b.tabs;
    let audio = config.tabs.show_audio_indicator;
    // Tab groups are tab sets (Safari): the bar shows one set, so no chips or colour markers.
    let chips = false;
    let mut out = State {
        slot,
        private: b.private_mode,
        narrow: bar.narrow,
        editing: b.address_editing(),
        drag: b.toolbar_ui_drag(),
        settling: b.bar_settling,
        hold: b.tab_hold,
        strip_in: b.chrome.strip_aimed_in(),
        tear_window: b.tear_window_shown(),
        compact_style: config.layout.tab_bar == TabBarStyle::Compact,
        external: b.incoming.as_ref().map(|i| External { x: i.at.0, title: i.title.clone() }),
        metrics: metrics(config),
        ..State::default()
    };
    let mut last_group = None;
    for (i, tab) in tabs.all().iter().enumerate() {
        let group = tab.group.and_then(|id| tabs.group(id));
        if tab.group != last_group {
            last_group = tab.group;
            if chips && let Some(g) = group {
                out.chips.push(Chip {
                    id: g.id,
                    name: crate::chrome::group_title(g),
                    color: g.color.color().to_f32(),
                    before: out.tabs.len(),
                });
            }
        }
        if chips && !tabs.is_shown(i) {
            continue;
        }
        out.tabs.push(Tab {
            view: tab.view,
            index: i,
            title: tab.label(),
            favicon: b.kit_favicon(&tab.url),
            active: i == tabs.active_index(),
            pinned: tab.pinned,
            audio: (audio && (tab.playing_media || tab.muted)).then_some(tab.muted),
            recording: crate::permission_prompt::capture_icon(tab.capture).map(|(_, c)| c.to_f32()),
            group: tab.group,
            group_color: None,
        });
    }
    out
}

fn metrics(config: &Config) -> Metrics {
    let l = &config.layout;
    Metrics {
        min: l.tab_min_width,
        icon: l.tab_icon_width.min(l.tab_min_width),
        pinned: l.pinned_tab_width,
        always_titles: l.always_show_tab_titles,
        compact_active: l.tab_width,
        compact_editing: l.compact_address_width,
        compact_max: if l.compact_tab_max_width > 0.0 { l.compact_tab_max_width } else { f32::INFINITY },
    }
}

/// How the tabs share a row `room` wide.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Widths {
    /// Each unpinned tab (the compact selected one aside).
    pub tab: f32,
    pub pinned: f32,
    /// Titles are shown.
    pub titles: bool,
    /// The row's whole width (more than `room` when it scrolls).
    pub total: f32,
}

/// Separate: `flexible` tabs and `pinned` pinned ones share `room`; a held width caps them.
pub(crate) fn separate_widths(
    m: &Metrics,
    room: f32,
    flexible: usize,
    pinned: usize,
    pinned_side: f32,
    hold: Option<f32>,
) -> Widths {
    let pinned_w = if m.pinned > 0.0 { m.pinned } else { pinned_side };
    let rest = (room - pinned as f32 * pinned_w).max(0.0);
    let mut tab = if flexible == 0 { 0.0 } else { rest / flexible as f32 };
    if let Some(h) = hold {
        tab = crate::tabclose::held_width(tab, Some(h));
    }
    let floor = if m.always_titles { m.min } else { m.icon };
    let tab = tab.max(floor);
    let titles = m.always_titles || tab >= m.min;
    let total = pinned as f32 * pinned_w + flexible as f32 * tab;
    Widths { tab, pinned: pinned_w, titles, total }
}

/// Compact: the selected tab is `active` wide; the `others` share the rest up to their
/// maximum. Returns (selected width, others' widths, how many others fit).
pub(crate) fn compact_widths(m: &Metrics, room: f32, others: usize, editing: bool) -> (f32, f32, usize) {
    let wanted = if editing { m.compact_editing } else { m.compact_active };
    if others == 0 {
        return (room.max(0.0), 0.0, 0);
    }
    let floor = if m.always_titles { m.min } else { m.icon };
    let active = wanted.min(room).max(0.0);
    let rest = (room - active).max(0.0);
    let each = (rest / others as f32).min(m.compact_max);
    if each >= floor {
        return (active, each, others);
    }
    let fit = (rest / floor).floor() as usize;
    (active, floor, fit.min(others))
}

/// The key of the separate strip's reveal spring (0 gone, 1 shown).
const STRIP_REVEAL: &str = "tabbar-reveal";
/// The key of the layout style's spring (0 separate, 1 compact): only used to know whether a
/// switch is still moving.
const STRIP_STYLE: &str = "tabbar-style";
/// The key of the strip's contents spring (0 faded out and slid up, 1 shown).
const STRIP_CONTENT: &str = "tabbar-content";

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &State, _window: &WindowView) {
    // The strip's height eases in and out with `motion.tab_bar` (the page's room follows it:
    // `tab_bar_after_kit`); its contents fade and slide in a little behind it
    // (`motion.tab_bar_content`).
    // While the layout style switches (separate <-> compact) the strip, its contents, the compact
    // tabs and the address field all run on `motion.tab_bar_layout`, so they move as one.
    let style_target = f32::from(s.compact_style);
    let style = ui.animated(STRIP_STYLE, style_target, axion_kit::MotionToken::TabBarLayout);
    let switching = style != style_target;
    let (reveal_token, content_token) = if switching {
        (axion_kit::MotionToken::TabBarLayout, axion_kit::MotionToken::TabBarLayout)
    } else {
        (axion_kit::MotionToken::TabBar, axion_kit::MotionToken::TabBarContent)
    };
    let target = if s.strip_in { 1.0 } else { 0.0 };
    let reveal = ui.animated(STRIP_REVEAL, target, reveal_token);
    let content = ui.animated(STRIP_CONTENT, target, content_token);
    let Some(slot) = s.slot else {
        // The compact bar's tabs are the toolbar's; one torn off floats here all the same.
        torn_tab(ui, s);
        return;
    };
    let t = ui.theme().theme.controls.tab_bar.clone();
    let slot = strip_of(slot, &t);
    let cell_h = t.tab_height.min(slot.size.y);
    let room = (slot.size.x - 2.0 * t.inset_x).max(0.0);
    let chips_w = s.chips.len() as f32 * chip_width(ui, s);
    let pinned = s.tabs.iter().filter(|t| t.pinned).count();
    // A tab of another window hovering here takes a place too: the others make room for it.
    let extra = usize::from(s.external.is_some());
    let w0 = separate_widths(&s.metrics, room - chips_w, s.tabs.len() - pinned, pinned, cell_h, s.hold);
    let w =
        separate_widths(&s.metrics, room - chips_w, s.tabs.len() - pinned + extra, pinned, cell_h, s.hold);
    // Clipped to the slot: while the sidebar slides, the tabs' layout animation must not draw
    // them over it.
    let slide = (1.0 - content.clamp(0.0, 1.0)) * ui.theme().theme.motion.tab_bar_slide;
    let mut area = ui.row("tabbar", |ui| {
        bar_background(ui, slot, s.bar_fill, &t);
        ui.element("lead").width(t.inset_x).height(0.0);
        let track_key = Ui::<ScreenMsg>::key_for("tabbar/track");
        let offset = ui.state(track_key).map_or(0.0, |st| st.slots[0]);
        let max_offset = (w.total + chips_w - room).max(0.0);
        let offset = offset.clamp(0.0, max_offset);
        let track = ui.element("track").height(cell_h).grow(1.0).sense(Sense::SCROLL);
        let track = track.clip().children(|ui| {
            // Where the hovering tab would go: by the tabs' places before it made room (so the
            // gap opening does not move the slot under the pointer).
            let ext = s.external.as_ref().map(|e| {
                let widths: Vec<f32> =
                    s.tabs.iter().map(|t| if t.pinned { w0.pinned } else { w0.tab }).collect();
                let start = slot.origin.x + t.inset_x + chips_w - offset;
                (crate::window_registry::slot_at(e.x, start, &widths), e)
            });
            ui.row("tabs", |ui| tab_row(ui, s, w, cell_h, offset, slot, ext))
                .height(cell_h)
                .scroll_offset([offset, slide])
                .opacity(content)
                .animate_layout_with(axion_kit::MotionToken::Reorder);
        });
        let track = track.response();
        // Wheel and touchpad scroll the row sideways (a vertical wheel too).
        let delta = track.events.scroll[0] + track.events.scroll[1] * t.wheel_factor;
        if delta != 0.0 && max_offset > 0.0 {
            let next = (offset + delta).clamp(0.0, max_offset);
            if let Some(st) = ui.state_mut(track_key) {
                st.slots[0] = next;
            }
            let now = ui.time();
            ui.request_wake(now);
        }
        // The selected tab comes into view when it changes.
        let active = s.tabs.iter().position(|t| t.active).map_or(-1.0, |i| i as f32);
        if let Some(st) = ui.state_mut(track_key)
            && st.slots[1] != active + 1.0
        {
            st.slots[1] = active + 1.0;
            if let Some(x) = tab_x(s, w, chips_w, active as usize) {
                let tab_w = if s.tabs[active as usize].pinned { w.pinned } else { w.tab };
                let shown = st.slots[0].max(x + tab_w - room).min(x).clamp(0.0, max_offset);
                if shown != st.slots[0] {
                    st.slots[0] = shown;
                    let now = ui.time();
                    ui.request_wake(now);
                }
            }
        }
        if s.hold.is_some() && !track.hovered {
            ui.send(ScreenMsg::TabBar(Msg::ReleaseHold));
        }
        ui.element("trail").width(t.inset_x).height(0.0);
    });
    // The strip's shade fades with the square root of its height (it is gone before it is small).
    let strip_alpha = reveal.clamp(0.0, 1.0).sqrt();
    // Top-anchored, so the shrinking height wipes the strip away upwards (the row keeps its
    // place inside it).
    let node = area.node();
    area.ui().style_mut(node).padding.top = taffy::LengthPercentage::length(0.5 * (slot.size.y - cell_h));
    area.at([slot.origin.x, slot.origin.y])
        .height(slot.size.y * reveal.clamp(0.0, 1.0))
        .align(axion_kit::Align::Start)
        .width(slot.size.x)
        .clip()
        // Its glass (the selected tab) shows the tabs under it, never the page beside the bar.
        .backdrop_clip()
        .opacity(strip_alpha);
    torn_tab(ui, s);
}

/// The strip in its row `slot`: inset by `strip_inset_x` / `strip_inset_y` (Safari's strip
/// is a capsule clear of the window's edges).
fn strip_of(slot: Frame, t: &axion_config::TabBar) -> Frame {
    let (x, y) = (t.strip_inset_x.max(0.0), t.strip_inset_y.max(0.0));
    Frame::new(
        slot.origin.x + x,
        slot.origin.y + y,
        (slot.size.x - 2.0 * x).max(0.0),
        (slot.size.y - 2.0 * y).max(0.0),
    )
}

/// The strip's capsule: its shade (`fill` when the page tints the bar, else the scheme's) and a
/// hairline around it.
fn bar_background(ui: &mut Ui<ScreenMsg>, strip: Frame, fill: Option<[f32; 4]>, t: &axion_config::TabBar) {
    let dark = ui.theme().theme.scheme == axion_kit::Scheme::Dark;
    let (shade, border) =
        if dark { (t.bar_fill_dark, t.bar_border_dark) } else { (t.bar_fill_light, t.bar_border_light) };
    let fill = fill.unwrap_or(shade);
    let line = t.bar_border_width.max(0.0);
    let n = ui.element("strip").capsule().node();
    let st = ui.style_mut(n);
    st.position = taffy::Position::Absolute;
    st.inset.left = taffy::LengthPercentageAuto::length(0.0);
    st.inset.top = taffy::LengthPercentageAuto::length(0.0);
    st.size = taffy::Size {
        width: taffy::Dimension::length(strip.size.x),
        height: taffy::Dimension::length(strip.size.y),
    };
    if fill[3] > 0.0 {
        ui.paint(n, PaintOp::Fill { color: Ink::Rgba(fill), inset: 0.0 });
    }
    if border[3] > 0.0 && line > 0.0 {
        ui.paint(n, PaintOp::Stroke { color: Ink::Rgba(border), width: line, inset: 0.0 });
    }
}

/// Where tab `i` starts in the row (pt, before scrolling).
fn tab_x(s: &State, w: Widths, chips_w: f32, i: usize) -> Option<f32> {
    if i >= s.tabs.len() {
        return None;
    }
    let chip = if s.chips.is_empty() { 0.0 } else { chips_w / s.chips.len() as f32 };
    let mut x = 0.0;
    for (k, tab) in s.tabs.iter().enumerate() {
        x += chip * s.chips.iter().filter(|c| c.before == k).count() as f32;
        if k == i {
            return Some(x);
        }
        x += if tab.pinned { w.pinned } else { w.tab };
    }
    None
}

fn chip_width(ui: &Ui<ScreenMsg>, s: &State) -> f32 {
    if s.chips.is_empty() { 0.0 } else { ui.theme().layout.toolbar_cell_width * 2.5 }
}

/// The separate strip's tabs (and chips), with the dragged one floating at the pointer.
fn tab_row(
    ui: &mut Ui<ScreenMsg>,
    s: &State,
    w: Widths,
    cell_h: f32,
    offset: f32,
    slot: Frame,
    ext: Option<(usize, &External)>,
) {
    let chip_w = chip_width(ui, s);
    let chips_w = chip_w * s.chips.len() as f32;
    let dragging = s.drag.and_then(|d| s.tabs.iter().position(|t| t.view == d.view).map(|i| (i, d)));
    // Where the dragged tab would land, and the row with a gap there (none while it is torn
    // off: the others close up).
    let hysteresis = ui.theme().theme.controls.tab_bar.drag_hysteresis;
    let landing = dragging.map(|(i, d)| landing_of(s, w, chips_w, i, d, hysteresis));
    let gap_at = landing.filter(|_| !dragging.is_some_and(|(_, d)| d.torn)).map(|l| l.slot);
    let mut shown = 0;
    let neighbours_quiet = quiet_neighbours(ui, s, "tabbar/track/tabs");
    selection_pills(ui, s, w, chips_w, cell_h, dragging.map(|(i, _)| i), gap_at);
    // A tab that just opened grows in from nothing (one at a time: a whole set shown at once
    // just appears); a closed one fades where it was while the others close up.
    let row_key = ui.parent_key();
    let row_known = ui.state(row_key).is_some();
    let fresh: Vec<ViewId> = s
        .tabs
        .iter()
        .filter(|t| ui.state(row_key.child(&("tab", t.view.0))).is_none())
        .map(|t| t.view)
        .collect();
    let grows = (row_known && fresh.len() == 1).then(|| fresh[0]);
    for (k, tab) in s.tabs.iter().enumerate() {
        for chip in s.chips.iter().filter(|c| c.before == k) {
            group_chip(ui, chip, chip_w, cell_h);
        }
        if dragging.is_some_and(|(i, _)| i == k) {
            continue;
        }
        if ext.is_some_and(|(at, _)| at == shown) {
            ui.element("ext-gap").width(w.tab).height(cell_h);
        }
        if let Some((i, _)) = dragging.filter(|_| gap_at == Some(shown)) {
            let gap_w = if s.tabs[i].pinned { w.pinned } else { w.tab };
            ui.element("drop-gap").width(gap_w).height(cell_h);
        }
        let width = if tab.pinned { w.pinned } else { w.tab };
        let grown = ui.animated(
            ("grow", tab.view.0),
            if grows == Some(tab.view) { 0.0 } else { 1.0 },
            axion_kit::MotionToken::Layout,
        );
        let width = width * grown;
        let separator = k > 0 && neighbours_quiet.get(k).copied().unwrap_or(false);
        // The tab let go stays lifted (above the selected tab's glass) until it is in place.
        let mut lifted = false;
        if let Some((view, fresh)) = s.settling.filter(|(view, _)| *view == tab.view) {
            let key = Ui::<ScreenMsg>::key_for(&format!("tabbar/track/tabs/tab-{}", view.0));
            lifted = fresh || ui.state(key).is_some_and(|st| st.is_sliding());
            if fresh || !lifted {
                ui.send(ScreenMsg::TabBar(Msg::Settled(!lifted)));
            }
        }
        let lift = if lifted { Lift::Lifted } else { Lift::Flat };
        tab_widget(ui, s, tab, width, cell_h, w.titles, separator, None, lift, landing);
        shown += 1;
    }
    if let Some((at, e)) = ext {
        if at >= shown {
            ui.element("ext-gap").width(w.tab).height(cell_h);
        }
        // Its pill floats over the gap, like a dragged tab does.
        let before: f32 = s.tabs.iter().take(at).map(|t| if t.pinned { w.pinned } else { w.tab }).sum();
        let inset = ui.theme().theme.controls.tab_bar.inset_x;
        let x = slot.origin.x + inset + before - offset;
        let y = slot.origin.y + (slot.size.y - cell_h) / 2.0;
        let pill = Tab {
            view: ViewId(u32::MAX - 1),
            index: usize::MAX,
            title: e.title.clone(),
            favicon: None,
            active: true,
            pinned: false,
            audio: None,
            recording: None,
            group: None,
            group_color: None,
        };
        tab_widget(ui, s, &pill, w.tab, cell_h, w.titles, false, Some([x, y]), Lift::Lifted, None);
    }
    if let Some((i, d)) = dragging {
        if gap_at.is_some_and(|g| g >= shown) {
            let gap_w = if s.tabs[i].pinned { w.pinned } else { w.tab };
            ui.element("drop-gap").width(gap_w).height(cell_h);
        }
        // The dragged tab floats over the others at the pointer, its own size (no stretch).
        let x0 = tab_x(s, w, chips_w, i).unwrap_or(0.0);
        let inset = ui.theme().theme.controls.tab_bar.inset_x;
        let room = slot.size.x - 2.0 * inset;
        let width = if s.tabs[i].pinned { w.pinned } else { w.tab };
        let x =
            (slot.origin.x + inset + x0 + d.dx - offset).clamp(slot.origin.x, slot.origin.x + inset + room);
        let y = slot.origin.y + (slot.size.y - cell_h) / 2.0;
        // Torn off, the strip clips it: it is drawn at the pointer outside the strip
        // ([`torn_tab`]) and stays here unseen, the widget that gets the drag.
        let lift = if d.torn { Lift::Hidden } else { Lift::Lifted };
        tab_widget(ui, s, &s.tabs[i], width, cell_h, w.titles, false, Some([x, y]), lift, landing);
    }
}

/// The selection's glass while the selection changes: no travel from tab to tab. The glass of
/// the tab that was selected fades out in place (`motion.tab_select_out`), and the newly
/// selected tab's fades and scales in on the tab itself (`motion.tab_select_in`, from
/// `motion.tab_select_scale_from`). Each tab keeps how much of the glass it has (`pill_k`: 1
/// selected, 0 not); at rest the selected tab's face is the glass and there is no widget here.
/// None for a tab that is lifted (dragged, settling), which is glass itself.
fn selection_pills(
    ui: &mut Ui<ScreenMsg>,
    s: &State,
    w: Widths,
    chips_w: f32,
    cell_h: f32,
    dragged: Option<usize>,
    gap_at: Option<usize>,
) {
    let inset = ui.theme().theme.controls.tab_bar.pill_inset;
    let from = ui.theme().theme.motion.tab_select_scale_from;
    for (i, tab) in s.tabs.iter().enumerate() {
        if dragged == Some(i) || s.settling.is_some_and(|(view, _)| view == tab.view) {
            continue;
        }
        let (target, token) = if tab.active {
            (1.0, axion_kit::MotionToken::TabSelectIn)
        } else {
            (0.0, axion_kit::MotionToken::TabSelectOut)
        };
        let k = ui.animated(("pill", tab.view.0), target, token).clamp(0.0, 1.0);
        if k <= PILL_GONE || (tab.active && k >= PILL_DONE) {
            continue;
        }
        let width = if tab.pinned { w.pinned } else { w.tab };
        let mut x = tab_x(s, w, chips_w, i).unwrap_or(0.0);
        if let Some(d) = dragged {
            // The dragged tab is out of the row and its gap is elsewhere.
            let dw = if s.tabs[d].pinned { w.pinned } else { w.tab };
            let shown = if d < i { i - 1 } else { i };
            x += if d < i { -dw } else { 0.0 } + if gap_at.is_some_and(|g| g <= shown) { dw } else { 0.0 };
        }
        let rect = pill_rect(x, width, cell_h, inset, k, from);
        let n = ui
            .element(("selection", tab.view.0))
            .capsule()
            .glass(Level::CHROME)
            .snap_layout()
            .opacity(k)
            .node();
        let st = ui.style_mut(n);
        st.position = taffy::Position::Absolute;
        st.inset.left = taffy::LengthPercentageAuto::length(rect.origin.x);
        st.inset.top = taffy::LengthPercentageAuto::length(rect.origin.y);
        st.size = taffy::Size {
            width: taffy::Dimension::length(rect.size.x),
            height: taffy::Dimension::length(rect.size.y),
        };
    }
}

/// How little of the glass counts as gone, and how much as there (the face's own glass takes
/// over).
const PILL_GONE: f32 = 0.004;
const PILL_DONE: f32 = 0.995;

/// The glass of a tab at `x` (its cell `width` x `height`) when it has `k` of it (0 to 1): the
/// resting pill (the cell less `inset`) scaled about its centre from `from` (at 0) to 1 (at 1).
/// It never moves: the centre is the tab's.
fn pill_rect(x: f32, width: f32, height: f32, inset: f32, k: f32, from: f32) -> Frame {
    let scale = from + (1.0 - from) * k.clamp(0.0, 1.0);
    let (w, h) = ((width - 2.0 * inset).max(0.0), (height - 2.0 * inset).max(0.0));
    let (sw, sh) = (w * scale, h * scale);
    Frame::new(x + inset + (w - sw) / 2.0, inset + (h - sh) / 2.0, sw, sh)
}

/// How much of the selection's glass tab `view` has (1 when it has none to animate).
fn pill_k(ui: &Ui<ScreenMsg>, view: ViewId) -> f32 {
    ui.state(ui.parent_key().child(&("pill", view.0))).map_or(1.0, |st| st.value.value())
}

/// The landing of tab `i` dragged by `d`: its slot among the others (from the slot shown last)
/// and the drop target.
fn landing_of(s: &State, w: Widths, chips_w: f32, i: usize, d: Dragging, hysteresis: f32) -> Landing {
    let width_of = |t: &Tab| if t.pinned { w.pinned } else { w.tab };
    let others: Vec<f32> =
        s.tabs.iter().enumerate().filter(|&(k, _)| k != i).map(|(_, t)| width_of(t)).collect();
    let left = tab_x(s, w, chips_w, i).unwrap_or(0.0) + d.dx;
    let slot = landing_slot(&others, width_of(&s.tabs[i]), left, d.slot, hysteresis);
    let rows = rows_of(s, w, chips_w);
    Landing { slot, target: bar_target_at(&rows, d.view, s.tabs[i].group, slot) }
}

/// The tabs' rows for [`bar_target_at`] (positions in the row, before scrolling).
fn rows_of(s: &State, w: Widths, chips_w: f32) -> Vec<SidebarRow> {
    s.tabs
        .iter()
        .enumerate()
        .map(|(k, t)| {
            let x = tab_x(s, w, chips_w, k).unwrap_or(0.0);
            let width = if t.pinned { w.pinned } else { w.tab };
            SidebarRow { view: t.view, frame: Frame::new(x, 0.0, width, 1.0), index: t.index, group: t.group }
        })
        .collect()
}

/// For each tab, whether the hairline before it shows: neither it nor the one before is
/// selected or hovered.
fn quiet_neighbours(ui: &Ui<ScreenMsg>, s: &State, row: &str) -> Vec<bool> {
    let hovered = |t: &Tab| {
        let path = format!("{row}/tab-{}", t.view.0);
        ui.state(Ui::<ScreenMsg>::key_for(&path)).is_some_and(|st| st.is_hovered())
    };
    let loud: Vec<bool> = s.tabs.iter().map(|t| t.active || hovered(t)).collect();
    (0..s.tabs.len()).map(|k| k > 0 && !loud[k] && !loud[k - 1]).collect()
}

/// A tab group's chip: its colour and name; a click folds the group.
fn group_chip(ui: &mut Ui<ScreenMsg>, chip: &Chip, width: f32, height: f32) {
    let r = ui
        .row(("chip", chip.id), |ui| {
            let dot = ui.element("dot").width(8.0).height(8.0).circle().node();
            ui.paint(dot, PaintOp::Fill { color: Ink::Rgba(chip.color), inset: 0.0 });
            ui.label(&chip.name).text_role(axion_kit::TextRole::Footnote).shrink(1.0);
        })
        .width(width)
        .height(height)
        .gap(6.0)
        .padding_x(8.0)
        .sense(Sense::CLICK)
        .capsule()
        .response();
    if r.clicked() {
        ui.send(ScreenMsg::TabBar(Msg::ToggleGroup(chip.id)));
    }
    if r.context_click().is_some() {
        ui.send(ScreenMsg::TabBar(Msg::GroupMenu(chip.id, frame(&r))));
    }
}

fn frame(r: &Response) -> Frame {
    Frame::new(r.rect.x, r.rect.y, r.rect.w, r.rect.h)
}

/// One tab: glass pill when selected, hover shine, close at the left on hover, favicon and title
/// centred, speaker at the right; `at`: floating there (dragged).
/// The opacity of a hidden tab (not a look: it is not drawn at all).
const UNSEEN: f32 = 0.0;

/// How a tab lies on the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lift {
    Flat,
    /// Dragged or settling: floating glass above the others.
    Lifted,
    /// Torn off: drawn elsewhere, unseen here.
    Hidden,
}

/// The tab torn off the strip, at the pointer where it was grabbed (anywhere in the window,
/// above everything of the strip).
fn torn_tab(ui: &mut Ui<ScreenMsg>, s: &State) {
    if s.tear_window {
        return;
    }
    let Some((tab, d)) =
        s.drag.filter(|d| d.torn).and_then(|d| Some((s.tabs.iter().find(|t| t.view == d.view)?, d)))
    else {
        return;
    };
    let t = ui.theme().theme.controls.tab_bar.clone();
    let (width, cell_h, titles) = match s.slot.map(|slot| strip_of(slot, &t)) {
        Some(slot) => {
            let cell_h = t.tab_height.min(slot.size.y);
            let room = (slot.size.x - 2.0 * t.inset_x).max(0.0);
            let pinned = s.tabs.iter().filter(|t| t.pinned).count();
            let w = separate_widths(&s.metrics, room, s.tabs.len() - pinned, pinned, cell_h, s.hold);
            (if tab.pinned { w.pinned } else { w.tab }, cell_h, w.titles)
        }
        // Compact: a tab of the smallest width that still shows its title.
        None => {
            let h = ui.theme().layout.capsule_height;
            (if tab.pinned { h } else { s.metrics.min }, h, true)
        }
    };
    let at = [d.pos[0] - d.grab[0], d.pos[1] - d.grab[1]];
    ui.row("tabbar-torn", |ui| {
        tab_widget(ui, s, tab, width, cell_h, titles, false, Some(at), Lift::Lifted, None);
    });
}

#[allow(clippy::too_many_arguments)]
fn tab_widget(
    ui: &mut Ui<ScreenMsg>,
    s: &State,
    tab: &Tab,
    width: f32,
    height: f32,
    titles: bool,
    separator: bool,
    at: Option<[f32; 2]>,
    lift: Lift,
    landing: Option<Landing>,
) {
    let lifted = lift == Lift::Lifted;
    let t = ui.theme().theme.controls.tab_bar.clone();
    // The cell (`width` x `height`) takes the pointer and carries the hairline; the face, inset
    // in it, is what shows: glass when selected, flat otherwise; hover is the shine on it (`controls.hover_shine`).
    let face_w = (width - 2.0 * t.pill_inset).max(0.0);
    // The selected tab's glass is a widget of its own while it fades in (`selection_pills`).
    let in_row = s.slot.is_some() && at.is_none();
    let k = if in_row { pill_k(ui, tab.view) } else { 1.0 };
    let pill_fading = in_row && k < PILL_DONE;
    // Its glass shows under it (fading in, or out on a tab no longer selected): the tab's content
    // goes on the glass's layer, above it (content of the base layer lies below all glass).
    let on_glass = in_row && if tab.active { k < PILL_DONE } else { k > PILL_GONE };
    let face_h = (height - 2.0 * t.pill_inset).max(0.0);
    let mut b = ui
        .element(("tab", tab.view.0))
        .transition(axion_kit::Transition::Fade)
        .width(width)
        .min_width(width)
        .shrink(0.0)
        .height(height)
        .sense(Sense::DRAG)
        .horizontal()
        .align(axion_kit::Align::Center)
        .justify(axion_kit::Justify::Center);
    if let Some(at) = at {
        // Lifted: it follows the pointer at once; let go, it slides into its slot.
        b = b.at(at).snap_layout();
    }
    if on_glass {
        b = b.layer(Level::CHROME);
    }
    let node = b.node();
    let look = interaction(b.ui(), node);
    let ui_ref = b.ui();
    // A press on the close button shows hover on it alone (the tab loses its own): the button
    // stays while it is held, or the release would find it gone and the click lost.
    let close_held = {
        let path = ui_ref.parent_key().child(&("tab", tab.view.0)).child(&"face").child(&"close");
        ui_ref.state(path).is_some_and(|st| st.is_pressed())
    };
    let closable = (look.hovered || close_held) && !tab.pinned && at.is_none() && titles;
    // A roomy tab centres its icon and title between room for the close button at either end.
    // A narrow one (they would reach that room) gives the room to the title, and on hover the
    // close button takes the icon's place (Safari), so titles stay readable in a full bar.
    let labelled = titles && !tab.pinned;
    let roomy = labelled && {
        // Selected and other tabs share the weight (Safari), so the title measures plain.
        let title_w = ui_ref.measure_text(&tab.title, axion_kit::TextRole::Chrome, false, None)[0];
        t.favicon_size + t.favicon_gap + title_w <= face_w - 2.0 * (t.padding_x + t.close_size)
    };
    // The title's room when it is not roomy: the face less its padding, the icon, the
    // recording dot and the speaker's room.
    let recording_w = if tab.recording.is_some() { t.favicon_gap + 0.5 * t.favicon_size } else { 0.0 };
    let speaker_w = if tab.audio.is_some() { t.close_size } else { 0.0 };
    let title_room =
        (face_w - 2.0 * t.padding_x - speaker_w - t.favicon_size - t.favicon_gap - recording_w).max(0.0);
    let in_icon_place = closable && !roomy;
    let b = b.children(|ui| {
        if separator {
            let sep = ui.add_node(&"separator");
            let st = ui.style_mut(sep);
            st.position = taffy::Position::Absolute;
            st.inset.left = taffy::LengthPercentageAuto::length(-0.5 * t.separator_width);
            st.inset.top = taffy::LengthPercentageAuto::length(0.5 * (height - t.separator_height));
            st.size = taffy::Size {
                width: taffy::Dimension::length(t.separator_width),
                height: taffy::Dimension::length(t.separator_height),
            };
            ui.paint(
                sep,
                PaintOp::Fill { color: Ink::Role(ColorRole::Label, t.separator_opacity), inset: 0.0 },
            );
        }
        let mut face = ui
            .element("face")
            .width(face_w)
            .min_width(face_w)
            .shrink(0.0)
            .height(face_h)
            .clip()
            .capsule()
            .horizontal()
            .align(axion_kit::Align::Center)
            .justify(axion_kit::Justify::Center)
            // The face takes the hover too, so the shine stays inside it (also while pressed).
            .sense(Sense::HOVER)
            .shine(axion_kit::Shine::Own)
            // The selected tab's glass pill is long: its rim alone, no shine (flat tabs keep the fill).
            .no_shine();
        let face_node = face.node();
        if lifted {
            face = face.glass(Level::FLOATING);
        } else if tab.active && pill_fading {
            // The glass fades in under it ([`selection_pills`]); it is flat until it is there.
        } else if tab.active {
            face = face.glass(Level::CHROME);
        }
        let face = face.children(|ui| {
            if closable {
                let left =
                    if roomy { t.padding_x } else { t.padding_x + 0.5 * (t.favicon_size - t.close_size) };
                close_button(ui, tab, width, face_h, left, &t);
            }
            // The icon and the gap after it keep their size (items shrink by default, which let a
            // long title slide over the icon); only the title gives way.
            if in_icon_place {
                ui.element("favicon").width(t.favicon_size).height(t.favicon_size).shrink(0.0);
            } else if let Some(id) = tab.favicon {
                let n = ui
                    .element("favicon")
                    .width(t.favicon_size)
                    .height(t.favicon_size)
                    .shrink(0.0)
                    .corner(Corner::Radius(t.favicon_radius))
                    .node();
                ui.paint(n, PaintOp::Image { id, opacity: 1.0 });
            } else {
                // The globe stands in for the site icon at its size.
                let n = ui.element("favicon").width(t.favicon_size).height(t.favicon_size).shrink(0.0).node();
                let color = ColorRole::SecondaryLabel.into();
                let size = t.favicon_size;
                ui.paint(
                    n,
                    PaintOp::Icon { icon: Icon::Globe, weight: axion_kit::Weight::Regular, size, color },
                );
            }
            if titles && !tab.pinned {
                ui.element("gap").width(t.favicon_gap).height(0.0).shrink(0.0);
                // One line: the title keeps its width, its box clips it.
                ui.element("title")
                    .shrink(1.0)
                    .min_width(0.0)
                    .clip()
                    .horizontal()
                    .align(axion_kit::Align::Center)
                    .children(|ui| title(ui, &tab.title, title_room, false));
            }
            if let Some(color) = tab.recording.filter(|_| !tab.pinned) {
                ui.element("rec-gap").width(t.favicon_gap).height(0.0).shrink(0.0);
                let dot = ui
                    .element("recording")
                    .width(0.5 * t.favicon_size)
                    .height(0.5 * t.favicon_size)
                    .shrink(0.0)
                    .circle()
                    .node();
                ui.paint(dot, PaintOp::Fill { color: Ink::Rgba(color), inset: 0.0 });
            }
            if let Some(muted) = tab.audio.filter(|_| titles && !tab.pinned) {
                speaker(ui, tab, muted, face_h, &t);
            }
            if let Some(color) = tab.group_color {
                let marker = ui.element("group").capsule().node();
                let st = ui.style_mut(marker);
                st.position = taffy::Position::Absolute;
                let mw = face_w * t.group_marker_share;
                st.inset.left = taffy::LengthPercentageAuto::length(0.5 * (face_w - mw));
                st.inset.bottom = taffy::LengthPercentageAuto::length(0.0);
                st.size = taffy::Size {
                    width: taffy::Dimension::length(mw),
                    height: taffy::Dimension::length(t.group_marker_height),
                };
                ui.paint(marker, PaintOp::Fill { color: Ink::Rgba(color), inset: 0.0 });
            }
        });
        match (labelled, roomy) {
            (true, true) => {
                face.padding_x(t.padding_x + t.close_size);
            }
            (true, false) => {
                // The speaker keeps its room at the right.
                let right = t.padding_x + if tab.audio.is_some() { t.close_size } else { 0.0 };
                let mut face = face.padding_x(t.padding_x);
                face.ui().style_mut(face_node).padding.right = taffy::LengthPercentage::length(right);
            }
            _ => {}
        }
    });
    let b = if tab.pinned { b.tooltip(&tab.title) } else { b };
    let b = if lift == Lift::Hidden { b.opacity(UNSEEN) } else { b };
    let r = b.response();
    tab_events(ui, s, tab, &r, width, landing);
}

/// What a tab's press, drag, clicks and right click do.
fn tab_events(
    ui: &mut Ui<ScreenMsg>,
    s: &State,
    tab: &Tab,
    r: &Response,
    width: f32,
    landing: Option<Landing>,
) {
    if let Some(d) = r.drag().filter(|d| d.active) {
        let dx = d.pos[0] - d.start[0];
        // The first frame: it lands where it is.
        let landing = landing.unwrap_or_else(|| Landing {
            slot: s.tabs.iter().position(|t| t.view == tab.view).unwrap_or(0),
            target: (tab.index, tab.group),
        });
        ui.send(ScreenMsg::TabBar(Msg::Drag {
            view: tab.view,
            dx,
            start: d.start,
            pos: d.pos,
            origin: [r.rect.x, r.rect.y],
            landing,
            released: d.released,
        }));
    } else if r.clicked() && !tab.active {
        ui.send(ScreenMsg::TabBar(Msg::Select(tab.view)));
    }
    if r.middle_click().is_some() {
        ui.send(ScreenMsg::TabBar(Msg::Close(tab.view, width)));
    }
    if r.context_click().is_some() {
        ui.send(ScreenMsg::TabBar(Msg::Menu(tab.view, frame(r))));
    }
}

/// A tab's title, cut with an ellipsis to `room` pt (its box clips what is left over).
fn title(ui: &mut Ui<ScreenMsg>, text: &str, room: f32, emphasized: bool) {
    let text = ellipsized(ui, text, axion_kit::TextRole::Chrome, emphasized, room);
    ui.label(&text).text_role(axion_kit::TextRole::Chrome).shrink(0.0);
}

/// `text` as it fits one line `room` pt wide: whole, or cut at a character with "…" after it
/// (Safari's tail truncation; the kit's labels only clip).
pub(crate) fn ellipsized<M>(
    ui: &mut Ui<M>,
    text: &str,
    role: axion_kit::TextRole,
    emphasized: bool,
    room: f32,
) -> String {
    const ELLIPSIS: char = '…';
    let fits = |ui: &mut Ui<M>, s: &str| ui.measure_text(s, role, emphasized, None)[0] <= room + 0.5;
    if fits(ui, text) {
        return text.to_owned();
    }
    let cuts: Vec<usize> = text.char_indices().map(|(i, _)| i).skip(1).collect();
    let cut_at = |n: usize| format!("{}{ELLIPSIS}", text[..cuts[n]].trim_end());
    // The longest prefix that fits with the ellipsis (binary search over the cut points).
    let (mut lo, mut hi) = (0usize, cuts.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if fits(ui, &cut_at(mid - 1)) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo == 0 { ELLIPSIS.to_string() } else { cut_at(lo - 1) }
}

/// The hover close button at a tab's left edge, `left` pt in.
fn close_button(
    ui: &mut Ui<ScreenMsg>,
    tab: &Tab,
    width: f32,
    height: f32,
    left: f32,
    t: &axion_config::TabBar,
) {
    let mut b = ui.element("close").width(t.close_size).height(t.close_size).circle().sense(Sense::CLICK);
    let node = b.node();
    {
        let ui = b.ui();
        let st = ui.style_mut(node);
        st.position = taffy::Position::Absolute;
        st.inset.left = taffy::LengthPercentageAuto::length(left);
        st.inset.top = taffy::LengthPercentageAuto::length(0.5 * (height - t.close_size));
        // Hover: the shine (`controls.hover_shine`), no round wash.
        axion_kit::controls::common::shine(ui, node, axion_kit::Shine::Own);
        ui.paint(
            node,
            PaintOp::Icon {
                icon: Icon::X,
                weight: axion_kit::Weight::Bold,
                size: t.close_glyph,
                color: ColorRole::SecondaryLabel.into(),
            },
        );
    }
    let r = b.tooltip(tr("Close Tab")).response();
    // A middle click on the button closes the tab as one on the tab does.
    if r.middle_click().is_some() {
        ui.send(ScreenMsg::TabBar(Msg::Close(tab.view, width)));
    }
    if r.clicked() {
        let others = ui.modifiers().alt;
        ui.send(ScreenMsg::TabBar(if others {
            Msg::CloseOthers(tab.view)
        } else {
            Msg::Close(tab.view, width)
        }));
    }
}

/// The speaker at a playing tab's right edge: a click mutes or unmutes.
fn speaker(ui: &mut Ui<ScreenMsg>, tab: &Tab, muted: bool, height: f32, t: &axion_config::TabBar) {
    let icon = if muted { Icon::Muted } else { Icon::Volume };
    let mut b = ui.element("speaker").width(t.close_size).height(t.close_size).circle().sense(Sense::CLICK);
    let node = b.node();
    {
        let ui = b.ui();
        let st = ui.style_mut(node);
        st.position = taffy::Position::Absolute;
        st.inset.right = taffy::LengthPercentageAuto::length(t.padding_x);
        st.inset.top = taffy::LengthPercentageAuto::length(0.5 * (height - t.close_size));
        let color = if muted { ColorRole::SecondaryLabel } else { ColorRole::Accent };
        ui.paint(
            node,
            PaintOp::Icon {
                icon,
                weight: axion_kit::Weight::Regular,
                size: t.speaker_size,
                color: color.into(),
            },
        );
    }
    let r = b.tooltip(if muted { tr("Unmute Tab") } else { tr("Mute Tab") }).response();
    if r.clicked() {
        ui.send(ScreenMsg::TabBar(Msg::Mute(tab.view)));
    }
}

/// The compact bar's tabs in the toolbar row, `width` wide: the selected tab is the address
/// field (`toolbar::address`), the others share the rest (a window of them around the selected
/// one when they don't all fit). Children of the toolbar's content row, so the field keeps
/// its key.
/// The compact bar in `width`; `blend` is how far the switch from the separate bar has come
/// (1 at rest: the others share their room; 0: the field has all of it), `fade` the others'
/// opacity.
pub(crate) fn compact(
    ui: &mut Ui<ScreenMsg>,
    s: &State,
    address: &mut Address,
    width: f32,
    blend: f32,
    fade: f32,
) {
    let t = ui.theme().theme.controls.tab_bar.clone();
    let height = ui.theme().layout.capsule_height;
    let active = s.tabs.iter().position(|t| t.active);
    let Some(active) = active.filter(|_| !s.narrow) else {
        toolbar::address(ui, address, width, s.tabs.iter().find(|t| t.active).and_then(|t| t.favicon));
        return;
    };
    let others = s.tabs.len() - 1;
    let (rest_active_w, each, fit) =
        compact_widths(&s.metrics, width - t.compact_gap * others as f32, others, s.editing);
    // Mid-switch the others grow out of (or shrink into) the field, which gives up (takes
    // back) their room; at rest this is exactly the plain layout.
    let blend = blend.clamp(0.0, 1.0);
    let active_w = if blend >= 1.0 { rest_active_w } else { rest_active_w * blend + width * (1.0 - blend) };
    let gap = t.compact_gap * blend;
    let mid = blend < 1.0;
    let titles = s.metrics.always_titles || each >= s.metrics.min;
    // The window of tabs shown around the selected one.
    let before_all = active;
    let after_all = others - before_all;
    let half = fit / 2;
    let before = before_all.min(half.max(fit.saturating_sub(after_all)));
    let after = (fit - before).min(after_all);
    let first = active - before;
    let last = active + after;
    let quiet_before = quiet_neighbours(ui, s, "toolbar/content/tabs-before");
    let quiet_after = quiet_neighbours(ui, s, "toolbar/content/tabs-after");
    let row = ui
        .row("tabs-before", |ui| {
            for (k, tab) in s.tabs.iter().enumerate().take(active).skip(first) {
                let w = (if tab.pinned { height } else { each }) * blend;
                tab_widget(
                    ui,
                    s,
                    tab,
                    w,
                    height,
                    titles,
                    k > first && quiet_before[k],
                    None,
                    Lift::Flat,
                    None,
                );
            }
        })
        .gap(gap)
        .opacity(fade);
    // Mid-switch the tabs are narrower than their content: clipped.
    (if mid { row.clip() } else { row }).animate_layout();
    if before > 0 {
        ui.element("before-gap").width(gap).height(0.0);
    }
    toolbar::address(ui, address, active_w, s.tabs[active].favicon);
    if after > 0 {
        ui.element("after-gap").width(gap).height(0.0);
    }
    let row = ui
        .row("tabs-after", |ui| {
            for (k, tab) in s.tabs.iter().enumerate().take(last + 1).skip(active + 1) {
                let w = (if tab.pinned { height } else { each }) * blend;
                tab_widget(
                    ui,
                    s,
                    tab,
                    w,
                    height,
                    titles,
                    k > active + 1 && quiet_after[k],
                    None,
                    Lift::Flat,
                    None,
                );
            }
        })
        .gap(gap)
        .opacity(fade);
    // Mid-switch the tabs are narrower than their content: clipped.
    (if mid { row.clip() } else { row }).animate_layout();
}

impl Browser {
    pub(super) fn tab_bar_message(&mut self, msg: Msg) {
        if self.is_locked() {
            return;
        }
        match msg {
            Msg::Select(view) => {
                if let Some(i) = self.tabs.index_of(view) {
                    self.select_tab(i);
                }
            }
            Msg::Close(view, width) => {
                if self.config.tabs.keep_width_while_closing && self.tabs.len() > 2 {
                    self.tab_hold = Some(width);
                }
                if let Some(i) = self.tabs.index_of(view) {
                    self.close_tab(i);
                }
            }
            Msg::CloseOthers(view) => {
                let others: Vec<ViewId> =
                    self.tabs.all().iter().filter(|t| t.view != view && !t.pinned).map(|t| t.view).collect();
                for other in others {
                    self.close_tab_in(self.private_mode, other);
                }
            }
            Msg::Mute(view) => {
                if let Some(i) = self.tabs.index_of(view) {
                    self.toggle_tab_mute_at(false, i);
                }
            }
            Msg::Menu(view, anchor) => self.open_tab_menu_at(view, self.private_mode, anchor),
            Msg::ToggleGroup(id) => self.toggle_tab_group(id),
            Msg::GroupMenu(id, anchor) => self.open_tab_group_menu_at(id, anchor, false),
            Msg::Drag { view, dx, start, pos, origin, landing, released } => {
                let (start, pos) = (glam::Vec2::from(start), glam::Vec2::from(pos));
                let grab = self
                    .bar_drag
                    .filter(|d| d.view == view)
                    .map_or(start - glam::Vec2::from(origin), |d| glam::Vec2::from(d.grab));
                let drag = Dragging {
                    view,
                    dx,
                    slot: landing.slot,
                    start: start.into(),
                    pos: pos.into(),
                    grab: grab.into(),
                    torn: self.bar_zone(pos) == Zone::TornOff,
                };
                self.bar_drag(drag, landing, released);
            }
            Msg::ReleaseHold => {
                self.tab_hold = None;
            }
            Msg::Settled(done) => {
                self.bar_settling =
                    if done { None } else { self.bar_settling.map(|(view, _)| (view, false)) };
            }
        }
    }

    /// Where a tab dragged out of the bar is at `p` (window pt): over the strip (the toolbar
    /// row for the compact bar), torn off it, or out of the window.
    pub(crate) fn bar_zone(&self, p: glam::Vec2) -> Zone {
        let slot = if self.config.layout.tab_bar == TabBarStyle::Separate {
            KitSlot::TabBar
        } else {
            KitSlot::Toolbar
        };
        let Some(home) = self.chrome.kit_slot(&self.ui, slot) else { return Zone::Home };
        let tabs = &self.config.tabs;
        let torn = self.bar_drag.is_some_and(|d| d.torn);
        drag_zone(
            home,
            self.logical_size(),
            p,
            crate::tabdrag::tear_distance(tabs, torn),
            tabs.drag_out_distance,
        )
    }

    /// A tab of the bar is dragged (or let go).
    fn bar_drag(&mut self, drag: Dragging, landing: Landing, released: bool) {
        let view = drag.view;
        self.tab_hold = None;
        if self.bar_drag_out == Some(view) {
            // It left the window as a system drag: the release is not a drop.
            if released {
                self.bar_drag_out = None;
            }
            return;
        }
        if !released {
            if self.bar_drag.is_none() {
                tracing::debug!(?view, "tab drag started (bar)");
            }
            if drag.torn != self.bar_drag.is_some_and(|d| d.torn) {
                tracing::debug!(?view, torn = drag.torn, "tab drag: torn off the bar, or back on it");
            }
            self.bar_drag = Some(drag);
            self.tear_drag(view, drag.start.into(), drag.pos.into(), drag.torn);
            return;
        }
        self.bar_drag = None;
        self.bar_settling = Some((view, true));
        if self.tear_released(view) {
            // A window of its own has the tab (it follows the pointer, or opens now).
            self.tabs_changed = true;
            return;
        }
        if crate::tabdrag::release_action(if drag.torn { Zone::TornOff } else { Zone::Home })
            == crate::tabdrag::Release::NewWindow
        {
            // Let go off the strip: the tab opens in a window of its own there.
            let place = self.torn_off_place(drag.start.into(), drag.pos.into());
            self.open_tab_in_new_window(view, self.private_mode, place);
            self.tabs_changed = true;
            return;
        }
        let target = landing.target;
        let private = self.private_mode;
        let Some(from) = self.tabs.index_of(view) else { return };
        let (index, tab_group) = target;
        let pinned = self.tabs.pinned_count();
        let was_pinned = self.tabs.all()[from].pinned;
        // Dropped among the pinned tabs it pins; a pinned tab dropped past them unpins.
        let pin = !was_pinned && index < pinned;
        let unpin = was_pinned && index >= pinned;
        if pin || unpin {
            if let Some(at) = self.tabs.set_pinned(from, pin) {
                self.tabs.move_tab(at, index);
            }
            tracing::info!(pinned = pin, "tab pinned by dragging");
            self.tabs_changed = true;
            return;
        }
        self.tab_dropped(view, private, Some(Target { private, index, tab_group, on_header: false }));
    }

    /// After a kit frame: the strip's spring gives the page its room (laid out again, as
    /// the sidebar's does). Returns whether it moved.
    pub(super) fn tab_bar_after_kit(&mut self) -> bool {
        let Some(k) = self.kit.ui().state(Ui::<ScreenMsg>::key_for(STRIP_REVEAL)).map(|s| s.value.value())
        else {
            return false;
        };
        if !self.chrome.set_strip_reveal(k) {
            return false;
        }
        self.update_layout();
        true
    }

    /// The bar's dragged tab, for the view.
    pub(crate) fn toolbar_ui_drag(&self) -> Option<Dragging> {
        self.bar_drag
    }

    /// The bar's tabs where the kit laid them out (pt): drop places for tabs handed over from
    /// another window.
    pub(crate) fn bar_tab_rows(&self) -> Vec<SidebarRow> {
        let compact = self.config.layout.tab_bar == TabBarStyle::Compact;
        self.tabs
            .all()
            .iter()
            .enumerate()
            .filter_map(|(i, tab)| {
                let path = if compact && i == self.tabs.active_index() {
                    toolbar::ADDRESS.to_owned()
                } else if compact {
                    let side = if i < self.tabs.active_index() { "tabs-before" } else { "tabs-after" };
                    format!("toolbar/content/{side}/tab-{}", tab.view.0)
                } else {
                    format!("tabbar/track/tabs/tab-{}", tab.view.0)
                };
                let frame = self.kit_frame_of(&path)?;
                Some(SidebarRow { view: tab.view, frame, index: i, group: tab.group })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metrics() -> Metrics {
        super::metrics(&Config::default())
    }

    /// Safari: the tabs share the whole strip equally, drop their titles below the minimum
    /// and scroll past the icon width (3, 12 and 40 tabs in a 1400 pt strip).
    #[test]
    fn tabs_share_the_strip_then_lose_titles_then_scroll() {
        let m = metrics();
        let room = 1380.0;
        let three = separate_widths(&m, room, 3, 0, 28.0, None);
        assert_eq!((three.tab, three.titles, three.total), (460.0, true, room));
        let twelve = separate_widths(&m, room, 12, 0, 28.0, None);
        assert!(twelve.titles && (twelve.tab - 115.0).abs() < 0.01, "{twelve:?}");
        let forty = separate_widths(&m, room, 40, 0, 28.0, None);
        assert!(!forty.titles, "icons only");
        assert_eq!(forty.tab, m.icon, "never narrower than an icon");
        assert!(forty.total > room, "the row scrolls");
        // Always show titles: the row scrolls at the minimum instead.
        let titled = separate_widths(&Metrics { always_titles: true, ..m }, room, 40, 0, 28.0, None);
        assert!(titled.titles && titled.tab == m.min);
    }

    #[test]
    fn pinned_tabs_are_squares_and_the_rest_share() {
        let m = metrics();
        let w = separate_widths(&m, 1000.0, 4, 2, 28.0, None);
        assert_eq!(w.pinned, 28.0);
        assert_eq!(w.tab, (1000.0 - 56.0) / 4.0);
        // A configured pinned width wins.
        let w = separate_widths(&Metrics { pinned: 40.0, ..m }, 1000.0, 4, 2, 28.0, None);
        assert_eq!(w.pinned, 40.0);
    }

    #[test]
    fn a_held_width_never_grows_the_tabs() {
        let m = metrics();
        let w = separate_widths(&m, 1000.0, 4, 0, 28.0, Some(200.0));
        assert_eq!(w.tab, 200.0, "held after a close");
        let w = separate_widths(&m, 1000.0, 8, 0, 28.0, Some(200.0));
        assert_eq!(w.tab, 125.0, "shrinks as usual when there is less room");
    }

    fn bar_state(tabs: usize) -> State {
        State {
            slot: Some(Frame::new(0.0, 52.0, 1000.0, 36.0)),
            tabs: (0..tabs)
                .map(|i| Tab {
                    view: ViewId(i as u32 + 1),
                    index: i,
                    title: format!("Tab {}", i + 1),
                    favicon: None,
                    active: i == 0,
                    pinned: false,
                    audio: None,
                    recording: None,
                    group: None,
                    group_color: None,
                })
                .collect(),
            metrics: metrics(),
            strip_in: true,
            ..State::default()
        }
    }

    struct Rig {
        ui: Ui<ScreenMsg>,
        s: State,
        t: f32,
    }

    impl Rig {
        fn new(s: State) -> Self {
            Self::with_config(s, &Config::default())
        }

        fn with_config(s: State, config: &Config) -> Self {
            let theme = axion_kit::KitTheme::from_config(config, axion_config::Scheme::Light);
            let mut rig = Self { ui: Ui::new(theme), s, t: 0.0 };
            rig.frame();
            rig.frame();
            rig
        }

        fn frame(&mut self) -> Vec<ScreenMsg> {
            let window = WindowView {
                size: glam::Vec2::new(1000.0, 700.0),
                fullscreen: false,
                button_colors: axion_kit::controls::window_buttons::WindowButtonColors::from_config(
                    &Config::default().window,
                ),
            };
            self.t += 0.05;
            let info = axion_kit::FrameInfo { viewport: [1000.0, 700.0], scale: 1.0, time: self.t };
            let s = &self.s;
            self.ui.frame(info, |ui| view(ui, s, &window));
            self.ui.drain_messages().collect()
        }

        fn rect(&self, path: &str) -> axion_kit::Rect {
            self.ui.rect_of(Ui::<ScreenMsg>::key_for(path)).unwrap_or_else(|| panic!("{path} laid out"))
        }

        fn input(&mut self, event: axion_kit::InputEvent) -> Vec<ScreenMsg> {
            self.ui.push_input(event);
            self.frame()
        }

        /// Hovers tab `view`, then clicks `button` at the centre of `path` (its own frame for
        /// each event, as the browser feeds them).
        fn click(&mut self, view: u32, path: &str, button: axion_kit::PointerButton) -> Vec<ScreenMsg> {
            use axion_kit::InputEvent;
            let tab = self.rect(&format!("tabbar/track/tabs/tab-{view}"));
            let mut out = self.input(InputEvent::PointerMoved([tab.x + tab.w / 2.0, tab.y + tab.h / 2.0]));
            out.extend(self.frame());
            let r = self.rect(path);
            out.extend(self.input(InputEvent::PointerMoved([r.x + r.w / 2.0, r.y + r.h / 2.0])));
            out.extend(self.input(InputEvent::PointerButton { button, pressed: true }));
            out.extend(self.input(InputEvent::PointerButton { button, pressed: false }));
            out.extend(self.frame());
            out
        }
    }

    /// The close button that shows on a hovered tab takes a click (the press must not take it
    /// away), a middle click on a tab or its button closes the tab, Alt-click closes the others,
    /// and a click on the tab selects it.
    #[test]
    fn close_button_middle_click_and_alt_click() {
        use axion_kit::PointerButton::{Middle, Primary};
        let mut rig = Rig::new(bar_state(4));
        let close = "tabbar/track/tabs/tab-3/face/close";
        let msgs = rig.click(3, close, Primary);
        assert!(msgs.iter().any(|m| matches!(m, ScreenMsg::TabBar(Msg::Close(ViewId(3), _)))), "{msgs:?}");
        assert!(!msgs.iter().any(|m| matches!(m, ScreenMsg::TabBar(Msg::Select(_)))), "{msgs:?}");
        // The selected tab's button too.
        let msgs = rig.click(1, "tabbar/track/tabs/tab-1/face/close", Primary);
        assert!(msgs.iter().any(|m| matches!(m, ScreenMsg::TabBar(Msg::Close(ViewId(1), _)))), "{msgs:?}");
        // Middle click: on the tab and on its close button.
        let msgs = rig.click(2, "tabbar/track/tabs/tab-2/face/title", Middle);
        assert!(msgs.iter().any(|m| matches!(m, ScreenMsg::TabBar(Msg::Close(ViewId(2), _)))), "{msgs:?}");
        let msgs = rig.click(4, "tabbar/track/tabs/tab-4/face/close", Middle);
        assert!(msgs.iter().any(|m| matches!(m, ScreenMsg::TabBar(Msg::Close(ViewId(4), _)))), "{msgs:?}");
        // Alt-click on the close button: the others go.
        let alt = axion_config::Modifiers { alt: true, ..Default::default() };
        rig.input(axion_kit::InputEvent::Modifiers(alt));
        let msgs = rig.click(3, close, Primary);
        assert!(msgs.contains(&ScreenMsg::TabBar(Msg::CloseOthers(ViewId(3)))), "{msgs:?}");
        rig.input(axion_kit::InputEvent::Modifiers(axion_config::Modifiers::default()));
        // A plain click on another tab selects it.
        let msgs = rig.click(2, "tabbar/track/tabs/tab-2/face/title", Primary);
        assert!(msgs.contains(&ScreenMsg::TabBar(Msg::Select(ViewId(2)))), "{msgs:?}");
        assert!(!msgs.iter().any(|m| matches!(m, ScreenMsg::TabBar(Msg::Close(..)))), "{msgs:?}");
    }

    /// A tab pulled down off the strip reports where the pointer is (the browser tears it off
    /// there); torn off, it floats at the pointer outside the strip's clip while the widget
    /// that has the drag stays unseen in the strip.
    #[test]
    fn a_tab_dragged_off_the_strip_floats_at_the_pointer() {
        use axion_kit::{InputEvent, PointerButton};
        let mut rig = Rig::new(bar_state(3));
        let tab = rig.rect("tabbar/track/tabs/tab-2");
        let start = [tab.x + tab.w / 2.0, tab.y + tab.h / 2.0];
        rig.input(InputEvent::PointerMoved(start));
        rig.input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        let to = [start[0] + 40.0, start[1] + 200.0];
        let msgs = rig.input(InputEvent::PointerMoved(to));
        let drag = msgs.iter().find_map(|m| match m {
            ScreenMsg::TabBar(Msg::Drag { view, start: s, pos, origin, released, .. }) => {
                Some((*view, *s, *pos, *origin, *released))
            }
            _ => None,
        });
        let (view, s0, pos, origin, released) = drag.expect("a drag message");
        assert_eq!((view, s0, pos, released), (ViewId(2), start, to, false));
        assert_eq!(origin, [tab.x, tab.y], "the tab's place when the drag began");
        // The browser found it torn off.
        let grab = [start[0] - origin[0], start[1] - origin[1]];
        rig.s.drag = Some(Dragging { view, dx: 40.0, slot: 1, start, pos: to, grab, torn: true });
        rig.frame();
        rig.frame();
        let torn = rig.rect("tabbar-torn/tab-2");
        assert_eq!([torn.x, torn.y], [to[0] - grab[0], to[1] - grab[1]], "under the pointer as grabbed");
        assert!(rig.ui.rect_of(Ui::<ScreenMsg>::key_for("tabbar/track/tabs/tab-2")).is_some(), "still there");
        // No gap among the others: tab 3 moved up next to tab 1.
        let (one, three) = (rig.rect("tabbar/track/tabs/tab-1"), rig.rect("tabbar/track/tabs/tab-3"));
        assert!((three.x - (one.x + one.w)).abs() < 1.0 || rig.ui.wants_frame(rig.t), "{one:?} {three:?}");
        let msgs = rig.input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        assert!(
            msgs.iter().any(|m| matches!(m, ScreenMsg::TabBar(Msg::Drag { released: true, .. }))),
            "the release reaches the browser: {msgs:?}"
        );
    }

    /// A new tab grows in from nothing; the selection's glass does not travel to a newly
    /// selected tab: it fades and scales in on the tab itself while the old one fades out in
    /// place (Reduce Motion aside).
    #[test]
    fn a_new_tab_grows_in_and_the_glass_does_not_travel() {
        let mut rig = Rig::new(bar_state(2));
        let built = |rig: &Rig, view: u32| {
            let path = format!("tabbar/track/tabs/selection-{view}");
            rig.ui.key_paths().contains(&path)
        };
        assert!(!built(&rig, 1), "at rest the selected tab's face is the glass");
        rig.s = bar_state(3);
        rig.frame();
        let new = rig.rect("tabbar/track/tabs/tab-3");
        let others = rig.rect("tabbar/track/tabs/tab-1");
        assert!(new.w < others.w / 2.0, "it starts narrow: {new:?}");
        for _ in 0..40 {
            rig.frame();
        }
        let new = rig.rect("tabbar/track/tabs/tab-3");
        assert!((new.w - rig.rect("tabbar/track/tabs/tab-1").w).abs() < 0.5, "then as wide as the others");
        // Select the third: its glass is on it from the first frame, scaled and faint; the first
        // tab's stays where it is and fades.
        for (i, t) in rig.s.tabs.iter_mut().enumerate() {
            t.active = i == 2;
        }
        rig.frame();
        rig.frame();
        let (first, third) = (rig.rect("tabbar/track/tabs/tab-1"), rig.rect("tabbar/track/tabs/tab-3"));
        assert!(built(&rig, 3) && built(&rig, 1), "both glasses are there: {:?}", rig.ui.key_paths());
        let inset = Config::default().controls.tab_bar.pill_inset;
        let mut last = 0.0;
        let mut seen = 0;
        for step in 0..30 {
            if !built(&rig, 3) {
                break;
            }
            seen += 1;
            let pill = rig.rect("tabbar/track/tabs/selection-3");
            let centre = (pill.x + pill.w / 2.0, pill.y + pill.h / 2.0);
            let tab_centre = (third.x + third.w / 2.0, third.y + third.h / 2.0);
            assert!(
                (centre.0 - tab_centre.0).abs() < 0.6 && (centre.1 - tab_centre.1).abs() < 0.6,
                "step {step}: centred on the new tab, no travel: {pill:?} {third:?}"
            );
            assert!(pill.w <= third.w - 2.0 * inset + 0.01, "step {step}: never bigger than at rest");
            assert!(pill.w >= (third.w - 2.0 * inset) * 0.95, "step {step}: starts near full size");
            if built(&rig, 1) {
                let old = rig.rect("tabbar/track/tabs/selection-1");
                assert!((old.x + old.w / 2.0 - (first.x + first.w / 2.0)).abs() < 0.6, "the old stays");
            }
            assert!(pill.w + 1e-3 >= last, "it grows monotonically: {} then {}", last, pill.w);
            last = pill.w;
            rig.frame();
        }
        assert!(seen >= 3, "the fade takes a few frames: {seen}");
        for _ in 0..40 {
            rig.frame();
        }
        assert!(!built(&rig, 3) && !built(&rig, 1), "there: the face is the glass again");
    }

    /// The strip's height eases from full to nothing and back with `motion.tab_bar`: it only
    /// ever moves one way, ends exactly on its resting value and the contents fade with it.
    /// A tab of another window hovering over the strip opens a gap at its slot and the others
    /// make room; its pill floats over the gap.
    #[test]
    fn a_tab_of_another_window_opens_a_gap_at_its_slot() {
        let mut rig = Rig::new(bar_state(3));
        let before: Vec<f32> = (1..=3).map(|i| rig.rect(&format!("tabbar/track/tabs/tab-{i}")).w).collect();
        // Over the second tab's right half: the slot is between tab 2 and tab 3.
        let x = rig.rect("tabbar/track/tabs/tab-2").x + before[1] * 0.75;
        rig.s.external = Some(External { x, title: "Dragged".into() });
        for _ in 0..40 {
            rig.frame();
        }
        let gap = rig.rect("tabbar/track/tabs/ext-gap");
        let (t2, t3) = (rig.rect("tabbar/track/tabs/tab-2"), rig.rect("tabbar/track/tabs/tab-3"));
        assert!(gap.x >= t2.x + t2.w - 0.5 && gap.x + gap.w <= t3.x + 0.5, "the gap lies between 2 and 3");
        let after: Vec<f32> = (1..=3).map(|i| rig.rect(&format!("tabbar/track/tabs/tab-{i}")).w).collect();
        assert!(after.iter().zip(&before).all(|(a, b)| a < b), "the tabs make room: {after:?} < {before:?}");
        assert!((gap.w - after[0]).abs() < 1.0, "the gap is a tab wide");
        // The pointer far left: before the first tab; far right: after the last.
        rig.s.external = Some(External { x: 2.0, title: "Dragged".into() });
        for _ in 0..40 {
            rig.frame();
        }
        assert!(rig.rect("tabbar/track/tabs/ext-gap").x < rig.rect("tabbar/track/tabs/tab-1").x);
        rig.s.external = Some(External { x: 990.0, title: "Dragged".into() });
        for _ in 0..40 {
            rig.frame();
        }
        assert!(rig.rect("tabbar/track/tabs/ext-gap").x > rig.rect("tabbar/track/tabs/tab-3").x);
        // It leaves: the tabs have their width back.
        rig.s.external = None;
        for _ in 0..40 {
            rig.frame();
        }
        let back: Vec<f32> = (1..=3).map(|i| rig.rect(&format!("tabbar/track/tabs/tab-{i}")).w).collect();
        assert_eq!(back, before);
    }

    #[test]
    fn the_strip_eases_its_height_in_and_out() {
        let mut rig = Rig::new(bar_state(3));
        let full = rig.rect("tabbar").h;
        assert!(full > 20.0, "shown at rest: {full}");
        rig.s.strip_in = false;
        let mut heights = Vec::new();
        for _ in 0..40 {
            rig.frame();
            heights.push(rig.rect("tabbar").h);
        }
        assert!(heights[1] < full, "it starts at once: {heights:?}");
        assert!(heights.windows(2).all(|w| w[1] <= w[0] + 1e-3), "only shrinks: {heights:?}");
        assert!(
            heights.iter().filter(|h| **h > 0.5 && **h < full - 0.5).count() >= 3,
            "in between: {heights:?}"
        );
        assert_eq!(*heights.last().unwrap_or(&1.0), 0.0, "gone exactly");
        rig.s.strip_in = true;
        let mut heights = Vec::new();
        for _ in 0..40 {
            rig.frame();
            heights.push(rig.rect("tabbar").h);
        }
        assert!(heights.windows(2).all(|w| w[1] >= w[0] - 1e-3), "only grows: {heights:?}");
        assert_eq!(*heights.last().unwrap_or(&0.0), full, "the layout's value exactly");
    }

    /// Reduce Motion: the strip is there or gone from the very next frame.
    #[test]
    fn reduce_motion_shows_and_hides_the_strip_at_once() {
        let mut config = Config::default();
        config.preferences.accessibility.reduce_motion = true;
        let mut rig = Rig::with_config(bar_state(3), &config);
        let full = rig.rect("tabbar").h;
        rig.s.strip_in = false;
        rig.frame();
        rig.frame();
        assert_eq!(rig.rect("tabbar").h, 0.0);
        rig.s.strip_in = true;
        rig.frame();
        rig.frame();
        assert_eq!(rig.rect("tabbar").h, full);
    }

    /// The glass's rectangle for a selection fading in: centred on the tab, scaled from
    /// `motion.tab_select_scale_from` to the resting pill, never moving.
    #[test]
    fn selection_glass_scales_about_the_tab_centre() {
        let (x, width, height, inset, from) = (300.0, 120.0, 36.0, 2.0, 0.96);
        let rest = pill_rect(x, width, height, inset, 1.0, from);
        assert_eq!(rest, Frame::new(302.0, 2.0, 116.0, 32.0), "at rest the cell less the inset");
        let start = pill_rect(x, width, height, inset, 0.0, from);
        assert!((start.size.x - 116.0 * 0.96).abs() < 1e-3 && (start.size.y - 32.0 * 0.96).abs() < 1e-3);
        for k in [0.0, 0.25, 0.5, 0.9, 1.0] {
            let r = pill_rect(x, width, height, inset, k, from);
            assert!((r.origin.x + r.size.x / 2.0 - 360.0).abs() < 1e-3, "k {k}: same centre");
            assert!((r.origin.y + r.size.y / 2.0 - 18.0).abs() < 1e-3);
        }
    }

    /// Compact: the selected tab (the address) is wider and grows while edited; the others
    /// share the rest, and only a window of them shows when they don't fit.
    #[test]
    fn compact_selected_tab_is_wider_and_grows_while_editing() {
        let m = metrics();
        let (active, each, fit) = compact_widths(&m, 1000.0, 4, false);
        assert_eq!(active, m.compact_active);
        assert_eq!((each, fit), ((1000.0 - active) / 4.0, 4));
        let (editing, each_editing, _) = compact_widths(&m, 1000.0, 4, true);
        assert_eq!(editing, m.compact_editing);
        assert!(each_editing < each);
        let (_, each, fit) = compact_widths(&m, 1000.0, 39, false);
        assert_eq!(each, m.icon);
        assert!(fit < 39 && fit as f32 * m.icon <= 1000.0 - m.compact_active, "{fit}");
        // Alone: the whole row.
        assert_eq!(compact_widths(&m, 700.0, 0, false), (700.0, 0.0, 0));
    }
}

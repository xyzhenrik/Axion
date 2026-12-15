//! The toolbar's edit mode ("Customize Toolbar…", like Safari's and iOS's): the real toolbar
//! becomes editable in place.
//!
//! - **Entering**: "Customize Toolbar…" in the toolbar's right-click menus, and in the "»" menu
//!   ([`Browser::enter_toolbar_edit`]). Not in locked private browsing or
//!   on the Playlist page (the bare toolbar).
//! - **The toolbar** shows every configured item (also the ones that show only sometimes, such
//!   as Downloads), no "»" menu, flexible spaces as placeholders `flexible_space_width` wide;
//!   the address field is a fixed placeholder in the middle (never dragged or removed). Each
//!   entry (each button, each capsule as a whole) has a thin outline that breathes in sync
//!   (`controls.toolbar_edit.outline_*`; still at mid opacity with Reduce Motion; solid while
//!   dragged) and each item has a round remove badge at its top left. Clicks select instead of acting.
//! - **The tray** hangs under the toolbar (floating glass): every item not on the toolbar
//!   (spaces always), grouped as in Settings' "Add Item", with "Reset to Default" and "Done".
//!   It scrolls when it is taller than `tray_max_height`; a hint shows when the window is too
//!   narrow for the whole toolbar.
//! - **Dragging** (the one place where chrome is draggable, by the user's decision): an item of
//!   the tray or the toolbar follows the pointer as floating glass. Over the toolbar a gap
//!   opens where it would land ([`landing_at`], with `drop_hysteresis` like the tab bar's
//!   landing slot): between entries it lands standalone, inside a capsule (not within
//!   `pill_edge` of its ends) it joins it, in the middle (`join_share`) of a standalone button
//!   it makes a capsule with it; the capsule it would join gets an accent outline. Past the
//!   zones' ends it lands at the end nearest to where it is. Over the tray letting go removes
//!   it; elsewhere it goes back. Let go, everything slides to its place (`motion.reorder`).
//!   Esc while dragging puts it back.
//! - **Keyboard**: Tab and Shift+Tab select items of the toolbar and the tray, ← → move the
//!   selected toolbar item (past the field it changes sides), Delete removes it, Return adds
//!   the selected tray item at the end of the right zone, Esc leaves.
//! - **Leaving**: Done, or Esc while nothing is dragged. Every change applies and is saved as
//!   it happens (`[toolbar]`).
//!
//! The model and its drop operations are `axion-config/src/toolbar.rs` ([`DropTarget`]); this
//! file lays the edit mode out ([`geometry`]), finds where a drag lands ([`landing_at`]), keeps
//! its state ([`EditMode`]) and builds it ([`view`]).

use axion_compositor::Rect as Frame;
use axion_config::{
    Chord, Key, Toolbar, ToolbarDrop as DropTarget, ToolbarEdit as Tokens, ToolbarEntry, ToolbarItem,
    ToolbarZone as Zone,
};
use axion_i18n::{tr, tr_fmt};
use axion_kit::{
    Align, ColorRole, Corner, Icon, Ink, Level, MotionToken, PaintOp, Response, Sense, TextAlign, TextRole,
    Ui, Weight,
};
use taffy::{Dimension, LengthPercentageAuto, Position};

use super::toolbar::{self, State};
use super::{Browser, Msg as ScreenMsg, WindowView, area, window_buttons};
use crate::toolbar_items::{self, Choice, Group};
use axion_engine::Engine as _;

/// The tray's key.
pub(crate) const TRAY: &str = "toolbar-tray";

/// Where a dragged item came from.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Source {
    /// Slot `index` of the toolbar ([`Toolbar::slots`]), holding this item.
    Slot(usize, ToolbarItem),
    /// A choice of the tray.
    Tray(ToolbarEntry),
}

/// Where a drag would land.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Landing {
    Toolbar(DropTarget),
    /// Over the tray: letting go removes a toolbar item (a tray item just goes back).
    Remove,
    /// Anywhere else: letting go puts it back.
    Nowhere,
}

impl Landing {
    fn target(self) -> Option<DropTarget> {
        match self {
            Landing::Toolbar(t) => Some(t),
            _ => None,
        }
    }
}

/// A drag in progress.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Drag {
    pub source: Source,
    /// The pointer (window pt).
    pub pos: [f32; 2],
    /// Where on the item it was picked up (pt from its top left).
    pub grab: [f32; 2],
    pub landing: Landing,
}

/// What the keyboard selected: a toolbar slot or a tray item (index of the tray's choices).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Selection {
    Slot(usize),
    Tile(usize),
}

/// What a key did in edit mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeyOutcome {
    /// Not an edit-mode key.
    Unused,
    /// Used; the toolbar is unchanged.
    Used,
    /// The toolbar changed.
    Changed,
    /// Leave edit mode.
    Leave,
}

/// The edit mode's state (`Browser::toolbar_edit`).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct EditMode {
    pub drag: Option<Drag>,
    pub selected: Option<Selection>,
    /// Esc cancelled the drag: the rest of that press (until it is let go) is ignored.
    cancelled: bool,
}

impl EditMode {
    /// A drag moved, or was let go (`released`). Returns whether the toolbar changed.
    pub(crate) fn dragged(&mut self, toolbar: &mut Toolbar, drag: Drag, released: bool) -> bool {
        if self.cancelled {
            if released {
                self.cancelled = false;
            }
            return false;
        }
        if !released {
            self.selected = None;
            self.drag = Some(drag);
            return false;
        }
        self.drag = None;
        match (drag.source, drag.landing) {
            (Source::Slot(index, item), Landing::Toolbar(target)) => {
                let changed = toolbar.move_slot_to(index, target);
                self.selected = slot_near(toolbar, item, Some(index)).map(Selection::Slot);
                changed
            }
            (Source::Slot(index, _), Landing::Remove) => {
                toolbar.remove_slot(index);
                true
            }
            (Source::Tray(entry), Landing::Toolbar(target)) => toolbar.insert_at(entry, target),
            _ => false,
        }
    }

    /// Esc: puts a dragged item back. Returns whether there was one.
    pub(crate) fn cancel(&mut self) -> bool {
        if self.drag.take().is_some() {
            self.cancelled = true;
            return true;
        }
        false
    }

    /// The remove badge (or Delete) of slot `index`.
    pub(crate) fn remove(&mut self, toolbar: &mut Toolbar, index: usize) {
        toolbar.remove_slot(index);
        let n = toolbar.slots().len();
        self.selected = match self.selected {
            Some(Selection::Slot(_)) if n > 0 => Some(Selection::Slot(index.min(n - 1))),
            Some(Selection::Slot(_)) => None,
            other => other,
        };
    }

    /// Return on a tray item (or a double click): it goes to the end of the right zone.
    pub(crate) fn add(&mut self, toolbar: &mut Toolbar, entry: ToolbarEntry) -> bool {
        let before = toolbar.clone();
        toolbar.add(Zone::Right, entry);
        if *toolbar == before {
            return false;
        }
        self.selected = toolbar.slots().len().checked_sub(1).map(Selection::Slot);
        true
    }

    /// A key while editing (`tiles`: the tray's choices in their order).
    pub(crate) fn key(&mut self, toolbar: &mut Toolbar, chord: &Chord, tiles: &[ToolbarEntry]) -> KeyOutcome {
        let Key::Named(name) = &chord.key else { return KeyOutcome::Unused };
        let m = chord.modifiers;
        let plain = m == Default::default();
        if name == "Escape" && plain {
            return if self.cancel() { KeyOutcome::Used } else { KeyOutcome::Leave };
        }
        if self.drag.is_some() {
            return KeyOutcome::Unused;
        }
        let slots = toolbar.slots().len();
        let all = slots + tiles.len();
        let index = |s: Selection| match s {
            Selection::Slot(i) => i,
            Selection::Tile(i) => slots + i,
        };
        let of = |i: usize| if i < slots { Selection::Slot(i) } else { Selection::Tile(i - slots) };
        match (name.as_str(), self.selected) {
            ("Tab", sel) if !m.ctrl && !m.alt && !m.logo && all > 0 => {
                let next = match sel.map(index) {
                    None if m.shift => all - 1,
                    None => 0,
                    Some(i) if m.shift => (i + all - 1) % all,
                    Some(i) => (i + 1) % all,
                };
                self.selected = Some(of(next.min(all - 1)));
                KeyOutcome::Used
            }
            (_, _) if !plain => KeyOutcome::Unused,
            ("Left" | "Right", Some(Selection::Slot(i))) => {
                let item = toolbar.slots().get(i).map(|s| s.item);
                if let Some(item) = item
                    && toolbar.move_slot(i, name == "Left")
                {
                    self.selected = slot_near(toolbar, item, Some(i)).map(Selection::Slot);
                    return KeyOutcome::Changed;
                }
                KeyOutcome::Used
            }
            ("Left" | "Right", Some(Selection::Tile(i))) if !tiles.is_empty() => {
                let n = tiles.len();
                let next = if name == "Left" { (i + n - 1) % n } else { (i + 1) % n };
                self.selected = Some(Selection::Tile(next));
                KeyOutcome::Used
            }
            ("Delete" | "Backspace", Some(Selection::Slot(i))) if i < slots => {
                self.remove(toolbar, i);
                KeyOutcome::Changed
            }
            ("Enter", Some(Selection::Tile(i))) => match tiles.get(i) {
                Some(entry) if self.add(toolbar, entry.clone()) => KeyOutcome::Changed,
                _ => KeyOutcome::Used,
            },
            _ => KeyOutcome::Unused,
        }
    }
}

/// The slot of `item` after an edit: the one nearest to `near` (spaces repeat).
fn slot_near(toolbar: &Toolbar, item: ToolbarItem, near: Option<usize>) -> Option<usize> {
    let near = near.unwrap_or(0);
    toolbar
        .slots()
        .iter()
        .enumerate()
        .filter(|(_, s)| s.item == item)
        .map(|(i, _)| i)
        .min_by_key(|i| i.abs_diff(near))
}

// ---- geometry ----

/// The edit mode's sizes (pt).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Metrics {
    pub cell: f32,
    pub gap: f32,
    /// Where the left zone starts (after the window buttons or the inset).
    pub lead: f32,
    /// The room after the right zone (window buttons at the right, or the inset).
    pub trail: f32,
    pub address_max: f32,
    pub address_min: f32,
    /// A flexible space's width.
    pub flex: f32,
}

impl Metrics {
    pub(crate) fn of(s: &State, t: &Tokens) -> Self {
        let m = &s.metrics;
        let lead = if s.lights && !m.lights_right {
            m.lights_lead + m.lights_width + m.lights_margin
        } else {
            m.inset
        };
        let trail = if s.lights && m.lights_right {
            m.lights_margin + m.lights_width + m.lights_trail
        } else {
            m.inset
        };
        Self {
            cell: m.cell,
            gap: m.gap,
            lead,
            trail,
            address_max: m.address_max,
            address_min: m.address_min,
            flex: t.flexible_space_width.max(m.cell),
        }
    }

    fn width_of(&self, item: ToolbarItem) -> f32 {
        if item == ToolbarItem::FlexibleSpace { self.flex } else { self.cell }
    }

    fn width_of_all(&self, items: &[ToolbarItem]) -> f32 {
        items.iter().map(|i| self.width_of(*i)).sum()
    }
}

/// What a laid-out unit is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A capsule of several cells (or a button a drop would join: then with a gap cell).
    Pill,
    Single,
    Space,
    /// The gap a drag opened between entries.
    Gap,
}

/// One cell as laid out (x in pt from the slot's left edge).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Cell {
    /// `None`: the gap inside a capsule where a drop would join it.
    pub item: Option<ToolbarItem>,
    /// Its slot in the laid-out toolbar.
    pub slot: Option<usize>,
    pub x: f32,
    pub w: f32,
}

/// One entry (or the drop gap) as laid out.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Unit {
    pub zone: Zone,
    /// Its entry in the zone (the gap: the entry it stands before).
    pub entry: usize,
    pub kind: Kind,
    pub x: f32,
    pub w: f32,
    pub cells: Vec<Cell>,
    /// A drop would join it (the accent outline).
    pub target: bool,
}

/// The toolbar as laid out in edit mode.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Geometry {
    pub units: Vec<Unit>,
    pub field_x: f32,
    pub field_w: f32,
    pub gap: f32,
    /// The zones' entries.
    pub left_len: usize,
    pub right_len: usize,
    /// The window is too narrow for every item and the field's least width.
    pub narrow: bool,
}

/// Lays `toolbar` out in a slot `width` wide, with a drop gap `gap.1` wide at `gap.0`. The
/// zones pack towards the window's edges as outside edit mode; the field is centred between.
pub(crate) fn geometry(
    toolbar: &Toolbar,
    m: &Metrics,
    width: f32,
    gap: Option<(DropTarget, f32)>,
) -> Geometry {
    let left_slots = toolbar.zone(Zone::Left).iter().map(|e| e.items().len()).sum::<usize>();
    let mut left = zone_units(toolbar, Zone::Left, 0, m, gap);
    let mut right = zone_units(toolbar, Zone::Right, left_slots, m, gap);
    let extent = |units: &[Unit]| units.last().map_or(0.0, |u| u.x + u.w);
    let shift = |units: &mut [Unit], dx: f32| {
        for u in units {
            u.x += dx;
            for c in &mut u.cells {
                c.x += dx;
            }
        }
    };
    shift(&mut left, m.lead);
    let left_end = if left.is_empty() { m.lead } else { extent(&left) + m.gap };
    let right_w = extent(&right);
    let right_x = width - m.trail - right_w;
    shift(&mut right, right_x);
    let right_start = if right.is_empty() { width - m.trail } else { right_x - m.gap };
    let (field_x, field_w) =
        toolbar::centred(left_end, right_start, width / 2.0, m.address_max, m.address_min);
    let narrow = right_start - left_end < m.address_min.min(m.address_max);
    let mut units = left;
    units.extend(right);
    Geometry {
        units,
        field_x,
        field_w,
        gap: m.gap,
        left_len: toolbar.zone(Zone::Left).len(),
        right_len: toolbar.zone(Zone::Right).len(),
        narrow,
    }
}

/// The units of `zone` from x = 0 (each followed by the gap; the last one's not counted).
fn zone_units(
    toolbar: &Toolbar,
    zone: Zone,
    first_slot: usize,
    m: &Metrics,
    gap: Option<(DropTarget, f32)>,
) -> Vec<Unit> {
    let entries = toolbar.zone(zone);
    let mut units = Vec::new();
    let mut x = 0.0;
    let mut slot = first_slot;
    let gap_before = |i: usize| match gap {
        Some((DropTarget::Between { zone: z, index }, w)) if z == zone && index.min(entries.len()) == i => {
            Some(w)
        }
        _ => None,
    };
    for (i, entry) in entries.iter().enumerate() {
        if let Some(w) = gap_before(i) {
            units.push(Unit { zone, entry: i, kind: Kind::Gap, x, w, cells: Vec::new(), target: false });
            x += w + m.gap;
        }
        let items = entry.items();
        let space = items.len() == 1 && items[0].is_space();
        let into = match gap {
            Some((DropTarget::Into { zone: z, entry: e, at }, w)) if z == zone && e == i && !space => {
                Some((at.min(items.len()), w))
            }
            _ => None,
        };
        let mut cells = Vec::new();
        let mut cx = x;
        for (k, item) in items.iter().enumerate() {
            if let Some((_, w)) = into.filter(|(at, _)| *at == k) {
                cells.push(Cell { item: None, slot: None, x: cx, w });
                cx += w;
            }
            let w = m.width_of(*item);
            cells.push(Cell { item: Some(*item), slot: Some(slot), x: cx, w });
            cx += w;
            slot += 1;
        }
        if let Some((_, w)) = into.filter(|(at, _)| *at == items.len()) {
            cells.push(Cell { item: None, slot: None, x: cx, w });
            cx += w;
        }
        let kind = if space {
            Kind::Space
        } else if cells.len() > 1 {
            Kind::Pill
        } else {
            Kind::Single
        };
        units.push(Unit { zone, entry: i, kind, x, w: cx - x, cells, target: into.is_some() });
        x = cx + m.gap;
    }
    if let Some(w) = gap_before(entries.len()).filter(|_| units.last().is_none_or(|u| u.kind != Kind::Gap)) {
        units.push(Unit {
            zone,
            entry: entries.len(),
            kind: Kind::Gap,
            x,
            w,
            cells: Vec::new(),
            target: false,
        });
    }
    units
}

/// Where a drop at `x` (pt from the slot's left edge; the dragged item's centre) lands in
/// `geo` (laid out with the gap at `prev`). `joins`: the dragged item may join a capsule (not
/// a space). See the module docs.
pub(crate) fn landing_at(
    geo: &Geometry,
    x: f32,
    prev: Option<DropTarget>,
    joins: bool,
    t: &Tokens,
) -> DropTarget {
    let half = geo.gap / 2.0;
    for u in &geo.units {
        if x < u.x - half || x >= u.x + u.w + half {
            continue;
        }
        let before = DropTarget::Between { zone: u.zone, index: u.entry };
        let after = DropTarget::Between { zone: u.zone, index: u.entry + 1 };
        let halves = if x < u.x + u.w / 2.0 { before } else { after };
        return match u.kind {
            Kind::Gap => prev.unwrap_or(before),
            Kind::Space => halves,
            _ if !joins => halves,
            Kind::Single => {
                let inner = u.w * t.join_share.clamp(0.0, 1.0);
                let lo = u.x + (u.w - inner) / 2.0;
                if x < lo {
                    before
                } else if x >= lo + inner {
                    after
                } else {
                    let at = usize::from(x >= u.x + u.w / 2.0);
                    DropTarget::Into { zone: u.zone, entry: u.entry, at }
                }
            }
            Kind::Pill => {
                let edge = t.pill_edge.clamp(0.0, u.w / 2.0);
                if x < u.x + edge {
                    before
                } else if x >= u.x + u.w - edge {
                    after
                } else if u.cells.iter().any(|c| c.item.is_none() && x >= c.x && x < c.x + c.w) {
                    prev.unwrap_or(halves)
                } else {
                    let at = u.cells.iter().filter(|c| c.item.is_some() && c.x + c.w / 2.0 <= x).count();
                    DropTarget::Into { zone: u.zone, entry: u.entry, at }
                }
            }
        };
    }
    // The free room: the end of the zone nearest to it.
    let centre = geo.field_x + geo.field_w / 2.0;
    if x < centre {
        let first = geo.units.iter().find(|u| u.zone == Zone::Left);
        let index = if first.is_some_and(|u| x < u.x) { 0 } else { geo.left_len };
        DropTarget::Between { zone: Zone::Left, index }
    } else {
        let last = geo.units.iter().rev().find(|u| u.zone == Zone::Right);
        let index = if last.is_some_and(|u| x >= u.x + u.w) { geo.right_len } else { 0 };
        DropTarget::Between { zone: Zone::Right, index }
    }
}

/// [`landing_at`] with hysteresis: the landing shown (`prev`) stays while the pointer is within
/// `drop_hysteresis` of a place that still gives it, so it does not flicker at a boundary.
pub(crate) fn settled_landing(
    geo: &Geometry,
    x: f32,
    prev: Option<DropTarget>,
    joins: bool,
    t: &Tokens,
) -> DropTarget {
    let at = |x: f32| landing_at(geo, x, prev, joins, t);
    let fresh = at(x);
    let h = t.drop_hysteresis.max(0.0);
    match prev {
        Some(p) if fresh != p && (at(x - h) == p || at(x + h) == p) => p,
        _ => fresh,
    }
}

// ---- the view ----

/// What the edit mode shows (part of the toolbar's [`State`]).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EditView {
    pub mode: EditMode,
    /// The tray's choices (`toolbar_items::choices`).
    pub choices: Vec<Choice>,
    /// The toolbar is the default one ("Reset to Default" is off).
    pub is_default: bool,
}

/// The tray's choices as entries, in the tray's order (for the keyboard).
pub(crate) fn tray_order(choices: &[Choice]) -> Vec<ToolbarEntry> {
    let mut out = Vec::new();
    for group in Group::ALL {
        out.extend(choices.iter().filter(|c| c.group == group).map(|c| c.entry.clone()));
    }
    out
}

/// The edit mode's own messages.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    /// Enters edit mode.
    Enter,
    /// A drag moved or was let go.
    Drag(Drag, bool),
    /// A remove badge: this slot.
    Remove(usize),
    /// A tray item was double-clicked.
    Add(ToolbarEntry),
    Select(Option<Selection>),
    Reset,
    Done,
}

/// What the drag handlers need (all pt).
struct DragCtx<'a> {
    geo: &'a Geometry,
    slot: Frame,
    tray: Option<axion_kit::Rect>,
    prev: Option<DropTarget>,
    /// The drag shown so far (its grab point stays).
    current: Option<&'a Drag>,
    t: &'a Tokens,
    metrics: Metrics,
}

impl DragCtx<'_> {
    /// The drag message for `source` picked up in `r` (when it moved past the threshold).
    fn message(&self, r: &Response, source: Source, origin: [f32; 2]) -> Option<ScreenMsg> {
        let d = r.drag().filter(|d| d.active)?;
        let items = match &source {
            Source::Slot(_, item) => vec![*item],
            Source::Tray(entry) => entry.items().to_vec(),
        };
        let joins = !items.iter().any(|i| i.is_space());
        let grab = self.current.map_or([d.start[0] - origin[0], d.start[1] - origin[1]], |c| c.grab);
        let w = self.metrics.width_of_all(&items);
        let centre = d.pos[0] - grab[0] + w / 2.0;
        let p = d.pos;
        let s = self.slot;
        let in_tray =
            self.tray.is_some_and(|t| p[0] >= t.x && p[0] < t.x + t.w && p[1] >= t.y && p[1] < t.y + t.h);
        let in_bar = p[1] >= s.origin.y - self.t.drop_reach
            && p[1] < s.origin.y + s.size.y + self.t.drop_reach
            && p[0] >= s.origin.x
            && p[0] < s.origin.x + s.size.x;
        let landing = if in_tray {
            Landing::Remove
        } else if in_bar {
            Landing::Toolbar(settled_landing(self.geo, centre - s.origin.x, self.prev, joins, self.t))
        } else {
            Landing::Nowhere
        };
        Some(ScreenMsg::ToolbarEdit(Msg::Drag(Drag { source, pos: d.pos, grab, landing }, d.released)))
    }
}

/// Positions `node` absolutely in its parent.
fn place(ui: &mut Ui<ScreenMsg>, node: axion_kit::NodeId, x: f32, y: f32, w: f32, h: f32) {
    let st = ui.style_mut(node);
    st.position = Position::Absolute;
    st.inset.left = LengthPercentageAuto::length(x);
    st.inset.top = LengthPercentageAuto::length(y);
    st.size = taffy::Size { width: Dimension::length(w), height: Dimension::length(h) };
}

/// The kit key of a cell: stable per item (spaces by their slot), so a dropped item slides.
fn cell_key(item: ToolbarItem, real_slot: usize) -> String {
    if item.is_space() { format!("edit-space-{real_slot}") } else { format!("edit-cell-{}", item.id()) }
}

/// The tooltip of an item in edit mode.
fn cell_tooltip(item: ToolbarItem) -> String {
    let name = tr(toolbar_items::info(item).label);
    tr_fmt!("{item}: drag to move it, or onto the tray to remove it", item = name)
}

/// How a cell is drawn.
struct CellLook {
    /// Its own glass (standalone, or floating while dragged).
    glass: Option<Level>,
    /// The remove badge (the real slot it removes).
    badge: Option<usize>,
    selected: bool,
    /// The breathing outline's colour (None: none, e.g. inside a capsule).
    pulse: Option<Ink>,
    opacity: f32,
}

/// One item's cell in edit mode (a space shows as a placeholder). Returns its response.
fn edit_cell(
    ui: &mut Ui<ScreenMsg>,
    key: &str,
    item: ToolbarItem,
    w: f32,
    h: f32,
    at: Option<[f32; 2]>,
    look: &CellLook,
) -> (Response, axion_kit::NodeId) {
    let t = ui.theme().theme.controls.toolbar_edit.clone();
    let glyph = ui.theme().theme.controls.toolbar.glyph_size;
    let info = toolbar_items::info(item);
    let space = item.is_space();
    let mut b = ui
        .element(key)
        .width(w)
        .height(h)
        .horizontal()
        .align(Align::Center)
        .justify(axion_kit::Justify::Center)
        .sense(Sense::DRAG)
        .tooltip(&cell_tooltip(item))
        .opacity(look.opacity);
    b = if space || w > h { b.capsule() } else { b.circle() };
    b = match look.glass {
        Some(level) => b.glass(level),
        // In a capsule: drawn above the capsule's glass (a sibling of it).
        None => b.layer(Level::CHROME),
    };
    if let Some(at) = at {
        b = b.at(at).snap_layout();
    }
    let node = b.node();
    if space && look.glass.is_none() {
        b.ui().paint(node, PaintOp::Fill { color: ColorRole::Fill2.into(), inset: 0.0 });
    }
    if look.selected {
        let color = ColorRole::Accent.into();
        b.ui().paint(node, PaintOp::Stroke { color, width: t.outline_width, inset: 0.0 });
    } else if let Some(color) = look.pulse {
        b.ui().paint(node, PaintOp::Stroke { color, width: t.pulse_width, inset: 0.0 });
    }
    let badge = look.badge;
    let b = b.children(|ui| {
        let ink: Ink = if space { ColorRole::SecondaryLabel.into() } else { ColorRole::Label.into() };
        let n = ui.element("glyph").width(glyph).height(glyph).shrink(0.0).node();
        ui.paint(n, PaintOp::Icon { icon: info.icon, weight: Weight::Regular, size: glyph, color: ink });
        if let Some(slot) = badge {
            remove_badge(ui, item, slot, &t);
        }
    });
    let r = b.response();
    (r, node)
}

/// The round remove badge at a cell's top left.
fn remove_badge(ui: &mut Ui<ScreenMsg>, item: ToolbarItem, slot: usize, t: &Tokens) {
    let size = t.badge_size;
    let label = tr(toolbar_items::info(item).label);
    let mut b = ui
        .element("remove")
        .circle()
        .sense(Sense::CLICK)
        .tooltip(&tr_fmt!("Remove {item}", item = label))
        .fill(ColorRole::Destructive)
        .horizontal()
        .align(Align::Center)
        .justify(axion_kit::Justify::Center);
    let node = b.node();
    place(b.ui(), node, -t.badge_offset, -t.badge_offset, size, size);
    let b = b.children(|ui| {
        let glyph = t.badge_glyph_share * size;
        let n = ui.element("minus").width(glyph).height(glyph).shrink(0.0).node();
        let color = ColorRole::OnAccent.into();
        ui.paint(n, PaintOp::Icon { icon: Icon::Minus, weight: Weight::Bold, size: glyph, color });
    });
    if b.clicked() {
        ui.send(ScreenMsg::ToolbarEdit(Msg::Remove(slot)));
    }
}

/// The outlines' shared breath, 0-1 (a smooth cosine; 0.5 and still without motion).
fn breath(moves: bool, now: f32, period: f32) -> f32 {
    if moves && period > 0.0 { 0.5 - 0.5 * (std::f32::consts::TAU * now / period).cos() } else { 0.5 }
}

/// The toolbar in edit mode, and the tray under it.
pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &State, e: &EditView, window: &WindowView) {
    let Some(slot) = s.slot else { return };
    let t = ui.theme().theme.controls.toolbar_edit.clone();
    let m = Metrics::of(s, &t);
    let cap_h = s.metrics.capsule_height;
    let top = ((slot.size.y - cap_h) / 2.0).max(0.0);
    let drag = e.mode.drag.as_ref();
    let (others, dragged_w) = match drag.map(|d| &d.source) {
        Some(Source::Slot(i, item)) => (s.items.without_slot(*i), m.width_of(*item)),
        Some(Source::Tray(entry)) => (s.items.clone(), m.width_of_all(entry.items())),
        None => (s.items.clone(), 0.0),
    };
    let prev = drag.and_then(|d| d.landing.target());
    let geo = geometry(&others, &m, slot.size.x, prev.map(|p| (p, dragged_w)));
    let dragged_slot = match drag.map(|d| &d.source) {
        Some(Source::Slot(i, _)) => Some(*i),
        _ => None,
    };
    // The real slot of a slot of `others`.
    let real = |j: usize| match dragged_slot {
        Some(i) if j >= i => j + 1,
        _ => j,
    };
    let tray_rect = ui.rect_of(Ui::<ScreenMsg>::key_for(TRAY));
    let ctx = DragCtx { geo: &geo, slot, tray: tray_rect, prev, current: drag, t: &t, metrics: m };
    let moves = ui.theme().motion.moves();
    let now = ui.time();
    // One shared phase for every outline: breathing between the two opacities, still at the
    // middle with Reduce Motion. Frames come only while edit mode is open (this view runs).
    let (lo, hi) = (t.outline_opacity_min, t.outline_opacity_max.max(t.outline_opacity_min));
    let breath = breath(moves, now, t.outline_period);
    if moves && t.outline_period > 0.0 {
        ui.request_wake(now + 1.0 / t.outline_rate.max(1.0));
    }
    let outline_base: Ink = Ink::Rgba(if ui.theme().theme.scheme == axion_kit::Scheme::Dark {
        t.outline_color_dark
    } else {
        t.outline_color_light
    });
    let outline = outline_base.opacity(lo + (hi - lo) * breath);
    let outline_solid = outline_base.opacity(hi);
    let selected = e.mode.selected;
    let glyph = ui.theme().theme.controls.toolbar.glyph_size;
    // The field's glyph sits where a button's would.
    let field_pad = 0.5 * (s.metrics.cell - glyph).max(0.0);
    let mut msgs = Vec::new();
    area(ui, "toolbar", slot, Some(slot.size.x), |ui| {
        ui.row("content", |ui| {
            if s.lights && !s.metrics.lights_right && !s.lights_in_sidebar {
                if s.metrics.lights_lead > 0.0 {
                    ui.element("lights-lead").width(s.metrics.lights_lead).height(0.0);
                }
                window_buttons(ui, window, false);
            }
            for u in &geo.units {
                match u.kind {
                    Kind::Gap => {
                        let n = ui.element("edit-gap").capsule().node();
                        place(ui, n, u.x, top, u.w, cap_h);
                        ui.paint(n, PaintOp::Fill { color: ColorRole::Fill3.into(), inset: 0.0 });
                    }
                    Kind::Pill => {
                        let items: Vec<ToolbarItem> = u.cells.iter().filter_map(|c| c.item).collect();
                        let key = format!("edit-{}", toolbar::pill_key(&items));
                        let n = ui.element(key.as_str()).capsule().glass(Level::CHROME).node();
                        place(ui, n, u.x, top, u.w, cap_h);
                        if u.target {
                            let color = ColorRole::Accent.into();
                            ui.paint(n, PaintOp::Stroke { color, width: t.outline_width, inset: 0.0 });
                        } else {
                            ui.paint(n, PaintOp::Stroke { color: outline, width: t.pulse_width, inset: 0.0 });
                        }
                    }
                    Kind::Single | Kind::Space => {}
                }
                for c in &u.cells {
                    let (Some(item), Some(j)) = (c.item, c.slot) else { continue };
                    let real_slot = real(j);
                    let look = CellLook {
                        glass: (u.kind == Kind::Single).then_some(Level::CHROME),
                        badge: drag.is_none().then_some(real_slot),
                        selected: selected == Some(Selection::Slot(real_slot)),
                        pulse: (u.kind != Kind::Pill).then_some(outline),
                        opacity: 1.0,
                    };
                    let key = cell_key(item, real_slot);
                    let (r, node) = edit_cell(ui, &key, item, c.w, cap_h, None, &look);
                    place(ui, node, c.x, top, c.w, cap_h);
                    cell_events(&mut msgs, &ctx, &r, Source::Slot(real_slot, item), real_slot);
                }
            }
            // The field: a placeholder in its place (never edited, dragged or removed).
            let field = ui
                .row("edit-field", |ui| {
                    ui.icon(Icon::Search).color(ColorRole::SecondaryLabel);
                    ui.label(tr("Search or enter website name"))
                        .secondary()
                        .clip()
                        .shrink(1.0)
                        .min_width(0.0);
                })
                .capsule()
                .glass(Level::CHROME)
                .no_shine()
                .gap(0.5 * s.metrics.gap)
                .padding_x(field_pad)
                .align(Align::Center)
                .clip()
                .tooltip(tr("The address field stays in the middle"));
            let n = field.node();
            drop(field);
            place(ui, n, geo.field_x, top, geo.field_w, cap_h);
            if s.lights && s.metrics.lights_right {
                ui.spacer();
                window_buttons(ui, window, false);
                if s.metrics.lights_trail > 0.0 {
                    ui.element("lights-trail").width(s.metrics.lights_trail).height(0.0);
                }
            }
            // The dragged item floats at the pointer (as its own glass).
            if let Some(d) = drag {
                let at = [d.pos[0] - d.grab[0], d.pos[1] - d.grab[1]];
                let opacity = if d.landing == Landing::Remove { t.removing_opacity } else { 1.0 };
                let look = CellLook {
                    glass: Some(Level::FLOATING),
                    badge: None,
                    selected: false,
                    pulse: Some(outline_solid),
                    opacity,
                };
                match &d.source {
                    Source::Slot(i, item) => {
                        let key = cell_key(*item, *i);
                        let (r, _) = edit_cell(ui, &key, *item, m.width_of(*item), cap_h, Some(at), &look);
                        cell_events(&mut msgs, &ctx, &r, Source::Slot(*i, *item), *i);
                    }
                    Source::Tray(entry) => {
                        let mut x = at[0];
                        for item in entry.items() {
                            let w = m.width_of(*item);
                            let key = cell_key(*item, usize::MAX);
                            drop(edit_cell(ui, &key, *item, w, cap_h, Some([x, at[1]]), &look));
                            x += w;
                        }
                    }
                }
            }
        })
        .width(slot.size.x)
        .height(slot.size.y)
        .animate_layout_with(MotionToken::Reorder);
    });
    for msg in msgs {
        ui.send(msg);
    }
    tray(ui, s, e, &geo, &ctx, window);
}

/// A toolbar cell's press, drag and click.
fn cell_events(msgs: &mut Vec<ScreenMsg>, ctx: &DragCtx<'_>, r: &Response, source: Source, slot: usize) {
    if let Some(msg) = ctx.message(r, source, [r.rect.x, r.rect.y]) {
        msgs.push(msg);
    } else if r.clicked() {
        msgs.push(ScreenMsg::ToolbarEdit(Msg::Select(Some(Selection::Slot(slot)))));
    }
}

/// The tray under the toolbar: the items not on it, grouped, with Reset and Done.
fn tray(
    ui: &mut Ui<ScreenMsg>,
    s: &State,
    e: &EditView,
    geo: &Geometry,
    ctx: &DragCtx<'_>,
    window: &WindowView,
) {
    let Some(slot) = s.slot else { return };
    let t = ctx.t;
    let popover = ui.theme().theme.controls.popover.clone();
    // Centred under the toolbar (beside a docked sidebar too), inside the window.
    let width = (slot.size.x - 2.0 * t.tray_margin).min(t.tray_max_width).max(0.0);
    let x = (slot.origin.x + (slot.size.x - width) / 2.0).clamp(0.0, (window.size.x - width).max(0.0));
    let y = slot.origin.y + slot.size.y + t.tray_gap;
    let inner = (width - 2.0 * popover.padding).max(t.tile_width);
    let per_row = (((inner + t.tile_gap) / (t.tile_width + t.tile_gap)).floor() as usize).max(1);
    let removing = e.mode.drag.as_ref().is_some_and(|d| d.landing == Landing::Remove);
    let order = tray_order(&e.choices);
    let mut msgs = Vec::new();
    let panel = ui
        .column(TRAY, |ui| {
            ui.row("head", |ui| {
                ui.column("text", |ui| {
                    ui.label(tr("Customize Toolbar")).emphasized();
                    ui.label(tr("Drag items into the toolbar, or drag them here to remove them."))
                        .secondary()
                        .text_role(TextRole::Footnote);
                })
                .shrink(1.0)
                .min_width(0.0);
                ui.spacer();
                let reset = ui
                    .button("reset")
                    .label(tr("Reset to Default"))
                    .enabled(!e.is_default)
                    .tooltip(tr("Put the default toolbar back"));
                if reset.clicked() {
                    msgs.push(ScreenMsg::ToolbarEdit(Msg::Reset));
                }
                let done =
                    ui.button("done").label(tr("Done")).prominent().tooltip(tr("Leave Customize Toolbar"));
                if done.clicked() {
                    msgs.push(ScreenMsg::ToolbarEdit(Msg::Done));
                }
            })
            .gap(t.tile_gap)
            .align(Align::Center);
            if geo.narrow {
                ui.label(tr("The window is too narrow for every item. Widen it to see the whole toolbar."))
                    .secondary()
                    .text_role(TextRole::Footnote);
            }
            // The groups side by side, wrapping into lines (a group longer than a line goes on
            // in the next one).
            let lines = tray_lines(&e.choices, per_row);
            let items = |ui: &mut Ui<ScreenMsg>| {
                for (n, line) in lines.iter().enumerate() {
                    ui.row(("line", n), |ui| {
                        for (b, block) in line.iter().enumerate() {
                            ui.column(("block", b), |ui| {
                                // A group going on keeps the heading's room.
                                let title = if block.heading { tr(block.group.title()) } else { " " };
                                ui.label(title).secondary().text_role(TextRole::Footnote);
                                ui.row("tiles", |ui| {
                                    for choice in &block.choices {
                                        let i = order.iter().position(|o| *o == choice.entry).unwrap_or(0);
                                        let on = e.mode.selected == Some(Selection::Tile(i));
                                        tile(ui, &mut msgs, ctx, choice, on, i);
                                    }
                                })
                                .gap(t.tile_gap)
                                .align(Align::Start);
                            })
                            .gap(0.5 * t.tile_gap);
                        }
                    })
                    .gap(t.tile_gap + t.tile_width / 2.0)
                    .align(Align::Start);
                }
            };
            // Taller than `tray_max_height`: it scrolls.
            let line = ui.measure_text("Ag", TextRole::Footnote, false, None)[1];
            let cap_h = ui.theme().layout.capsule_height;
            // Names may take two lines.
            let tile_h = cap_h + 1.5 * t.tile_gap + 2.0 * line;
            let height = lines.len() as f32 * (line + 1.5 * t.tile_gap + tile_h);
            if height > t.tray_max_height {
                ui.scroll_view("items", items).content_gap(t.tile_gap).height(t.tray_max_height).fill_width();
            } else {
                ui.column("items", items).gap(t.tile_gap).fill_width();
            }
        })
        .at([x, y])
        .width(width)
        .padding(popover.padding)
        .gap(t.tile_gap)
        .glass(Level::FLOATING)
        .corner(Corner::Radius(popover.radius));
    let node = panel.node();
    drop(panel);
    if removing {
        ui.paint(
            node,
            PaintOp::Stroke { color: ColorRole::Accent.into(), width: t.outline_width, inset: 0.0 },
        );
    }
    for msg in msgs {
        ui.send(msg);
    }
}

/// A group's run of tray items in one line.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Block {
    pub group: Group,
    pub choices: Vec<Choice>,
    /// Its first run (the heading shows).
    pub heading: bool,
}

/// The tray's lines: the groups in order, side by side in lines of `per_row` items; a group
/// that does not fit the rest of a line starts the next one, a group longer than a line goes
/// on in the next. A group takes half an item's room more for the gap after it.
pub(crate) fn tray_lines(choices: &[Choice], per_row: usize) -> Vec<Vec<Block>> {
    let per_row = per_row.max(1) as f32;
    let mut lines: Vec<Vec<Block>> = Vec::new();
    let mut used = per_row;
    for group in Group::ALL {
        let mut rest: Vec<Choice> = choices.iter().filter(|c| c.group == group).cloned().collect();
        let mut heading = true;
        while !rest.is_empty() {
            let room = (per_row - used).max(0.0).floor() as usize;
            let fits = rest.len() <= room;
            // A new line unless it fits, or it is longer than a line and the line is empty.
            if !fits && (room == 0 || (rest.len() as f32) <= per_row || used > 0.0) {
                lines.push(Vec::new());
                used = 0.0;
                continue;
            }
            let take = rest.len().min(room);
            let run: Vec<Choice> = rest.drain(..take).collect();
            used += take as f32 + 0.5;
            if let Some(line) = lines.last_mut() {
                line.push(Block { group, choices: run, heading });
            }
            heading = false;
        }
    }
    lines
}

/// One item of the tray: its glyph on a small capsule, its name under it.
fn tile(
    ui: &mut Ui<ScreenMsg>,
    msgs: &mut Vec<ScreenMsg>,
    ctx: &DragCtx<'_>,
    choice: &Choice,
    selected: bool,
    i: usize,
) {
    let t = ctx.t;
    let cap_h = ui.theme().layout.capsule_height;
    let glyph = ui.theme().theme.controls.toolbar.glyph_size;
    let key = format!("tile-{}", choice.entry.items().iter().map(|i| i.id()).collect::<Vec<_>>().join("+"));
    let items = choice.entry.items().to_vec();
    let w = ctx.metrics.width_of_all(&items);
    let b = ui
        .column(key.as_str(), |ui| {
            let face = ui.row("face", |ui| {
                for item in &items {
                    let n = ui.element(item.id()).width(ctx.metrics.width_of(*item)).height(cap_h).node();
                    let st = ui.style_mut(n);
                    st.flex_shrink = 0.0;
                    st.align_items = taffy::AlignItems::CENTER;
                    st.justify_content = taffy::JustifyContent::CENTER;
                    ui.with_parent(n, |ui| {
                        let g = ui.element("glyph").width(glyph).height(glyph).shrink(0.0).node();
                        let icon = toolbar_items::info(*item).icon;
                        let color =
                            if item.is_space() { ColorRole::SecondaryLabel } else { ColorRole::Label };
                        ui.paint(
                            g,
                            PaintOp::Icon { icon, weight: Weight::Regular, size: glyph, color: color.into() },
                        );
                    });
                }
            });
            face.width(w).height(cap_h).capsule().fill(ColorRole::Fill2);
            ui.label(tr(choice.label))
                .text_role(TextRole::Footnote)
                .align_text(TextAlign::Center)
                .width(t.tile_width);
        })
        .width(t.tile_width)
        .align(Align::Center)
        .gap(0.5 * t.tile_gap)
        .padding_y(0.5 * t.tile_gap)
        .corner(Corner::Radius(t.tile_gap))
        .sense(Sense::DRAG)
        .tooltip(&tr_fmt!(
            "{item}: {description} Drag it into the toolbar.",
            item = tr(choice.label),
            description = tr(choice.description)
        ));
    let node = b.node();
    let r = b.response();
    if selected {
        ui.paint(
            node,
            PaintOp::Stroke { color: ColorRole::Accent.into(), width: t.outline_width, inset: 0.0 },
        );
    }
    // The pointer's place on the glyph capsule (centred in the tile).
    let origin = [r.rect.x + (r.rect.w - w) / 2.0, r.rect.y + 0.5 * t.tile_gap];
    if let Some(msg) = ctx.message(&r, Source::Tray(choice.entry.clone()), origin) {
        msgs.push(msg);
    } else if r.double_clicked() {
        msgs.push(ScreenMsg::ToolbarEdit(Msg::Add(choice.entry.clone())));
    } else if r.clicked() {
        msgs.push(ScreenMsg::ToolbarEdit(Msg::Select(Some(Selection::Tile(i)))));
    }
}

// ---- the browser's side ----

impl Browser {
    /// Whether the toolbar is being customized.
    pub(crate) fn toolbar_editing(&self) -> bool {
        self.toolbar_edit.is_some()
    }

    /// "Customize Toolbar…": the real toolbar becomes editable (see the module docs).
    pub(crate) fn enter_toolbar_edit(&mut self) {
        if self.toolbar_edit.is_some() || self.is_locked() || self.playlist_open() {
            return;
        }
        if self.settings.is_open() {
            self.close_settings();
        }
        self.close_popovers();
        self.end_address_editing();
        if let Some(view) = self.active_view() {
            self.engine.set_focus(view, false);
        }
        self.toolbar_edit = Some(EditMode::default());
        tracing::info!("toolbar: edit mode");
        self.kit.invalidate();
    }

    /// Done (or Esc): the toolbar is itself again; the config is written now.
    pub(crate) fn leave_toolbar_edit(&mut self) {
        if self.toolbar_edit.take().is_none() {
            return;
        }
        tracing::info!("toolbar: edit mode ended");
        self.save_config_now();
        self.kit.invalidate();
        if let Some(view) = self.active_view() {
            self.engine.set_focus(view, true);
        }
    }

    /// The toolbar changed in edit mode: applied at once, saved a moment later.
    fn toolbar_edited(&mut self) {
        self.config_dirty_since.get_or_insert(std::time::Instant::now());
        self.settings.invalidate();
        self.update_layout();
        self.kit.invalidate();
    }

    pub(super) fn toolbar_edit_message(&mut self, msg: Msg) {
        if msg == Msg::Enter {
            self.enter_toolbar_edit();
            return;
        }
        let Some(mut mode) = self.toolbar_edit.take() else { return };
        let mut leave = false;
        let changed = match msg {
            Msg::Enter => false,
            Msg::Drag(drag, released) => mode.dragged(&mut self.config.toolbar, drag, released),
            Msg::Remove(slot) => {
                mode.remove(&mut self.config.toolbar, slot);
                true
            }
            Msg::Add(entry) => mode.add(&mut self.config.toolbar, entry),
            Msg::Select(sel) => {
                mode.selected = sel;
                false
            }
            Msg::Reset => {
                let always = self.config.toolbar.always_show_downloads;
                self.config.toolbar = Toolbar { always_show_downloads: always, ..Toolbar::default() };
                mode.selected = None;
                true
            }
            Msg::Done => {
                leave = true;
                false
            }
        };
        self.toolbar_edit = Some(mode);
        if changed {
            self.toolbar_edited();
        }
        if leave {
            self.leave_toolbar_edit();
        }
        self.kit.invalidate();
    }

    /// A key while editing the toolbar. Returns whether edit mode used it.
    pub(crate) fn toolbar_edit_key(&mut self, chord: &Chord) -> bool {
        // A focused field (Find on Page, a dialog's) keeps its keys, Esc too unless it puts a
        // dragged item back.
        let escape = matches!(&chord.key, Key::Named(k) if k == "Escape");
        let dragging = self.toolbar_edit.as_ref().is_some_and(|m| m.drag.is_some());
        let focused = self.kit.ui_ref().focused().is_some() || self.ui.focused().is_some();
        if focused && !(escape && dragging) {
            return false;
        }
        let Some(mut mode) = self.toolbar_edit.take() else { return false };
        let tiles = tray_order(&toolbar_items::choices(&self.config.toolbar));
        let outcome = mode.key(&mut self.config.toolbar, chord, &tiles);
        self.toolbar_edit = Some(mode);
        match outcome {
            KeyOutcome::Unused => return false,
            KeyOutcome::Used => {}
            KeyOutcome::Changed => self.toolbar_edited(),
            KeyOutcome::Leave => self.leave_toolbar_edit(),
        }
        self.kit.invalidate();
        true
    }

    /// The edit mode as the toolbar's view shows it.
    pub(crate) fn toolbar_edit_view(&self) -> Option<EditView> {
        let mode = self.toolbar_edit.as_ref()?;
        let default = Toolbar {
            always_show_downloads: self.config.toolbar.always_show_downloads,
            ..Toolbar::default()
        };
        Some(EditView {
            mode: mode.clone(),
            choices: toolbar_items::choices(&self.config.toolbar),
            is_default: self.config.toolbar == default,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ToolbarItem as I;

    fn metrics() -> Metrics {
        Metrics {
            cell: 36.0,
            gap: 8.0,
            lead: 8.0,
            trail: 8.0,
            address_max: 600.0,
            address_min: 200.0,
            flex: 64.0,
        }
    }

    fn tokens() -> Tokens {
        Tokens::default()
    }

    /// Left: [Back | Forward] Home; right: Share [New Tab | Overview].
    fn toolbar() -> Toolbar {
        Toolbar {
            left: vec![ToolbarEntry::Pill(vec![I::Back, I::Forward]), ToolbarEntry::Item(I::Home)],
            right: vec![ToolbarEntry::Item(I::Share), ToolbarEntry::Pill(vec![I::NewTab, I::TabOverview])],
            always_show_downloads: false,
        }
    }

    fn unit(g: &Geometry, zone: Zone, entry: usize) -> &Unit {
        g.units.iter().find(|u| u.zone == zone && u.entry == entry && u.kind != Kind::Gap).expect("unit")
    }

    #[test]
    fn the_zones_pack_to_the_edges_and_the_field_centres() {
        let g = geometry(&toolbar(), &metrics(), 1200.0, None);
        let nav = unit(&g, Zone::Left, 0);
        assert_eq!((nav.x, nav.w, nav.kind), (8.0, 72.0, Kind::Pill));
        let home = unit(&g, Zone::Left, 1);
        assert_eq!((home.x, home.kind), (88.0, Kind::Single));
        let pill = unit(&g, Zone::Right, 1);
        assert_eq!(pill.x + pill.w, 1192.0);
        assert_eq!(g.field_x + g.field_w / 2.0, 600.0);
        assert_eq!(g.field_w, 600.0);
        assert!(!g.narrow);
        assert!(geometry(&toolbar(), &metrics(), 400.0, None).narrow);
        // Slots count left to right.
        let slots: Vec<_> = g.units.iter().flat_map(|u| u.cells.iter().filter_map(|c| c.slot)).collect();
        assert_eq!(slots, vec![0, 1, 2, 3, 4, 5]);
    }

    /// Between two entries a drop is standalone; inside a capsule it joins at the cell; the
    /// middle of a standalone button joins it; its sides and a capsule's ends are beside.
    #[test]
    fn drop_slots_standalone_join_and_beside() {
        let t = tokens();
        let g = geometry(&toolbar(), &metrics(), 1200.0, None);
        let at = |x: f32| landing_at(&g, x, None, true, &t);
        // Between the nav pill (8..80) and Home (88..124).
        assert_eq!(at(84.0), DropTarget::Between { zone: Zone::Left, index: 1 });
        // Inside the nav pill: before Forward's centre (62) at 1, past it at 2.
        assert_eq!(at(50.0), DropTarget::Into { zone: Zone::Left, entry: 0, at: 1 });
        assert_eq!(at(20.0), DropTarget::Into { zone: Zone::Left, entry: 0, at: 0 });
        assert_eq!(at(66.0), DropTarget::Into { zone: Zone::Left, entry: 0, at: 2 });
        // Within `pill_edge` of its ends: beside it.
        assert_eq!(at(10.0), DropTarget::Between { zone: Zone::Left, index: 0 });
        assert_eq!(at(78.0), DropTarget::Between { zone: Zone::Left, index: 1 });
        // Home: its middle joins (a new capsule), its sides are beside.
        assert_eq!(at(104.0), DropTarget::Into { zone: Zone::Left, entry: 1, at: 0 });
        assert_eq!(at(108.0), DropTarget::Into { zone: Zone::Left, entry: 1, at: 1 });
        assert_eq!(at(90.0), DropTarget::Between { zone: Zone::Left, index: 1 });
        assert_eq!(at(122.0), DropTarget::Between { zone: Zone::Left, index: 2 });
        // A space never joins: halves.
        assert_eq!(
            landing_at(&g, 104.0, None, false, &t),
            DropTarget::Between { zone: Zone::Left, index: 1 }
        );
        assert_eq!(landing_at(&g, 50.0, None, false, &t), DropTarget::Between { zone: Zone::Left, index: 1 });
    }

    /// Past the zones' ends: the nearest end (the free room before the field is the left
    /// zone's end, after it the right zone's start).
    #[test]
    fn drop_slots_at_the_zone_ends() {
        let t = tokens();
        let g = geometry(&toolbar(), &metrics(), 1200.0, None);
        let at = |x: f32| landing_at(&g, x, None, true, &t);
        assert_eq!(at(2.0), DropTarget::Between { zone: Zone::Left, index: 0 });
        assert_eq!(at(250.0), DropTarget::Between { zone: Zone::Left, index: 2 });
        assert_eq!(at(560.0), DropTarget::Between { zone: Zone::Left, index: 2 });
        assert_eq!(at(640.0), DropTarget::Between { zone: Zone::Right, index: 0 });
        assert_eq!(at(1196.0), DropTarget::Between { zone: Zone::Right, index: 2 });
    }

    /// Dragging a cell out of a capsule: the others close up, and dropping between the
    /// capsule's rest and its neighbour makes it standalone (the capsule splits).
    #[test]
    fn a_cell_dragged_out_of_a_capsule_lands_standalone() {
        let t = tokens();
        let full = toolbar();
        // Forward (slot 1) is dragged: the nav capsule is Back alone.
        let others = full.without_slot(1);
        let g = geometry(&others, &metrics(), 1200.0, None);
        assert_eq!(unit(&g, Zone::Left, 0).kind, Kind::Single);
        let target = landing_at(&g, 48.0, None, true, &t);
        assert_eq!(target, DropTarget::Between { zone: Zone::Left, index: 1 });
        let mut moved = full.clone();
        assert!(moved.move_slot_to(1, target));
        assert_eq!(
            moved.left,
            vec![ToolbarEntry::Item(I::Back), ToolbarEntry::Item(I::Forward), ToolbarEntry::Item(I::Home)]
        );
    }

    /// The gap opens at the landing and holds while the pointer is over it; it moves on only
    /// `drop_hysteresis` past a boundary.
    #[test]
    fn the_gap_opens_at_the_landing_and_holds_with_hysteresis() {
        let t = tokens();
        let m = metrics();
        let here = DropTarget::Between { zone: Zone::Left, index: 1 };
        let g = geometry(&toolbar(), &m, 1200.0, Some((here, 36.0)));
        let gap = g.units.iter().find(|u| u.kind == Kind::Gap).expect("gap");
        assert_eq!((gap.x, gap.w), (88.0, 36.0));
        assert_eq!(unit(&g, Zone::Left, 1).x, 132.0, "Home moved right by the gap");
        assert_eq!(landing_at(&g, 100.0, Some(here), true, &t), here, "over the gap: stays");
        // Home's left side (132..143) is beside it, i.e. still here; its middle would join.
        assert_eq!(settled_landing(&g, 136.0, Some(here), true, &t), here);
        let join = DropTarget::Into { zone: Zone::Left, entry: 1, at: 0 };
        assert_eq!(landing_at(&g, 146.0, Some(here), true, &t), join);
        assert_eq!(settled_landing(&g, 146.0, Some(here), true, &t), here, "within the hysteresis");
        assert_eq!(settled_landing(&g, 149.0, Some(here), true, &t), join, "past it");
        // A join target capsule shows the gap cell inside it, outlined.
        let g = geometry(
            &toolbar(),
            &m,
            1200.0,
            Some((DropTarget::Into { zone: Zone::Left, entry: 0, at: 1 }, 36.0)),
        );
        let nav = unit(&g, Zone::Left, 0);
        assert!(nav.target && nav.w == 108.0 && nav.cells[1].item.is_none(), "{nav:?}");
    }

    /// The state machine: a drag moves without changing the toolbar, the release applies the
    /// landing; Esc cancels (and the rest of the press is ignored); Esc without a drag leaves.
    #[test]
    fn the_edit_state_machine() {
        let mut mode = EditMode::default();
        let mut t = toolbar();
        let target = DropTarget::Between { zone: Zone::Right, index: 0 };
        let drag = Drag {
            source: Source::Slot(2, I::Home),
            pos: [600.0, 20.0],
            grab: [10.0, 10.0],
            landing: Landing::Toolbar(target),
        };
        assert!(!mode.dragged(&mut t, drag.clone(), false));
        assert_eq!(t, toolbar(), "nothing changes while dragging");
        assert!(mode.drag.is_some());
        assert!(mode.dragged(&mut t, drag.clone(), true));
        assert!(mode.drag.is_none());
        assert_eq!(t.right[0], ToolbarEntry::Item(I::Home));
        assert_eq!(mode.selected, Some(Selection::Slot(2)), "the dropped item is selected");

        // Esc while dragging puts it back; the release of that press does nothing.
        let mut t = toolbar();
        let esc: Chord = "Escape".parse().expect("chord");
        assert!(!mode.dragged(&mut t, drag.clone(), false));
        assert_eq!(mode.key(&mut t, &esc, &[]), KeyOutcome::Used);
        assert!(mode.drag.is_none());
        assert!(!mode.dragged(&mut t, drag.clone(), false));
        assert!(!mode.dragged(&mut t, drag.clone(), true));
        assert_eq!(t, toolbar());
        assert!(mode.drag.is_none());
        // Esc with nothing dragged leaves edit mode.
        assert_eq!(mode.key(&mut t, &esc, &[]), KeyOutcome::Leave);

        // Dropped on the tray: removed; dropped nowhere: back.
        let away = Drag { landing: Landing::Remove, ..drag.clone() };
        assert!(mode.dragged(&mut t, away, true));
        assert!(!t.contains(I::Home));
        let mut t = toolbar();
        let nowhere = Drag { landing: Landing::Nowhere, ..drag };
        assert!(!mode.dragged(&mut t, nowhere, true));
        assert_eq!(t, toolbar());
    }

    /// Adding from the tray (a drop, Return, a double click) and removing (badge, Delete).
    #[test]
    fn adding_and_removing() {
        let mut mode = EditMode::default();
        let mut t = toolbar();
        let into = DropTarget::Into { zone: Zone::Right, entry: 1, at: 1 };
        let drag = Drag {
            source: Source::Tray(ToolbarEntry::Item(I::Print)),
            pos: [0.0; 2],
            grab: [0.0; 2],
            landing: Landing::Toolbar(into),
        };
        assert!(mode.dragged(&mut t, drag, true));
        assert_eq!(t.right[1], ToolbarEntry::Pill(vec![I::NewTab, I::Print, I::TabOverview]));
        // Return on a tray item: the end of the right zone.
        let tiles = tray_order(&toolbar_items::choices(&t));
        let find = tiles.iter().position(|e| *e == ToolbarEntry::Item(I::Find)).expect("find");
        mode.selected = Some(Selection::Tile(find));
        let enter: Chord = "Enter".parse().expect("chord");
        assert_eq!(mode.key(&mut t, &enter, &tiles), KeyOutcome::Changed);
        assert_eq!(t.right.last(), Some(&ToolbarEntry::Item(I::Find)));
        let last = t.slots().len() - 1;
        assert_eq!(mode.selected, Some(Selection::Slot(last)));
        // Delete removes the selected item; arrows move it.
        let left: Chord = "Left".parse().expect("chord");
        assert_eq!(mode.key(&mut t, &left, &tiles), KeyOutcome::Changed);
        assert_eq!(t.slots()[last - 1].item, I::Find);
        let delete: Chord = "Delete".parse().expect("chord");
        assert_eq!(mode.key(&mut t, &delete, &tiles), KeyOutcome::Changed);
        assert!(!t.contains(I::Find));
        // The badge.
        mode.remove(&mut t, 0);
        assert!(!t.contains(I::Back));
        // A double click on a tray item.
        assert!(mode.add(&mut t, ToolbarEntry::Pill(vec![I::ZoomOut, I::ZoomIn])));
        assert_eq!(t.right.last(), Some(&ToolbarEntry::Pill(vec![I::ZoomOut, I::ZoomIn])));
        // Tab walks the toolbar, then the tray.
        let tab: Chord = "Tab".parse().expect("chord");
        mode.selected = None;
        assert_eq!(mode.key(&mut t, &tab, &tiles), KeyOutcome::Used);
        assert_eq!(mode.selected, Some(Selection::Slot(0)));
    }

    /// The tray keeps every choice in group order and no line holds more than it has room for.
    #[test]
    fn tray_lines_pack_groups_side_by_side() {
        let choices =
            toolbar_items::choices(&Toolbar { left: vec![], right: vec![], always_show_downloads: false });
        for per_row in [1, 3, 5, 9, 12, 40] {
            let lines = tray_lines(&choices, per_row);
            let flat: Vec<ToolbarEntry> =
                lines.iter().flatten().flat_map(|b| b.choices.iter().map(|c| c.entry.clone())).collect();
            assert_eq!(flat, tray_order(&choices), "{per_row}");
            for line in &lines {
                let n: usize = line.iter().map(|b| b.choices.len()).sum();
                assert!(n <= per_row && n > 0, "{per_row}: {n}");
            }
            // Each group's heading once.
            for group in Group::ALL {
                let headings = lines.iter().flatten().filter(|b| b.group == group && b.heading).count();
                assert!(headings <= 1, "{group:?}");
            }
        }
        assert!(tray_lines(&choices, choices.len() + Group::ALL.len()).len() == 1, "a wide tray: one line");
    }

    // ---- the built view, driven with the pointer ----

    use axion_config::Config;
    use axion_kit::{FrameInfo, InputEvent, KitTheme, PointerButton};

    /// The browser's side in small: edit mode and the toolbar, fed the view's messages.
    struct Harness {
        ui: Ui<ScreenMsg>,
        mode: EditMode,
        toolbar: Toolbar,
        time: f32,
        width: f32,
        reduce_motion: bool,
    }

    impl Harness {
        fn new(width: f32, reduce_motion: bool) -> Self {
            let mut config = Config::default();
            config.preferences.accessibility.reduce_motion = reduce_motion;
            let ui = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Light));
            Self {
                ui,
                mode: EditMode::default(),
                toolbar: Toolbar::default(),
                time: 0.0,
                width,
                reduce_motion,
            }
        }

        fn state(&self) -> State {
            let config = Config::default();
            let l = &config.layout;
            State {
                slot: Some(Frame::new(0.0, 0.0, self.width, l.bar_height)),
                metrics: toolbar::Metrics {
                    gap: l.capsule_gap,
                    inset: l.margin,
                    cell: l.toolbar_cell_width,
                    address_max: l.address_max_width,
                    address_min: l.address_min_width,
                    capsule_height: l.capsule_height,
                    ..toolbar::Metrics::default()
                },
                items: self.toolbar.clone(),
                edit: Some(EditView {
                    mode: self.mode.clone(),
                    choices: toolbar_items::choices(&self.toolbar),
                    is_default: self.toolbar == Toolbar::default(),
                }),
                ..State::default()
            }
        }

        /// One frame; its messages go where the browser sends them. Returns them.
        fn frame(&mut self) -> Vec<Msg> {
            self.time += 1.0 / 60.0;
            let window = WindowView {
                size: glam::Vec2::new(self.width, 700.0),
                fullscreen: false,
                button_colors: axion_kit::controls::window_buttons::WindowButtonColors::from_config(
                    &Config::default().window,
                ),
            };
            let s = self.state();
            let edit = s.edit.clone().expect("editing");
            let info = FrameInfo { viewport: [self.width, 700.0], scale: 1.0, time: self.time };
            self.ui.frame(info, |ui| view(ui, &s, &edit, &window));
            let msgs: Vec<Msg> = self
                .ui
                .drain_messages()
                .filter_map(|m| if let ScreenMsg::ToolbarEdit(m) = m { Some(m) } else { None })
                .collect();
            for m in &msgs {
                match m.clone() {
                    Msg::Drag(d, released) => {
                        let _ = self.mode.dragged(&mut self.toolbar, d, released);
                    }
                    Msg::Remove(slot) => self.mode.remove(&mut self.toolbar, slot),
                    Msg::Select(sel) => self.mode.selected = sel,
                    _ => {}
                }
            }
            msgs
        }

        fn rect(&self, end: &str) -> axion_kit::Rect {
            let path = self.ui.key_paths().into_iter().find(|p| p.ends_with(end)).expect(end);
            self.ui.rect_of(Ui::<ScreenMsg>::key_for(&path)).expect("laid out")
        }

        fn has(&self, end: &str) -> bool {
            self.ui.key_paths().iter().any(|p| p.ends_with(end))
        }

        fn pointer(&mut self, p: [f32; 2]) {
            self.ui.push_input(InputEvent::PointerMoved(p));
        }

        fn button(&mut self, pressed: bool) {
            self.ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed });
        }

        /// Drags from `from` to `to` in `steps` frames and lets go; returns the last drag shown
        /// before letting go.
        fn drag(&mut self, from: [f32; 2], to: [f32; 2], steps: usize) -> Option<Drag> {
            self.pointer(from);
            self.frame();
            self.button(true);
            self.frame();
            for k in 1..=steps {
                let f = k as f32 / steps as f32;
                self.pointer([from[0] + (to[0] - from[0]) * f, from[1] + (to[1] - from[1]) * f]);
                self.frame();
            }
            let shown = self.mode.drag.clone();
            self.button(false);
            self.frame();
            shown
        }
    }

    fn centre(r: axion_kit::Rect) -> [f32; 2] {
        [r.x + r.w / 2.0, r.y + r.h / 2.0]
    }

    /// The edit mode as built: every configured item with a badge, the field placeholder, the
    /// tray with the unused items; no "»".
    /// The outline breathes smoothly between its ends and stands still with Reduce Motion.
    #[test]
    fn the_outline_breathes_and_stands_still_without_motion() {
        assert!(breath(true, 0.0, 1.8).abs() < 1e-5);
        assert!((breath(true, 0.9, 1.8) - 1.0).abs() < 1e-5);
        assert!((breath(true, 1.8, 1.8)).abs() < 1e-5);
        for now in [0.0, 0.4, 0.9] {
            assert_eq!(breath(false, now, 1.8), 0.5);
        }
    }

    /// The breathing outline stays soft: a low peak, in the label colour at less than full strength.
    #[test]
    fn the_outline_defaults_stay_soft() {
        let e = Tokens::default();
        assert!(e.outline_opacity_max <= 0.4 + 1e-6 && e.outline_opacity_min <= 0.1 + 1e-6);
        assert!(e.outline_opacity_min < e.outline_opacity_max);
        for c in [e.outline_color_light, e.outline_color_dark] {
            assert!(c[3] < 1.0, "softer than the full label colour: {c:?}");
        }
    }

    #[test]
    fn the_edit_mode_shows_every_item_badges_and_the_tray() {
        let mut h = Harness::new(1200.0, false);
        h.toolbar.right.push(ToolbarEntry::Item(I::Print));
        h.frame();
        h.frame();
        for item in [I::Sidebar, I::TabGroups, I::Back, I::Downloads, I::Extensions, I::Print] {
            assert!(h.has(&format!("edit-cell-{}/remove", item.id())), "{item:?} and its badge");
        }
        assert!(!h.has("overflow"), "no » in edit mode");
        assert!(h.has("toolbar/content/edit-field"));
        assert!(h.has("tile-copy_link") && h.has("tile-flexible_space"), "the tray offers what is missing");
        assert!(!h.has("tile-print"), "but not what is on the toolbar");
        // The breathing outline keeps frames coming; Reduce Motion: still.
        assert!(h.ui.next_wake().is_some());
        let mut still = Harness::new(1200.0, true);
        still.frame();
        assert!(still.reduce_motion && still.ui.next_wake().is_none());
        // The badge removes.
        let badge = h.rect("edit-cell-print/remove");
        h.pointer(centre(badge));
        h.frame();
        h.button(true);
        h.frame();
        h.button(false);
        let msgs = h.frame();
        assert!(msgs.iter().any(|m| matches!(m, Msg::Remove(_))), "{msgs:?}");
        assert!(!h.toolbar.contains(I::Print));
    }

    /// Dragging Home over Share: a gap opens there while dragging (the floating Home at the
    /// pointer), and letting go moves it; a press on an item without moving only selects it.
    #[test]
    fn dragging_an_item_moves_it_with_a_gap_on_the_way() {
        let mut h = Harness::new(1200.0, false);
        h.frame();
        h.frame();
        let home = centre(h.rect("edit-cell-home"));
        let share = h.rect("edit-cell-share");
        // A click selects.
        h.pointer(home);
        h.frame();
        h.button(true);
        h.frame();
        h.button(false);
        h.frame();
        let home_slot = Toolbar::default().slots().iter().position(|s| s.item == I::Home).expect("home");
        assert_eq!(h.mode.selected, Some(Selection::Slot(home_slot)));
        // Over the gap between Extensions and the capsule (just left of Downloads).
        let downloads = h.rect("edit-cell-downloads");
        let to = [downloads.x - 0.5 * share.w, home[1]];
        let shown = h.drag(home, to, 30).expect("a drag was shown");
        assert!(matches!(shown.landing, Landing::Toolbar(_)), "{shown:?}");
        assert_eq!(h.toolbar.right[1], ToolbarEntry::Item(I::Home), "{:?}", h.toolbar);
        assert!(h.mode.drag.is_none());
    }

    /// A tray item dragged into a capsule joins it; dragged onto the tray, a toolbar item goes.
    #[test]
    fn tray_items_join_capsules_and_the_tray_takes_items_away() {
        let mut h = Harness::new(1200.0, false);
        h.frame();
        h.frame();
        let tile = centre(h.rect("tile-copy_link/face"));
        let share = centre(h.rect("edit-cell-share"));
        h.drag(tile, share, 30);
        let pill = h.toolbar.right.iter().find_map(|e| match e {
            ToolbarEntry::Pill(items) if items.contains(&I::CopyLink) => Some(items.clone()),
            _ => None,
        });
        assert!(pill.is_some_and(|p| p.contains(&I::Share)), "{:?}", h.toolbar);
        h.frame();
        h.frame();
        let home = centre(h.rect("edit-cell-home"));
        let tray = centre(h.rect(TRAY));
        h.drag(home, tray, 30);
        assert!(!h.toolbar.contains(I::Home), "{:?}", h.toolbar);
    }
}

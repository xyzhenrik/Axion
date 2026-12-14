//! Menus, context menus, submenus and type-select (spec §3.6).
//!
//! The items are a function too; it only runs while the menu is open:
//!
//! ```ignore
//! // A context menu for any widget: opens where it was right-clicked.
//! let row = ui.element(("download", id)).height(32.0).sense(Sense::CLICK).response();
//! ui.context_menu("row-menu", &row, |m| {
//!     m.item("Open").shortcut("Ctrl+O").on_click(Msg::Open(id));
//!     m.item("Show in Folder").on_click(Msg::Reveal(id));
//!     m.separator();
//!     m.toggle("Keep in List", &mut state.keep);          // a checkmark item bound to a bool
//!     m.submenu("Share", |m| {
//!         m.item("Copy Link").on_click(Msg::CopyLink(id));
//!     });
//!     m.separator();
//!     m.item("Remove").enabled(can_remove).on_click(Msg::Remove(id));
//! });
//!
//! // A pull-down menu under any button.
//! let more = ui.element("more").width(36.0).height(36.0).capsule().glass(Level::CHROME).response();
//! ui.menu_for("more-menu", &more, |m| {
//!     if m.item("New Tab Group").clicked() {
//!         state.groups.add();
//!     }
//! });
//!
//! // The app owns the open flag and the place.
//! ui.menu("menu", &mut state.menu_open, MenuPlacement::At([x, y]), |m| { /* … */ });
//! ```
//!
//! Like macOS:
//! - The highlight is the accent with white text, and follows the pointer at once (no fade).
//!   A chosen item blinks once (`controls.menu.blink`), then the menu fades out.
//! - Up/Down move the highlight, Right/Left open and close submenus, Return/Space choose, Esc or
//!   a click outside closes. Typing jumps to the first item starting with what was typed
//!   (type-select).
//! - Submenus open on hover and stay open while the pointer heads toward them.
//! - A menu appears like a popover, almost at once: a quick ease-out fade (`motion.popover_in`)
//!   with a tiny scale from `motion.popover_scale_from` about where it was opened (the click
//!   point, the anchor), and fades out quicker (`motion.popover_out`). Reduce Motion: the fade.
//!   Submenus fade (`motion.menu_plain`).
//! - [`MenuPlacement::Popover`] hangs a menu from a toolbar button with the popover's arrow
//!   (the page menu); context menus, pull-downs and pop-up buttons have none.
//! - Metrics are `controls.menu`: 24 pt rows, a 22 pt highlight 6 pt in from the menu's edge,
//!   and a menu radius concentric with the highlight's (`highlight_radius + highlight_inset`).

use axion_config::Chord;
use axion_glass::Rect;
use axion_icons::{Icon, Weight};
use taffy::{Dimension, FlexDirection, LengthPercentage, LengthPercentageAuto, Position};

use crate::controls::segmented::{inside, named};
use crate::draw::{Level, MAX_GLASS_LEVEL};
use crate::input::Events;
use crate::key::{IntoKey, KeyHasher, KeyId};
use crate::node::{Corner, GlassSpec, Ink, NIL, NodeId, PaintOp, Role, Sense, TextAlign};
use crate::response::{Builder, Label, Response, Widget};
use crate::theme::{ColorRole, KitTheme, TextRole};
use crate::transition::Transition;
use crate::ui::Ui;

// Slots of a menu panel's state.
const HIGHLIGHT: usize = 0;
/// 0: no submenu shown; 1: shown (pointer); 2: opened from the keyboard.
const SUB: usize = 1;
// Slot 2: the number of rows last frame (to find the row under the pointer).
/// Row chosen from the keyboard last frame (it reports `clicked()` now).
const KB_ACTIVATE: usize = 3;

// Slots of the root menu's key sink.
const TS_MATCH: usize = 0;
const TS_LEN: usize = 1;
const TS_TIME: usize = 2;
/// Frame time an item was chosen at (the blink), or negative.
const BLINK: usize = 3;

/// Menu geometry, from `controls.menu` (pt).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuMetrics {
    /// Row pitch.
    pub row: f32,
    /// Height of the highlight in a row.
    pub highlight: f32,
    /// The highlight's distance from the menu's side edges.
    pub inset: f32,
    pub highlight_radius: f32,
    /// The menu's corner radius (concentric with the highlight).
    pub radius: f32,
    /// Space above the first and below the last row (the highlight is `inset` from the top).
    pub pad_y: f32,
    pub lead: f32,
    pub check: f32,
    pub check_glyph: f32,
    pub trail: f32,
    pub shortcut_gap: f32,
    pub chevron: f32,
    /// Height of a separator row.
    pub separator: f32,
    pub separator_width: f32,
    pub min_width: f32,
    /// Seconds of each half of the activation blink.
    pub blink: f32,
    /// Type-select starts a new search after this pause (seconds).
    pub type_select_pause: f32,
}

impl MenuMetrics {
    pub fn new(theme: &KitTheme) -> Self {
        let m = &theme.theme.controls.menu;
        let em = m.font_size;
        let gap = 0.5 * (m.row_height - m.highlight_height).max(0.0);
        Self {
            row: m.row_height,
            highlight: m.highlight_height,
            inset: m.highlight_inset,
            highlight_radius: m.highlight_radius,
            radius: m.radius(),
            pad_y: (m.highlight_inset - gap).max(0.0),
            lead: m.lead_em * em,
            check: m.check_em * em,
            check_glyph: m.check_glyph_em * em,
            trail: m.trail_em * em,
            shortcut_gap: m.shortcut_gap_em * em,
            chevron: m.chevron_em * em,
            separator: 2.0 * m.separator_margin + m.separator_width,
            separator_width: m.separator_width,
            min_width: m.min_width_em * em,
            blink: m.blink,
            type_select_pause: m.type_select_pause,
        }
    }

    /// Where item titles start, from the menu's left edge.
    pub fn text_x(&self) -> f32 {
        self.inset + self.lead + self.check
    }
}

/// Where a menu opens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MenuPlacement {
    /// Top left at a point (context menus); it moves to stay inside the window.
    At([f32; 2]),
    /// Under a widget, left edges aligned (pull-down menus).
    Below(KeyId),
    /// Over a widget, with item `row`'s title where the widget's text starts (`text_x` pt from
    /// its left edge): pop-up buttons. With `end`, the value is right-aligned (iOS rows): the
    /// titles end where the widget's text ends instead, and the menu grows to the left.
    Over { anchor: KeyId, row: usize, text_x: f32, end: bool },
    /// Under a toolbar button like a popover: centred on it, with the popover's arrow
    /// (`controls.popover.arrow_*`) whose tip is on the button's centre.
    Popover(KeyId),
}

/// The items of an open menu (see the module docs).
pub struct Menu<'u, M> {
    ui: &'u mut Ui<M>,
    lv: MenuLevel,
}

/// A row of a menu (built with [`Menu::item`], [`Menu::toggle`] or [`Menu::submenu`]).
pub struct MenuItem<'m, M> {
    lv: &'m mut MenuLevel,
    index: u32,
    text: (u32, u32),
    text_w: f32,
    shortcut: Option<((u32, u32), f32)>,
    check: bool,
    icon: Option<Icon>,
    toggle: Option<&'m mut bool>,
    submenu: Option<SubmenuFn<'m, M>>,
}

type SubmenuFn<'m, M> = Box<dyn FnOnce(&mut Menu<'_, M>) + 'm>;

/// What the frame's pointer did (shared by all levels of one menu).
#[derive(Clone, Copy, Debug, Default)]
struct PointerInfo {
    now: Option<[f32; 2]>,
    before: Option<[f32; 2]>,
    moved: bool,
}

#[derive(Clone, Copy, Debug)]
struct ItemInfo {
    text: (u32, u32),
    enabled: bool,
    submenu: bool,
    /// Top of the row inside the menu.
    y: f32,
}

/// One level (the menu or a submenu) while it is built.
struct MenuLevel {
    key: KeyId,
    depth: u8,
    /// Glass level of the panel (0: drawn flat).
    glass: u8,
    /// The layer it is drawn on.
    layer: u8,
    m: MenuMetrics,
    highlight: i32,
    sub: f32,
    kb_activate: i32,
    /// Row under the pointer.
    hovered: i32,
    /// Opened from the keyboard: highlight the first item.
    kb_open: bool,
    born: bool,
    interactive: bool,
    blink_off: bool,
    /// The press that opened the menu was released: the row under the pointer is chosen.
    release_activates: bool,
    pointer: PointerInfo,
    rect: Rect,
    rows: u32,
    seps: u32,
    headers: u32,
    height: f32,
    width: f32,
    items: Vec<ItemInfo>,
    activated: bool,
    child: Option<Box<Summary>>,
}

/// A built level, for keyboard handling after the build.
struct Summary {
    key: KeyId,
    items: Vec<ItemInfo>,
    highlight: i32,
    sub: f32,
    activated: bool,
    child: Option<Box<Summary>>,
}

/// A key with a suffix (`menu#open`), for the kit's own state next to a user key.
pub(crate) struct Tagged<'k, K: ?Sized>(pub &'k K, pub &'static str);

impl<K: IntoKey + ?Sized> IntoKey for Tagged<'_, K> {
    fn hash_key(&self, h: &mut KeyHasher) {
        self.0.hash_key(h);
        h.bytes(b"#");
        h.bytes(self.1.as_bytes());
    }
    fn write_key(&self, out: &mut String) {
        self.0.write_key(out);
        out.push('#');
        out.push_str(self.1);
    }
}

/// How a menu is run.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MenuSpec {
    pub place: MenuPlacement,
    /// The widget it opens from.
    pub anchor: Option<KeyId>,
    /// Row highlighted when the menu opens (-1: none).
    pub highlight: i32,
    /// Opened from the keyboard (the first item is highlighted unless `highlight` says).
    pub keyboard: bool,
    pub release_activates: bool,
    /// The menu is at least this wide.
    pub min_width: f32,
}

impl MenuSpec {
    pub fn new(place: MenuPlacement) -> Self {
        let anchor = match place {
            MenuPlacement::Below(k) | MenuPlacement::Over { anchor: k, .. } | MenuPlacement::Popover(k) => {
                Some(k)
            }
            MenuPlacement::At(_) => None,
        };
        Self { place, anchor, highlight: -1, keyboard: false, release_activates: false, min_width: 0.0 }
    }
}

impl<M> Ui<M> {
    /// A menu whose open flag the app owns: built while `*open`; choosing an item, Esc or a
    /// click outside sets it to false.
    pub fn menu(
        &mut self,
        key: impl IntoKey,
        open: &mut bool,
        place: MenuPlacement,
        items: impl FnOnce(&mut Menu<'_, M>),
    ) {
        run_menu(self, &key, open, MenuSpec::new(place), items);
    }

    /// A context menu for `target`: opens where it was right-clicked (call it every frame,
    /// after building `target`).
    pub fn context_menu(
        &mut self,
        key: impl IntoKey,
        target: &Response,
        items: impl FnOnce(&mut Menu<'_, M>),
    ) {
        let holder = self.holder(&key);
        let mut slots = self.state(holder).map_or([0.0; 4], |s| s.slots);
        if let Some(p) = target.context_click() {
            slots = [1.0, p[0], p[1], 0.0];
        }
        let mut open = slots[0] > 0.5;
        run_menu(self, &key, &mut open, MenuSpec::new(MenuPlacement::At([slots[1], slots[2]])), items);
        slots[0] = if open { 1.0 } else { 0.0 };
        if let Some(s) = self.state_mut(holder) {
            s.slots = slots;
        }
    }

    /// Opens a context menu at `point` from code (the menu key and parent must be those of the
    /// [`Ui::context_menu`] call): the context-menu key, Shift+F10.
    pub fn open_context_menu(&mut self, key: impl IntoKey, point: [f32; 2]) {
        let holder = self.holder(&key);
        if let Some(s) = self.state_mut(holder) {
            s.slots = [1.0, point[0], point[1], 1.0];
        }
    }

    /// A pull-down menu under `anchor` (any widget): opens when it is clicked. Call it every
    /// frame, after building the anchor.
    pub fn menu_for(&mut self, key: impl IntoKey, anchor: &Response, items: impl FnOnce(&mut Menu<'_, M>)) {
        let holder = self.holder(&key);
        let mut slots = self.state(holder).map_or([0.0; 4], |s| s.slots);
        let mut spec = MenuSpec::new(MenuPlacement::Below(anchor.key));
        if anchor.clicked() && slots[0] < 0.5 {
            slots = [1.0, 0.0, 0.0, if anchor.events.activated { 1.0 } else { 0.0 }];
            spec.keyboard = anchor.events.activated;
        }
        let mut open = slots[0] > 0.5;
        let was_open = open;
        run_menu(self, &key, &mut open, spec, items);
        if was_open && !open {
            self.set_focus(Some(anchor.key));
        }
        slots[0] = if open { 1.0 } else { 0.0 };
        if let Some(s) = self.state_mut(holder) {
            s.slots = slots;
        }
    }

    /// A value-only state next to `key` that survives while it is asked for every frame.
    pub(crate) fn holder(&mut self, key: &impl IntoKey) -> KeyId {
        let tagged = Tagged(key, "open");
        let id = self.parent_key().child(&tagged);
        let _ = self.animated(tagged, 0.0, crate::MotionToken::Layout);
        id
    }
}

/// The highest glass level or layer around the node children are added to now.
pub(crate) fn ambient_level<M>(ui: &Ui<M>) -> u8 {
    let mut i = ui.parents.last().copied().unwrap_or(0);
    let mut level = 0u8;
    while i != NIL {
        let n = ui.arena.node(i);
        if let Some(g) = n.glass {
            level = level.max(g.level);
        }
        if let Some(l) = n.layer {
            level = level.max(l.index() as u8);
        }
        i = n.parent;
    }
    level
}

/// The row key `index` of the panel `panel`.
fn row_key(panel: KeyId, index: u32) -> KeyId {
    panel.child(&("row", index))
}

/// The submenu panel of row `index`.
fn submenu_key(panel: KeyId, index: u32) -> KeyId {
    row_key(panel, index).child(&"submenu")
}

/// The open submenu of `panel` (from its state), if any.
fn open_child<M>(ui: &Ui<M>, panel: KeyId) -> Option<KeyId> {
    let s = ui.state(panel)?;
    let (highlight, sub) = (s.slots[HIGHLIGHT], s.slots[SUB]);
    (sub > 0.0 && highlight >= 0.0)
        .then(|| submenu_key(panel, highlight as u32))
        .filter(|k| ui.state(*k).is_some())
}

/// Whether `p` is over an open submenu of `panel` (at any depth).
fn over_submenus<M>(ui: &Ui<M>, panel: KeyId, p: [f32; 2]) -> bool {
    let mut at = panel;
    while let Some(child) = open_child(ui, at) {
        if ui.rect_of(child).is_some_and(|r| inside(r, p)) {
            return true;
        }
        at = child;
    }
    false
}

/// Whether the pointer moving from `a` to `p` heads into `target` (the triangle from `a` to the
/// target's near edge): the submenu stays while the pointer crosses other rows to reach it.
fn heading_to(a: [f32; 2], p: [f32; 2], target: Rect) -> bool {
    let right = target.x >= a[0];
    let edge = if right { target.x } else { target.right() };
    if (right && p[0] <= a[0]) || (!right && p[0] >= a[0]) {
        return false;
    }
    let (b, c) = ([edge, target.y], [edge, target.bottom()]);
    let sign = |p1: [f32; 2], p2: [f32; 2], p3: [f32; 2]| {
        (p1[0] - p3[0]) * (p2[1] - p3[1]) - (p2[0] - p3[0]) * (p1[1] - p3[1])
    };
    let (d1, d2, d3) = (sign(p, a, b), sign(p, b, c), sign(p, c, a));
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}

/// Sets up a menu panel node: layout, glass (or its flat stand-in with a shadow).
fn panel_look<M>(ui: &mut Ui<M>, panel: NodeId, glass: u8, layer: u8, m: &MenuMetrics) {
    let style = ui.style_mut(panel);
    style.flex_direction = FlexDirection::Column;
    style.padding = taffy::Rect {
        left: LengthPercentage::length(m.inset),
        right: LengthPercentage::length(m.inset),
        top: LengthPercentage::length(m.pad_y),
        bottom: LengthPercentage::length(m.pad_y),
    };
    let n = ui.node_mut(panel);
    n.corner = Corner::Radius(m.radius);
    n.role = Role::Menu;
    n.sense |= Sense::HOVER;
    if glass > 0 {
        n.glass = Some(GlassSpec::new(glass));
        return;
    }
    n.layer = Some(Level::Glass(layer));
    let theme = &ui.theme().theme;
    let shadow = theme.glass.optics.shadow_large;
    let border = theme.border.map(crate::rgba);
    let color = Ink::Rgba([0.0, 0.0, 0.0, shadow.opacity]);
    ui.paint(panel, PaintOp::Shadow { offset_y: shadow.offset_y, blur: shadow.blur, color });
    ui.paint(panel, PaintOp::Fill { color: ColorRole::ContentBackground.into(), inset: 0.0 });
    let line = border.map_or(Ink::from(ColorRole::Separator), Ink::Rgba);
    ui.paint(panel, PaintOp::Stroke { color: line, width: m.separator_width, inset: 0.0 });
}

impl MenuLevel {
    /// Starts a level on `panel`: reads its state and decides the highlight from the pointer.
    #[allow(clippy::too_many_arguments)]
    fn begin<M>(
        ui: &mut Ui<M>,
        panel: NodeId,
        depth: u8,
        glass: u8,
        layer: u8,
        pointer: PointerInfo,
        interactive: bool,
        kb_open: bool,
    ) -> Self {
        let m = MenuMetrics::new(ui.theme());
        let key = ui.node_key(panel);
        let state = ui.node_state(panel);
        let born = state.is_new();
        // A root menu's state is set up by `run_menu` when it opens.
        if born && depth > 0 {
            state.slots = [-1.0, 0.0, 0.0, -1.0];
        }
        let [highlight, sub, rows, kb] = state.slots;
        let rect = state.rect();
        let mut lv = MenuLevel {
            key,
            depth,
            glass,
            layer,
            m,
            highlight: highlight as i32,
            sub,
            kb_activate: kb as i32,
            hovered: -1,
            kb_open,
            born,
            interactive,
            blink_off: false,
            release_activates: false,
            pointer,
            rect,
            rows: 0,
            seps: 0,
            headers: 0,
            height: m.pad_y,
            width: 0.0,
            items: Vec::new(),
            activated: false,
            child: None,
        };
        let Some(p) = pointer.now else { return lv };
        let in_child = over_submenus(ui, key, p);
        if !in_child && inside(rect, p) {
            lv.hovered = (0..rows as u32)
                .find(|&i| ui.rect_of(row_key(key, i)).is_some_and(|r| inside(r, p)))
                .map_or(-1, |i| i as i32);
        }
        if !interactive || !pointer.moved || in_child {
            return lv;
        }
        let toward = open_child(ui, key)
            .and_then(|k| ui.rect_of(k))
            .zip(pointer.before)
            .is_some_and(|(r, a)| heading_to(a, p, r));
        if lv.hovered >= 0 {
            if !(lv.sub > 0.0 && lv.hovered != lv.highlight && toward) {
                lv.highlight = lv.hovered;
                lv.sub = 1.0;
            }
        } else if inside(rect, p) {
            if !(lv.sub > 0.0 && toward) {
                lv.highlight = -1;
                lv.sub = 0.0;
            }
        } else if lv.sub == 0.0 {
            lv.highlight = -1;
        }
        lv
    }

    /// Ends the level: stores its state and returns its size (pt) and summary.
    fn end<M>(mut self, ui: &mut Ui<M>, panel: NodeId, min_width: f32) -> ([f32; 2], Summary) {
        if self.kb_open && self.born && self.highlight < 0 {
            self.highlight = self.items.iter().position(|i| i.enabled).map_or(-1, |i| i as i32);
            ui.invalidate();
        }
        let m = self.m;
        let width = (self.width + 2.0 * m.inset).max(m.min_width).max(min_width);
        let height = self.height + m.pad_y;
        ui.style_mut(panel).size = taffy::Size::from_lengths(width, height);
        let state = ui.node_state(panel);
        state.slots = [self.highlight as f32, self.sub, self.rows as f32, -1.0];
        let summary = Summary {
            key: self.key,
            items: self.items,
            highlight: self.highlight,
            sub: self.sub,
            activated: self.activated,
            child: self.child,
        };
        ([width, height], summary)
    }
}

/// Keeps a menu of size `size` inside the window.
fn clamp_to_window<M>(ui: &Ui<M>, mut pos: [f32; 2], size: [f32; 2]) -> [f32; 2] {
    let view = ui.frame_info().viewport;
    let margin = ui.theme().layout.margin;
    pos[0] = pos[0].min(view[0] - margin - size[0]).max(margin);
    pos[1] = pos[1].min(view[1] - margin - size[1]).max(margin);
    pos
}

/// Builds an open menu under the current parent. Returns whether it closed this frame.
pub(crate) fn run_menu<M>(
    ui: &mut Ui<M>,
    key: &impl IntoKey,
    open: &mut bool,
    spec: MenuSpec,
    items: impl FnOnce(&mut Menu<'_, M>),
) -> bool {
    if !*open {
        return false;
    }
    let theme = ui.theme();
    let liquid = theme.liquid();
    let m = MenuMetrics::new(theme);
    let now = ui.time();
    let panel_key = ui.parent_key().child(key);
    let sink_key = panel_key.child(&"keys");

    // Esc, a click outside, or the end of the blink close it before anything is built (what was
    // drawn last fades out).
    let events = ui.take_events(panel_key);
    let blink = ui.state(sink_key).map_or(-1.0, |s| s.slots[BLINK]);
    if events.dismissed || (blink >= 0.0 && now - blink >= 2.0 * m.blink) {
        *open = false;
        return true;
    }

    // The anchor moved (a scroll view under it was scrolled, the window was resized): the menu
    // closes instead of hanging where the button was.
    let anchor_pos = spec.anchor.and_then(|k| ui.visual_rect_of(k)).map(|r| [r.x, r.y]);
    let tracked =
        ui.state(panel_key.child(&"anchor")).filter(|s| s.slots[2] > 0.5).map(|s| [s.slots[0], s.slots[1]]);
    if let (Some(at), Some(was)) = (anchor_pos, tracked)
        && (was[0] - at[0]).abs().max((was[1] - at[1]).abs()) > 0.5
    {
        *open = false;
        return true;
    }

    let layer = crate::controls::popover::popup_level(ui);
    let glass = if liquid { layer } else { 0 };
    let panel = ui.add_node(key);
    {
        let n = ui.node_mut(panel);
        n.dismissable = true;
        n.light_dismiss = true;
    }
    panel_look(ui, panel, glass, layer, &m);

    // The key sink: holds keyboard focus while the menu is open (invisible: no ring).
    let sink = ui.with_parent(panel, |ui| ui.add_node(&"keys"));
    {
        let n = ui.node_mut(sink);
        n.sense = Sense::FOCUS;
        n.opacity = 0.0;
        let style = ui.style_mut(sink);
        style.position = Position::Absolute;
        style.size = taffy::Size::from_lengths(0.0, 0.0);
    }
    let sink_events = ui.take_events(sink_key);
    let sink_state = ui.node_state(sink);
    let first_frame = sink_state.is_new();
    if first_frame {
        sink_state.slots = [-1.0, 0.0, f32::NEG_INFINITY, -1.0];
        let state = ui.node_state(panel);
        let first = if spec.highlight >= 0 { spec.highlight } else { -1 };
        state.slots = [first as f32, 0.0, 0.0, -1.0];
    }
    if ui.focused() != Some(sink_key) {
        ui.set_focus(Some(sink_key));
    }

    // The pointer since the last frame (for the highlight and submenu triangles).
    let pointer_now = ui.pointer();
    let ptr = ui.with_parent(panel, |ui| {
        let id = ui.parent_key().child(&"pointer");
        let _ = ui.animated("pointer", 0.0, crate::MotionToken::Layout);
        id
    });
    let before = ui.state(ptr).and_then(|s| (s.slots[2] > 0.5).then_some([s.slots[0], s.slots[1]]));
    let pointer = PointerInfo { now: pointer_now, before, moved: before.is_some() && pointer_now != before };
    if let Some(s) = ui.state_mut(ptr) {
        s.slots = match pointer_now {
            Some(p) => [p[0], p[1], 1.0, 0.0],
            None => [0.0, 0.0, 0.0, 0.0],
        };
    }

    // Remember where the anchor is (the state exists once the first frame built it).
    let tracker = ui.with_parent(panel, |ui| {
        let _ = ui.animated("anchor", 0.0, crate::MotionToken::Layout);
        ui.parent_key().child(&"anchor")
    });
    if let Some(s) = ui.state_mut(tracker) {
        // Tracked only from the second frame on: an anchor built in the menu's own first frame
        // has no layout yet (its rect is a placeholder), and its first real place is not a move.
        let known = if anchor_pos.is_some() && !first_frame { 1.0 } else { 0.0 };
        s.slots = [anchor_pos.map_or(0.0, |p| p[0]), anchor_pos.map_or(0.0, |p| p[1]), known, 0.0];
    }

    let blinking = blink >= 0.0;
    if blinking {
        let next = blink + if now - blink < m.blink { m.blink } else { 2.0 * m.blink };
        ui.request_wake(next);
    }
    let kb_open = spec.keyboard && spec.highlight < 0;
    let mut lv = MenuLevel::begin(ui, panel, 0, glass, layer, pointer, !blinking, kb_open);
    lv.blink_off = blinking && now - blink < m.blink;
    lv.release_activates = spec.release_activates;
    let level = ui.with_parent(panel, |ui| {
        let mut menu = Menu { ui, lv };
        items(&mut menu);
        menu.lv
    });

    // Size and place.
    let anchor_rect = spec.anchor.and_then(|k| ui.visual_rect_of(k));
    let mut min_width = spec.min_width;
    let mut pos = [0.0, 0.0];
    match spec.place {
        MenuPlacement::At(p) => pos = p,
        MenuPlacement::Below(_) => {
            if let Some(r) = anchor_rect {
                pos = [r.x, r.bottom() + ui.theme().layout.capsule_gap];
            }
        }
        MenuPlacement::Over { row, text_x, .. } => {
            if let Some(r) = anchor_rect {
                let row_y = level.items.get(row).map_or(m.pad_y, |i| i.y);
                pos = [r.x + text_x - m.text_x(), r.y + 0.5 * (r.h - m.row) - row_y];
                min_width = min_width.max(r.right() - pos[0]);
            }
        }
        // Placed with its size below.
        MenuPlacement::Popover(_) => {}
    }
    let (size, summary) = level.end(ui, panel, min_width);
    let view = ui.frame_info().viewport;
    let margin = ui.theme().layout.margin;
    match spec.place {
        MenuPlacement::At(p) => {
            if pos[0] + size[0] > view[0] - margin {
                pos[0] = p[0] - size[0];
            }
            if pos[1] + size[1] > view[1] - margin && p[1] - size[1] >= margin {
                pos[1] = p[1] - size[1];
            }
        }
        MenuPlacement::Below(_) => {
            if let Some(r) = anchor_rect
                && pos[1] + size[1] > view[1] - margin
            {
                pos[1] = r.y - ui.theme().layout.capsule_gap - size[1];
            }
        }
        MenuPlacement::Over { end: true, .. } => {
            if let Some(r) = anchor_rect {
                pos[0] = r.right() + m.inset + m.trail - size[0];
            }
        }
        MenuPlacement::Over { .. } | MenuPlacement::Popover(_) => {}
    }
    let mut pos = clamp_to_window(ui, pos, size);
    // It scales in about where it was opened: the click, the anchor (on the panel's edge
    // facing it), the arrow's tip.
    let mut origin = match (spec.place, anchor_rect) {
        (MenuPlacement::At(p), _) => p,
        (MenuPlacement::Below(_), Some(r)) => {
            let x = r.center()[0].clamp(pos[0], pos[0] + size[0]);
            if pos[1] >= r.bottom() { [x, pos[1]] } else { [x, pos[1] + size[1]] }
        }
        (_, Some(r)) => r.center(),
        (_, None) => [pos[0] + 0.5 * size[0], pos[1]],
    };
    let mut arrow = None;
    if let (MenuPlacement::Popover(_), Some(r)) = (spec.place, anchor_rect) {
        let (at, a, tip) = crate::controls::popover::arrow_placement(ui, r, size, true);
        (pos, arrow, origin) = (at, a, tip);
    }
    let n = ui.node_mut(panel);
    n.floating = Some(pos);
    n.arrow = arrow;
    ui.set_transition(panel, Transition::Pop { origin });

    // Keyboard, on the deepest open level.
    keyboard(ui, &summary, sink_key, &sink_events);
    if summary_activated(&summary) && !blinking {
        if let Some(s) = ui.state_mut(sink_key) {
            s.slots[BLINK] = now;
        }
        ui.request_wake(now + m.blink);
    }
    false
}

fn summary_activated(s: &Summary) -> bool {
    s.activated || s.child.as_deref().is_some_and(summary_activated)
}

/// The open chain of levels, root first.
fn chain(root: &Summary) -> Vec<&Summary> {
    let mut levels = vec![root];
    let mut at = root;
    while at.sub > 0.0
        && at.highlight >= 0
        && let Some(child) = at.child.as_deref()
    {
        levels.push(child);
        at = child;
    }
    levels
}

/// The next enabled item after `from` in direction `step` (no wrap).
fn step_enabled(items: &[ItemInfo], from: i32, step: i32) -> i32 {
    let n = items.len() as i32;
    let mut i = if from < 0 { if step > 0 { -1 } else { n } } else { from };
    loop {
        i += step;
        if i < 0 || i >= n {
            return from;
        }
        if items[i as usize].enabled {
            return i;
        }
    }
}

/// Up/Down/Right/Left/Return/Space and type-select on the deepest open level.
fn keyboard<M>(ui: &mut Ui<M>, root: &Summary, sink: KeyId, events: &Events) {
    if events.keys.is_empty() && events.text.is_empty() {
        return;
    }
    let levels = chain(root);
    let Some(&active) = levels.last() else { return };
    let parent = levels.len().checked_sub(2).map(|i| levels[i]);
    let now = ui.time();
    let pause = root_pause(ui);
    let typing = ui.state(sink).is_some_and(|s| s.slots[TS_LEN] > 0.0 && now - s.slots[TS_TIME] < pause);
    let mut highlight = active.highlight;
    let mut sub = active.sub;
    let mut kb_activate = -1;
    let mut parent_sub = parent.map(|p| p.sub);
    let mut used: Vec<Chord> = Vec::new();
    let item = |i: i32| active.items.get(i.max(0) as usize).filter(|_| i >= 0);
    for chord in &events.keys {
        let handled = if named(chord, "Down") {
            highlight = step_enabled(&active.items, highlight, 1);
            sub = 0.0;
            true
        } else if named(chord, "Up") {
            highlight = step_enabled(&active.items, highlight, -1);
            sub = 0.0;
            true
        } else if named(chord, "Home") {
            highlight = step_enabled(&active.items, -1, 1);
            sub = 0.0;
            true
        } else if named(chord, "End") {
            highlight = step_enabled(&active.items, -1, -1);
            sub = 0.0;
            true
        } else if named(chord, "Right") {
            if item(highlight).is_some_and(|i| i.submenu && i.enabled) {
                sub = 2.0;
            }
            true
        } else if named(chord, "Left") {
            if parent_sub.is_some() {
                parent_sub = Some(0.0);
            }
            true
        } else if named(chord, "Enter") || (named(chord, "Space") && !typing) {
            match item(highlight) {
                Some(i) if i.submenu && i.enabled => sub = 2.0,
                Some(i) if i.enabled => kb_activate = highlight,
                _ => {}
            }
            true
        } else {
            named(chord, "Space")
        };
        if handled {
            used.push(chord.clone());
        }
    }
    for chord in &used {
        ui.consume_key(chord);
    }

    // Type-select: the first item whose title starts with what was typed.
    let typed: Vec<char> = events.text.chars().filter(|c| !c.is_control()).collect();
    if !typed.is_empty() {
        let [mut matched, mut len, last, _] = ui.state(sink).map_or([-1.0, 0.0, 0.0, 0.0], |s| s.slots);
        if now - last >= pause {
            len = 0.0;
        }
        for c in typed {
            if len == 0.0 && c.is_whitespace() {
                continue;
            }
            let prefix: Vec<char> = item(matched as i32)
                .filter(|_| len > 0.0)
                .map(|i| ui.arena.text(i.text.0, i.text.1).chars().take(len as usize).collect())
                .unwrap_or_default();
            let found = active.items.iter().position(|i| {
                i.enabled && starts_with(ui.arena.text(i.text.0, i.text.1), prefix.iter().copied().chain([c]))
            });
            if let Some(f) = found {
                matched = f as f32;
                len += 1.0;
                highlight = f as i32;
                sub = 0.0;
            }
        }
        if let Some(s) = ui.state_mut(sink) {
            s.slots[TS_MATCH] = matched;
            s.slots[TS_LEN] = len;
            s.slots[TS_TIME] = now;
        }
    }

    if let Some(s) = ui.state_mut(active.key) {
        s.slots[HIGHLIGHT] = highlight as f32;
        s.slots[SUB] = sub;
        s.slots[KB_ACTIVATE] = kb_activate as f32;
    }
    if let (Some(p), Some(value)) = (parent, parent_sub)
        && let Some(s) = ui.state_mut(p.key)
    {
        s.slots[SUB] = value;
    }
    ui.invalidate();
}

/// `controls.menu.type_select_pause`.
fn root_pause<M>(ui: &Ui<M>) -> f32 {
    ui.theme().theme.controls.menu.type_select_pause
}

/// A chord as menus show it: words joined with "+" in the interface language (`Ctrl+Shift+T`,
/// German `Strg+Umschalt+T`), never macOS symbols.
pub fn chord_text(chord: &Chord) -> String {
    chord.label()
}

/// Case-insensitive prefix test without allocating.
fn starts_with(text: &str, prefix: impl Iterator<Item = char>) -> bool {
    let mut chars = text.chars().flat_map(char::to_lowercase);
    for p in prefix.flat_map(char::to_lowercase) {
        if chars.next() != Some(p) {
            return false;
        }
    }
    true
}

impl<'u, M> Menu<'u, M> {
    /// The `Ui` (for custom content inside the menu).
    pub fn ui(&mut self) -> &mut Ui<M> {
        self.ui
    }

    /// The menu's metrics.
    pub fn metrics(&self) -> MenuMetrics {
        self.lv.m
    }

    fn row(&mut self, text: &str) -> (NodeId, u32, (u32, u32), f32) {
        let index = self.lv.rows;
        self.lv.rows += 1;
        let node = self.ui.add_node(&("row", index));
        let w = self.ui.measure_text(text, TextRole::Body, false, None)[0];
        let range = self.ui.push_text(text);
        (node, index, range, w)
    }

    /// An item: `.on_click(msg)` or `.clicked()`, `.shortcut("Ctrl+O")`, `.checked(true)`,
    /// `.enabled(false)`.
    pub fn item(&mut self, text: &str) -> Builder<'_, M, MenuItem<'_, M>> {
        let (node, index, text, text_w) = self.row(text);
        let lv = &mut self.lv;
        Builder::new(
            self.ui,
            node,
            MenuItem {
                lv,
                index,
                text,
                text_w,
                shortcut: None,
                check: false,
                icon: None,
                toggle: None,
                submenu: None,
            },
        )
    }

    /// An item with a checkmark bound to `value`: choosing it flips the value.
    pub fn toggle<'s>(&'s mut self, text: &str, value: &'s mut bool) -> Builder<'s, M, MenuItem<'s, M>> {
        let (node, index, text, text_w) = self.row(text);
        let check = *value;
        let lv = &mut self.lv;
        Builder::new(
            self.ui,
            node,
            MenuItem {
                lv,
                index,
                text,
                text_w,
                shortcut: None,
                check,
                icon: None,
                toggle: Some(value),
                submenu: None,
            },
        )
    }

    /// An item that opens a submenu (on hover, Right or Return); `items` runs while it is open.
    pub fn submenu<'s>(
        &'s mut self,
        text: &str,
        items: impl FnOnce(&mut Menu<'_, M>) + 's,
    ) -> Builder<'s, M, MenuItem<'s, M>> {
        let (node, index, text, text_w) = self.row(text);
        let lv = &mut self.lv;
        let submenu: SubmenuFn<'s, M> = Box::new(items);
        Builder::new(
            self.ui,
            node,
            MenuItem {
                lv,
                index,
                text,
                text_w,
                shortcut: None,
                check: false,
                icon: None,
                toggle: None,
                submenu: Some(submenu),
            },
        )
    }

    /// A separator line (inset to the titles).
    pub fn separator(&mut self) {
        let m = self.lv.m;
        let n = self.lv.seps;
        self.lv.seps += 1;
        self.lv.height += m.separator;
        let node = self.ui.add_node(&("separator", n));
        let style = self.ui.style_mut(node);
        style.size.height = Dimension::length(m.separator);
        style.flex_shrink = 0.0;
        style.justify_content = taffy::JustifyContent::CENTER;
        style.flex_direction = FlexDirection::Column;
        style.padding.left = LengthPercentage::length(m.lead + m.check);
        style.padding.right = LengthPercentage::length(m.trail);
        self.ui.with_parent(node, |ui| {
            let line = ui.add_node(&"line");
            ui.style_mut(line).size.height = Dimension::length(m.separator_width);
            ui.paint(line, PaintOp::Fill { color: ColorRole::Separator.into(), inset: 0.0 });
        });
    }

    /// A section title (not choosable).
    pub fn header(&mut self, text: &str) {
        let m = self.lv.m;
        let n = self.lv.headers;
        self.lv.headers += 1;
        self.lv.height += m.row;
        let w = self.ui.measure_text(text, TextRole::Subheadline, true, None)[0];
        self.lv.width = self.lv.width.max(m.lead + m.check + w + m.trail);
        let node = self.ui.add_node(&("header", n));
        let style = self.ui.style_mut(node);
        style.size.height = Dimension::length(m.row);
        style.flex_shrink = 0.0;
        style.flex_direction = FlexDirection::Row;
        style.align_items = taffy::AlignItems::CENTER;
        style.padding.left = LengthPercentage::length(m.lead + m.check);
        let range = self.ui.push_text(text);
        self.ui.with_parent(node, |ui| {
            let label = ui.add_auto_node("label");
            Builder::new(
                ui,
                label,
                Label {
                    text: range,
                    role: TextRole::Subheadline,
                    color: ColorRole::SecondaryLabel,
                    emphasized: true,
                    align: TextAlign::Start,
                    ink: None,
                },
            );
        });
    }
}

impl<M> Builder<'_, M, MenuItem<'_, M>> {
    /// The keyboard shortcut shown at the right (secondary label colour).
    pub fn shortcut(mut self, text: &str) -> Self {
        let w = self.ui().measure_text(text, TextRole::Body, false, None)[0];
        let range = self.ui().push_text(text);
        self.widget_mut().shortcut = Some((range, w));
        self
    }

    /// The shortcut of a keymap chord, in words (`Ctrl+Shift+T`, see [`chord_text`]).
    pub fn chord(self, chord: &Chord) -> Self {
        let text = chord_text(chord);
        self.shortcut(&text)
    }

    /// Shows a checkmark.
    pub fn checked(mut self, checked: bool) -> Self {
        self.widget_mut().check = checked;
        self
    }

    /// A symbol before the title (Golden Gate menus use them sparingly: share targets).
    pub fn menu_icon(mut self, icon: Icon) -> Self {
        self.widget_mut().icon = Some(icon);
        self
    }
}

impl<'m, M> Widget<M> for MenuItem<'m, M> {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, response: &mut Response) {
        let lv = &mut *self.lv;
        let m = lv.m;
        let i = self.index as i32;
        let enabled = response.enabled;
        let has_sub = self.submenu.is_some();
        let y = lv.height;
        lv.height += m.row;

        // Choosing.
        let chosen = enabled
            && lv.interactive
            && (response.clicked() || lv.kb_activate == i || (lv.release_activates && lv.hovered == i));
        response.events.clicks = 0;
        if chosen {
            lv.highlight = i;
            if has_sub {
                lv.sub = if lv.kb_activate == i { 2.0 } else { 1.0 };
            } else {
                response.events.clicks = 1;
                lv.activated = true;
                lv.sub = 0.0;
                if let Some(value) = self.toggle.as_deref_mut() {
                    *value = !*value;
                    ui.mark_changed();
                }
            }
        }
        let highlighted = enabled && lv.highlight == i && !lv.blink_off;
        lv.items.push(ItemInfo { text: self.text, enabled, submenu: has_sub, y });

        // The row: 24 pt with the 22 pt highlight in it.
        ui.node_mut(node).sense = Sense::CLICK;
        ui.node_mut(node).role = Role::MenuItem;
        // Screen readers follow the highlight (menus keep the keyboard focus on themselves).
        let a = &mut ui.node_mut(node).a11y;
        a.active = highlighted;
        if self.check {
            a.toggled = Some(true);
        }
        let style = ui.style_mut(node);
        style.size.height = Dimension::length(m.row);
        style.flex_shrink = 0.0;
        style.flex_direction = FlexDirection::Row;
        let gap = LengthPercentage::length(0.5 * (m.row - m.highlight));
        style.padding.top = gap;
        style.padding.bottom = gap;

        let body = ui.theme().text_style(TextRole::Body).size;
        let fg = if highlighted { ColorRole::OnAccent } else { ColorRole::Label };
        let dim = if highlighted { ColorRole::OnAccent } else { ColorRole::SecondaryLabel };
        let mut width = m.lead + m.check + self.text_w + m.trail;
        let hl = ui.with_parent(node, |ui| ui.add_node(&"highlight"));
        let style = ui.style_mut(hl);
        style.flex_grow = 1.0;
        style.flex_direction = FlexDirection::Row;
        style.align_items = taffy::AlignItems::CENTER;
        style.padding.left = LengthPercentage::length(m.lead);
        style.padding.right = LengthPercentage::length(m.trail);
        ui.node_mut(hl).corner = Corner::Radius(m.highlight_radius);
        if highlighted {
            ui.paint(hl, PaintOp::Fill { color: ColorRole::Accent.into(), inset: 0.0 });
        }
        ui.with_parent(hl, |ui| {
            let check = ui.add_node(&"check");
            let style = ui.style_mut(check);
            style.size = taffy::Size::from_lengths(m.check_glyph, m.check_glyph);
            style.margin.right = LengthPercentageAuto::length(m.check - m.check_glyph);
            style.flex_shrink = 0.0;
            if self.check {
                let color = fg.into();
                let size = m.check_glyph;
                ui.paint(check, PaintOp::Icon { icon: Icon::Check, weight: Weight::Bold, size, color });
            }
            if let Some(icon) = self.icon {
                let n = ui.add_node(&"icon");
                let style = ui.style_mut(n);
                style.size = taffy::Size::from_lengths(body, body);
                style.flex_shrink = 0.0;
                style.margin.right = LengthPercentageAuto::length(m.lead);
                ui.paint(n, PaintOp::Icon { icon, weight: Weight::Regular, size: body, color: fg.into() });
                width += body + m.lead;
            }
            let label = ui.add_node(&"title");
            Builder::new(
                ui,
                label,
                Label {
                    text: self.text,
                    role: TextRole::Body,
                    color: fg,
                    emphasized: false,
                    align: TextAlign::Start,
                    ink: None,
                },
            );
            if self.shortcut.is_some() || has_sub {
                let gap = ui.add_node(&"gap");
                let style = ui.style_mut(gap);
                style.flex_grow = 1.0;
                style.min_size.width = LengthPercentageAuto::length(m.shortcut_gap);
                width += m.shortcut_gap;
            }
            if let Some((range, w)) = self.shortcut {
                let n = ui.add_node(&"shortcut");
                Builder::new(
                    ui,
                    n,
                    Label {
                        text: range,
                        role: TextRole::Body,
                        color: dim,
                        emphasized: false,
                        align: TextAlign::End,
                        ink: None,
                    },
                );
                width += w;
            }
            if has_sub {
                let n = ui.add_node(&"chevron");
                let style = ui.style_mut(n);
                style.size = taffy::Size::from_lengths(m.chevron, m.chevron);
                style.flex_shrink = 0.0;
                let color = fg.into();
                ui.paint(
                    n,
                    PaintOp::Icon { icon: Icon::CaretRight, weight: Weight::Bold, size: m.chevron, color },
                );
                width += m.chevron;
            }
        });
        lv.width = lv.width.max(width);

        // The submenu, beside the row.
        if !(has_sub && highlighted && lv.sub > 0.0 && lv.interactive) {
            return;
        }
        let row = ui.rect_of(row_key(lv.key, self.index)).filter(|r| r.w > 0.0);
        let Some(row) = row else {
            ui.invalidate();
            return;
        };
        let Some(items) = self.submenu.take() else { return };
        let layer = (lv.layer + 1).min(MAX_GLASS_LEVEL);
        let glass = if lv.glass > 0 && lv.glass < MAX_GLASS_LEVEL { layer } else { 0 };
        let panel = ui.with_parent(node, |ui| ui.add_node(&"submenu"));
        ui.set_transition(panel, Transition::Fade);
        panel_look(ui, panel, glass, layer, &m);
        let mut child = MenuLevel::begin(
            ui,
            panel,
            lv.depth + 1,
            glass,
            layer,
            lv.pointer,
            lv.interactive,
            lv.sub >= 2.0,
        );
        child.blink_off = lv.blink_off;
        let child = ui.with_parent(panel, |ui| {
            let mut menu = Menu { ui, lv: child };
            items(&mut menu);
            menu.lv
        });
        let (size, summary) = child.end(ui, panel, 0.0);
        let parent = lv.rect;
        let view = ui.frame_info().viewport;
        let margin = ui.theme().layout.margin;
        let mut x = parent.right();
        if x + size[0] > view[0] - margin {
            x = parent.x - size[0];
        }
        let pos = clamp_to_window(ui, [x, row.y - m.pad_y], size);
        ui.node_mut(panel).floating = Some(pos);
        lv.activated |= summary_activated(&summary);
        lv.child = Some(Box::new(summary));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heading_into_a_submenu_on_the_right() {
        let target = Rect::new(100.0, 0.0, 80.0, 100.0);
        assert!(heading_to([50.0, 50.0], [60.0, 45.0], target));
        assert!(!heading_to([50.0, 50.0], [40.0, 45.0], target), "moving away");
        assert!(!heading_to([50.0, 50.0], [52.0, 90.0], target), "steeply down: another row");
    }

    #[test]
    fn chords_read_as_words() {
        let chord = |s: &str| s.parse::<Chord>().expect("chord");
        assert_eq!(chord_text(&chord("Ctrl+Shift+t")), "Ctrl+Shift+T");
        assert_eq!(chord_text(&chord("Super+Enter")), "Super+Enter");
        assert_eq!(chord_text(&chord("Alt+F4")), "Alt+F4");
    }

    #[test]
    fn prefix_matching_ignores_case() {
        assert!(starts_with("Bookmarks", "bo".chars()));
        assert!(!starts_with("Bookmarks", "bx".chars()));
        assert!(!starts_with("B", "bo".chars()));
    }

    use axion_config::{Config, Scheme};

    use crate::draw::Prim;
    use crate::input::{InputEvent, PointerButton};
    use crate::ui::FrameInfo;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Msg {
        Open,
        Copy,
        Paste,
        Mail,
    }

    fn ui_with(config: &Config) -> Ui<Msg> {
        Ui::new(KitTheme::from_config(config, Scheme::Light))
    }

    fn info(time: f32) -> FrameInfo {
        FrameInfo { viewport: [800.0, 600.0], scale: 2.0, time }
    }

    struct World {
        reader: bool,
    }

    fn screen(ui: &mut Ui<Msg>, w: &mut World) {
        let target = ui.element("target").width(800.0).height(600.0).sense(Sense::CLICK).response();
        ui.context_menu("menu", &target, |m| {
            m.item("Open").shortcut("Ctrl+O").on_click(Msg::Open);
            m.item("Copy").on_click(Msg::Copy);
            m.item("Cut").enabled(false);
            m.separator();
            m.item("Paste").on_click(Msg::Paste);
            m.toggle("Reader", &mut w.reader);
            m.submenu("Share", |m| {
                m.item("Mail").on_click(Msg::Mail);
                m.item("Notes");
            });
        });
    }

    /// A driver: frames at 120 Hz with the screen above.
    struct Run {
        ui: Ui<Msg>,
        world: World,
        t: f32,
        sent: Vec<Msg>,
    }

    impl Run {
        fn new(config: &Config) -> Self {
            let mut run =
                Run { ui: ui_with(config), world: World { reader: false }, t: 0.0, sent: Vec::new() };
            run.frames(1);
            run
        }

        fn frames(&mut self, n: usize) {
            for _ in 0..n {
                let world = &mut self.world;
                self.ui.frame(info(self.t), |ui| screen(ui, world));
                self.sent.extend(self.ui.drain_messages());
                self.t += 1.0 / 120.0;
            }
        }

        fn input(&mut self, event: InputEvent) {
            self.ui.push_input(event);
        }

        fn key(&mut self, name: &str) {
            self.input(InputEvent::Key { chord: name.parse().expect("chord"), pressed: true });
            self.frames(1);
        }

        fn click(&mut self, button: PointerButton, p: [f32; 2]) {
            self.input(InputEvent::PointerMoved(p));
            self.input(InputEvent::PointerButton { button, pressed: true });
            self.input(InputEvent::PointerButton { button, pressed: false });
            self.frames(1);
        }

        fn open_at(&mut self, p: [f32; 2]) {
            self.click(PointerButton::Secondary, p);
            // Fully faded in.
            self.frames(60);
        }

        fn rect(&self, path: &str) -> Rect {
            self.ui.rect_of(Ui::<Msg>::key_for(path)).unwrap_or_default()
        }

        fn highlight(&self) -> f32 {
            self.ui.state(Ui::<Msg>::key_for("menu")).map_or(-2.0, |s| s.slots[HIGHLIGHT])
        }

        fn is_open(&self) -> bool {
            self.ui.state(Ui::<Msg>::key_for("menu")).is_some_and(|s| s.ghost.is_none())
        }

        /// Accent rects in the draw list (physical px).
        fn accent_rects(&self) -> Vec<(Rect, f32, f32)> {
            let accent = self.ui.theme().color(ColorRole::Accent);
            self.ui
                .draw_list()
                .prims()
                .filter_map(|p| match p {
                    Prim::Rect { rect, radius, color } if color[..3] == accent[..3] => {
                        Some((*rect, *radius, color[3]))
                    }
                    _ => None,
                })
                .collect()
        }
    }

    #[test]
    fn menu_metrics_follow_the_spec() {
        let mut run = Run::new(&Config::default());
        run.open_at([40.0, 40.0]);
        assert!(run.is_open());
        let panel = run.rect("menu");
        assert_eq!((panel.x, panel.y), (40.0, 40.0), "top left at the click");
        let rows: Vec<Rect> = (0..4).map(|i| run.rect(&format!("menu/row-{i}"))).collect();
        assert_eq!(rows[1].y - rows[0].y, 24.0, "row pitch");
        assert_eq!(rows[0].h, 24.0);
        let hl = run.rect("menu/row-0/highlight");
        assert_eq!(hl.h, 22.0, "highlight height");
        assert_eq!(hl.x - panel.x, 6.0, "highlight inset (left)");
        assert_eq!(panel.right() - hl.right(), 6.0, "highlight inset (right)");
        assert_eq!(hl.y - panel.y, 6.0, "highlight inset (top)");
        let m = MenuMetrics::new(run.ui.theme());
        assert_eq!(m.radius, m.highlight_radius + m.inset, "concentric");
        // The separator row sits between Cut and Paste.
        assert_eq!(rows[3].y - rows[2].y, 24.0 + m.separator);
        let glass = &run.ui.draw_list().layer(Level::FLOATING).glass.shapes;
        assert_eq!(glass.len(), 1);
        assert_eq!(glass[0].kind, axion_glass::ShapeKind::RoundedRect { radius: m.radius * 2.0 });
    }

    #[test]
    fn the_highlight_follows_the_pointer_without_a_fade() {
        let mut run = Run::new(&Config::default());
        run.open_at([40.0, 40.0]);
        assert!(run.accent_rects().is_empty(), "nothing highlighted at first");
        let row = run.rect("menu/row-1");
        run.input(InputEvent::PointerMoved(row.center()));
        run.frames(1);
        let accent = run.accent_rects();
        assert_eq!(accent.len(), 1);
        let (rect, radius, alpha) = accent[0];
        let full = run.ui.theme().color(ColorRole::Accent)[3];
        assert_eq!(alpha, full, "the highlight is at full strength in the first frame");
        assert_eq!(rect.h, 44.0);
        assert_eq!(radius, 9.0);
        // Moving to the next row moves it in one frame too.
        run.input(InputEvent::PointerMoved(run.rect("menu/row-0").center()));
        run.frames(1);
        let accent = run.accent_rects();
        assert_eq!(accent.len(), 1);
        assert_eq!(accent[0].0.y, rect.y - 48.0);
        // A disabled item never highlights.
        run.input(InputEvent::PointerMoved(run.rect("menu/row-2").center()));
        run.frames(1);
        assert!(run.accent_rects().is_empty());
    }

    #[test]
    fn choosing_blinks_then_closes_and_sends() {
        let mut run = Run::new(&Config::default());
        run.open_at([40.0, 40.0]);
        let row = run.rect("menu/row-1").center();
        run.click(PointerButton::Primary, row);
        assert_eq!(run.sent, [Msg::Copy]);
        run.frames(1);
        // The blink: off, on, then the menu goes.
        assert!(run.accent_rects().is_empty(), "blink off");
        let blink = MenuMetrics::new(run.ui.theme()).blink;
        let at = run.t;
        while run.t < at + blink {
            run.frames(1);
        }
        assert_eq!(run.accent_rects().len(), 1, "blink on");
        assert!(run.is_open());
        while run.t < at + 2.0 * blink + 0.02 {
            run.frames(1);
        }
        assert!(!run.is_open(), "closed after the blink");
        assert_eq!(run.sent, [Msg::Copy], "sent once");
    }

    #[test]
    fn the_keyboard_drives_the_menu() {
        let mut run = Run::new(&Config::default());
        run.open_at([40.0, 40.0]);
        run.key("Down");
        run.frames(1);
        assert_eq!(run.highlight(), 0.0);
        run.key("Down");
        run.key("Down");
        run.frames(1);
        assert_eq!(run.highlight(), 3.0, "the disabled item is skipped");
        run.key("Up");
        run.frames(1);
        assert_eq!(run.highlight(), 1.0);
        // Into the submenu and back.
        run.key("End");
        run.frames(1);
        assert_eq!(run.highlight(), 5.0);
        run.key("Right");
        run.frames(2);
        let sub = Ui::<Msg>::key_for("menu/row-5/submenu");
        assert_eq!(run.ui.state(sub).map(|s| s.slots[HIGHLIGHT]), Some(0.0), "first item of the submenu");
        run.key("Left");
        run.frames(30);
        assert!(run.ui.state(sub).is_none_or(|s| s.ghost.is_some()), "submenu closed");
        run.key("Right");
        run.frames(2);
        run.key("Enter");
        run.frames(2);
        assert_eq!(run.sent, [Msg::Mail]);
        assert!(run.ui.drain_unhandled_keys().next().is_none(), "the menu used its keys");
    }

    #[test]
    fn typing_selects_the_first_matching_item() {
        let mut run = Run::new(&Config::default());
        run.open_at([40.0, 40.0]);
        run.input(InputEvent::Text("p".into()));
        run.frames(2);
        assert_eq!(run.highlight(), 3.0, "Paste");
        run.input(InputEvent::Text("c".into()));
        run.frames(2);
        assert_eq!(run.highlight(), 3.0, "\"pc\" matches nothing: stays");
        run.t += 2.0;
        run.input(InputEvent::Text("co".into()));
        run.frames(2);
        assert_eq!(run.highlight(), 1.0, "after a pause a new search: Copy");
        run.t += 2.0;
        run.input(InputEvent::Text("R".into()));
        run.frames(2);
        assert_eq!(run.highlight(), 4.0, "Reader");
        // Space right after typing is part of the search; after a pause it chooses.
        run.t += 2.0;
        run.key("Space");
        run.frames(2);
        assert!(run.world.reader, "Space chose the toggle");
    }

    #[test]
    fn submenus_open_on_hover_and_survive_the_way_there() {
        let mut run = Run::new(&Config::default());
        run.open_at([40.0, 40.0]);
        let share = run.rect("menu/row-5");
        run.input(InputEvent::PointerMoved(share.center()));
        run.frames(2);
        let sub = run.rect("menu/row-5/submenu");
        assert!(sub.w > 0.0, "open");
        assert_eq!(sub.x, run.rect("menu").right(), "beside the menu");
        assert_eq!(sub.y + MenuMetrics::new(run.ui.theme()).pad_y, share.y, "first row level with the item");
        // Heading right and a little down toward the submenu keeps it, even over another row.
        let toward = [share.center()[0] + 60.0, share.bottom() + 2.0];
        run.input(InputEvent::PointerMoved(toward));
        run.frames(1);
        assert_eq!(run.highlight(), 5.0, "still Share");
        // Straight up onto another row: the submenu closes.
        run.input(InputEvent::PointerMoved(run.rect("menu/row-0").center()));
        run.frames(30);
        assert_eq!(run.highlight(), 0.0);
        let sub = Ui::<Msg>::key_for("menu/row-5/submenu");
        assert!(run.ui.state(sub).is_none_or(|s| s.ghost.is_some()));
    }

    #[test]
    fn esc_and_clicks_outside_close_it() {
        let mut run = Run::new(&Config::default());
        run.open_at([40.0, 40.0]);
        run.key("Escape");
        run.frames(30);
        assert!(!run.is_open());
        run.open_at([40.0, 40.0]);
        run.click(PointerButton::Primary, [500.0, 500.0]);
        run.frames(30);
        assert!(!run.is_open());
        assert!(run.sent.is_empty());
    }

    #[test]
    fn menus_pop_in_about_where_they_were_opened() {
        // A context menu scales in about the click.
        let mut run = Run::new(&Config::default());
        run.open_at([40.0, 40.0]);
        let t = run.ui.state(Ui::<Msg>::key_for("menu")).map(|s| s.transition);
        assert_eq!(t, Some(Transition::Pop { origin: [40.0, 40.0] }));

        // A pull-down from a button, glass or not, Flat or not: about the button's centre on
        // the menu's top edge. Never a morph out of the button.
        let open = |config: &Config, glass: bool, place: Option<MenuPlacement>| {
            let mut ui = ui_with(config);
            let mut open = false;
            let mut build = |ui: &mut Ui<Msg>| {
                let b = ui.element("button").at([100.0, 20.0]).width(36.0).height(36.0).capsule();
                let b = if glass { b.glass(Level::CHROME) } else { b };
                let r = b.on_click(Msg::Open).response();
                match place {
                    Some(place) => {
                        open |= r.clicked();
                        ui.menu("pull", &mut open, place, |m| {
                            m.item("A");
                        });
                    }
                    None => ui.menu_for("pull", &r, |m| {
                        m.item("A");
                    }),
                }
            };
            ui.frame(info(0.0), &mut build);
            ui.push_input(InputEvent::PointerMoved([110.0, 30.0]));
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
            ui.frame(info(0.1), &mut build);
            ui.frame(info(0.2), &mut build);
            ui.frame(info(1.0), &mut build);
            let key = Ui::<Msg>::key_for("pull");
            (ui.state(key).map(|s| s.transition), ui.rect_of(key).unwrap_or_default(), ui.draw_list().clone())
        };
        let config = Config::default();
        let mut flat = Config::default();
        flat.glass.style = axion_config::GlassStyle::Flat;
        for (config, glass) in [(&config, true), (&config, false), (&flat, true)] {
            let (t, rect, _) = open(config, glass, None);
            assert_eq!(t, Some(Transition::Pop { origin: [118.0, rect.y] }), "{rect:?}");
        }

        // As a popover (the page menu): centred on the button with the arrow's tip on its
        // centre, and it scales in about the tip.
        let anchor = Ui::<Msg>::key_for("button");
        for config in [&config, &flat] {
            let (t, rect, list) = open(config, true, Some(MenuPlacement::Popover(anchor)));
            let p = &config.controls.popover;
            assert!((rect.center()[0] - 118.0).abs() < 0.5, "centred: {rect:?}");
            assert!((rect.y - (56.0 + p.arrow_gap + p.arrow_height)).abs() < 0.5, "{rect:?}");
            assert_eq!(t, Some(Transition::Pop { origin: [118.0, rect.y - p.arrow_height] }));
            // The arrow is drawn: on the glass shape, or the Flat card's callout.
            let arrow = list.layers.iter().find_map(|l| {
                l.glass.shapes.iter().find_map(|s| s.arrow).or_else(|| {
                    l.prims.iter().find_map(|p| match p {
                        crate::draw::Prim::Callout { arrow, .. } => Some(*arrow),
                        _ => None,
                    })
                })
            });
            let arrow = arrow.expect("an arrow");
            assert!((arrow.x - 118.0 * 2.0).abs() < 0.5, "tip on the button's centre (px): {arrow:?}");
        }
    }

    #[test]
    fn flat_menus_are_opaque_with_a_shadow() {
        let mut config = Config::default();
        config.glass.style = axion_config::GlassStyle::Flat;
        let mut run = Run::new(&config);
        run.open_at([40.0, 40.0]);
        let list = run.ui.draw_list();
        assert!(list.layers().iter().all(|l| l.glass.is_empty()));
        let layer = &list.layer(Level::FLOATING).prims;
        assert!(matches!(layer[0], Prim::Shadow { .. }));
        let white = run.ui.theme().color(ColorRole::ContentBackground);
        assert!(matches!(layer[1], Prim::Rect { color, .. } if color == white));
    }

    #[test]
    fn menus_keep_inside_the_window() {
        let mut run = Run::new(&Config::default());
        run.open_at([790.0, 590.0]);
        let panel = run.rect("menu");
        assert!(panel.right() <= 800.0 && panel.bottom() <= 600.0, "{panel:?}");
        assert_eq!(panel.right(), 790.0, "flipped to the left of the pointer");
    }
}

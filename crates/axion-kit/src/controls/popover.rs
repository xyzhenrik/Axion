//! Popovers (spec §3.7). (WP-C5)
//!
//! ```ignore
//! // Opens when the button is clicked; grows out of it when it is glass.
//! let downloads = ui.element("downloads").width(36.0).height(36.0).circle().glass(Level::CHROME).response();
//! ui.popover_for("downloads-popover", &downloads, |ui| {
//!     ui.label("Downloads").emphasized();
//!     // rows …
//! });
//!
//! // The app owns the open flag.
//! ui.popover("shields", &mut state.shields_open, &shields_button, |ui| { /* … */ });
//! ```
//!
//! - Arrowless glass (`controls.popover`: radius 16, padding 14, at least 220 wide), centred
//!   under its anchor (above it when there is no room below) and kept inside the window.
//! - Grows out of a glass anchor (`motion.morph_open`, back with `motion.morph_close`): the
//!   panel starts as a round blob merged with the anchor and becomes the panel; its content
//!   fades in once the shape has mostly arrived. A plain anchor, Flat mode: a fade. Reduce
//!   Motion: a cross-fade.
//! - Esc or a click outside closes it (light dismiss); Tab stays inside. Focus returns to the
//!   anchor.
//! - **Not draggable** (plan §1.6: only things are draggable, never panels).

use axion_anim::MotionToken;
use taffy::{Dimension, FlexDirection, LengthPercentage, LengthPercentageAuto};

use crate::controls::menu::{Tagged, ambient_level, is_glass};
use crate::draw::{Level, MAX_GLASS_LEVEL};
use crate::key::{IntoKey, KeyId};
use crate::node::{Corner, GlassSpec, Ink, NodeId, PaintOp, Role, Sense};
use crate::response::Response;
use crate::theme::ColorRole;
use crate::transition::Transition;
use crate::ui::Ui;

impl<M> Ui<M> {
    /// A popover under `anchor` whose open flag the app owns: built while `*open`; Esc or a
    /// click outside sets it to false. Call it every frame, after building the anchor.
    pub fn popover(
        &mut self,
        key: impl IntoKey,
        open: &mut bool,
        anchor: &Response,
        content: impl FnOnce(&mut Ui<M>),
    ) {
        let was_open = *open;
        run_popover(self, &key, open, anchor.key, true, content);
        if was_open && !*open {
            self.set_focus(Some(anchor.key));
        }
    }

    /// A popover that a click outside leaves open (only Esc or the app closes it): a question
    /// the page waits for, such as a permission prompt.
    pub fn popover_sticky(
        &mut self,
        key: impl IntoKey,
        open: &mut bool,
        anchor: &Response,
        content: impl FnOnce(&mut Ui<M>),
    ) {
        run_popover(self, &key, open, anchor.key, false, content);
    }

    /// A popover that opens when `anchor` is clicked (a second click on it closes it again).
    pub fn popover_for(&mut self, key: impl IntoKey, anchor: &Response, content: impl FnOnce(&mut Ui<M>)) {
        let holder = self.holder(&key);
        let mut open = self.state(holder).is_some_and(|s| s.slots[0] > 0.5);
        if anchor.clicked() {
            open = !open;
        }
        self.popover(key, &mut open, anchor, content);
        if let Some(s) = self.state_mut(holder) {
            s.slots[0] = if open { 1.0 } else { 0.0 };
        }
    }
}

fn run_popover<M>(
    ui: &mut Ui<M>,
    key: &impl IntoKey,
    open: &mut bool,
    anchor: KeyId,
    light_dismiss: bool,
    content: impl FnOnce(&mut Ui<M>),
) {
    if !*open {
        return;
    }
    let panel_key = ui.parent_key().child(key);
    if ui.take_events(panel_key).dismissed {
        *open = false;
        return;
    }
    let theme = ui.theme();
    let p = theme.theme.controls.popover.clone();
    let gap = theme.layout.capsule_gap;
    let margin = theme.layout.margin;
    let liquid = theme.liquid();
    let level = floating_level(ui);

    let panel = ui.add_node(key);
    let transition =
        if liquid && on_glass(ui, anchor) { Transition::MorphFrom(anchor) } else { Transition::Fade };
    ui.set_transition(panel, transition);
    {
        let n = ui.node_mut(panel);
        n.dismissable = true;
        n.light_dismiss = light_dismiss;
        n.sense |= Sense::HOVER;
        n.role = Role::Dialog;
        // The content shows only inside the growing shape.
        n.clip = true;
    }
    let style = ui.style_mut(panel);
    style.flex_direction = FlexDirection::Column;
    style.padding = uniform(p.padding);
    style.min_size.width = LengthPercentageAuto::length(p.min_width);
    floating_surface(ui, panel, level, p.radius);
    ui.with_parent(panel, content);

    // Centred under the anchor, from last frame's size (the first frame is still invisible).
    let size = size_or(ui, panel_key, [p.min_width, 0.0]);
    let view = ui.frame_info().viewport;
    let a = ui.rect_of(anchor).unwrap_or_default();
    let mut x = a.center()[0] - 0.5 * size[0];
    let mut y = a.bottom() + gap;
    if y + size[1] > view[1] - margin && a.y - gap - size[1] >= margin {
        y = a.y - gap - size[1];
    }
    x = x.min(view[0] - margin - size[0]).max(margin);
    y = y.min(view[1] - margin - size[1]).max(margin);
    ui.node_mut(panel).floating = Some([x, y]);
}

/// Whether `key` is glass or a cell of a glass group (a toolbar button in a capsule): then the
/// panel grows out of it.
fn on_glass<M>(ui: &Ui<M>, key: KeyId) -> bool {
    if is_glass(ui, key) {
        return true;
    }
    let Some(node) = ui.arena.nodes.iter().find(|n| n.key == key) else { return false };
    let mut p = node.parent;
    while p != crate::node::NIL {
        let parent = ui.arena.node(p);
        if parent.glass.is_some() {
            return true;
        }
        p = parent.parent;
    }
    false
}

/// The glass level of a panel opened here: above anything it is opened from.
pub(crate) fn floating_level<M>(ui: &Ui<M>) -> u8 {
    (ambient_level(ui) + 1).clamp(Level::FLOATING.index() as u8, MAX_GLASS_LEVEL)
}

/// The surface of a floating panel (popover, sheet, alert, toast): large glass at `level`, or
/// in Flat mode an opaque card with the large shadow and a hairline.
pub(crate) fn floating_surface<M>(ui: &mut Ui<M>, node: NodeId, level: u8, radius: f32) {
    surface(ui, node, level, Corner::Radius(radius));
}

pub(crate) fn surface<M>(ui: &mut Ui<M>, node: NodeId, level: u8, corner: Corner) {
    ui.node_mut(node).corner = corner;
    if ui.theme().liquid() {
        ui.node_mut(node).glass = Some(GlassSpec::new(level));
        return;
    }
    ui.node_mut(node).layer = Some(Level::Glass(level));
    let theme = &ui.theme().theme;
    let shadow = theme.glass.optics.shadow_large;
    let border = theme.border.map(crate::rgba);
    let line_width = theme.controls.menu.separator_width;
    let color = Ink::Rgba([0.0, 0.0, 0.0, shadow.opacity]);
    ui.paint(node, PaintOp::Shadow { offset_y: shadow.offset_y, blur: shadow.blur, color });
    ui.paint(node, PaintOp::Fill { color: ColorRole::ContentBackground.into(), inset: 0.0 });
    let line = border.map_or(Ink::from(ColorRole::Separator), Ink::Rgba);
    ui.paint(node, PaintOp::Stroke { color: line, width: line_width, inset: 0.0 });
}

/// The same padding on every side.
pub(crate) fn uniform(pt: f32) -> taffy::Rect<LengthPercentage> {
    let p = LengthPercentage::length(pt);
    taffy::Rect { left: p, right: p, top: p, bottom: p }
}

/// `key`'s size from the last frame, or `fallback` (and another frame) before it was laid out.
pub(crate) fn size_or<M>(ui: &mut Ui<M>, key: KeyId, fallback: [f32; 2]) -> [f32; 2] {
    match ui.rect_of(key) {
        Some(r) if r.w > 0.0 => [r.w, r.h],
        _ => {
            ui.invalidate();
            fallback
        }
    }
}

/// A 0–1 value under `tag` next to `key` that follows `target` with `token`, starting from 0 the
/// first time it is asked for (so a panel that is open from the start still enters).
pub(crate) fn drive<M>(
    ui: &mut Ui<M>,
    key: &impl IntoKey,
    tag: &'static str,
    target: f32,
    token: MotionToken,
) -> f32 {
    let tagged = Tagged(key, tag);
    let id = ui.parent_key().child(&tagged);
    let fresh = ui.state(id).is_none();
    let value = ui.animated(tagged, if fresh { 0.0 } else { target }, token);
    if fresh && target != value {
        let motion = ui.motion(token);
        if let Some(s) = ui.state_mut(id) {
            s.value.animate_to(target, motion);
        }
        ui.mark_animating();
    }
    value
}

/// A box filling `width` × `height` pt.
pub(crate) fn sized(style: &mut taffy::Style, width: f32, height: f32) {
    style.size = taffy::Size { width: Dimension::length(width), height: Dimension::length(height) };
}

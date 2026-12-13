//! Popovers (spec §3.7). (WP-C5)
//!
//! ```ignore
//! // Opens when the button is clicked, its arrow pointing at it.
//! let downloads = ui.element("downloads").width(36.0).height(36.0).circle().glass(Level::CHROME).response();
//! ui.popover_for("downloads-popover", &downloads, |ui| {
//!     ui.label("Downloads").emphasized();
//!     // rows …
//! });
//!
//! // No anchor to point at: no arrow.
//! ui.popover("overlay", &mut open, &top_centre, |ui| { /* … */ }).arrowless();
//!
//! // The app owns the open flag.
//! ui.popover("shields", &mut state.shields_open, &shields_button, |ui| { /* … */ });
//! ```
//!
//! - Glass (`controls.popover`: radius 16, padding 14, at least 220 wide) centred under its
//!   anchor (above it when there is no room below) and kept inside the window, with Safari's
//!   arrow: a small rounded triangle on the edge facing the anchor whose tip points at the
//!   anchor's centre (`controls.popover.arrow_*`). It is part of the same outline (glass rim,
//!   shadow and refraction, or the Flat card, run around it) and stays on the straight part
//!   of the edge when the panel is pushed inside the window. Anchorless popovers (one hanging
//!   from the top of the window) opt out with [`Popover::arrowless`]. Menus, sheets, alerts and
//!   tooltips never have one (a pull-down menu can: [`crate::controls::menu::MenuPlacement::Popover`]).
//! - Appears like on macOS, almost at once "out of nothing": a quick ease-out fade
//!   (`motion.popover_in`, ≈ 0.18 s) with a tiny scale from `motion.popover_scale_from` (0.97)
//!   about the arrow's tip, and leaves with a quicker fade (`motion.popover_out`, 0.10 s). It
//!   never grows out of its button. Reduce Motion: the fade alone.
//! - Esc or a click outside closes it (light dismiss); Tab stays inside. Focus returns to the
//!   anchor.
//! - **Not draggable** (plan §1.6: only things are draggable, never panels).

use axion_anim::MotionToken;
use axion_glass::{Arrow, ArrowEdge, Rect, continuous_corner};
use taffy::{Dimension, FlexDirection, LengthPercentage, LengthPercentageAuto};

use crate::controls::menu::{Tagged, ambient_level};
use crate::draw::{Level, MAX_GLASS_LEVEL};
use crate::key::{IntoKey, KeyId};
use crate::node::{Corner, GlassSpec, Ink, NodeId, PaintOp, Role, Sense};
use crate::response::Response;
use crate::theme::ColorRole;
use crate::transition::Transition;
use crate::ui::Ui;

/// An open popover, returned by [`Ui::popover`] and [`Ui::popover_for`].
pub struct Popover<'u, M> {
    ui: &'u mut Ui<M>,
    /// The panel while it is open.
    panel: Option<(NodeId, KeyId)>,
    anchor: KeyId,
}

impl<M> Popover<'_, M> {
    /// No arrow: for a popover without a control to point at (one hanging from the top of the
    /// window). It keeps the plain gap to its anchor.
    pub fn arrowless(self) {
        if let Some((panel, key)) = self.panel {
            place(self.ui, panel, key, self.anchor, false);
        }
    }
}

impl<M> Ui<M> {
    /// A popover under `anchor` whose open flag the app owns: built while `*open`; Esc or a
    /// click outside sets it to false. Call it every frame, after building the anchor.
    pub fn popover(
        &mut self,
        key: impl IntoKey,
        open: &mut bool,
        anchor: &Response,
        content: impl FnOnce(&mut Ui<M>),
    ) -> Popover<'_, M> {
        let was_open = *open;
        let panel = run_popover(self, &key, open, anchor.key, true, content);
        if was_open && !*open {
            self.set_focus(Some(anchor.key));
        }
        Popover { ui: self, panel, anchor: anchor.key }
    }

    /// A popover that a click outside leaves open (only Esc or the app closes it): a question
    /// the page waits for, such as a permission prompt.
    pub fn popover_sticky(
        &mut self,
        key: impl IntoKey,
        open: &mut bool,
        anchor: &Response,
        content: impl FnOnce(&mut Ui<M>),
    ) -> Popover<'_, M> {
        let panel = run_popover(self, &key, open, anchor.key, false, content);
        Popover { ui: self, panel, anchor: anchor.key }
    }

    /// A popover that opens when `anchor` is clicked (a second click on it closes it again).
    pub fn popover_for(
        &mut self,
        key: impl IntoKey,
        anchor: &Response,
        content: impl FnOnce(&mut Ui<M>),
    ) -> Popover<'_, M> {
        let holder = self.holder(&key);
        let mut open = self.state(holder).is_some_and(|s| s.slots[0] > 0.5);
        if anchor.clicked() {
            open = !open;
        }
        let panel = self.popover(key, &mut open, anchor, content).panel;
        if let Some(s) = self.state_mut(holder) {
            s.slots[0] = if open { 1.0 } else { 0.0 };
        }
        Popover { ui: self, panel, anchor: anchor.key }
    }
}

fn run_popover<M>(
    ui: &mut Ui<M>,
    key: &impl IntoKey,
    open: &mut bool,
    anchor: KeyId,
    light_dismiss: bool,
    content: impl FnOnce(&mut Ui<M>),
) -> Option<(NodeId, KeyId)> {
    if !*open {
        return None;
    }
    let panel_key = ui.parent_key().child(key);
    if ui.take_events(panel_key).dismissed {
        *open = false;
        return None;
    }
    let p = ui.theme().theme.controls.popover.clone();
    let level = floating_level(ui);

    let panel = ui.add_node(key);
    {
        let n = ui.node_mut(panel);
        n.dismissable = true;
        n.light_dismiss = light_dismiss;
        n.sense |= Sense::HOVER;
        n.role = Role::Dialog;
        n.clip = true;
    }
    let style = ui.style_mut(panel);
    style.flex_direction = FlexDirection::Column;
    style.padding = uniform(p.padding);
    style.min_size.width = LengthPercentageAuto::length(p.min_width);
    floating_surface(ui, panel, level, p.radius);
    ui.with_parent(panel, content);
    place(ui, panel, panel_key, anchor, true);
    Some((panel, panel_key))
}

/// Places the panel at its anchor, from last frame's size (the first frame is still
/// invisible): centred under it (above it when there is no room below), inside the window.
/// With `arrow`, the gap leaves room for the arrow, whose tip points at the anchor's centre.
/// It scales in about the tip ([`Transition::Pop`]).
fn place<M>(ui: &mut Ui<M>, panel: NodeId, panel_key: KeyId, anchor: KeyId, arrow: bool) {
    let min_width = ui.theme().theme.controls.popover.min_width;
    let size = size_or(ui, panel_key, [min_width, 0.0]);
    let a = ui.visual_rect_of(anchor).unwrap_or_default();
    let (pos, arrow, origin) = arrow_placement(ui, a, size, arrow);
    let n = ui.node_mut(panel);
    n.floating = Some(pos);
    n.arrow = arrow;
    ui.set_transition(panel, Transition::Pop { origin });
}

/// Where a panel of `size` goes for an anchor at `a` (pt): centred under it (above it when there
/// is no room below) and inside the window. Returns its top-left corner, its arrow (when
/// `arrow`: on the edge facing the anchor, its tip on the anchor's centre) and the point it
/// scales in about (the tip, or the middle of the edge facing the anchor).
pub(crate) fn arrow_placement<M>(
    ui: &Ui<M>,
    a: Rect,
    size: [f32; 2],
    arrow: bool,
) -> ([f32; 2], Option<Arrow>, [f32; 2]) {
    let theme = ui.theme();
    let p = &theme.theme.controls.popover;
    let margin = theme.layout.margin;
    let gap = if arrow { p.arrow_gap + p.arrow_height } else { theme.layout.capsule_gap };
    let view = ui.frame_info().viewport;
    let centre = a.center()[0];
    let mut x = centre - 0.5 * size[0];
    let mut y = a.bottom() + gap;
    let mut edge = ArrowEdge::Top;
    if y + size[1] > view[1] - margin && a.y - gap - size[1] >= margin {
        y = a.y - gap - size[1];
        edge = ArrowEdge::Bottom;
    }
    // Inside the window. The arrow keeps pointing at the anchor (the drawing moves its tip
    // onto the straight part of the edge if the anchor lies past a corner).
    x = x.min(view[0] - margin - size[0]).max(margin);
    y = y.min(view[1] - margin - size[1]).max(margin);
    if arrow {
        // The tip belongs on the anchor's centre: the panel may come closer to the window's
        // edge than the margin to make the arrow fit on the straight part of its edge.
        let smoothing = theme.theme.glass.optics.corner_smoothing;
        let extent = continuous_corner(p.radius, smoothing, 0.5 * size[0].min(size[1])).0;
        let inset = extent + p.arrow_base_radius + 0.5 * p.arrow_width;
        x = fit_x(x, size[0], centre, inset, view[0], 0.5 * margin);
    }
    let tip = if arrow { p.arrow_height } else { 0.0 };
    let origin = match edge {
        ArrowEdge::Top => [centre, y - tip],
        _ => [centre, y + size[1] + tip],
    };
    let arrow = arrow.then_some(Arrow {
        x: centre - x,
        edge,
        width: p.arrow_width,
        height: p.arrow_height,
        tip_radius: p.arrow_tip_radius,
        base_radius: p.arrow_base_radius,
    });
    ([x, y], arrow, origin)
}

/// The panel's left edge `x` (already inside the window's margin) moved just far enough that
/// `centre` lies `inset` or more from both side edges of a panel `width` wide, without coming
/// closer than `floor` to the sides of a window `view_width` wide. Unchanged when the arrow cannot fit at all (a narrow panel).
pub(crate) fn fit_x(x: f32, width: f32, centre: f32, inset: f32, view_width: f32, floor: f32) -> f32 {
    let (lo, hi) = (centre + inset - width, centre - inset);
    if lo > hi {
        return x;
    }
    x.clamp(lo, hi).min(view_width - floor - width).max(floor)
}

/// The glass level of a panel opened here: above anything it is opened from.
pub(crate) fn floating_level<M>(ui: &Ui<M>) -> u8 {
    popup_level(ui)
}

/// The level of a sheet, popover or menu opened here: one above everything it is opened from
/// and, inside a modal panel, above the panel's header controls too
/// ([`Level::FLOATING_TOP`]); never the tooltips' level.
pub(crate) fn popup_level<M>(ui: &Ui<M>) -> u8 {
    let floor = if ui.sheet_area.is_some() { Level::FLOATING_TOP.index() as u8 } else { 0 };
    (ambient_level(ui).max(floor) + 1).clamp(Level::FLOATING.index() as u8, MAX_GLASS_LEVEL - 1)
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

#[cfg(test)]
mod geometry_tests {
    use super::*;

    #[test]
    fn the_panel_moves_so_the_tip_stays_on_the_anchor_centre() {
        // A 280 wide panel in a 1000 wide window, inset 35: anchor centre 42 from the right edge.
        let (w, view, inset) = (280.0, 1000.0, 35.0);
        let centre = view - 42.0;
        let x = fit_x(view - 12.0 - w, w, centre, inset, view, 6.0);
        // The tip is `inset` from the panel's right edge, and the panel stays inside the window.
        assert!((x + w - centre - inset).abs() < 1e-3, "{x}");
        assert!(x + w <= view);
        // Anchors in the middle do not move the panel.
        assert_eq!(fit_x(360.0, w, 500.0, inset, view, 6.0), 360.0);
        // At the far left the window's edge stops the panel.
        let x = fit_x(12.0, w, 30.0, inset, view, 6.0);
        assert_eq!(x, 6.0);
    }

    #[test]
    fn a_panel_too_narrow_for_its_arrow_stays_put() {
        assert_eq!(fit_x(10.0, 50.0, 500.0, 35.0, 1000.0, 6.0), 10.0);
    }

    /// The arrow's tip and its whole base lie on the straight part of the edge, between the
    /// corners' ends, for any anchor, with circular and continuous corners alike.
    #[test]
    fn the_arrow_never_overlaps_a_corner() {
        let rect = Rect::new(100.0, 50.0, 280.0, 200.0);
        for smoothing in [0.0, 0.6] {
            let extent = continuous_corner(16.0, smoothing, 100.0).0;
            for tip in [-50.0, 100.0, 120.0, 140.0, 240.0, 360.0, 379.0, 500.0] {
                let arrow = Arrow {
                    x: tip,
                    edge: ArrowEdge::Top,
                    width: 20.0,
                    height: 10.0,
                    tip_radius: 2.5,
                    base_radius: 4.0,
                };
                let a = arrow.clamped(rect, extent);
                let reach = 0.5 * a.width + a.base_radius;
                assert!(a.x - reach >= rect.x + extent - 1e-3, "{tip}: {}", a.x - reach);
                assert!(a.x + reach <= rect.right() - extent + 1e-3, "{tip}: {}", a.x + reach);
                let inset = a.edge_inset(extent);
                if (rect.x + inset..=rect.right() - inset).contains(&tip) {
                    assert_eq!(a.x, tip, "it fits: the tip stays on the anchor's centre");
                }
            }
        }
    }
}

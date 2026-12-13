//! Scroll views (spec §1.4): vertical scrolling with an overlay scrollbar, a rubber band past
//! the ends and, opt-in, the *hard* scroll edge of macOS panels. (WP-C6)
//!
//! ```ignore
//! ui.scroll_view("content", |ui| {
//!     ui.form("general", |ui| { … });
//! })
//! .hard_edge()
//! .grow(1.0);
//! ```
//!
//! - **Scrolling:** wheel and touchpad (`InputEvent::Scroll`) over the view, its scrollbar
//!   dragged, or the keys (Up/Down, Page Up/Down, Home/End) while the view has focus
//!   (`.focusable()`). The offset lives in the widget state, so it survives rebuilds.
//! - **Rubber band:** past an end the content follows with resistance
//!   (`controls.scroll.rubber_band`, [`RubberBand`]); it springs back (`motion.layout`) when
//!   the fingers leave the touchpad (`ScrollEnd`) or `rubber_band_idle` after the last wheel
//!   step. Reduce Motion stops at the ends instead.
//! - **Overlay scrollbar:** a thin capsule over the content's right edge, shown while
//!   scrolling and for `scrollbar_linger` after, fading with `motion.hover`; only when the
//!   content is taller than the view. It takes no layout space.
//! - **Hard edge:** `.hard_edge()` draws a separator along the top once the content is
//!   scrolled (the opaque bar above it is the pane's own toolbar).
//!
//! The view clips; give it a size (`.grow(1.0)`, `.height(..)`). Children are laid out in a
//! column at their natural height. Layout rects of children ([`Ui::rect_of`]) do not include
//! the scroll offset; [`scroll_offset_of`] gives it.

use axion_anim::{MotionToken, RubberBand};
use taffy::{Dimension, FlexDirection, LengthPercentageAuto, Overflow, Position};

use crate::controls::common::interaction;
use crate::controls::switch::plain_key;
use crate::key::{IntoKey, KeyId};
use crate::node::{Corner, Ink, NodeId, PaintOp, Sense};
use crate::response::{Builder, Response, Widget};
use crate::theme::ColorRole;
use crate::ui::Ui;

// Slots of the view's widget state (`value` holds the shown offset).
/// Time of the last scroll step.
const LAST_SCROLL: usize = 0;
/// The scrollbar is shown until this time.
const SHOW_UNTIL: usize = 1;
/// The offset when a scrollbar drag began.
const DRAG_FROM: usize = 2;
/// Which child was revealed last (so a reveal happens once per change).
const REVEALED: usize = 3;

/// A vertical scroll view (see the module docs).
pub struct ScrollView {
    viewport: NodeId,
    content: NodeId,
    hard_edge: bool,
    reveal: Option<KeyId>,
    fade: Option<ColorRole>,
}

impl<M> Ui<M> {
    /// A vertical scroll view around `children`; see [`crate::controls::scroll`].
    pub fn scroll_view(
        &mut self,
        key: impl IntoKey,
        children: impl FnOnce(&mut Ui<M>),
    ) -> Builder<'_, M, ScrollView> {
        let node = self.add_node(&key);
        self.node_mut(node).sense |= Sense::SCROLL;
        let style = self.style_mut(node);
        style.position = Position::Relative;
        style.flex_direction = FlexDirection::Column;
        style.overflow = taffy::Point { x: Overflow::Hidden, y: Overflow::Hidden };
        style.min_size.height = LengthPercentageAuto::length(0.0);
        let (viewport, content) = self.with_parent(node, |ui| {
            let viewport = ui.add_node(&"viewport");
            ui.node_mut(viewport).clip = true;
            let style = ui.style_mut(viewport);
            style.flex_direction = FlexDirection::Column;
            style.flex_grow = 1.0;
            style.flex_shrink = 1.0;
            style.flex_basis = Dimension::length(0.0);
            style.min_size.height = LengthPercentageAuto::length(0.0);
            style.overflow = taffy::Point { x: Overflow::Hidden, y: Overflow::Hidden };
            let content = ui.with_parent(viewport, |ui| {
                let content = ui.add_node(&"content");
                let style = ui.style_mut(content);
                style.flex_direction = FlexDirection::Column;
                style.flex_shrink = 0.0;
                ui.with_parent(content, children);
                content
            });
            (viewport, content)
        });
        Builder::new(self, node, ScrollView { viewport, content, hard_edge: false, reveal: None, fade: None })
    }
}

impl<M> Builder<'_, M, ScrollView> {
    /// A separator along the top once the content is scrolled (panels under a toolbar).
    pub fn hard_edge(mut self) -> Self {
        self.widget_mut().hard_edge = true;
        self
    }

    /// Scrolls the child with this key into view once, when the key changes (the selected row of
    /// a list when it opens or the selection moves). It waits until the view and the child have
    /// been laid out.
    pub fn reveal(mut self, child: KeyId) -> Self {
        self.widget_mut().reveal = Some(child);
        self
    }

    /// While there is more content below the view, its bottom edge fades into `background`, so
    /// no row looks cut off mid-row (`controls.scroll.fade_height`).
    pub fn bottom_fade(mut self, background: ColorRole) -> Self {
        self.widget_mut().fade = Some(background);
        self
    }

    /// Space inside the scrolled content (raw pt, like [`Builder::padding`]).
    pub fn content_padding(mut self, pt: f32) -> Self {
        let content = self.widget_mut().content;
        let p = taffy::LengthPercentage::length(pt);
        self.ui().style_mut(content).padding = taffy::Rect { left: p, right: p, top: p, bottom: p };
        self
    }

    /// Space between the scrolled children.
    pub fn content_gap(mut self, pt: f32) -> Self {
        let content = self.widget_mut().content;
        let g = taffy::LengthPercentage::length(pt);
        self.ui().style_mut(content).gap = taffy::Size { width: g, height: g };
        self
    }
}

/// The current scroll offset (pt) of the scroll view at `key`.
pub fn scroll_offset_of<M>(ui: &Ui<M>, key: KeyId) -> f32 {
    ui.state(key).map_or(0.0, |s| s.value.value())
}

impl<M> Widget<M> for ScrollView {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, response: &mut Response) {
        let tokens = ui.theme().theme.controls.scroll.clone();
        let moves = ui.theme().motion.moves();
        let band = RubberBand { constant: if moves { tokens.rubber_band } else { 0.0 } };
        let now = ui.time();
        let content_key = ui.node_key(self.content);
        let view = ui.node_state(node).rect();
        let content_h = ui.state(content_key).map_or(0.0, |s| s.rect().h);
        let range = view.h.max(0.0);
        let max = (content_h - range).max(0.0);

        // The thumb's events (it is built below, but its input is already queued).
        let thumb_key = ui.node_key(node).child(&"scrollbar");
        let thumb_events = ui.take_events(thumb_key);

        let state = ui.node_state(node);
        let mut shown = state.value.value();
        let mut scrolled = false;
        let mut delta = response.events.scroll[1];
        let mut used = Vec::new();
        for chord in &response.events.keys {
            let page = (range - tokens.line_step).max(tokens.line_step);
            // Keys never rubber-band.
            shown = match plain_key(chord) {
                Some("Down") => shown + tokens.line_step,
                Some("Up") => shown - tokens.line_step,
                Some("PageDown") => shown + page,
                Some("PageUp") => shown - page,
                Some("Home") => 0.0,
                Some("End") => max,
                _ => continue,
            }
            .clamp(0.0, max);
            scrolled = true;
            used.push(chord.clone());
        }
        for chord in &used {
            ui.consume_key(chord);
        }
        if let Some(child) = self.reveal {
            let tag = (child.0 >> 40) as f32 + 1.0;
            let laid_out = range > 0.0 && content_h > 0.0;
            let content_top = ui.state(content_key).map_or(0.0, |s| s.rect().y);
            if let Some(rect) = ui.rect_of(child)
                && laid_out
                && ui.node_state(node).slots[REVEALED] != tag
            {
                // Clear of the fade at the bottom edge, when there is one.
                let fade = if self.fade.is_some() { tokens.fade_height } else { 0.0 };
                let margin = tokens.reveal_margin.max(fade).min(0.5 * range);
                let top = rect.y - content_top;
                let bottom = top + rect.h;
                if top - margin < shown {
                    shown = (top - margin).clamp(0.0, max);
                    scrolled = true;
                } else if bottom + margin > shown + range {
                    shown = (bottom + margin - range).clamp(0.0, max);
                    scrolled = true;
                }
                let state = ui.node_state(node);
                state.slots[REVEALED] = tag;
                if scrolled {
                    state.value.set(shown);
                }
            }
        }
        let state = ui.node_state(node);
        if let Some(drag) = thumb_events.drag {
            if thumb_events.pressed {
                state.slots[DRAG_FROM] = shown;
            }
            let thumb = thumb_length(&tokens, range, content_h);
            let track = (range - 2.0 * tokens.scrollbar_inset - thumb).max(f32::EPSILON);
            let target = state.slots[DRAG_FROM] + (drag.pos[1] - drag.start[1]) * max / track;
            shown = target.clamp(0.0, max);
            scrolled = true;
            delta = 0.0;
        }
        if delta != 0.0 {
            // Back from what is shown to the overscroll that shows it, add, and band again.
            let edge = shown.clamp(0.0, max);
            let raw = edge + band.inverse(shown - edge, range) + delta;
            let edge = raw.clamp(0.0, max);
            shown = edge + band.apply(raw - edge, range);
            state.slots[LAST_SCROLL] = now;
            scrolled = true;
        }
        if scrolled {
            state.value.set(shown);
            state.slots[SHOW_UNTIL] = now + tokens.scrollbar_linger;
            ui.request_wake(now + tokens.scrollbar_linger);
            ui.invalidate();
        }

        // Spring back from an overscroll, or into range after the content shrank.
        let state = ui.node_state(node);
        let edge = shown.clamp(0.0, max);
        let idle = now - state.slots[LAST_SCROLL] >= tokens.rubber_band_idle;
        let held = thumb_events.drag.is_some_and(|d| !d.released);
        if (shown - edge).abs() > f32::EPSILON && !held && (response.events.scroll_end || idle) {
            if state.value.target() != edge {
                let motion = ui.theme().motion.resolve(MotionToken::Layout);
                let state = ui.node_state(node);
                state.value.animate_to(edge, motion);
                ui.mark_animating();
            }
        } else if (shown - edge).abs() > f32::EPSILON && !idle {
            let at = ui.node_state(node).slots[LAST_SCROLL] + tokens.rubber_band_idle;
            ui.request_wake(at);
        }
        let state = ui.node_state(node);
        let shown = state.value.value();
        let show_until = state.slots[SHOW_UNTIL];
        ui.node_mut(self.viewport).content_offset = [0.0, -shown];

        // Hard edge: a separator once scrolled.
        if self.hard_edge {
            let amount = (shown / tokens.edge_distance.max(f32::EPSILON)).clamp(0.0, 1.0);
            if amount > 0.0 {
                ui.with_parent(node, |ui| {
                    let edge = overlay(ui, &"edge", [0.0, 0.0], None, tokens.edge_width);
                    ui.style_mut(edge).inset.right = LengthPercentageAuto::length(0.0);
                    let color = Ink::from(ColorRole::Separator).opacity(amount);
                    ui.paint(edge, PaintOp::Fill { color, inset: 0.0 });
                });
            }
        }

        // The fade at the bottom edge while more is below.
        if let Some(background) = self.fade
            && max - shown > 1.0
            && tokens.fade_steps > 0
        {
            let steps = tokens.fade_steps;
            let step_h = tokens.fade_height / steps as f32;
            ui.with_parent(node, |ui| {
                for i in 0..steps {
                    let strip = ui.add_node(&("fade", i));
                    let style = ui.style_mut(strip);
                    style.position = Position::Absolute;
                    style.inset.left = LengthPercentageAuto::length(0.0);
                    style.inset.right = LengthPercentageAuto::length(0.0);
                    style.inset.bottom = LengthPercentageAuto::length((steps - 1 - i) as f32 * step_h);
                    style.size.height = Dimension::length(step_h + 0.5);
                    let alpha = (i + 1) as f32 / (steps + 1) as f32;
                    ui.paint(
                        strip,
                        PaintOp::Fill { color: Ink::from(background).opacity(alpha), inset: 0.0 },
                    );
                }
            });
        }

        // Overlay scrollbar.
        let thumb_drag = thumb_events.drag.is_some_and(|d| !d.released);
        let visible = max > 0.0 && (now < show_until || thumb_drag);
        let opacity = ui.with_parent(node, |ui| {
            ui.animated("scrollbar-opacity", if visible { 1.0 } else { 0.0 }, MotionToken::HoverOut)
        });
        if max > 0.0 && opacity > 0.0 {
            let mut length = thumb_length(&tokens, range, content_h);
            // Overscrolled, the thumb shortens against the end.
            let over = (shown - shown.clamp(0.0, max)).abs();
            length = (length - over).max(tokens.scrollbar_width);
            let track = range - 2.0 * tokens.scrollbar_inset;
            let t = (shown / max).clamp(0.0, 1.0);
            let top = tokens.scrollbar_inset + (track - length) * t;
            ui.with_parent(node, |ui| {
                let thumb = ui.add_node(&"scrollbar");
                let n = ui.node_mut(thumb);
                n.sense |= Sense::DRAG;
                n.corner = Corner::Capsule;
                n.opacity = opacity;
                let style = ui.style_mut(thumb);
                style.position = Position::Absolute;
                style.inset.top = LengthPercentageAuto::length(top);
                style.inset.right = LengthPercentageAuto::length(tokens.scrollbar_inset);
                style.size.width = Dimension::length(tokens.scrollbar_width);
                style.size.height = Dimension::length(length);
                let look = interaction(ui, thumb);
                let alpha =
                    tokens.scrollbar_opacity * (1.0 + 0.5 * look.hover.max(look.press.clamp(0.0, 1.0)));
                ui.paint(
                    thumb,
                    PaintOp::Fill { color: Ink::from(ColorRole::Label).opacity(alpha), inset: 0.0 },
                );
            });
            if visible {
                ui.request_wake(show_until);
            }
        }
    }
}

fn thumb_length(tokens: &axion_config::Scroll, range: f32, content: f32) -> f32 {
    let track = (range - 2.0 * tokens.scrollbar_inset).max(0.0);
    if content <= 0.0 {
        return track;
    }
    (track * range / content).clamp(tokens.scrollbar_min_length.min(track), track)
}

/// An absolutely placed child of the current parent: `pos` from the top left, `width` (none:
/// stretched by the caller), `height`.
fn overlay<M>(ui: &mut Ui<M>, key: &impl IntoKey, pos: [f32; 2], width: Option<f32>, height: f32) -> NodeId {
    let node = ui.add_node(key);
    let style = ui.style_mut(node);
    style.position = Position::Absolute;
    style.inset.left = LengthPercentageAuto::length(pos[0]);
    style.inset.top = LengthPercentageAuto::length(pos[1]);
    if let Some(w) = width {
        style.size.width = Dimension::length(w);
    }
    style.size.height = Dimension::length(height);
    node
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Scheme};

    use crate::{FrameInfo, InputEvent, KitTheme, Ui};

    const VIEW: [f32; 2] = [200.0, 100.0];

    fn screen(ui: &mut Ui<()>) {
        ui.scroll_view("s", |ui| {
            for i in 0..10u32 {
                ui.element(("row", i)).height(40.0);
            }
        })
        .hard_edge()
        .height(VIEW[1])
        .width(VIEW[0]);
    }

    fn frame(ui: &mut Ui<()>, t: f32) {
        ui.frame(FrameInfo { viewport: VIEW, scale: 1.0, time: t }, screen);
    }

    fn offset(ui: &Ui<()>) -> f32 {
        super::scroll_offset_of(ui, Ui::<()>::key_for("s"))
    }

    #[test]
    fn scrolls_rubber_bands_and_springs_back() {
        let mut ui: Ui<()> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        frame(&mut ui, 0.0);
        frame(&mut ui, 0.01);
        ui.push_input(InputEvent::PointerMoved([50.0, 50.0]));
        ui.push_input(InputEvent::Scroll([0.0, 120.0]));
        frame(&mut ui, 0.02);
        assert!((offset(&ui) - 120.0).abs() < 0.01, "{}", offset(&ui));
        // Content 400, view 100: at most 300; past it the content resists.
        ui.push_input(InputEvent::Scroll([0.0, 400.0]));
        frame(&mut ui, 0.03);
        let over = offset(&ui) - 300.0;
        assert!(over > 0.0 && over < 100.0, "overscroll shown {over}");
        ui.push_input(InputEvent::ScrollEnd);
        let mut t = 0.04;
        for _ in 0..240 {
            frame(&mut ui, t);
            t += 1.0 / 120.0;
        }
        assert!((offset(&ui) - 300.0).abs() < 0.5, "sprang back to {}", offset(&ui));
        // The hard edge shows once scrolled.
        let edge = Ui::<()>::key_for("s/edge");
        assert!(ui.rect_of(edge).is_some_and(|r| r.w > 0.0));
    }

    #[test]
    fn short_content_does_not_scroll() {
        let mut ui: Ui<()> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let short = |ui: &mut Ui<()>| {
            ui.scroll_view("s", |ui| {
                ui.element("a").height(40.0);
            })
            .height(VIEW[1])
            .width(VIEW[0]);
        };
        let info = FrameInfo { viewport: VIEW, scale: 1.0, time: 0.0 };
        ui.frame(info, short);
        ui.frame(info, short);
        ui.push_input(InputEvent::PointerMoved([50.0, 50.0]));
        ui.push_input(InputEvent::Scroll([0.0, 50.0]));
        let mut t = 0.01;
        for _ in 0..240 {
            ui.frame(FrameInfo { time: t, ..info }, short);
            t += 1.0 / 120.0;
        }
        assert!(offset(&ui).abs() < 0.5, "{}", offset(&ui));
    }

    /// `.reveal(child)` scrolls a child into view once (when its key changes) and leaves the
    /// offset to the user afterwards; `.bottom_fade(..)` adds its strips only while more is below.
    #[test]
    fn reveal_scrolls_a_child_into_view_once() {
        let mut ui: Ui<()> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let revealed = |ui: &mut Ui<()>| {
            ui.scroll_view("s", |ui| {
                for i in 0..10u32 {
                    ui.element(("row", i)).height(40.0);
                }
            })
            .reveal(Ui::<()>::key_for("s/viewport/content/row-7"))
            .bottom_fade(crate::ColorRole::SidebarBackground)
            .height(VIEW[1])
            .width(VIEW[0]);
        };
        let info = FrameInfo { viewport: VIEW, scale: 1.0, time: 0.0 };
        for i in 0..4 {
            ui.frame(FrameInfo { time: 0.01 * i as f32, ..info }, revealed);
        }
        // Row 7 spans 280-320: its bottom edge plus the margin at the view's bottom.
        let scroll = Config::default().controls.scroll;
        let margin = scroll.reveal_margin.max(scroll.fade_height);
        assert!((offset(&ui) - (320.0 + margin - VIEW[1])).abs() < 0.01, "{}", offset(&ui));
        // Scrolled to the top by the user, it stays there.
        ui.push_input(InputEvent::PointerMoved([50.0, 50.0]));
        ui.push_input(InputEvent::Scroll([0.0, -500.0]));
        for i in 4..8 {
            ui.frame(FrameInfo { time: 0.01 * i as f32, ..info }, revealed);
        }
        assert!(offset(&ui) < 5.0, "{}", offset(&ui));
        assert!(ui.key_paths().iter().any(|p| p.contains("/fade")), "fade while more is below");
    }
}

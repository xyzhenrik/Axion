//! Split views: a leading pane (a sidebar), a hairline divider and the content. (WP-C6)
//!
//! ```ignore
//! ui.split_view("settings", |ui| sidebar(ui, s))
//!     .trailing(|ui| pane(ui, s))                 // the closures run one after the other
//!     .collapsed(!s.sidebar_visible)              // slides with `motion.layout`
//!     .grow(1.0);
//! ui.split_view("browser", |ui| tabs(ui, s))
//!     .trailing(|ui| page(ui, s))
//!     .resizable(&mut s.sidebar_width, 180.0..=360.0);   // opt-in: drag the divider
//! ```
//!
//! - The leading pane keeps its own width (its content's, or `.leading_width(..)`); the trailing
//!   pane takes the rest. Both stretch to the view's height.
//! - The divider is `controls.split.divider_width` of the separator colour.
//! - `.collapsed(true)` slides the leading pane shut (`motion.layout`); its content keeps its
//!   width while it slides, so nothing reflows.
//! - `.resizable(..)` (off by default: panels are not draggable, and a fixed split is the
//!   System Settings look) adds a `handle_width` strip over the divider that resizes the
//!   leading pane within the range, with the column-resize cursor.

use std::ops::RangeInclusive;

use axion_anim::MotionToken;
use taffy::{AlignItems, Dimension, FlexDirection, LengthPercentageAuto, Overflow, Position};

use crate::controls::common::interaction;
use crate::key::IntoKey;
use crate::node::{NodeId, PaintOp, Sense};
use crate::response::{Builder, Response, Widget};
use crate::theme::ColorRole;
use crate::ui::{CursorShape, Ui};

/// Slot of the handle's state: the width when a resize began.
const DRAG_FROM: usize = 0;

/// A split view (see [`Ui::split_view`]).
pub struct SplitView<'a> {
    leading: NodeId,
    inner: NodeId,
    divider: NodeId,
    trailing: NodeId,
    width: Option<f32>,
    collapsed: bool,
    resize: Option<(&'a mut f32, RangeInclusive<f32>)>,
}

impl<M> Ui<M> {
    /// A split view with `leading` in the leading pane; `.trailing(..)` fills the other one.
    /// See [`crate::controls::split`].
    pub fn split_view<'a>(
        &mut self,
        key: impl IntoKey,
        leading: impl FnOnce(&mut Ui<M>),
    ) -> Builder<'_, M, SplitView<'a>> {
        let node = self.add_node(&key);
        let divider_width = self.theme().theme.controls.split.divider_width;
        let style = self.style_mut(node);
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::STRETCH;
        style.min_size.height = LengthPercentageAuto::length(0.0);
        let parts = self.with_parent(node, |ui| {
            let lead = ui.add_node(&"leading");
            ui.node_mut(lead).clip = true;
            let style = ui.style_mut(lead);
            style.flex_direction = FlexDirection::Row;
            style.align_items = AlignItems::STRETCH;
            style.flex_shrink = 0.0;
            style.overflow = taffy::Point { x: Overflow::Hidden, y: Overflow::Hidden };
            let inner = ui.with_parent(lead, |ui| {
                let inner = ui.add_node(&"pane");
                let style = ui.style_mut(inner);
                style.flex_direction = FlexDirection::Column;
                style.align_items = AlignItems::STRETCH;
                style.flex_shrink = 0.0;
                ui.with_parent(inner, leading);
                inner
            });
            let divider = ui.add_node(&"divider");
            let style = ui.style_mut(divider);
            style.size.width = Dimension::length(divider_width);
            style.flex_shrink = 0.0;
            style.position = Position::Relative;
            ui.paint(divider, PaintOp::Fill { color: ColorRole::Separator.into(), inset: 0.0 });
            let content = ui.add_node(&"trailing");
            let style = ui.style_mut(content);
            style.flex_direction = FlexDirection::Column;
            style.align_items = AlignItems::STRETCH;
            style.flex_grow = 1.0;
            style.flex_shrink = 1.0;
            style.min_size.width = LengthPercentageAuto::length(0.0);
            style.min_size.height = LengthPercentageAuto::length(0.0);
            (lead, inner, divider, content)
        });
        let (lead, inner, divider, trailing) = parts;
        let split = SplitView {
            leading: lead,
            inner,
            divider,
            trailing,
            width: None,
            collapsed: false,
            resize: None,
        };
        Builder::new(self, node, split)
    }
}

impl<'a, M> Builder<'_, M, SplitView<'a>> {
    /// The content of the trailing pane (it takes the free width).
    pub fn trailing(mut self, content: impl FnOnce(&mut Ui<M>)) -> Self {
        let pane = self.widget_mut().trailing;
        self.ui().with_parent(pane, content);
        self
    }

    /// The leading pane's width (pt); without it the pane is as wide as its content.
    pub fn leading_width(mut self, pt: f32) -> Self {
        self.widget_mut().width = Some(pt);
        self
    }

    /// Slides the leading pane shut (or open again).
    pub fn collapsed(mut self, collapsed: bool) -> Self {
        self.widget_mut().collapsed = collapsed;
        self
    }

    /// Lets the user resize the leading pane by dragging the divider; writes `width`.
    pub fn resizable(mut self, width: &'a mut f32, range: RangeInclusive<f32>) -> Self {
        let w = self.widget_mut();
        w.width = Some(*width);
        w.resize = Some((width, range));
        self
    }
}

impl<M> Widget<M> for SplitView<'_> {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, _response: &mut Response) {
        let tokens = ui.theme().theme.controls.split.clone();
        let inner_key = ui.node_key(self.inner);
        let full = self.width.or_else(|| ui.state(inner_key).map(|s| s.rect().w).filter(|w| *w > 0.0));

        // Resizing through the handle over the divider.
        if let Some((width, range)) = self.resize.as_mut() {
            let handle_key = ui.node_key(self.divider).child(&"handle");
            let events = ui.take_events(handle_key);
            ui.with_parent(self.divider, |ui| {
                let handle = ui.add_node(&"handle");
                ui.node_mut(handle).sense |= Sense::DRAG;
                let style = ui.style_mut(handle);
                style.position = Position::Absolute;
                style.inset.top = LengthPercentageAuto::length(0.0);
                style.inset.bottom = LengthPercentageAuto::length(0.0);
                style.inset.left =
                    LengthPercentageAuto::length(-0.5 * (tokens.handle_width - tokens.divider_width));
                style.size.width = Dimension::length(tokens.handle_width);
                let look = interaction(ui, handle);
                let state = ui.node_state(handle);
                if events.pressed {
                    state.slots[DRAG_FROM] = **width;
                }
                if let Some(drag) = events.drag
                    && drag.active
                {
                    let target = (state.slots[DRAG_FROM] + drag.pos[0] - drag.start[0])
                        .clamp(*range.start(), *range.end());
                    if target != **width {
                        **width = target;
                        ui.mark_changed();
                        ui.invalidate();
                    }
                }
                if look.hovered || look.pressed {
                    ui.set_cursor(CursorShape::ResizeColumn);
                }
            });
            self.width = Some(**width);
        }

        // Collapse: the pane's content keeps its width while the pane closes over it.
        let shut = ui.with_parent(node, |ui| {
            ui.animated("collapse", if self.collapsed { 1.0 } else { 0.0 }, MotionToken::Layout)
        });
        if let Some(full) = self.width.or(full) {
            ui.style_mut(self.inner).size.width = Dimension::length(full);
            if shut > 0.0 {
                ui.style_mut(self.leading).size.width = Dimension::length(full * (1.0 - shut).max(0.0));
            }
        }
        if shut >= 1.0 {
            ui.style_mut(self.divider).display = taffy::Display::None;
        }
    }
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Scheme};

    use crate::{FrameInfo, InputEvent, KitTheme, PointerButton, Ui};

    fn screen(ui: &mut Ui<()>, width: &mut f32, collapsed: bool) {
        ui.split_view("s", |ui| {
            ui.element("side").fill_height();
        })
        .trailing(|ui| {
            ui.element("main").grow(1.0);
        })
        .resizable(width, 100.0..=200.0)
        .collapsed(collapsed)
        .width(600.0)
        .height(300.0);
    }

    #[test]
    fn resizes_and_collapses() {
        let mut ui: Ui<()> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let mut width = 150.0;
        let mut t = 0.0;
        let mut frame = |ui: &mut Ui<()>, width: &mut f32, collapsed: bool| {
            t += 1.0 / 120.0;
            ui.frame(FrameInfo { viewport: [600.0, 300.0], scale: 1.0, time: t }, |ui| {
                screen(ui, width, collapsed)
            });
        };
        frame(&mut ui, &mut width, false);
        frame(&mut ui, &mut width, false);
        let rect = |ui: &Ui<()>, p: &str| ui.rect_of(Ui::<()>::key_for(p)).expect(p);
        assert_eq!(rect(&ui, "s/leading").w, 150.0);
        assert_eq!(rect(&ui, "s/trailing").x, 150.5);
        let handle = rect(&ui, "s/divider/handle");
        ui.push_input(InputEvent::PointerMoved(handle.center()));
        frame(&mut ui, &mut width, false);
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        frame(&mut ui, &mut width, false);
        for dx in [10.0, 30.0, 300.0] {
            ui.push_input(InputEvent::PointerMoved([handle.center()[0] + dx, handle.center()[1]]));
            frame(&mut ui, &mut width, false);
        }
        assert_eq!(width, 200.0, "clamped to the range");
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        for _ in 0..200 {
            frame(&mut ui, &mut width, true);
        }
        assert!(rect(&ui, "s/leading").w < 0.5);
        assert_eq!(rect(&ui, "s/leading/pane").w, 200.0);
    }
}

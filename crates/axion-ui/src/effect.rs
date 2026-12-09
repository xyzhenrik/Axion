//! The effect stack: a node's animated scale, offset, rotation, opacity, tint and frame.
//!
//! SwiftUI's `scaleEffect`, `offset`, `rotationEffect`, `opacity` and the implicit animation of
//! layout. A widget declares its *targets* (`Widget::scale`, `offset`, `spin`, `opacity`, its
//! layout frame, the paint of its background); the node's [`Effects`] in the [`StateStore`] hold
//! the *shown* values, each an `axion_motion::Animated` that follows its target on the animation
//! of the transaction the change happened in (see `transaction.rs`). Because the record lives
//! under the node's [`StateKey`], a page rebuilt mid-animation finds its springs running and
//! retargets them with their velocity.
//!
//! Painting composes the node's own effects, an animated frame and the press swell into **one**
//! [`Xf`] that carries the node's whole subtree (content, backing plate, nested glass, clipped
//! lists) about the node's centre, so glass and what lies on it move as one by construction. The
//! carry is applied when the subtree has been emitted (the painter works on layer stacks that
//! only know their rectangles then): there is no per-widget special case any more, the press
//! swell is just one more contributor.

use axion_motion::{Color as MColor, Rect as MRect};

use super::*;

/// The shown (animated) effect values of one node.
pub(crate) struct Effects {
    pub(crate) opacity: Animated<f32>,
    pub(crate) scale: Animated<f32>,
    /// Logical px.
    pub(crate) offset: Animated<Vec2>,
    /// Degrees, clockwise.
    pub(crate) rotation: Animated<f32>,
    /// The background's paint as the theme resolved it (OKLab while it moves).
    pub(crate) tint: Option<Animated<MColor>>,
    /// The layout frame (logical px, window space) the node is drawn at.
    pub(crate) frame: Option<Animated<MRect>>,
    /// The value of the node's implicit `.animation(_, value:)` when it was last looked at.
    pub(crate) hash: Option<u64>,
}

impl Effects {
    /// A record at rest at the widget's declared values.
    pub(crate) fn new(widget: &Widget) -> Self {
        Self {
            opacity: Animated::new(widget.opacity),
            scale: Animated::new(widget.scale),
            offset: Animated::new(widget.offset),
            rotation: Animated::new(widget.spin),
            tint: None,
            frame: None,
            hash: widget.implicit.as_ref().map(|(_, h)| *h),
        }
    }

    /// Advances every value; `true` while any is still moving.
    pub(crate) fn step(&mut self, dt: f32) -> bool {
        let mut moving =
            [self.opacity.step(dt), self.scale.step(dt), self.offset.step(dt), self.rotation.step(dt)]
                .contains(&true);
        if let Some(t) = &mut self.tint {
            moving |= t.step(dt);
        }
        if let Some(f) = &mut self.frame {
            moving |= f.step(dt);
        }
        moving
    }

    pub(crate) fn is_moving(&self) -> bool {
        !(self.opacity.is_settled()
            && self.scale.is_settled()
            && self.offset.is_settled()
            && self.rotation.is_settled()
            && self.tint.as_ref().is_none_or(Animated::is_settled)
            && self.frame.as_ref().is_none_or(Animated::is_settled))
    }
}

/// The paint of a widget's background that can animate (glass tint, a fill).
pub(crate) fn background_paint(widget: &Widget) -> Option<Paint> {
    match widget.background {
        Background::TintedGlass(_, paint) | Background::Fill(paint, _) => Some(paint),
        _ => None,
    }
}

impl Ui {
    /// The effects of `node` while it takes part (see `Widget::participates`).
    pub(crate) fn fx(&self, node: NodeId) -> Option<&Effects> {
        self.entry_of(node)?.fx.as_ref()
    }

    /// The opacity `node` is drawn at: animated if its opacity is an effect, else the widget's.
    pub(crate) fn shown_opacity(&self, node: NodeId, widget: &Widget) -> f32 {
        if !widget.participates() {
            return widget.opacity;
        }
        self.fx(node).map_or(widget.opacity, |f| f.opacity.value().clamp(0.0, 1.0))
    }

    /// The colour of `node`'s background paint as drawn (`resolved` is what the theme says).
    pub(crate) fn shown_tint(&self, node: NodeId, widget: &Widget, resolved: [f32; 4]) -> [f32; 4] {
        if !widget.participates() {
            return resolved;
        }
        match self.fx(node).and_then(|f| f.tint.as_ref()) {
            Some(tint) => tint.value().to_srgb(),
            None => resolved,
        }
    }

    /// The transform of `node`'s subtree: its own effects, an animated frame and (`press_on`) the
    /// press swell of held glass, composed about `bg_px`'s centre. `px` is the layout frame and
    /// `bg_px` the background's (both physical px). `None` while everything is at rest.
    pub(crate) fn effect_xf(
        &self,
        node: NodeId,
        widget: &Widget,
        px: Rect,
        bg_px: Rect,
        press_on: bool,
    ) -> Option<Xf> {
        let s = self.scale;
        let press = self.press_get(node).filter(|_| press_on).map(|press| {
            let glass = &self.theme.config().glass;
            // The stretch grows with the pointer's distance but resists more and more; its limit
            // is what a pull used to reach at most (and never more than the glass's size allows:
            // wide bars barely stretch).
            let limit = glass
                .drag_stretch_max()
                .min(PULL_STRETCH * self.pull_limit() * s / bg_px.size.max_element().max(1.0));
            // UIScrollView's rubber band over the glass's own size, but at least
            // `glass.drag_range_min` (its "range"): small buttons need a long pull.
            let range = (bg_px.size.max_element() / s).max(glass.drag_range_min());
            let e = axion_motion::drag_stretch(press.distance.value(), limit, range, glass.rubber_band_c());
            (press, e)
        });
        let fx = if widget.participates() { self.fx(node) } else { None };
        let (k, rotation, offset) = fx
            .map_or((1.0, 0.0, Vec2::ZERO), |f| (f.scale.value(), f.rotation.value(), f.offset.value() * s));
        // An animated frame: the layout the subtree was laid out in, mapped onto where the node is drawn.
        let (centre_delta, ratio) = match fx.and_then(|f| f.frame.as_ref()) {
            Some(frame) if px.size.min_element() > 0.0 => {
                let (value, target) = (frame.value(), frame.target());
                let size = Vec2::new(value.w, value.h) / Vec2::new(target.w.max(1e-3), target.h.max(1e-3));
                let centre = |r: MRect| Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
                ((centre(value) - centre(target)) * s, size)
            }
            _ => (Vec2::ZERO, Vec2::ONE),
        };
        let at_rest = press.is_none()
            && (k - 1.0).abs() < 1e-4
            && rotation.abs() < 1e-3
            && offset.length() < 1e-3
            && centre_delta.length() < 1e-3
            && (ratio - Vec2::ONE).abs().max_element() < 1e-4;
        if at_rest {
            return None;
        }
        let (angle, press_lin, press_offset, press_scale, stretch) = match press {
            Some((press, e)) => {
                let (angle, lin) = stretch_matrix(press.dir, e, press.scale.value());
                let pull = Vec2::new(press.offset.value().x, press.offset.value().y) * s;
                (angle, lin, pull, press.scale.value(), Vec2::new(1.0 + e, 1.0 / (1.0 + e)))
            }
            None => (0.0, Mat2::IDENTITY, Vec2::ZERO, 1.0, Vec2::ONE),
        };
        let spin = Mat2::from_angle(rotation.to_radians());
        let lin = Mat2::from_diagonal(ratio) * spin * (press_lin * k);
        let diag = Vec2::new(press_lin.x_axis.x.abs() * k * ratio.x, press_lin.y_axis.y.abs() * k * ratio.y);
        let total = press_offset + offset + centre_delta;
        Some(Xf {
            scale: press_scale * k,
            offset: total,
            stretch,
            angle,
            lin,
            size: diag,
            ratio,
            text_scale: diag.x,
            carry: Some(Carry { from: bg_px.center(), to: bg_px.center() + total }),
        })
    }

    /// Whether any effect, press, knob or cover is still moving (the frame loop keeps going).
    pub fn is_animating(&self) -> bool {
        self.state.is_moving()
    }
}

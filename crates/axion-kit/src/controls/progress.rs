//! Progress bars and spinners.
//!
//! ```ignore
//! ui.progress("download", Some(done / total));
//! ui.progress("connecting", None); // indeterminate
//! ui.spinner("loading");
//! ```
//!
//! A bar is a `controls.progress.bar_height` capsule track with the accent fill growing from
//! the left (it springs to new values with `motion.layout`). Without a value a piece of
//! `indeterminate_share` slides across every `indeterminate_period` seconds. The spinner is a
//! ring of dots whose brightness turns once per `spinner_period`, one dot at a time (a frame per
//! step, not per display frame). Under Reduce Motion the indeterminate piece and the spinner
//! still move: they are the only sign of activity.

use std::f32::consts::TAU;

use axion_anim::MotionToken;
use taffy::{Dimension, LengthPercentageAuto, Position};

use crate::key::IntoKey;
use crate::node::{Corner, Ink, NodeId, PaintOp, Role};
use crate::response::{Builder, Response, Widget};
use crate::theme::ColorRole;
use crate::ui::Ui;

/// A progress bar (see [`Ui::progress`]).
pub struct Progress {
    value: Option<f32>,
}

/// A spinner (see [`Ui::spinner`]).
pub struct Spinner;

impl<M> Ui<M> {
    /// A progress bar at `value` (0–1), or an indeterminate one for `None`. It takes the free
    /// width of its row.
    pub fn progress(&mut self, key: impl IntoKey, value: Option<f32>) -> Builder<'_, M, Progress> {
        let node = self.add_node(&key);
        let n = self.node_mut(node);
        n.role = Role::Progress;
        n.corner = Corner::Capsule;
        n.clip = true;
        Builder::new(self, node, Progress { value })
    }

    /// An indeterminate spinner (`controls.progress.spinner_size`).
    pub fn spinner(&mut self, key: impl IntoKey) -> Builder<'_, M, Spinner> {
        let node = self.add_node(&key);
        self.node_mut(node).role = Role::Progress;
        Builder::new(self, node, Spinner)
    }
}

impl<M> Builder<'_, M, Progress> {
    /// Changes the value (`None`: indeterminate).
    pub fn value(mut self, value: Option<f32>) -> Self {
        self.widget_mut().value = value;
        self
    }
}

impl<M> Widget<M> for Progress {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, _response: &mut Response) {
        if let Some(value) = self.value {
            let numeric = crate::a11y::Numeric { value: f64::from(value), min: 0.0, max: 1.0, step: 0.0 };
            ui.set_a11y_numeric(node, numeric);
        }
        let tokens = ui.theme().theme.controls.progress.clone();
        let style = ui.style_mut(node);
        style.size.height = Dimension::length(tokens.bar_height);
        style.flex_shrink = 0.0;
        crate::controls::slider::grow_unless_sized(style);
        style.position = Position::Relative;
        ui.paint(node, PaintOp::Fill { color: ColorRole::Fill2.into(), inset: 0.0 });

        let (left, width) = match self.value {
            Some(value) => {
                let motion = ui.theme().motion.resolve(MotionToken::Layout);
                let state = ui.node_state(node);
                let target = value.clamp(0.0, 1.0);
                if state.is_new() {
                    state.value.set(target);
                } else {
                    state.value.animate_to(target, motion);
                }
                (0.0, state.value.value().clamp(0.0, 1.0))
            }
            None => {
                let period = tokens.indeterminate_period.max(f32::EPSILON);
                let share = tokens.indeterminate_share.clamp(0.0, 1.0);
                let phase = (ui.time() / period).fract();
                ui.mark_animating();
                (phase * (1.0 + share) - share, share)
            }
        };
        if width <= 0.0 {
            return;
        }
        let fill = ui.with_parent(node, |ui| ui.add_node(&"fill"));
        ui.node_mut(fill).corner = Corner::Capsule;
        let style = ui.style_mut(fill);
        style.position = Position::Absolute;
        style.inset.left = LengthPercentageAuto::percent(left);
        style.inset.top = LengthPercentageAuto::length(0.0);
        style.size.width = Dimension::percent(width);
        style.size.height = Dimension::length(tokens.bar_height);
        ui.paint(fill, PaintOp::Fill { color: ColorRole::Accent.into(), inset: 0.0 });
    }
}

impl<M> Widget<M> for Spinner {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, _response: &mut Response) {
        let tokens = ui.theme().theme.controls.progress.clone();
        let size = tokens.spinner_size;
        let style = ui.style_mut(node);
        style.size.width = Dimension::length(size);
        style.size.height = Dimension::length(size);
        style.flex_shrink = 0.0;
        style.position = Position::Relative;

        let count = tokens.spinner_dots.max(1);
        let period = tokens.spinner_period.max(f32::EPSILON);
        let step_time = period / count as f32;
        let now = ui.time();
        let steps = (now / step_time).floor();
        // One frame per step.
        ui.request_wake((steps + 1.0) * step_time);
        let head = steps as u32 % count;

        let dot = size * tokens.spinner_dot_share;
        let ring = 0.5 * (size - dot);
        let min = tokens.spinner_min_opacity.clamp(0.0, 1.0);
        ui.with_parent(node, |ui| {
            for i in 0..count {
                // Clockwise from the top; the dots behind the head fade out.
                let angle = TAU * i as f32 / count as f32;
                let (x, y) = (0.5 * size + ring * angle.sin(), 0.5 * size - ring * angle.cos());
                let behind = (head + count - i) % count;
                let opacity = 1.0 - (1.0 - min) * behind as f32 / count as f32;
                let d = ui.add_node(&("dot", i));
                ui.node_mut(d).corner = Corner::Circle;
                let style = ui.style_mut(d);
                style.position = Position::Absolute;
                style.inset.left = LengthPercentageAuto::length(x - 0.5 * dot);
                style.inset.top = LengthPercentageAuto::length(y - 0.5 * dot);
                style.size.width = Dimension::length(dot);
                style.size.height = Dimension::length(dot);
                ui.paint(
                    d,
                    PaintOp::Fill { color: Ink::from(ColorRole::Label).opacity(opacity), inset: 0.0 },
                );
            }
        });
    }
}

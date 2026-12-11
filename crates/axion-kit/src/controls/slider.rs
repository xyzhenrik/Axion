//! Sliders (spec §3.4).
//!
//! ```ignore
//! ui.slider("volume", &mut volume, 0.0..=1.0);
//! ui.slider("size", &mut size, 9.0..=24.0).step(1.0).width(200.0);
//! ui.slider("quality", &mut q, 0.0..=4.0).ticks(5).on_change(Msg::Quality);
//! ```
//!
//! An 8 pt capsule track (`controls.slider.track_height`) with the accent fill from the minimum
//! (or from [`Builder::neutral`]) to the knob; grey in an inactive window, none with
//! [`Builder::unfilled`]. The knob is a white 24 × 16 lozenge. Pressed, it turns into clear
//! glass and swells uniformly (`controls.slider.press_scale`), refracting the track; a drag moves
//! it with the pointer at that size. A press on the track jumps the knob there; a press on the
//! knob keeps the grab offset. Ticks are dots inside the track, their range inset by half the
//! knob. Arrow keys step (`step`, the ticks, or `controls.slider.key_step_share` of the
//! range); Home and End go to the ends.

use std::ops::RangeInclusive;

use axion_anim::MotionToken;
use taffy::{Dimension, LengthPercentageAuto, Position};

use crate::controls::common::interaction;
use crate::controls::switch::{DRAG_FROM, Knob, held, plain_key};
use crate::key::IntoKey;
use crate::node::{Corner, NodeId, PaintOp, Role, Sense};
use crate::response::{Builder, Response, Widget};
use crate::theme::{ColorRole, ControlSize};
use crate::ui::Ui;

/// A slider bound to an `f32` (see [`Ui::slider`]).
pub struct Slider<'a, M> {
    value: &'a mut f32,
    min: f32,
    max: f32,
    step: Option<f32>,
    ticks: u32,
    neutral: Option<f32>,
    filled: bool,
    on_change: Option<M>,
}

impl<M> Ui<M> {
    /// A horizontal slider over `range` that writes `value`. It takes the free width of its row
    /// (`.width(..)` sets one).
    pub fn slider<'a>(
        &mut self,
        key: impl IntoKey,
        value: &'a mut f32,
        range: RangeInclusive<f32>,
    ) -> Builder<'_, M, Slider<'a, M>> {
        let node = self.add_node(&key);
        let n = self.node_mut(node);
        n.sense |= Sense::DRAG | Sense::FOCUS;
        n.role = Role::Slider;
        n.corner = Corner::Capsule;
        let (min, max) = range.into_inner();
        Builder::new(
            self,
            node,
            Slider { value, min, max, step: None, ticks: 0, neutral: None, filled: true, on_change: None },
        )
    }
}

impl<M> Builder<'_, M, Slider<'_, M>> {
    /// Values snap to multiples of `step` from the minimum.
    pub fn step(mut self, step: f32) -> Self {
        self.widget_mut().step = (step > 0.0).then_some(step);
        self
    }

    /// `count` tick dots spread over the range (the ends included); the value snaps to them.
    pub fn ticks(mut self, count: u32) -> Self {
        self.widget_mut().ticks = count;
        self
    }

    /// The fill starts at this value instead of the minimum (a balance or offset slider).
    pub fn neutral(mut self, value: f32) -> Self {
        self.widget_mut().neutral = Some(value);
        self
    }

    /// No accent fill (`tintProminence = none`).
    pub fn unfilled(mut self) -> Self {
        self.widget_mut().filled = false;
        self
    }

    /// Pushes `msg` when the user changes the value.
    pub fn on_change(mut self, msg: M) -> Self {
        self.widget_mut().on_change = Some(msg);
        self
    }
}

impl<M> Slider<'_, M> {
    fn span(&self) -> f32 {
        let span = self.max - self.min;
        if span.abs() > f32::EPSILON { span } else { 1.0 }
    }

    /// The share of the range `v` is at, 0–1.
    fn fraction(&self, v: f32) -> f32 {
        ((v - self.min) / self.span()).clamp(0.0, 1.0)
    }

    /// The value at share `f`, snapped to the step or ticks.
    fn value_at(&self, f: f32) -> f32 {
        let f = f.clamp(0.0, 1.0);
        if self.ticks > 1 {
            let n = (self.ticks - 1) as f32;
            return self.min + (f * n).round() / n * self.span();
        }
        let v = self.min + f * self.span();
        match self.step {
            Some(step) => (self.min + ((v - self.min) / step).round() * step).clamp(self.min, self.max),
            None => v,
        }
    }

    fn snaps(&self) -> bool {
        self.ticks > 1 || self.step.is_some()
    }

    /// How far an arrow key moves the value.
    fn key_step(&self, share: f32) -> f32 {
        if self.ticks > 1 {
            self.span() / (self.ticks - 1) as f32
        } else {
            self.step.unwrap_or(share * self.span())
        }
    }
}

impl<M> Widget<M> for Slider<'_, M> {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, response: &mut Response) {
        let tokens = ui.theme().theme.controls.slider.clone();
        let height = ui.theme().size(ControlSize::Medium).height.max(tokens.knob_height);
        let style = ui.style_mut(node);
        grow_unless_sized(style);
        // The containing block of the track and the rail.
        style.position = Position::Relative;
        if style.size.height == Dimension::auto() {
            style.size.height = Dimension::length(height);
        }
        let height = response.rect.h.max(height);
        let (kw, kh) = (tokens.knob_width, tokens.knob_height);
        let rect = response.rect;
        let travel = (rect.w - kw).max(f32::EPSILON);

        // Input.
        let key = response.key;
        let held = held(ui, key);
        let mut value = self.value.clamp(self.min.min(self.max), self.max.max(self.min));
        let current = self.fraction(value);
        let pointer = ui.pointer();
        let events = &response.events;
        let state = ui.node_state(node);
        if events.pressed
            && let Some(p) = pointer
        {
            let knob_x = rect.x + 0.5 * kw + current * travel;
            if (p[0] - knob_x).abs() <= 0.5 * kw {
                state.slots[DRAG_FROM] = current;
            } else {
                let f = (p[0] - rect.x - 0.5 * kw) / travel;
                state.slots[DRAG_FROM] = f.clamp(0.0, 1.0);
                value = self.value_at(f);
            }
        }
        if let Some(drag) = events.drag {
            let f = state.slots[DRAG_FROM] + (drag.pos[0] - drag.start[0]) / travel;
            value = self.value_at(f);
        }
        let key_step = self.key_step(tokens.key_step_share);
        let (lo, hi) = (self.min.min(self.max), self.max.max(self.min));
        for chord in &events.keys {
            value = match plain_key(chord) {
                Some("Left" | "Down") => (value - key_step).clamp(lo, hi),
                Some("Right" | "Up") => (value + key_step).clamp(lo, hi),
                Some("Home") => self.min,
                Some("End") => self.max,
                _ => continue,
            };
            value = self.value_at(self.fraction(value));
            ui.consume_key(chord);
        }
        if value != *self.value {
            *self.value = value;
            ui.mark_changed();
            ui.invalidate();
            if let Some(msg) = self.on_change.take() {
                ui.send(msg);
            }
        }

        // The knob position: follows a free drag at once, springs to snapped and keyed values.
        let f = self.fraction(*self.value);
        let motion = ui.theme().motion.resolve(MotionToken::Selection);
        let state = ui.node_state(node);
        if state.is_new() || (held && !self.snaps()) {
            state.value.set(f);
        } else {
            state.value.animate_to(f, motion);
        }
        let shown = state.value.value().clamp(0.0, 1.0);
        let lift = ui
            .with_parent(node, |ui| ui.animated("lift", if held { 1.0 } else { 0.0 }, MotionToken::KnobLift));
        let look = interaction(ui, node);

        // Track, fill and ticks.
        let th = tokens.track_height;
        let track_top = 0.5 * (height - th);
        let on_fill = if ui.window_active() { ColorRole::Accent } else { ColorRole::TertiaryLabel };
        let origin = self.neutral.map_or(0.0, |n| self.fraction(n));
        let (from, to) = if shown < origin { (shown, origin) } else { (origin, shown) };
        let ticks = self.ticks;
        let tick = th * tokens.tick_share;
        let filled = self.filled;
        ui.with_parent(node, |ui| {
            let track = absolute(ui, &"track", LengthPercentageAuto::length(0.0), track_top, th);
            let style = ui.style_mut(track);
            style.inset.right = LengthPercentageAuto::length(0.0);
            ui.node_mut(track).corner = Corner::Capsule;
            ui.paint(track, PaintOp::Fill { color: ColorRole::Fill2.into(), inset: 0.0 });

            // The rail: where the knob's centre runs (inset by half the knob).
            let rail = ui.add_node(&"rail");
            let style = ui.style_mut(rail);
            style.position = Position::Absolute;
            style.inset.left = LengthPercentageAuto::length(0.5 * kw);
            style.inset.right = LengthPercentageAuto::length(0.5 * kw);
            style.inset.top = LengthPercentageAuto::length(0.0);
            style.inset.bottom = LengthPercentageAuto::length(0.0);
            ui.with_parent(rail, |ui| {
                if filled && to > from {
                    let fill = absolute(ui, &"fill", LengthPercentageAuto::percent(from), track_top, th);
                    ui.node_mut(fill).corner = Corner::Capsule;
                    let style = ui.style_mut(fill);
                    style.size.width = Dimension::auto();
                    style.inset.right = LengthPercentageAuto::percent(1.0 - to);
                    // From an end, the fill reaches the track's rounded end.
                    if from <= 0.0 {
                        style.margin.left = LengthPercentageAuto::length(-0.5 * kw);
                    }
                    if to >= 1.0 {
                        style.margin.right = LengthPercentageAuto::length(-0.5 * kw);
                    }
                    ui.paint(fill, PaintOp::Fill { color: on_fill.into(), inset: 0.0 });
                }
                if ticks > 1 {
                    let n = (ticks - 1) as f32;
                    for i in 0..ticks {
                        let at = i as f32 / n;
                        let dot = absolute(
                            ui,
                            &("tick", i),
                            LengthPercentageAuto::percent(at),
                            0.5 * (height - tick),
                            tick,
                        );
                        let style = ui.style_mut(dot);
                        style.size.width = Dimension::length(tick);
                        style.margin.left = LengthPercentageAuto::length(-0.5 * tick);
                        ui.node_mut(dot).corner = Corner::Circle;
                        let on = filled && at >= from && at <= to;
                        let color = if on { ColorRole::OnAccent } else { ColorRole::TertiaryLabel };
                        ui.paint(dot, PaintOp::Fill { color: color.into(), inset: 0.0 });
                    }
                }
                let s = 1.0 + (ui.theme().motion.scale(tokens.press_scale) - 1.0) * lift;
                let (w, h) = (kw * s, kh * s);
                let knob = Knob {
                    left: LengthPercentageAuto::percent(shown),
                    margin_left: -0.5 * w,
                    top: 0.5 * (height - h),
                    size: [w, h],
                    corner: Corner::Radius(tokens.knob_radius * s),
                    lift,
                    darken: tokens.press_darken * look.press.clamp(0.0, 1.0),
                    shadows: [tokens.knob_shadow, axion_config::Shadow::default()],
                };
                knob.build(ui, rail);
            });
        });
    }
}

/// An absolutely placed child `key` of the current parent: left edge `left`, top `top`, `h` tall,
/// as wide as its insets or width make it.
fn absolute<M>(ui: &mut Ui<M>, key: &impl IntoKey, left: LengthPercentageAuto, top: f32, h: f32) -> NodeId {
    let node = ui.add_node(key);
    let style = ui.style_mut(node);
    style.position = Position::Absolute;
    style.inset.left = left;
    style.inset.top = LengthPercentageAuto::length(top);
    style.size.height = Dimension::length(h);
    node
}

/// Takes the free width of the row unless a width or a grow share was given.
pub(crate) fn grow_unless_sized(style: &mut taffy::Style) {
    if style.size.width == Dimension::auto() && style.flex_grow == 0.0 {
        style.flex_grow = 1.0;
    }
}

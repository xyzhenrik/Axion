//! Sliders (spec §3.4).
//!
//! ```ignore
//! ui.slider("volume", &mut volume, 0.0..=1.0);
//! ui.slider("size", &mut size, 9.0..=24.0).step(1.0).width(200.0);
//! ui.slider("quality", &mut q, 0.0..=4.0).ticks(5).on_change(Msg::Quality);
//! ```
//!
//! iOS 26 proportions: a thick capsule track (`controls.slider.track_height`) with the accent
//! fill from the minimum (or from [`Builder::neutral`]) to the knob; grey in an inactive window,
//! none with [`Builder::unfilled`]. The knob is the regular switch's knob (`controls.switch`:
//! the same white capsule, shadows and growth). Pressed and held, or dragged, it grows
//! (`controls.switch.press_scale_x/_y`) and turns into the same clear thumb lens (no blur; the
//! track under it looks a little smaller and bends at its rim).
//!
//! The knob always follows a drag smoothly, also on a slider with stops (ticks or a step). The
//! value snaps live to the stop the knob is nearest to, counted from the stop the drag started
//! on: short of half way to the next stop it stays, from half way on it is the next one
//! ([`snap_from`]). On release the knob springs to that stop (`motion.selection`); without stops
//! it stays where it was let go. A press on the track moves the knob there (to the nearest
//! stop), animated; a press on the knob keeps the grab offset. Ticks are dots inside the track,
//! their range inset by half the knob. Arrow keys step (`step`, the ticks, or
//! `controls.slider.key_step_share` of the range); Home and End go to the ends.

use std::ops::RangeInclusive;

use axion_anim::MotionToken;
use taffy::{Dimension, LengthPercentageAuto, Position};

use crate::controls::switch::{DRAG_FROM, DRAGGING, Knob, held, knob_size, plain_key};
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

    /// The distance between two stops as a share of the range, if the slider has stops.
    fn stop_share(&self) -> Option<f32> {
        if self.ticks > 1 {
            Some(1.0 / (self.ticks - 1) as f32)
        } else {
            self.step.map(|step| (step / self.span()).abs()).filter(|s| *s > 0.0)
        }
    }

    /// The value a drag from the stop at share `origin` to share `f` gives (see [`snap_from`]).
    fn dragged_value(&self, origin: f32, f: f32) -> f32 {
        match self.stop_share() {
            Some(stop) => self.value_at(snap_from(origin, f, stop)),
            None => self.value_at(f),
        }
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
        let numeric = crate::a11y::Numeric {
            value: f64::from(*self.value),
            min: f64::from(self.min),
            max: f64::from(self.max),
            step: f64::from(self.step.unwrap_or(0.0)),
        };
        ui.set_a11y_numeric(node, numeric);
        let tokens = ui.theme().theme.controls.slider.clone();
        let switch = ui.theme().theme.controls.switch.clone();
        let (kw, kh) = (switch.regular.knob_width, switch.regular.knob_height);
        let height = ui.theme().size(ControlSize::Medium).height.max(kh);
        let style = ui.style_mut(node);
        grow_unless_sized(style);
        // The containing block of the track and the rail.
        style.position = Position::Relative;
        if style.size.height == Dimension::auto() {
            style.size.height = Dimension::length(height);
        }
        let height = response.rect.h.max(height);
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
                // A press on the track: the knob moves there (to the nearest stop), animated.
                let f = ((p[0] - rect.x - 0.5 * kw) / travel).clamp(0.0, 1.0);
                state.slots[DRAG_FROM] = f;
                value = self.value_at(f);
            }
            state.slots[ORIGIN] = self.fraction(value);
        }
        if !held {
            state.slots[DRAGGING] = 0.0;
        }
        if let Some(drag) = events.drag {
            // The knob follows the pointer smoothly; the value snaps from the origin stop.
            let f = (state.slots[DRAG_FROM] + (drag.pos[0] - drag.start[0]) / travel).clamp(0.0, 1.0);
            value = self.dragged_value(state.slots[ORIGIN], f);
            if held && !drag.released {
                state.slots[DRAGGING] = 1.0;
                state.value.set(f);
            } else {
                state.slots[DRAGGING] = 0.0;
            }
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

        // The knob position: follows a drag at once (set above), springs to everything else.
        let f = self.fraction(*self.value);
        let motion = ui.theme().motion.resolve(MotionToken::Selection);
        let state = ui.node_state(node);
        if state.is_new() {
            state.value.set(f);
        } else if state.slots[DRAGGING] <= 0.0 {
            state.value.animate_to(f, motion);
        }
        let shown = state.value.value().clamp(0.0, 1.0);
        let lift = ui
            .with_parent(node, |ui| ui.animated("lift", if held { 1.0 } else { 0.0 }, MotionToken::KnobLift));
        let [w, h] = knob_size(ui, &switch, switch.regular, lift);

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
            ui.paint(track, PaintOp::Fill { color: ColorRole::SliderTrack.into(), inset: 0.0 });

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
                let knob = Knob {
                    left: LengthPercentageAuto::percent(shown),
                    margin_left: -0.5 * w,
                    top: 0.5 * (height - h),
                    size: [w, h],
                    corner: Corner::Capsule,
                    lift,
                    darken: 0.0,
                    shadows: [switch.contact_shadow, switch.ambient_shadow],
                };
                knob.build(ui, rail);
            });
        });
    }
}

/// Slot of the slider's widget state: the value's share when the press began (the stop a drag
/// snaps from).
const ORIGIN: usize = 2;

/// Where a drag that started on the stop at share `origin` and is now at share `f` lands, with
/// stops `stop` apart (shares of the range): on the stop nearest to `f`, counted from `origin`.
/// Short of half way to the next stop it stays on the previous one; from half way on it is the
/// next one (ties go away from the origin).
pub fn snap_from(origin: f32, f: f32, stop: f32) -> f32 {
    if stop <= 0.0 {
        return f.clamp(0.0, 1.0);
    }
    let origin = (origin / stop).round() * stop;
    let steps = (f - origin) / stop;
    // A hair of tolerance, so exactly half way counts as half way despite rounding.
    let k = steps.signum() * (steps.abs() + 0.5 + 1e-4).floor();
    (origin + k * stop).clamp(0.0, 1.0)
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

#[cfg(test)]
mod tests {
    use super::snap_from;
    use crate::controls::switch::released_on;

    #[test]
    fn a_drag_snaps_from_its_origin_stop_at_half_way() {
        let stop = 0.25;
        // From stop 1 (0.25): short of half way back, from half way on the next stop.
        assert_eq!(snap_from(0.25, 0.25 + 0.49 * stop, stop), 0.25);
        assert_eq!(snap_from(0.25, 0.25 + 0.5 * stop, stop), 0.5);
        assert_eq!(snap_from(0.25, 0.25 - 0.5 * stop, stop), 0.0);
        assert_eq!(snap_from(0.25, 0.25 - 0.4 * stop, stop), 0.25);
        // Further: the nearest stop, ties away from the origin.
        assert_eq!(snap_from(0.25, 0.25 + 1.5 * stop, stop), 0.75);
        assert_eq!(snap_from(0.25, 0.25 + 1.3 * stop, stop), 0.5);
        // Clamped to the range; an origin between stops counts from its nearest stop.
        assert_eq!(snap_from(0.75, 1.4, stop), 1.0);
        assert_eq!(snap_from(0.26, 0.25 + 0.5 * stop, stop), 0.5);
        // No stops: the position itself.
        assert_eq!(snap_from(0.3, 0.42, 0.0), 0.42);
    }

    #[test]
    fn a_released_switch_flips_from_half_way() {
        assert!(!released_on(false, 0.49, 0.5));
        assert!(released_on(false, 0.5, 0.5));
        assert!(released_on(true, 0.51, 0.5));
        assert!(!released_on(true, 0.5, 0.5));
    }
}

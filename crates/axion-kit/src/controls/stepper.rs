//! Steppers: the small up/down arrow pair beside a number.
//!
//! ```ignore
//! ui.stepper("tabs", &mut count, 1.0..=20.0, 1.0);
//! ```
//!
//! A rounded bezel (`controls.stepper`) split into an up and a down half. A press steps at
//! once; held, it repeats after `repeat_delay` every `repeat_interval`. The half that would leave
//! the range is disabled. Focused, Up/Right and Down/Left step from the keyboard; Home and End go
//! to the ends.

use std::ops::RangeInclusive;

use axion_icons::{Icon, Weight};
use taffy::{Dimension, FlexDirection};

use crate::controls::common::{center, interaction};
use crate::controls::switch::{held, plain_key};
use crate::key::IntoKey;
use crate::node::{Corner, Ink, NodeId, PaintOp, Role, Sense};
use crate::response::{Builder, Response, Widget};
use crate::theme::ColorRole;
use crate::ui::Ui;

/// A stepper bound to an `f32` (see [`Ui::stepper`]).
pub struct Stepper<'a, M> {
    value: &'a mut f32,
    min: f32,
    max: f32,
    step: f32,
    on_change: Option<M>,
}

impl<M> Ui<M> {
    /// Up/down arrows that change `value` by `step` within `range`.
    pub fn stepper<'a>(
        &mut self,
        key: impl IntoKey,
        value: &'a mut f32,
        range: RangeInclusive<f32>,
        step: f32,
    ) -> Builder<'_, M, Stepper<'a, M>> {
        let node = self.add_node(&key);
        let n = self.node_mut(node);
        n.sense |= Sense::FOCUS;
        n.role = Role::Slider;
        n.clip = true;
        let (min, max) = range.into_inner();
        let step = if step > 0.0 { step } else { (max - min).abs().max(f32::EPSILON) };
        Builder::new(
            self,
            node,
            Stepper { value, min: min.min(max), max: max.max(min), step, on_change: None },
        )
    }
}

impl<M> Builder<'_, M, Stepper<'_, M>> {
    /// Pushes `msg` when the user changes the value.
    pub fn on_change(mut self, msg: M) -> Self {
        self.widget_mut().on_change = Some(msg);
        self
    }
}

/// The slot of a half's state: when it repeats next (frame time, s).
const NEXT_REPEAT: usize = 0;

impl<M> Widget<M> for Stepper<'_, M> {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, response: &mut Response) {
        let tokens = ui.theme().theme.controls.stepper.clone();
        let radius = tokens.radius;
        let n = ui.node_mut(node);
        n.corner = Corner::Radius(radius);
        let enabled = n.enabled;
        let style = ui.style_mut(node);
        style.size.width = Dimension::length(tokens.width);
        style.size.height = Dimension::length(tokens.height);
        style.flex_direction = FlexDirection::Column;
        style.flex_shrink = 0.0;

        let snap =
            |v: f32| (self.min + ((v - self.min) / self.step).round() * self.step).clamp(self.min, self.max);
        let mut value = snap(*self.value);
        for chord in &response.events.keys {
            value = match plain_key(chord) {
                Some("Up" | "Right") => snap(value + self.step),
                Some("Down" | "Left") => snap(value - self.step),
                Some("Home") => self.min,
                Some("End") => self.max,
                _ => continue,
            };
            ui.consume_key(chord);
        }

        // Bezel.
        let shadow = ui.theme().theme.controls.checkbox.shadow;
        let border = ui.theme().theme.controls.checkbox.border_width;
        let shadow_ink = Ink::Rgba([0.0, 0.0, 0.0, shadow.opacity]);
        ui.paint(node, PaintOp::Shadow { offset_y: shadow.offset_y, blur: shadow.blur, color: shadow_ink });
        ui.paint(node, PaintOp::Fill { color: ColorRole::ContentBackground.into(), inset: 0.0 });
        ui.paint(node, PaintOp::Fill { color: ColorRole::Fill3.into(), inset: 0.0 });
        ui.paint(
            node,
            PaintOp::Stroke { color: ColorRole::Separator.into(), width: border, inset: 0.5 * border },
        );

        let now = ui.time();
        for (key, icon, delta) in [("up", Icon::CaretUp, self.step), ("down", Icon::CaretDown, -self.step)] {
            let can = if delta > 0.0 { value < self.max } else { value > self.min };
            let half = ui.with_parent(node, |ui| ui.add_node(&key));
            let half_key = ui.node_key(half);
            let n = ui.node_mut(half);
            n.sense |= Sense::CLICK;
            n.role = Role::Button;
            n.enabled = enabled && can;
            ui.style_mut(half).flex_grow = 1.0;
            ui.style_mut(half).size.width = Dimension::percent(1.0);
            center(ui, half);
            let events = ui.take_events(half_key);
            let held = can && held(ui, half_key);
            let look = interaction(ui, half);
            let state = ui.node_state(half);
            let mut steps = 0;
            if can && events.pressed {
                steps += 1;
                state.slots[NEXT_REPEAT] = now + tokens.repeat_delay;
            }
            if held && look.pressed && !events.pressed && now >= state.slots[NEXT_REPEAT] {
                steps += 1;
                state.slots[NEXT_REPEAT] = now + tokens.repeat_interval;
            }
            let next = state.slots[NEXT_REPEAT];
            if held {
                ui.request_wake(next);
            }
            for _ in 0..steps {
                value = snap(value + delta);
            }
            let press = look.press.clamp(0.0, 1.0);
            if press > 0.0 {
                let wash = Ink::from(ColorRole::Label).opacity(tokens.press_fill * press);
                ui.paint(half, PaintOp::Fill { color: wash, inset: 0.0 });
            }
            ui.paint(
                half,
                PaintOp::Icon {
                    icon,
                    weight: Weight::Bold,
                    size: tokens.glyph_size,
                    color: ColorRole::Label.into(),
                },
            );
            if !can {
                ui.node_mut(half).opacity = ui.theme().theme.controls.buttons.disabled_opacity;
            }
        }

        if value != *self.value {
            *self.value = value;
            ui.mark_changed();
            ui.invalidate();
            if let Some(msg) = self.on_change.take() {
                ui.send(msg);
            }
        }
    }
}

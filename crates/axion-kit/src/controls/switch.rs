//! Switches (spec §3.3), plus the knob that switches and sliders share.
//!
//! ```ignore
//! ui.switch("wifi", &mut settings.wifi);
//! ui.switch("dark", &mut dark).control_size(ControlSize::Mini).on_change(Msg::Theme);
//! ```
//!
//! iPadOS 26 proportions, measured against the row title (`controls.switch.*`). The track is a
//! capsule: `quaternaryLabel` off, the accent on (grey in an inactive window), cross-faded with
//! a smoothstep of the knob position. The knob is a solid white horizontal capsule. Pressed and
//! held, or dragged, it grows (`controls.switch.press_scale_x/_y`, `motion.knob_lift`) past the
//! track's top and bottom, leans toward the end it rests at (`press_lean`) and turns into the
//! clear thumb lens (`axion_glass::Variant::Lens`: no blur; the track under it looks smaller
//! and wraps round the lens's ends at its rim); dragging moves it with the pointer at that fixed size (it never stretches with
//! speed). A released drag flips the switch once the knob is at least half way
//! (`controls.switch.drag_tracking`) across, else it springs back; then it settles with
//! `motion.toggle` and turns solid again. A click, Space or Enter toggles; Left and Right turn
//! it off and on. Flat mode keeps the solid knob (it still grows); Reduce Motion changes only
//! the material; Reduce Transparency uses frosted glass instead of the clear lens.

use axion_anim::MotionToken;
use axion_config::{Chord, Key, Shadow, SwitchSize};
use taffy::{Dimension, LengthPercentageAuto, Position};

use crate::controls::common::interaction;
use crate::draw::MAX_GLASS_LEVEL;
use crate::key::{IntoKey, KeyId};
use crate::node::{Corner, GlassSpec, Ink, NIL, NodeId, PaintOp, Role, Sense};
use crate::response::{Builder, Response, Widget};
use crate::theme::{ColorRole, ControlSize, rgba};
use crate::ui::Ui;

/// A switch bound to a `bool` (see [`Ui::switch`]).
pub struct Switch<'a, M> {
    value: &'a mut bool,
    size: ControlSize,
    /// `controls.switch.compact` (compact forms, popovers) instead of the control size.
    compact: bool,
    on_change: Option<M>,
}

impl<M> Ui<M> {
    /// A switch that flips `value`. Regular size; `.control_size(..)` picks mini (mini and
    /// small) or large (large and extra large).
    pub fn switch<'a>(&mut self, key: impl IntoKey, value: &'a mut bool) -> Builder<'_, M, Switch<'a, M>> {
        let node = self.add_node(&key);
        let n = self.node_mut(node);
        n.sense |= Sense::DRAG | Sense::FOCUS;
        n.role = Role::Toggle;
        n.corner = Corner::Capsule;
        Builder::new(self, node, Switch { value, size: ControlSize::Medium, compact: false, on_change: None })
    }
}

impl<M> Builder<'_, M, Switch<'_, M>> {
    /// Mini (mini, small), regular (medium) or large (large, extra large).
    pub fn control_size(mut self, size: ControlSize) -> Self {
        self.widget_mut().size = size;
        self
    }

    /// The compact switch (`controls.switch.compact`): compact forms, popovers and panels.
    pub fn compact(mut self) -> Self {
        self.widget_mut().compact = true;
        self
    }

    /// Pushes `msg` when the user flips the switch.
    pub fn on_change(mut self, msg: M) -> Self {
        self.widget_mut().on_change = Some(msg);
        self
    }
}

fn track_size(tokens: &axion_config::Switch, size: ControlSize) -> SwitchSize {
    match size {
        ControlSize::Mini | ControlSize::Small => tokens.mini,
        ControlSize::Medium => tokens.regular,
        ControlSize::Large | ControlSize::ExtraLarge => tokens.large,
    }
}

impl<M> Widget<M> for Switch<'_, M> {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, response: &mut Response) {
        ui.set_a11y_toggled(node, *self.value);
        let tokens = ui.theme().theme.controls.switch.clone();
        let size = if self.compact { tokens.compact } else { track_size(&tokens, self.size) };
        let style = ui.style_mut(node);
        style.size.width = Dimension::length(size.width);
        style.size.height = Dimension::length(size.height);
        style.flex_shrink = 0.0;
        // The containing block of the knob.
        style.position = Position::Relative;
        let margin = size.margin();
        let travel = (size.width - size.knob_width - 2.0 * margin).max(f32::EPSILON);

        let key = response.key;
        let held = held(ui, key);
        let state = ui.node_state(node);
        if state.is_new() {
            state.value.set(f32::from(u8::from(*self.value)));
        }
        let mut on = *self.value;
        let events = &response.events;
        if events.pressed {
            state.slots[DRAG_FROM] = state.value.value();
        }
        if let Some(drag) = events.drag
            && drag.active
        {
            let pos = (state.slots[DRAG_FROM] + (drag.pos[0] - drag.start[0]) / travel).clamp(0.0, 1.0);
            state.value.set(pos);
            state.slots[DRAGGING] = 1.0;
        }
        if state.slots[DRAGGING] > 0.0 && (events.released || !held) {
            on = released_on(on, state.value.value(), tokens.drag_tracking);
            state.slots[DRAGGING] = 0.0;
        }
        let dragging = state.slots[DRAGGING] > 0.0;
        if response.clicked() {
            on = !on;
        }
        for chord in &events.keys {
            match plain_key(chord) {
                Some("Left") => on = false,
                Some("Right") => on = true,
                _ => continue,
            }
            ui.consume_key(chord);
        }
        if on != *self.value {
            *self.value = on;
            ui.mark_changed();
            ui.invalidate();
            if let Some(msg) = self.on_change.take() {
                ui.send(msg);
            }
        }
        let toggle = ui.theme().motion.resolve(MotionToken::Toggle);
        let state = ui.node_state(node);
        if !dragging {
            state.value.animate_to(f32::from(u8::from(on)), toggle);
        }
        let pos = state.value.value();
        let lift = ui
            .with_parent(node, |ui| ui.animated("lift", if held { 1.0 } else { 0.0 }, MotionToken::KnobLift));
        let look = interaction(ui, node);

        // Track: off, then the on colour cross-faded in, then the pressed overlay.
        let t = pos.clamp(0.0, 1.0);
        let smooth = t * t * (3.0 - 2.0 * t);
        let on_color = if ui.window_active() { ColorRole::Accent } else { ColorRole::TertiaryLabel };
        ui.paint(node, PaintOp::Fill { color: ColorRole::SwitchOff.into(), inset: 0.0 });
        if smooth > 0.0 {
            ui.paint(node, PaintOp::Fill { color: Ink::from(on_color).opacity(smooth), inset: 0.0 });
        }
        // While the knob is the clear lens the track keeps its colour: the lens shows it, and
        // a dimmed track read as a dull, different colour inside and around the lens.
        let lens = knob_level(ui, node).is_some() && ui.theme().liquid();
        let lens_share = if lens { lift.clamp(0.0, 1.0) } else { 0.0 };
        let press = look.press.clamp(0.0, 1.0) * (1.0 - lens_share);
        if press > 0.0 {
            ui.paint(
                node,
                PaintOp::Fill { color: Ink::from(ColorRole::QuaternaryLabel).opacity(press), inset: 0.0 },
            );
        }

        let [w, h] = knob_size(ui, &tokens, size, lift);
        // The grown lens leans toward the end the knob rests at (none half way, none when it
        // does not grow).
        let grows = ui.theme().motion.scale(tokens.press_scale_x) > 1.0;
        let lean = if grows { (2.0 * t - 1.0) * tokens.press_lean * size.knob_width * lift } else { 0.0 };
        let cx = margin + pos * travel + 0.5 * size.knob_width + lean;
        let knob = Knob {
            left: LengthPercentageAuto::length(cx - 0.5 * w),
            margin_left: 0.0,
            top: 0.5 * (size.height - h),
            size: [w, h],
            corner: Corner::Capsule,
            lift,
            darken: 0.0,
            shadows: [tokens.contact_shadow, tokens.ambient_shadow],
        };
        knob.build(ui, node);
    }
}

/// The knob of a switch of `size` (and the slider's, which is the regular one), grown by `lift`
/// (0 = rest, 1 = held: `controls.switch.press_scale_x/_y`, none under Reduce Motion).
pub(crate) fn knob_size<M>(
    ui: &Ui<M>,
    tokens: &axion_config::Switch,
    size: SwitchSize,
    lift: f32,
) -> [f32; 2] {
    let motion = &ui.theme().motion;
    let scale_x = 1.0 + (motion.scale(tokens.press_scale_x) - 1.0) * lift;
    let scale_y = 1.0 + (motion.scale(tokens.press_scale_y) - 1.0) * lift;
    [size.knob_width * scale_x, size.knob_height * scale_y]
}

/// Where a released drag leaves a switch that was `on`, with the knob at `pos` (0 = off end,
/// 1 = on end): it flips once the knob has come `flip` (a share of the travel) or more of the
/// way from the side it started on, else it springs back.
pub(crate) fn released_on(on: bool, pos: f32, flip: f32) -> bool {
    if on { pos > 1.0 - flip } else { pos >= flip }
}

// Slots of the switch's and the slider's widget state.
/// The knob position when the press began.
pub(crate) const DRAG_FROM: usize = 0;
/// 1 while a drag moves the knob.
pub(crate) const DRAGGING: usize = 1;

/// Whether the primary button is held on `key` (inside it or not).
pub(crate) fn held<M>(ui: &Ui<M>, key: KeyId) -> bool {
    ui.input.press.is_some_and(|p| p.key == key)
}

/// The name of a named key pressed without modifiers (`Left`, `Home`, …).
pub(crate) fn plain_key(chord: &Chord) -> Option<&str> {
    match &chord.key {
        Key::Named(name) if chord.modifiers == axion_config::Modifiers::default() => Some(name),
        _ => None,
    }
}

/// The glass level a knob inside `node` can use: one above every glass around it, if any is
/// left (a knob is never glass inside glass of its level).
pub(crate) fn knob_level<M>(ui: &Ui<M>, node: NodeId) -> Option<u8> {
    let mut above = 0;
    let mut index = node.0;
    while index != NIL {
        let n = ui.arena.node(index);
        if let Some(glass) = n.glass {
            above = above.max(glass.level);
        }
        // A card drawn in a glass layer (a modal panel): the knob's glass goes above it.
        if let Some(layer) = n.layer {
            above = above.max(layer.index().min(usize::from(MAX_GLASS_LEVEL)) as u8);
        }
        index = n.parent;
    }
    (above < MAX_GLASS_LEVEL).then_some(above + 1)
}

/// The hairline rim of a raised white thumb (knob or segmented selection) in the light scheme.
pub(crate) fn paint_rim<M>(ui: &mut Ui<M>, node: NodeId) {
    let t = ui.theme();
    let tokens = &t.theme.controls.switch;
    if t.theme.scheme == axion_config::Scheme::Light && tokens.knob_rim_opacity > 0.0 {
        let (width, opacity) = (tokens.knob_rim_width, tokens.knob_rim_opacity);
        ui.paint(
            node,
            PaintOp::Stroke { color: Ink::Rgba([0.0, 0.0, 0.0, opacity]), width, inset: 0.5 * width },
        );
    }
}

/// A knob: a solid white capsule with its shadows, which turns into the clear thumb lens by
/// `lift` (frosted glass under Reduce Transparency).
pub(crate) struct Knob {
    /// Left edge inside the parent (absolute position), plus a margin (pt).
    pub left: LengthPercentageAuto,
    pub margin_left: f32,
    pub top: f32,
    pub size: [f32; 2],
    pub corner: Corner,
    /// 0 = solid knob, 1 = the clear lens (may overshoot).
    pub lift: f32,
    /// Black over the white knob (pressed in Flat mode).
    pub darken: f32,
    pub shadows: [Shadow; 2],
}

impl Knob {
    /// Adds the knob (key `knob`) and, while lifted, its lens (key `knob-glass`) under `parent`.
    pub fn build<M>(self, ui: &mut Ui<M>, parent: NodeId) {
        let level = knob_level(ui, parent).filter(|_| ui.theme().liquid());
        let frosted = ui.theme().theme.reduce_transparency;
        let glass = level.map_or(0.0, |_| self.lift.clamp(0.0, 1.0));
        // Opaque, so the track never shows through (the dark knob is white at 85 %): the knob
        // colour over the window background.
        let [r, g, b, a] = rgba(ui.theme().theme.colors.switch_knob);
        let under = rgba(ui.theme().theme.colors.window_background);
        let knob_color =
            [r * a + under[0] * (1.0 - a), g * a + under[1] * (1.0 - a), b * a + under[2] * (1.0 - a), 1.0];
        ui.with_parent(parent, |ui| {
            let knob = self.place(ui, &"knob");
            ui.node_mut(knob).opacity = 1.0 - glass;
            for shadow in self.shadows.into_iter().filter(|s| s.opacity > 0.0) {
                let color = Ink::Rgba([0.0, 0.0, 0.0, shadow.opacity]);
                ui.paint(knob, PaintOp::Shadow { offset_y: shadow.offset_y, blur: shadow.blur, color });
            }
            ui.paint(knob, PaintOp::Fill { color: Ink::Rgba(knob_color), inset: 0.0 });
            paint_rim(ui, knob);
            if self.darken > 0.0 {
                ui.paint(knob, PaintOp::Fill { color: Ink::Rgba([0.0, 0.0, 0.0, self.darken]), inset: 0.0 });
            }
            if let Some(level) = level
                && glass > 0.0
            {
                let lens = self.place(ui, &"knob-glass");
                let mut spec = GlassSpec::new(level);
                // The lens is clear and sharp; Reduce Transparency asks for frosted glass.
                spec.variant =
                    if frosted { axion_glass::Variant::Regular } else { axion_glass::Variant::Lens };
                let n = ui.node_mut(lens);
                n.glass = Some(spec);
                n.opacity = glass;
            }
        });
    }

    fn place<M>(&self, ui: &mut Ui<M>, key: &impl IntoKey) -> NodeId {
        let node = ui.add_node(key);
        ui.node_mut(node).corner = self.corner;
        let style = ui.style_mut(node);
        style.position = Position::Absolute;
        style.inset.left = self.left;
        style.inset.top = LengthPercentageAuto::length(self.top);
        style.margin.left = LengthPercentageAuto::length(self.margin_left);
        style.size.width = Dimension::length(self.size[0]);
        style.size.height = Dimension::length(self.size[1]);
        node
    }
}

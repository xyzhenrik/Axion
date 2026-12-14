//! Check boxes, plus the box that check boxes and radio buttons share.
//!
//! ```ignore
//! ui.checkbox("block", &mut shields.block_ads, "Block ads");
//! ui.checkbox("all", &mut all, "Select all").mixed(some_but_not_all);
//! ```
//!
//! A 14 pt rounded box (`controls.checkbox`) with a label beside it; the box and the label both
//! toggle it, the box takes keyboard focus (Space or Enter toggles). Unchecked it is the control
//! background with a hairline; checked it fills with the accent (grey in an inactive window) and
//! shows a check mark, or a dash when [`Builder::mixed`]. The change springs with
//! `motion.toggle`.

use axion_anim::MotionToken;
use axion_icons::{Icon, Weight};
use taffy::{AlignItems, Dimension, FlexDirection, LengthPercentage};

use crate::controls::common::center;
use crate::key::{IntoKey, KeyId};
use crate::node::{Corner, Ink, NodeId, PaintOp, Role, Sense};
use crate::response::{Builder, Response, Widget};
use crate::theme::{ColorRole, TextRole};
use crate::ui::Ui;

/// A check box bound to a `bool` (see [`Ui::checkbox`]).
pub struct Checkbox<'a, M> {
    value: &'a mut bool,
    label: (u32, u32),
    mixed: bool,
    on_change: Option<M>,
}

impl<M> Ui<M> {
    /// A check box with `label` beside it (empty: none) that flips `value`.
    pub fn checkbox<'a>(
        &mut self,
        key: impl IntoKey,
        value: &'a mut bool,
        label: &str,
    ) -> Builder<'_, M, Checkbox<'a, M>> {
        let node = toggle_row(self, &key);
        let label = self.push_text(label);
        Builder::new(self, node, Checkbox { value, label, mixed: false, on_change: None })
    }
}

impl<M> Builder<'_, M, Checkbox<'_, M>> {
    /// Shows a dash: some of what it stands for is on (a click turns it on).
    pub fn mixed(mut self, mixed: bool) -> Self {
        self.widget_mut().mixed = mixed;
        self
    }

    /// Pushes `msg` when the user flips it.
    pub fn on_change(mut self, msg: M) -> Self {
        self.widget_mut().on_change = Some(msg);
        self
    }
}

impl<M> Widget<M> for Checkbox<'_, M> {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, response: &mut Response) {
        let shown = self.mixed || *self.value;
        let glyph = if self.mixed { Icon::Minus } else { Icon::Check };
        let toggled = toggle_box(ui, node, response, BoxShape::Check(glyph), shown, self.label);
        if toggled {
            *self.value = self.mixed || !*self.value;
            ui.mark_changed();
            ui.invalidate();
            if let Some(msg) = self.on_change.take() {
                ui.send(msg);
            }
        }
    }
}

/// The outer node of a check box or radio button: a row that takes clicks (on the label too).
pub(crate) fn toggle_row<M>(ui: &mut Ui<M>, key: &impl IntoKey) -> NodeId {
    let node = ui.add_node(key);
    let gap = LengthPercentage::length(ui.theme().theme.controls.checkbox.label_gap);
    let n = ui.node_mut(node);
    n.sense |= Sense::CLICK;
    n.role = Role::Toggle;
    // Its box is what assistive technologies see.
    n.a11y.transparent = true;
    let style = ui.style_mut(node);
    style.flex_direction = FlexDirection::Row;
    style.align_items = AlignItems::CENTER;
    style.gap = taffy::Size { width: gap, height: gap };
    node
}

/// What the box shows when on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum BoxShape {
    /// A rounded box with this glyph (check mark or dash).
    Check(Icon),
    /// A circle with a dot.
    Radio,
}

/// Builds the box (key `box`, focusable) and the label under `row` and paints them for `on`.
/// Returns whether the box or the label was clicked (or the box activated).
pub(crate) fn toggle_box<M>(
    ui: &mut Ui<M>,
    row: NodeId,
    response: &Response,
    shape: BoxShape,
    on: bool,
    label: (u32, u32),
) -> bool {
    let tokens = ui.theme().theme.controls.checkbox.clone();
    let box_key: KeyId = ui.node_key(row).child(&"box");
    let box_events = ui.take_events(box_key);
    let enabled = ui.node(row).enabled;
    let clicked = enabled && (response.clicked() || box_events.clicks > 0);

    let amount = ui.with_parent(row, |ui| ui.animated("on", if on { 1.0 } else { 0.0 }, MotionToken::Toggle));
    let on_color = if ui.window_active() { ColorRole::Accent } else { ColorRole::TertiaryLabel };
    ui.with_parent(row, |ui| {
        let node = ui.add_node(&"box");
        let n = ui.node_mut(node);
        n.sense |= Sense::CLICK | Sense::FOCUS;
        // The box is the control for assistive technologies, named by the row's label.
        n.role = match shape {
            BoxShape::Check(_) => Role::CheckBox,
            BoxShape::Radio => Role::Radio,
        };
        n.a11y.toggled = Some(on);
        if label.1 > label.0 {
            n.a11y.name = Some(label);
        }
        n.corner = match shape {
            BoxShape::Check(_) => Corner::Radius(tokens.radius),
            BoxShape::Radio => Corner::Circle,
        };
        n.enabled = enabled;
        let style = ui.style_mut(node);
        style.size.width = Dimension::length(tokens.size);
        style.size.height = Dimension::length(tokens.size);
        style.flex_shrink = 0.0;
        center(ui, node);

        let fade = amount.clamp(0.0, 1.0);
        let shadow = Ink::Rgba([0.0, 0.0, 0.0, tokens.shadow.opacity]);
        ui.paint(
            node,
            PaintOp::Shadow { offset_y: tokens.shadow.offset_y, blur: tokens.shadow.blur, color: shadow },
        );
        ui.paint(node, PaintOp::Fill { color: ColorRole::ContentBackground.into(), inset: 0.0 });
        ui.paint(node, PaintOp::Fill { color: ColorRole::Fill3.into(), inset: 0.0 });
        ui.paint(
            node,
            PaintOp::Stroke {
                color: Ink::from(ColorRole::Separator).opacity(1.0 - fade),
                width: tokens.border_width,
                inset: 0.5 * tokens.border_width,
            },
        );
        if fade > 0.0 {
            ui.paint(node, PaintOp::Fill { color: Ink::from(on_color).opacity(fade), inset: 0.0 });
        }
        if fade > 0.0 {
            let mark = Ink::from(ColorRole::OnAccent).opacity(fade);
            match shape {
                BoxShape::Check(icon) => {
                    let size = tokens.size * tokens.glyph_share;
                    ui.paint(node, PaintOp::Icon { icon, weight: Weight::Bold, size, color: mark });
                }
                BoxShape::Radio => {
                    // The dot grows in with the spring (it may overshoot a little).
                    let d = tokens.size * tokens.dot_share * amount.max(0.0);
                    ui.with_parent(node, |ui| {
                        let dot = ui.add_node(&"dot");
                        ui.node_mut(dot).corner = Corner::Circle;
                        let style = ui.style_mut(dot);
                        style.size.width = Dimension::length(d);
                        style.size.height = Dimension::length(d);
                        style.flex_shrink = 0.0;
                        ui.paint(dot, PaintOp::Fill { color: mark, inset: 0.0 });
                    });
                }
            }
        }
    });
    if label.1 > label.0 {
        ui.with_parent(row, |ui| {
            let node = ui.add_node(&"label");
            let text = ui.arena.text(label.0, label.1);
            let mut hash = crate::key::KeyHasher::default_hasher();
            hash.bytes(text.as_bytes());
            let n = ui.node_mut(node);
            n.measure = crate::node::Measure::Text {
                start: label.0,
                end: label.1,
                role: TextRole::Body,
                emphasized: false,
                hash: hash.value(),
            };
            n.role = Role::Label;
            // The box's name already.
            n.a11y.hidden = true;
            ui.paint(
                node,
                PaintOp::Text {
                    start: label.0,
                    end: label.1,
                    role: TextRole::Body,
                    emphasized: false,
                    color: ColorRole::Label.into(),
                    align: crate::node::TextAlign::Start,
                },
            );
        });
    }
    clicked
}

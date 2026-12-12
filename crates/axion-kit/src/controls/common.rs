//! What controls share. Most of it is built into the kit already:
//!
//! - **Hover, press, focus:** [`interaction`] reads the springs of a node (in `Widget::finish`).
//! - **Focus ring:** drawn by the kit for any `.focusable()` (or `.on_click`) node with keyboard
//!   focus. Never draw one yourself.
//! - **Hover:** the shine ([`shine`]): a soft light under the pointer, on the glass or (off
//!   glass, Flat mode) a radial highlight in the label colour. No filled wash, nothing extra
//!   while pressed.
//! - **Click bounce:** `.bounce()` on the builder (off unless `controls.buttons.click_bounce`).
//! - **Disabled:** `.enabled(false)` dims and takes the input away.
//! - **Text colour on glass:** paint with a [`ColorRole`] ([`Ink`]), never with
//!   `theme.color(role)`: the role is resolved against the face of the glass it lands on, which
//!   may differ from the appearance. Content must be a *child* of the glass node to follow it.
//!   [`Ink::Rgba`] is for colours that never adapt (traffic lights, swatches).
//!
//! [`ColorRole`]: crate::ColorRole

use axion_glass::Rect;
use taffy::{AlignItems, JustifyContent};

use crate::node::{Ink, NodeId, Shine};
use crate::theme::ColorRole;
use crate::ui::Ui;

/// The animated interaction amounts of a node.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Interaction {
    /// 0–1, fading (`motion.hover`).
    pub hover: f32,
    /// 0–1, springing (`motion.press`, may overshoot).
    pub press: f32,
    /// 0–1, keyboard focus.
    pub focus: f32,
    /// The pointer is over it now.
    pub hovered: bool,
    /// Held down with the pointer inside.
    pub pressed: bool,
    /// Last frame's rect (pt): drag positions, anchoring.
    pub rect: Rect,
}

/// The interaction state of `node`.
pub fn interaction<M>(ui: &mut Ui<M>, node: NodeId) -> Interaction {
    let s = ui.node_state(node);
    Interaction {
        hover: s.hover(),
        press: s.press(),
        focus: s.focus(),
        hovered: s.is_hovered(),
        pressed: s.is_pressed(),
        rect: s.rect(),
    }
}

/// Centres a node's children both ways.
pub fn center<M>(ui: &mut Ui<M>, node: NodeId) {
    let style = ui.style_mut(node);
    style.align_items = AlignItems::CENTER;
    style.justify_content = JustifyContent::CENTER;
}

/// The hover feedback of an untinted glass button: the glass lights up around the pointer
/// (`controls.hover_shine`; the ordinary fill, `controls.hover_fill`, in Flat mode). Call after `.glass(..)`.
pub fn glass_feedback<M>(ui: &mut Ui<M>, node: NodeId, _state: Interaction) {
    shine(ui, node, Shine::Own);
}

/// The colour of a prominent (accent or destructive) surface: lighter while hovered (and pressed) (`controls.buttons`).
pub fn prominent_color<M>(ui: &Ui<M>, role: ColorRole, state: Interaction) -> Ink {
    let theme = ui.theme();
    let buttons = &theme.theme.controls.buttons;
    let [r, g, b, a] = theme.color(role);
    let lighter = mix([r, g, b, a], [1.0, 1.0, 1.0, a], buttons.prominent_hover_lighten * state.hover);
    Ink::Rgba(lighter)
}

/// Makes a glass node prominent: tinted with [`prominent_color`] (Flat mode fills with it). Put
/// `ColorRole::OnAccent` content on it. Call after `.glass(..)`.
pub fn prominent_glass<M>(ui: &mut Ui<M>, node: NodeId, role: ColorRole, state: Interaction) {
    let color = prominent_color(ui, role, state);
    if let Some(glass) = &mut ui.node_mut(node).glass {
        glass.tint = Some((color, 1.0));
    }
    shine(ui, node, Shine::Own);
}

/// Gives `node` the hover shine (see [`Shine`]): the glass it is (`Own`) or lies on
/// (`Container`) lights up around the pointer; a node without glass (and everything in Flat
/// mode) gets the ordinary hover instead, a soft label-colour fill in its shape
/// (`controls.hover_fill`). A press keeps it as it is.
pub fn shine<M>(ui: &mut Ui<M>, node: NodeId, mode: Shine) {
    ui.node_mut(node).shine = Some(mode);
}

/// Linear mix of two straight sRGB colours.
pub fn mix(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

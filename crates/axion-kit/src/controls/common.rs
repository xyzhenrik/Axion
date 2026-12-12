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

/// Makes `node` a split container (see `Builder::splits`): each child splits off the child
/// before it (the first off the one after it) when it appears after the container did.
pub(crate) fn split_children<M>(ui: &mut Ui<M>, node: NodeId) {
    ui.node_mut(node).split = true;
    let fresh = ui.node_state(node).is_new();
    let mut cells = Vec::new();
    let mut c = ui.arena.node(node.0).first_child;
    while c != crate::node::NIL {
        cells.push(c);
        c = ui.arena.node(c).next_sibling;
    }
    for (i, &cell) in cells.iter().enumerate() {
        let neighbour = if i > 0 { cells.get(i - 1) } else { cells.get(1) };
        let transition = match neighbour {
            Some(&n) if !fresh => crate::Transition::Split { from: ui.arena.node(n).key },
            _ => crate::Transition::None,
        };
        // A cell with a transition of its own keeps it.
        if ui.arena.node(cell).transition == crate::Transition::None {
            ui.set_transition(NodeId(cell), transition);
        }
    }
}

/// A button whose glyph changes in place (reload ↔ stop, play ↔ pause, a toolbar button
/// whose symbol follows a state): while the key stays, a new glyph does not just replace the
/// old one. The button swells briefly (`motion.swap_swell`, ≈ 1.1×) and settles back where it
/// is, and the glyph cross-swaps: the old one shrinks toward `motion.swap_glyph_from` and fades
/// out while the new one grows from there and fades in (`motion.swap`). Reduce Motion: the
/// glyph changes at once.
///
/// Paints the glyph on `glyph` (a box centred in the button) and sets the swell on `button`.
pub(crate) fn swap_glyph<M>(
    ui: &mut Ui<M>,
    button: NodeId,
    glyph: NodeId,
    icon: axion_icons::Icon,
    weight: axion_icons::Weight,
    size: f32,
    ink: Ink,
) {
    let motion = ui.motion(crate::MotionToken::Swap);
    let tokens = &ui.theme().theme.motion;
    let (swell, from) = (tokens.swap_swell, tokens.swap_glyph_from);
    let state = ui.node_state(button);
    if let Some(old) = state.icon.filter(|&old| old != icon) {
        state.icon_was = Some(old);
        state.swap.set(0.0);
        state.swap.animate_to(1.0, motion);
    }
    state.icon = Some(icon);
    let t = state.swap.value();
    let was = state.icon_was.filter(|_| t < 1.0);
    let Some(old) = was else {
        ui.paint(glyph, crate::node::PaintOp::Icon { icon, weight, size, color: ink });
        return;
    };
    ui.mark_animating();
    let t = t.clamp(0.0, 1.0);
    ui.node_mut(button).swell = 1.0 + (swell - 1.0) * (std::f32::consts::PI * t).sin();
    let out = 1.0 - t;
    ui.paint(
        glyph,
        crate::node::PaintOp::Icon {
            icon: old,
            weight,
            size: size * (from + (1.0 - from) * out),
            color: ink.opacity(out),
        },
    );
    ui.paint(
        glyph,
        crate::node::PaintOp::Icon {
            icon,
            weight,
            size: size * (from + (1.0 - from) * t),
            color: ink.opacity(t),
        },
    );
}

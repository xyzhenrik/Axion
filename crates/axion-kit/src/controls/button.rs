//! Buttons (spec §3.1, §3.14): push buttons in five sizes, glass, prominent, destructive,
//! icon-only, borderless, link and help buttons. (WP-C1)
//!
//! # Usage
//!
//! ```ignore
//! ui.button("ok").label("OK").on_click(Msg::Ok);                          // push, medium
//! ui.button("save").label("Save").default_button().on_click(Msg::Save);    // accent; Return clicks it
//! ui.button("go").label("Continue").size(ControlSize::Large).prominent();  // accent capsule
//! ui.button("delete").label("Delete").destructive();                      // red text
//! ui.button("erase").label("Erase").destructive().prominent();            // red fill
//! ui.button("share").icon(Icon::Share).label("Share").glass(Level::CHROME); // glass bezel
//! ui.button("gear").icon(Icon::Gear);                                      // square icon button
//! ui.button("more").icon(Icon::DotsThree).borderless();                   // no bezel until hovered
//! ui.button("off").label("Disabled").enabled(false);
//! if ui.button("again").label("Try Again").clicked() { retry(); }
//! ui.link("learn", "Learn more…").on_click(Msg::Help);                     // accent text
//! ui.help_button("help").on_click(Msg::Help);                              // the round "?"
//! ```
//!
//! - **Sizes:** `.size(ControlSize::Mini | Small | Medium | Large | ExtraLarge)` (default
//!   medium). Mini to medium are rounded rectangles, large and extra large capsules; icon-only
//!   buttons are square (circles in the capsule sizes).
//! - **Looks:** push (a grey fill), `.prominent()` (accent), `.destructive()`, `.borderless()`,
//!   or glass with the usual `.glass(Level::CHROME)`. They combine:
//!   `.glass(..).prominent()` is tinted accent glass.
//! - Hover is the shine (`controls.hover_shine`): glass lights up around the pointer, other
//!   buttons get a soft highlight in the label colour; pressing adds nothing. Focus ring,
//!   disabled dimming and the click bounce of glass (`controls.buttons.click_bounce`) are
//!   built in.

use axion_anim::{Motion, MotionToken};
use axion_icons::{Icon, Weight};
use taffy::{AlignItems, Dimension, FlexDirection, JustifyContent, LengthPercentage, LengthPercentageAuto};

use crate::controls::common::{glass_feedback, interaction, prominent_color, prominent_glass, shine};
use crate::key::{IntoKey, KeyHasher};
use crate::node::{Corner, Ink, Measure, NodeId, PaintOp, Role, Sense, Shine, TextAlign};
use crate::response::{Builder, Label, Response, Widget};
use crate::theme::{ColorRole, ControlSize, TextRole};
use crate::ui::{CursorShape, Ui};

/// The text of a help button.
const HELP_GLYPH: &str = "?";

/// A push, glass, prominent, destructive, icon-only or borderless button (see the module docs).
#[derive(Debug, Default)]
pub struct Button {
    label: Option<(u32, u32)>,
    icon: Option<Icon>,
    size: Option<ControlSize>,
    prominent: bool,
    destructive: bool,
    borderless: bool,
    default_button: bool,
    help: bool,
}

/// The text style of a control size (spec §3.1/§3.11: mini 10, small 11, medium and large 13,
/// extra large 15).
pub fn size_text_role(size: ControlSize) -> TextRole {
    match size {
        ControlSize::Mini => TextRole::Footnote,
        ControlSize::Small => TextRole::Subheadline,
        ControlSize::Medium | ControlSize::Large => TextRole::Body,
        ControlSize::ExtraLarge => TextRole::Title3,
    }
}

/// Whether a control size is drawn as a capsule (large and extra large).
pub fn is_capsule(size: ControlSize) -> bool {
    matches!(size, ControlSize::Large | ControlSize::ExtraLarge)
}

const SIZES: [ControlSize; 5] =
    [ControlSize::Mini, ControlSize::Small, ControlSize::Medium, ControlSize::Large, ControlSize::ExtraLarge];

impl<M> Ui<M> {
    /// A button; see the module docs of [`crate::controls::button`].
    pub fn button(&mut self, key: impl IntoKey) -> Builder<'_, M, Button> {
        let node = self.add_node(&key);
        let n = self.node_mut(node);
        n.sense |= Sense::CLICK | Sense::FOCUS;
        n.role = Role::Button;
        Builder::new(self, node, Button::default())
    }

    /// The round help button with a question mark (push bezel).
    pub fn help_button(&mut self, key: impl IntoKey) -> Builder<'_, M, Button> {
        let mut b = self.button(key);
        b.widget_mut().help = true;
        b
    }

    /// A text link in the accent colour (pointer cursor; dims while pressed).
    pub fn link(&mut self, key: impl IntoKey, text: &str) -> Builder<'_, M, Link> {
        let node = self.add_node(&key);
        let text = self.push_text(text);
        let n = self.node_mut(node);
        n.sense |= Sense::CLICK | Sense::FOCUS;
        n.role = Role::Button;
        Builder::new(self, node, Link { text, role: TextRole::Body })
    }
}

impl<M> Builder<'_, M, Button> {
    /// The button's text.
    pub fn label(mut self, text: &str) -> Self {
        let text = self.ui().push_text(text);
        self.widget_mut().label = Some(text);
        self
    }

    /// An icon (before the text, or alone: then the button is square or round).
    pub fn icon(mut self, icon: Icon) -> Self {
        self.widget_mut().icon = Some(icon);
        self
    }

    /// The primary action: tinted with the accent (on glass: accent glass).
    pub fn prominent(mut self) -> Self {
        self.widget_mut().prominent = true;
        self
    }

    /// A destructive action: red text, or a red fill with [`Self::prominent`].
    pub fn destructive(mut self) -> Self {
        self.widget_mut().destructive = true;
        self
    }

    /// No bezel: only the hover shine shows (icon buttons in panels).
    pub fn borderless(mut self) -> Self {
        self.widget_mut().borderless = true;
        self
    }

    /// The default button of a dialog: prominent, and Return clicks it (when no other widget
    /// used the key).
    pub fn default_button(mut self) -> Self {
        let w = self.widget_mut();
        w.prominent = true;
        w.default_button = true;
        self
    }
}

impl Button {
    /// The size set with `.size(..)` (it sets the node's height), else medium.
    fn resolve_size<M>(&self, ui: &mut Ui<M>, node: NodeId) -> ControlSize {
        if let Some(size) = self.size {
            return size;
        }
        let height = ui.style_mut(node).size.height;
        SIZES
            .into_iter()
            .find(|&s| height == Dimension::length(ui.theme().size(s).height))
            .unwrap_or_default()
    }
}

impl<M> Widget<M> for Button {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, response: &mut Response) {
        let size = self.resolve_size(ui, node);
        let token = ui.theme().size(size);
        let role = size_text_role(size);
        let text = ui.theme().text_style(role);
        let glass = ui.node(node).glass.is_some();
        let label = match (self.label, self.help) {
            (_, true) => Some(ui.push_text(HELP_GLYPH)),
            (label, false) => label,
        };
        let square = label.is_none() || self.help;

        // Return clicks the default button.
        if self.default_button
            && response.enabled
            && let Some(i) = ui.input.unhandled.iter().position(is_return)
        {
            ui.input.unhandled.remove(i);
            response.events.clicks = response.events.clicks.saturating_add(1);
            response.events.activated = true;
        }

        // Shape and layout: the height of the size; text buttons pad by half their height (the
        // capsule's end cap) and are at least twice as wide as tall.
        let corner = match (square, is_capsule(size)) {
            (true, true) => Corner::Circle,
            _ if self.help => Corner::Circle,
            (false, true) => Corner::Capsule,
            _ => Corner::Radius(token.radius),
        };
        let gap = (0.5 * (token.height - text.leading)).max(0.0);
        let style = ui.style_mut(node);
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::CENTER;
        style.justify_content = JustifyContent::CENTER;
        style.flex_shrink = 0.0;
        style.size.height = Dimension::length(token.height);
        style.gap =
            taffy::Size { width: LengthPercentage::length(gap), height: LengthPercentage::length(gap) };
        if square {
            style.size.width = Dimension::length(token.height);
        } else {
            let pad = LengthPercentage::length(0.5 * token.height);
            style.padding.left = pad;
            style.padding.right = pad;
            if !self.borderless && style.min_size.width == LengthPercentageAuto::auto() {
                style.min_size.width = LengthPercentageAuto::length(2.0 * token.height);
            }
        }
        ui.node_mut(node).corner = corner;

        // The bezel.
        let state = interaction(ui, node);
        let accent = if self.destructive { ColorRole::Destructive } else { ColorRole::Accent };
        let filled = self.prominent;
        let ink: ColorRole = if filled {
            ColorRole::OnAccent
        } else if self.destructive {
            ColorRole::Destructive
        } else {
            ColorRole::Label
        };
        if glass {
            // `.glass(..)` came after the builder read `.bounce()`: bounce here.
            ui.node_mut(node).bounce = true;
            if response.press_began() {
                bounce(ui, node);
            }
            if filled {
                prominent_glass(ui, node, accent, state);
            } else {
                glass_feedback(ui, node, state);
            }
        } else if filled {
            let color = prominent_color(ui, accent, state);
            ui.paint(node, PaintOp::Fill { color, inset: 0.0 });
        } else if self.borderless {
            shine(ui, node, Shine::Own);
        } else {
            ui.paint(node, PaintOp::Fill { color: ColorRole::Fill2.into(), inset: 0.0 });
            shine(ui, node, Shine::Own);
        }

        // Content. A bezel-less text button dims its label while pressed (see `text_press`).
        let dim = if self.borderless && !filled && self.icon.is_none() && !self.help && !glass {
            let press = text_press(ui, node, state.pressed);
            label_opacity(&ui.theme().theme.controls.text_button.clone(), press)
        } else {
            1.0
        };
        let help = self.help;
        let icon = self.icon.filter(|_| !help);
        ui.with_parent(node, |ui| {
            if let Some(icon) = icon {
                let n = ui.add_auto_node("icon");
                let s = ui.style_mut(n);
                s.size =
                    taffy::Size { width: Dimension::length(text.size), height: Dimension::length(text.size) };
                s.flex_shrink = 0.0;
                ui.node_mut(n).role = Role::Image;
                let weight = Weight::Regular;
                ui.paint(n, PaintOp::Icon { icon, weight, size: text.size, color: ink.into() });
            }
            if let Some(text) = label {
                let n = ui.add_auto_node("label");
                let widget =
                    Label { text, role, color: ink, emphasized: help, align: TextAlign::Center, ink: None };
                drop(Builder::new(ui, n, widget));
                ui.node_mut(n).opacity = dim;
            }
        });
    }
}

/// Starts the click swell (`motion.bounce_click`) of a button (which must have `bounce` set to
/// draw it), if `controls.buttons.click_bounce` is on. None under Reduce Motion (the motion is
/// instant there).
pub(crate) fn bounce<M>(ui: &mut Ui<M>, node: NodeId) {
    let peak = ui.theme().motion.bounce_scale - 1.0;
    if ui.theme().theme.controls.buttons.click_bounce
        && let Motion::Spring(spring) = ui.motion(MotionToken::BounceClick)
        && peak > 0.0
    {
        ui.node_state(node).bounce.fling(spring.velocity_for_peak(peak), spring);
        ui.mark_animating();
    }
}

fn is_return(chord: &axion_config::Chord) -> bool {
    let m = chord.modifiers;
    !(m.ctrl || m.shift || m.alt || m.logo)
        && matches!(&chord.key, axion_config::Key::Named(n) if n == "Enter")
}

/// A text link (see [`Ui::link`]).
#[derive(Debug)]
pub struct Link {
    text: (u32, u32),
    role: TextRole,
}

impl<M> Builder<'_, M, Link> {
    /// The text style (default body).
    pub fn text_role(mut self, role: TextRole) -> Self {
        self.widget_mut().role = role;
        self
    }
}

impl<M> Widget<M> for Link {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, _response: &mut Response) {
        let state = interaction(ui, node);
        if state.hovered {
            ui.set_cursor(CursorShape::Pointer);
        }
        let press = text_press(ui, node, state.pressed);
        let t = ui.theme().theme.controls.text_button.clone();
        let (start, end) = self.text;
        let mut hash = KeyHasher::default_hasher();
        hash.bytes(ui.arena.text(start, end).as_bytes());
        hash.bytes(&[self.role as u8]);
        let hash = hash.value();
        // The node reaches `pad` around the label (hit area and fill); the negative margin
        // keeps the label where it was.
        let style = ui.style_mut(node);
        style.padding = taffy::Rect {
            left: LengthPercentage::length(t.pad_x),
            right: LengthPercentage::length(t.pad_x),
            top: LengthPercentage::length(t.pad_y),
            bottom: LengthPercentage::length(t.pad_y),
        };
        style.margin = taffy::Rect {
            left: LengthPercentageAuto::length(-t.pad_x),
            right: LengthPercentageAuto::length(-t.pad_x),
            top: LengthPercentageAuto::length(-t.pad_y),
            bottom: LengthPercentageAuto::length(-t.pad_y),
        };
        ui.node_mut(node).corner = Corner::Radius(t.radius);
        // The flat hover fill, stronger while pressed. Never a glass shine.
        let hover = state.hover.clamp(0.0, 1.0);
        let amount = hover.max(press) * (1.0 + (t.press_fill - 1.0) * press);
        if amount > 0.0 {
            let tokens = &ui.theme().theme.controls.hover_fill;
            let opacity = match ui.theme().theme.scheme {
                axion_config::Scheme::Dark => tokens.opacity_dark,
                _ => tokens.opacity_light,
            };
            let ink = Ink::from(ColorRole::Label).opacity(opacity * amount);
            ui.paint(node, PaintOp::Fill { color: ink, inset: 0.0 });
        }
        ui.with_parent(node, |ui| {
            let n = ui.add_auto_node("text");
            ui.node_mut(n).measure = Measure::Text { start, end, role: self.role, emphasized: false, hash };
            let ink = Ink::from(ColorRole::Accent).opacity(label_opacity(&t, press));
            let op = PaintOp::Text {
                start,
                end,
                role: self.role,
                emphasized: false,
                color: ink,
                align: TextAlign::Start,
            };
            ui.paint(n, op);
        });
    }
}

/// The press amount of a text button (0-1): quick in, a short pulse (`controls.text_button`)
/// back out on release.
pub(crate) fn text_press<M>(ui: &mut Ui<M>, node: NodeId, pressed: bool) -> f32 {
    let t = ui.theme().theme.controls.text_button.clone();
    let motion = Motion::linear(if pressed { t.press_in } else { t.release });
    ui.with_parent(node, |ui| ui.animated_with("#press", if pressed { 1.0 } else { 0.0 }, motion))
        .clamp(0.0, 1.0)
}

/// Label opacity at a press amount.
pub(crate) fn label_opacity(t: &axion_config::TextButton, press: f32) -> f32 {
    1.0 - (1.0 - t.press_opacity) * press
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Scheme};

    use super::*;
    use crate::draw::{Level, Prim};
    use crate::input::{InputEvent, PointerButton};
    use crate::theme::KitTheme;
    use crate::ui::FrameInfo;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Msg {
        Ok,
        Save,
    }

    fn info(time: f32) -> FrameInfo {
        FrameInfo { viewport: [600.0, 400.0], scale: 1.0, time }
    }

    fn ui(scheme: Scheme) -> Ui<Msg> {
        Ui::new(KitTheme::from_config(&Config::default(), scheme))
    }

    fn key(path: &str) -> crate::KeyId {
        Ui::<Msg>::key_for(path)
    }

    #[test]
    fn sizes_follow_the_tokens() {
        let mut ui = ui(Scheme::Light);
        let screen = |ui: &mut Ui<Msg>| {
            ui.row("row", |ui| {
                for (name, size) in [
                    ("mini", ControlSize::Mini),
                    ("large", ControlSize::Large),
                    ("xl", ControlSize::ExtraLarge),
                ] {
                    ui.button(name).label("Button").size(size);
                }
                ui.button("medium").label("Button");
                ui.button("icon").icon(Icon::Gear).size(ControlSize::Large);
            });
        };
        ui.frame(info(0.0), screen);
        ui.frame(info(0.1), screen);
        let h = |p: &str| ui.rect_of(key(p)).map(|r| (r.w, r.h)).expect("rect");
        assert_eq!(h("row/mini").1, 16.0);
        assert_eq!(h("row/medium").1, 24.0);
        assert_eq!(h("row/large").1, 28.0);
        assert_eq!(h("row/xl").1, 36.0);
        assert_eq!(h("row/icon"), (28.0, 28.0), "icon-only buttons are round");
        assert!(h("row/medium").0 >= 48.0, "at least twice as wide as tall");
    }

    fn fills(ui: &Ui<Msg>) -> Vec<[f32; 4]> {
        ui.draw_list()
            .prims()
            .filter_map(|p| match p {
                Prim::Rect { color, .. } => Some(*color),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn prominent_lightens_on_hover_and_keeps_it_on_press() {
        let mut ui = ui(Scheme::Light);
        let screen = |ui: &mut Ui<Msg>| {
            ui.button("save").label("Save").prominent().on_click(Msg::Save);
        };
        ui.frame(info(0.0), screen);
        let rest = fills(&ui)[0];
        ui.push_input(InputEvent::PointerMoved([10.0, 10.0]));
        ui.frame(info(0.1), screen);
        ui.frame(info(1.0), screen);
        let hover = fills(&ui)[0];
        assert!(hover[0] > rest[0] && hover[2] >= rest[2], "{rest:?} {hover:?}");
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.frame(info(1.1), screen);
        ui.frame(info(1.4), screen);
        let pressed = fills(&ui)[0];
        assert!((pressed[2] - hover[2]).abs() < 1e-2, "{hover:?} {pressed:?}");
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        ui.frame(info(1.45), screen);
        assert_eq!(ui.drain_messages().collect::<Vec<_>>(), [Msg::Save]);
    }

    /// The flat hover fill: a rect in the label colour, its alpha (drawn under the bezel).
    fn hover_fill(ui: &Ui<Msg>) -> Option<f32> {
        let fills: Vec<_> = ui
            .draw_list()
            .prims()
            .filter_map(|p| match p {
                Prim::Rect { color, .. } => Some(color[3]),
                _ => None,
            })
            .collect();
        (fills.len() > 1).then(|| fills[0])
    }

    /// The glass shine (a soft shadow spot) must never show on a flat control.
    fn shine_spot(ui: &Ui<Msg>) -> bool {
        ui.draw_list().prims().any(|p| matches!(p, Prim::Shadow { offset_y, .. } if *offset_y == 0.0))
    }

    #[test]
    fn flat_push_buttons_fill_on_hover_without_a_shine() {
        for (scheme, dark) in [(Scheme::Light, false), (Scheme::Dark, true)] {
            let mut ui = ui(scheme);
            let screen = |ui: &mut Ui<Msg>| {
                ui.button("ok").label("OK").on_click(Msg::Ok);
            };
            ui.frame(info(0.0), screen);
            assert_eq!(fills(&ui).len(), 1, "the bezel alone");
            assert!(hover_fill(&ui).is_none(), "no fill at rest");
            ui.push_input(InputEvent::PointerMoved([10.0, 10.0]));
            ui.frame(info(0.1), screen);
            ui.frame(info(1.0), screen);
            assert!(!shine_spot(&ui), "no shine on a flat control");
            let alpha = hover_fill(&ui).expect("fill");
            let t = &ui.theme().theme.controls.hover_fill;
            let label = ui.theme().color(ColorRole::Label)[3];
            let opacity = if dark { t.opacity_dark } else { t.opacity_light };
            assert!((alpha - opacity * label).abs() < 1e-3, "{alpha} vs {opacity} * {label} dark={dark}");

            // A press changes nothing.
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
            ui.frame(info(1.1), screen);
            ui.frame(info(3.0), screen);
            assert_eq!(hover_fill(&ui), Some(alpha), "the fill stays as it is");
            assert_eq!(fills(&ui).len(), 2, "no press wash");

            // Leaving fades it out.
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
            ui.push_input(InputEvent::PointerMoved([300.0, 300.0]));
            ui.frame(info(3.1), screen);
            ui.frame(info(5.0), screen);
            assert!(hover_fill(&ui).is_none(), "faded out");
        }
    }

    #[test]
    fn glass_buttons_shine_on_hover_and_swell_when_pressed() {
        let mut ui = ui(Scheme::Light);
        let screen = |ui: &mut Ui<Msg>| {
            ui.row("r", |ui| {
                ui.button("g")
                    .label("Glass")
                    .size(ControlSize::ExtraLarge)
                    .glass(Level::CHROME)
                    .on_click(Msg::Ok);
            });
        };
        ui.frame(info(0.0), screen);
        ui.push_input(InputEvent::PointerMoved([20.0, 18.0]));
        ui.frame(info(0.1), screen);
        ui.frame(info(1.0), screen);
        let shape = ui.draw_list().layer(Level::CHROME).glass.shapes[0];
        assert!(shape.tint.is_none(), "no hover tint: {:?}", shape.tint);
        let shine = shape.press.expect("the glass lights up");
        assert_eq!((shine.point, shine.strength), ([20.0, 18.0], 1.0));
        assert!(!shine_spot(&ui) && hover_fill(&ui).is_none(), "no fill on glass");
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        ui.frame(info(1.1), screen);
        ui.frame(info(1.15), screen);
        let w = ui.draw_list().layer(Level::CHROME).glass.shapes[0].rect.w;
        let rest = ui.rect_of(key("r/g")).expect("rect").w;
        assert!(w > rest, "swells when pressed: {w} > {rest}");

        // Turned off (or under Reduce Motion), it does not.
        let mut config = Config::default();
        config.controls.buttons.click_bounce = false;
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&config, Scheme::Light));
        ui.frame(info(0.0), screen);
        ui.push_input(InputEvent::PointerMoved([20.0, 18.0]));
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        ui.frame(info(0.1), screen);
        ui.frame(info(0.15), screen);
        let w = ui.draw_list().layer(Level::CHROME).glass.shapes[0].rect.w;
        assert_eq!(w, rest, "no swell with controls.buttons.click_bounce off");
        let mut config = Config::default();
        config.preferences.accessibility.reduce_motion = true;
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&config, Scheme::Light));
        ui.frame(info(0.0), screen);
        ui.push_input(InputEvent::PointerMoved([20.0, 18.0]));
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.frame(info(0.1), screen);
        ui.frame(info(0.15), screen);
        let w = ui.draw_list().layer(Level::CHROME).glass.shapes[0].rect.w;
        assert_eq!(w, rest, "no swell under Reduce Motion");
    }

    #[test]
    fn return_clicks_the_default_button() {
        let mut ui = ui(Scheme::Dark);
        let screen = |ui: &mut Ui<Msg>| {
            ui.button("cancel").label("Cancel").on_click(Msg::Ok);
            ui.button("save").label("Save").default_button().on_click(Msg::Save);
        };
        ui.frame(info(0.0), screen);
        ui.push_input(InputEvent::Key { chord: "Enter".parse().expect("chord"), pressed: true });
        ui.frame(info(0.1), screen);
        assert_eq!(ui.drain_messages().collect::<Vec<_>>(), [Msg::Save]);
        assert_eq!(ui.drain_unhandled_keys().count(), 0, "used");
    }

    fn text_alpha(ui: &Ui<Msg>) -> f32 {
        ui.draw_list()
            .prims()
            .find_map(|p| match p {
                Prim::Text { color, .. } => Some(color[3]),
                _ => None,
            })
            .expect("text")
    }

    fn rect_alpha(ui: &Ui<Msg>) -> f32 {
        ui.draw_list()
            .prims()
            .find_map(|p| match p {
                Prim::Rect { color, .. } => Some(color[3]),
                _ => None,
            })
            .unwrap_or(0.0)
    }

    #[test]
    fn text_buttons_dim_and_fill_while_pressed_and_pulse_back() {
        for key_name in ["r/l", "r/b"] {
            let screen = |ui: &mut Ui<Msg>| {
                ui.row("r", |ui| {
                    if key_name == "r/l" {
                        ui.link("l", "Update Now").on_click(Msg::Ok);
                    } else {
                        ui.button("b").label("Remove").borderless().on_click(Msg::Ok);
                    }
                });
            };
            let mut ui = ui(Scheme::Light);
            ui.frame(info(0.0), screen);
            ui.frame(info(0.1), screen);
            let r = ui.rect_of(key(key_name)).expect("rect");
            let t = ui.theme().theme.controls.text_button.clone();
            let rest = text_alpha(&ui);
            ui.push_input(InputEvent::PointerMoved(r.center()));
            ui.frame(info(0.2), screen);
            ui.frame(info(1.0), screen);
            let hover_fill = rect_alpha(&ui);
            assert!(hover_fill > 0.0, "{key_name}: the flat hover fill shows");
            assert!(!shine_spot(&ui), "{key_name}: never a glass shine");
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
            ui.frame(info(1.1), screen);
            ui.frame(info(1.5), screen);
            let pressed = text_alpha(&ui);
            assert!(
                (pressed / rest - t.press_opacity).abs() < 0.02 && pressed < rest,
                "{key_name}: dims to the token: {rest} -> {pressed}"
            );
            if key_name == "r/l" {
                assert!(rect_alpha(&ui) > hover_fill, "the fill is stronger while pressed");
            }
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
            ui.frame(info(1.6), screen);
            ui.frame(info(1.6 + 0.5 * t.release), screen);
            let mid = text_alpha(&ui);
            assert!(mid > pressed && mid < rest, "{key_name}: pulsing back: {pressed} {mid} {rest}");
            ui.frame(info(1.6 + t.release + 0.2), screen);
            assert!((text_alpha(&ui) - rest).abs() < 1e-3, "{key_name}: release restores the label");
            assert_eq!(ui.drain_messages().count(), 1);
        }
    }

    #[test]
    fn links_measure_their_text_and_take_the_accent() {
        let mut ui = ui(Scheme::Light);
        ui.frame(info(0.0), |ui| {
            ui.link("l", "Learn more");
        });
        let r = ui.rect_of(key("l")).expect("rect");
        assert!(r.w > 20.0 && r.h > 10.0, "{r:?}");
        let accent = ui.theme().color(ColorRole::Accent);
        let colour = ui.draw_list().prims().find_map(|p| match p {
            Prim::Text { color, .. } => Some(*color),
            _ => None,
        });
        assert_eq!(colour, Some(accent));
    }
}

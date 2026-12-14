//! The window buttons: macOS traffic lights (spec §3.13) and the alternative styles. (WP-C1)
//!
//! # Usage
//!
//! ```ignore
//! ui.window_buttons("lights")
//!     .colors(WindowButtonColors::from_config(&config.window))  // optional: [window] colours
//!     .fullscreen(window.is_fullscreen())
//!     .on_close(Msg::Close)
//!     .on_minimize(Msg::Minimize)
//!     .on_zoom(Msg::Zoom)
//!     .pinned();   // at `layout.traffic_light_center_x/_y` in the window; leave out to lay out in a row
//! ```
//!
//! - Discs of `layout.traffic_light_size` (14) at a pitch of size + `traffic_light_gap` (23).
//! - Pointing anywhere at the group shows all three glyphs (×, −, the zoom arrows; the
//!   arrows turn inwards in fullscreen). Holding Option (Alt) turns zoom into +.
//! - An inactive window shows
//!   grey discs (`theme.*.window_button_inactive`) until the pointer is over them.
//! - `.look(WindowButtonStyle::MacFlat)` drops Golden Gate's depth (Tahoe's flat discs);
//!   `WindowButtonStyle::Adwaita` draws GNOME-like grey round buttons with the glyphs always shown.

use axion_config::WindowBehavior;
use axion_icons::{Icon, Weight};
use taffy::{AlignItems, Dimension, FlexDirection, LengthPercentage, LengthPercentageAuto, Position};

use crate::controls::common::{interaction, mix, shine};
use crate::key::IntoKey;
use crate::node::{Corner, Ink, NodeId, PaintOp, Role, Sense, Shine};
use crate::response::{Builder, Response, Widget};
use crate::theme::{ColorRole, rgba};
use crate::ui::Ui;

/// How the window buttons look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WindowButtonStyle {
    /// Golden Gate's traffic lights: coloured discs with a little depth.
    #[default]
    Mac,
    /// Tahoe's flat traffic lights.
    MacFlat,
    /// GNOME-like: grey round buttons (medium control size), glyphs always shown.
    Adwaita,
}

/// The colours of the traffic lights (`[window]` `light_*`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowButtonColors {
    pub close: [f32; 4],
    pub minimize: [f32; 4],
    pub zoom: [f32; 4],
    pub close_glyph: [f32; 4],
    pub minimize_glyph: [f32; 4],
    pub zoom_glyph: [f32; 4],
}

impl WindowButtonColors {
    /// The colours of `[window]`; the glyphs are shaded with `light_glyph`.
    pub fn from_config(window: &WindowBehavior) -> Self {
        let shade = rgba(window.light_glyph);
        let glyph = |c| {
            let c = rgba(c);
            [c[0] * shade[0], c[1] * shade[1], c[2] * shade[2], c[3] * shade[3]]
        };
        Self {
            close: rgba(window.light_close),
            minimize: rgba(window.light_minimize),
            zoom: rgba(window.light_zoom),
            close_glyph: glyph(window.light_close_glyph),
            minimize_glyph: glyph(window.light_minimize_glyph),
            zoom_glyph: glyph(window.light_zoom_glyph),
        }
    }
}

impl Default for WindowButtonColors {
    fn default() -> Self {
        Self::from_config(&WindowBehavior::default())
    }
}

/// Close, minimize and zoom (see the module docs).
pub struct WindowButtons<M> {
    on_close: Option<M>,
    on_minimize: Option<M>,
    on_zoom: Option<M>,
    fullscreen: bool,
    pinned: bool,
    look: WindowButtonStyle,
    colors: WindowButtonColors,
    /// Screen reader names (close, minimize, zoom).
    names: Option<[(u32, u32); 3]>,
}

impl<M> Ui<M> {
    /// The window's close, minimize and zoom buttons; see the module docs.
    pub fn window_buttons(&mut self, key: impl IntoKey) -> Builder<'_, M, WindowButtons<M>> {
        let node = self.add_node(&key);
        let n = self.node_mut(node);
        n.sense |= Sense::HOVER;
        n.role = Role::Group;
        let widget = WindowButtons {
            on_close: None,
            on_minimize: None,
            on_zoom: None,
            fullscreen: false,
            pinned: false,
            look: WindowButtonStyle::default(),
            colors: WindowButtonColors::default(),
            names: None,
        };
        Builder::new(self, node, widget)
    }
}

impl<M> Builder<'_, M, WindowButtons<M>> {
    pub fn on_close(mut self, msg: M) -> Self {
        self.widget_mut().on_close = Some(msg);
        self
    }

    pub fn on_minimize(mut self, msg: M) -> Self {
        self.widget_mut().on_minimize = Some(msg);
        self
    }

    /// Zoom: enter or leave fullscreen (Option-click: the app may maximize instead).
    pub fn on_zoom(mut self, msg: M) -> Self {
        self.widget_mut().on_zoom = Some(msg);
        self
    }

    /// The window is fullscreen: the zoom glyph's arrows point inwards.
    pub fn fullscreen(mut self, fullscreen: bool) -> Self {
        self.widget_mut().fullscreen = fullscreen;
        self
    }

    /// Places the group in the window's top left corner (`layout.traffic_light_center_x/_y`
    /// is the first button's centre), outside the layout flow.
    pub fn pinned(mut self) -> Self {
        self.widget_mut().pinned = true;
        self
    }

    pub fn look(mut self, look: WindowButtonStyle) -> Self {
        self.widget_mut().look = look;
        self
    }

    pub fn colors(mut self, colors: WindowButtonColors) -> Self {
        self.widget_mut().colors = colors;
        self
    }

    /// The buttons' names for screen readers (close, minimize, zoom), in the app's language.
    pub fn a11y_labels(mut self, close: &str, minimize: &str, zoom: &str) -> Self {
        let names = [close, minimize, zoom].map(|text| self.ui().push_text(text));
        self.widget_mut().names = Some(names);
        self
    }
}

#[derive(Clone, Copy)]
enum Which {
    Close,
    Minimize,
    Zoom,
}

const NAMES: [(&str, Which); 3] =
    [("close", Which::Close), ("minimize", Which::Minimize), ("zoom", Which::Zoom)];

fn absolute<M>(ui: &mut Ui<M>, node: NodeId, inset: f32, side: f32) {
    let style = ui.style_mut(node);
    style.position = Position::Absolute;
    style.inset.left = LengthPercentageAuto::length(inset);
    style.inset.top = LengthPercentageAuto::length(inset);
    style.size = taffy::Size { width: Dimension::length(side), height: Dimension::length(side) };
}

impl<M> Widget<M> for WindowButtons<M> {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, _response: &mut Response) {
        let theme = ui.theme();
        let layout = &theme.layout;
        let tokens = theme.theme.controls.window_buttons.clone();
        let adwaita = self.look == WindowButtonStyle::Adwaita;
        let diameter =
            if adwaita { theme.theme.controls.sizes.medium.height } else { layout.traffic_light_size };
        let (gap, ring, glyph_share) =
            (layout.traffic_light_gap, layout.traffic_light_ring, layout.traffic_light_glyph);
        let center = [layout.traffic_light_center_x, layout.traffic_light_center_y];
        let inactive = rgba(theme.theme.colors.window_button_inactive);

        let style = ui.style_mut(node);
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::CENTER;
        style.flex_shrink = 0.0;
        style.gap =
            taffy::Size { width: LengthPercentage::length(gap), height: LengthPercentage::length(gap) };
        if self.pinned {
            let half = 0.5 * diameter;
            ui.node_mut(node).floating = Some([center[0] - half, center[1] - half]);
        }

        let group = interaction(ui, node);
        // Colour while the window is in front, or while the pointer is on the group.
        let lit = if ui.window_active() { 1.0 } else { group.hover };
        let option = ui.modifiers().alt;
        let glyph_size = glyph_share * diameter;

        for (i, (name, which)) in NAMES.into_iter().enumerate() {
            let disc = ui.with_parent(node, |ui| ui.add_node(&name));
            let key = ui.node_key(disc);
            let n = ui.node_mut(disc);
            n.sense |= Sense::CLICK;
            n.role = Role::Button;
            n.a11y.name = self.names.map(|names| names[i]);
            n.corner = Corner::Circle;
            let style = ui.style_mut(disc);
            style.size =
                taffy::Size { width: Dimension::length(diameter), height: Dimension::length(diameter) };
            style.flex_shrink = 0.0;

            if ui.take_events(key).clicks > 0 {
                let msg = match which {
                    Which::Close => self.on_close.take(),
                    Which::Minimize => self.on_minimize.take(),
                    Which::Zoom => self.on_zoom.take(),
                };
                if let Some(msg) = msg {
                    ui.send(msg);
                }
            }

            let icon = match which {
                Which::Close => Icon::WindowClose,
                Which::Minimize => Icon::WindowMinimize,
                Which::Zoom if option && !adwaita => Icon::WindowPlus,
                Which::Zoom if self.fullscreen => Icon::RestoreArrows,
                Which::Zoom => Icon::ZoomArrows,
            };

            if adwaita {
                ui.paint(disc, PaintOp::Fill { color: ColorRole::Fill2.into(), inset: 0.0 });
                shine(ui, disc, Shine::Own);
                let color = Ink::from(ColorRole::Label);
                ui.with_parent(disc, |ui| {
                    let g = ui.add_auto_node("glyph");
                    absolute(ui, g, 0.0, diameter);
                    ui.paint(g, PaintOp::Icon { icon, weight: Weight::Regular, size: glyph_size, color });
                });
                continue;
            }

            let c = &self.colors;
            let (hue, glyph) = match which {
                Which::Close => (c.close, c.close_glyph),
                Which::Minimize => (c.minimize, c.minimize_glyph),
                Which::Zoom => (c.zoom, c.zoom_glyph),
            };
            let base = mix(inactive, hue, lit);
            let black = [0.0, 0.0, 0.0, base[3]];
            let white = [1.0, 1.0, 1.0, base[3]];
            let rim = mix(base, black, tokens.rim_darken);
            let depth = if self.look == WindowButtonStyle::Mac { tokens.depth } else { 0.0 };
            let face_side = (diameter - 2.0 * ring).max(0.0);

            ui.paint(disc, PaintOp::Fill { color: Ink::Rgba(rim), inset: 0.0 });
            ui.with_parent(disc, |ui| {
                // The face: darker at the bottom, a soft light from the top (Golden Gate depth).
                let face = ui.add_auto_node("face");
                absolute(ui, face, ring, face_side);
                let n = ui.node_mut(face);
                n.corner = Corner::Circle;
                n.clip = depth > 0.0;
                ui.paint(face, PaintOp::Fill { color: Ink::Rgba(mix(base, black, depth)), inset: 0.0 });
                if depth > 0.0 {
                    ui.with_parent(face, |ui| {
                        let light = ui.add_auto_node("light");
                        absolute(ui, light, 0.0, face_side);
                        ui.node_mut(light).corner = Corner::Circle;
                        let color = Ink::Rgba(mix(base, white, depth));
                        ui.paint(
                            light,
                            PaintOp::Shadow { offset_y: -0.5 * face_side, blur: face_side, color },
                        );
                    });
                }
                if group.hover > 0.0 {
                    let g = ui.add_auto_node("glyph");
                    absolute(ui, g, 0.0, diameter);
                    let color = Ink::Rgba(glyph).opacity(group.hover);
                    ui.paint(g, PaintOp::Icon { icon, weight: Weight::Regular, size: glyph_size, color });
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Modifiers, Scheme};

    use super::*;
    use crate::draw::Prim;
    use crate::input::{InputEvent, PointerButton};
    use crate::theme::KitTheme;
    use crate::ui::FrameInfo;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Msg {
        Close,
        Minimize,
        Zoom,
    }

    fn info(time: f32) -> FrameInfo {
        FrameInfo { viewport: [400.0, 100.0], scale: 1.0, time }
    }

    fn lights(ui: &mut Ui<Msg>) {
        ui.window_buttons("lights")
            .on_close(Msg::Close)
            .on_minimize(Msg::Minimize)
            .on_zoom(Msg::Zoom)
            .pinned();
    }

    fn key(path: &str) -> crate::KeyId {
        Ui::<Msg>::key_for(path)
    }

    fn icons(ui: &Ui<Msg>) -> Vec<Icon> {
        ui.draw_list()
            .prims()
            .filter_map(|p| match p {
                Prim::Icon { icon, color, .. } if color[3] > 0.5 => Some(*icon),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn geometry_follows_the_layout_tokens() {
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        ui.frame(info(0.0), lights);
        let c = |name: &str| ui.rect_of(key(&format!("lights/{name}"))).expect("rect");
        let (close, minimize, zoom) = (c("close"), c("minimize"), c("zoom"));
        assert_eq!((close.w, close.h), (14.0, 14.0));
        // Centred on the toolbar row (`layout.traffic_light_center_y`, half of `bar_height`).
        assert_eq!(close.center(), [25.0, 30.0]);
        assert_eq!(minimize.center()[0] - close.center()[0], 23.0);
        assert_eq!(zoom.center()[0] - minimize.center()[0], 23.0);
        assert!(icons(&ui).is_empty(), "no glyphs until hovered");
    }

    #[test]
    fn hovering_the_group_shows_every_glyph_and_option_shows_plus() {
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        ui.frame(info(0.0), lights);
        ui.push_input(InputEvent::PointerMoved([25.0, 30.0]));
        ui.frame(info(0.1), lights);
        ui.frame(info(1.0), lights);
        assert_eq!(icons(&ui), [Icon::WindowClose, Icon::WindowMinimize, Icon::ZoomArrows]);
        ui.push_input(InputEvent::Modifiers(Modifiers { alt: true, ..Modifiers::default() }));
        ui.frame(info(1.1), lights);
        assert_eq!(icons(&ui)[2], Icon::WindowPlus);
    }

    #[test]
    fn clicks_send_their_message() {
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        ui.frame(info(0.0), lights);
        let rim = |ui: &Ui<Msg>| {
            ui.draw_list().prims().find_map(|p| match p {
                Prim::Rect { color, .. } => Some(*color),
                _ => None,
            })
        };
        ui.push_input(InputEvent::PointerMoved([25.0, 30.0]));
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.frame(info(0.1), lights);
        ui.frame(info(0.3), lights);
        assert!(rim(&ui).is_some(), "disc");
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        ui.frame(info(0.35), lights);
        ui.push_input(InputEvent::PointerMoved([71.0, 30.0]));
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        ui.frame(info(0.4), lights);
        assert_eq!(ui.drain_messages().collect::<Vec<_>>(), [Msg::Close, Msg::Zoom]);
    }

    #[test]
    fn inactive_windows_grey_the_lights() {
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        ui.push_input(InputEvent::WindowFocused(false));
        ui.frame(info(0.0), lights);
        let grey = rgba(ui.theme().theme.colors.window_button_inactive);
        let face = ui
            .draw_list()
            .prims()
            .filter_map(|p| match p {
                Prim::Rect { color, .. } => Some(*color),
                _ => None,
            })
            .nth(1)
            .expect("face");
        let depth = ui.theme().theme.controls.window_buttons.depth;
        for i in 0..3 {
            assert!((face[i] - grey[i] * (1.0 - depth)).abs() < 1e-4, "{face:?}");
        }
    }
}

//! Media controls over video, QuickTime-like (the fullscreen player, Picture in Picture, the
//! Playlist's player): clear-glass circles and a timeline track. Sizes come from
//! `controls.media`.
//!
//! ```ignore
//! // A clear glass circle with a glyph (transport glyphs are filled).
//! ui.media_button("play", Icon::Pause, MediaSize::Play).transport().on_click(Msg::Toggle);
//! ui.media_button("back", Icon::SkipBack, MediaSize::Skip).badge("10").transport();
//! ui.media_button("pip", Icon::PictureInPicture, MediaSize::Custom(side));
//! // A clear glass capsule holding other controls.
//! ui.media_capsule("bar", |ui| { /* … */ }).width(400.0);
//! // A timeline or volume track, 0–1; `.track(thickness)` and a height for the grab area.
//! ui.media_slider("timeline", &mut at).track(6.0).height(28.0).on_change(Msg::Seek);
//! ```
//!
//! - Clear glass never adapts: content on it is drawn on a dark face (white glyphs), and Flat
//!   mode puts a dark veil (`controls.media.flat_opacity`) under it instead of an opaque fill.
//! - Hover is the glass's shine around the pointer (`controls.hover_shine`); pressing adds
//!   nothing; a click bounces the circle if `controls.buttons.click_bounce` is on.
//! - The track is white over a dim rest (`track_rest_opacity`); it grows by
//!   `track_hover_scale` while hovered or held. A press jumps to the pointer, a drag follows
//!   it; arrow keys step by `controls.slider.key_step_share`, Home and End go to the ends.

use axion_anim::MotionToken;
use axion_icons::{Icon, Weight};
use taffy::{AlignItems, Dimension, FlexDirection, JustifyContent, LengthPercentageAuto, Position};

use crate::controls::button::bounce;
use crate::controls::common::{glass_feedback, interaction};
use crate::controls::switch::{held, plain_key};
use crate::key::IntoKey;
use crate::node::{Corner, GlassSpec, Ink, NodeId, PaintOp, Role, Sense, TextAlign};
use crate::response::{Builder, Container, Label, Response, Widget};
use crate::theme::{ColorRole, TextRole};
use crate::ui::Ui;

/// How large a media circle is (`controls.media`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MediaSize {
    /// Above the timeline (captions, speed).
    Small,
    /// The top corners (close, Picture in Picture).
    Corner,
    /// Skip back and forward.
    Skip,
    /// Play and pause.
    Play,
    /// A diameter in pt (Picture in Picture scales its controls with the window).
    Custom(f32),
}

/// A clear glass circle with a glyph (see the module docs).
#[derive(Debug)]
pub struct MediaButton {
    icon: Icon,
    size: MediaSize,
    weight: Weight,
    badge: Option<(u32, u32)>,
}

/// A media track bound to an `f32` in 0–1 (see the module docs).
pub struct MediaSlider<'a, M> {
    value: &'a mut f32,
    thickness: Option<f32>,
    on_change: Option<M>,
}

impl<M> Ui<M> {
    /// A clear glass circle with `icon`.
    pub fn media_button(
        &mut self,
        key: impl IntoKey,
        icon: Icon,
        size: MediaSize,
    ) -> Builder<'_, M, MediaButton> {
        let node = self.add_node(&key);
        let n = self.node_mut(node);
        n.sense |= Sense::CLICK | Sense::FOCUS;
        n.role = Role::Button;
        n.corner = Corner::Circle;
        n.bounce = true;
        let mut glass = GlassSpec::new(1);
        glass.variant = axion_glass::Variant::Clear;
        n.glass = Some(glass);
        Builder::new(self, node, MediaButton { icon, size, weight: Weight::Regular, badge: None })
    }

    /// A clear glass capsule laying its children out in a row, centred.
    pub fn media_capsule(
        &mut self,
        key: impl IntoKey,
        children: impl FnOnce(&mut Ui<M>),
    ) -> Builder<'_, M, Container> {
        let node = self.add_node(&key);
        let n = self.node_mut(node);
        n.corner = Corner::Capsule;
        let mut glass = GlassSpec::new(1);
        glass.variant = axion_glass::Variant::Clear;
        n.glass = Some(glass);
        let style = self.style_mut(node);
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::CENTER;
        style.flex_shrink = 0.0;
        self.with_parent(node, children);
        Builder::new(self, node, Container)
    }

    /// A media track over 0–1 that writes `value`; it takes the free width of its row.
    pub fn media_slider<'a>(
        &mut self,
        key: impl IntoKey,
        value: &'a mut f32,
    ) -> Builder<'_, M, MediaSlider<'a, M>> {
        let node = self.add_node(&key);
        let n = self.node_mut(node);
        n.sense |= Sense::DRAG | Sense::FOCUS;
        n.role = Role::Slider;
        n.corner = Corner::Capsule;
        Builder::new(self, node, MediaSlider { value, thickness: None, on_change: None })
    }

    /// The diameter of a media circle of `size` (pt).
    pub fn media_diameter(&self, size: MediaSize) -> f32 {
        let t = &self.theme().theme.controls.media;
        match size {
            MediaSize::Small => t.small,
            MediaSize::Corner => t.corner,
            MediaSize::Skip => t.skip,
            MediaSize::Play => t.play,
            MediaSize::Custom(side) => side.max(0.0),
        }
    }
}

impl<M> Builder<'_, M, MediaButton> {
    /// A transport glyph (play, pause, skip): drawn filled.
    pub fn transport(mut self) -> Self {
        self.widget_mut().weight = Weight::Fill;
        self
    }

    /// Short text drawn over the glyph (the seconds inside the skip arrows).
    pub fn badge(mut self, text: &str) -> Self {
        let text = self.ui().push_text(text);
        self.widget_mut().badge = Some(text);
        self
    }
}

impl<M> Builder<'_, M, MediaSlider<'_, M>> {
    /// The track's thickness at rest (pt); default `controls.slider.track_height`.
    pub fn track(mut self, thickness: f32) -> Self {
        self.widget_mut().thickness = Some(thickness.max(1.0));
        self
    }

    /// Sends `msg` whenever the value changes.
    pub fn on_change(mut self, msg: M) -> Self {
        self.widget_mut().on_change = Some(msg);
        self
    }
}

impl<M> Widget<M> for MediaButton {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, response: &mut Response) {
        let side = ui.media_diameter(self.size);
        let glyph = side * ui.theme().theme.controls.media.glyph_share;
        let style = ui.style_mut(node);
        style.size = taffy::Size { width: Dimension::length(side), height: Dimension::length(side) };
        style.flex_shrink = 0.0;
        // The containing block of the badge.
        style.position = Position::Relative;
        style.align_items = AlignItems::CENTER;
        style.justify_content = JustifyContent::CENTER;
        let state = interaction(ui, node);
        glass_feedback(ui, node, state);
        if response.clicked() {
            bounce(ui, node);
        }
        let (icon, weight, badge) = (self.icon, self.weight, self.badge);
        ui.with_parent(node, |ui| {
            let n = ui.add_auto_node("glyph");
            let s = ui.style_mut(n);
            s.size = taffy::Size { width: Dimension::length(glyph), height: Dimension::length(glyph) };
            s.flex_shrink = 0.0;
            ui.node_mut(n).role = Role::Image;
            ui.paint(n, PaintOp::Icon { icon, weight, size: glyph, color: ColorRole::Label.into() });
            if let Some((start, end)) = badge {
                let b = ui.add_auto_node("badge");
                let s = ui.style_mut(b);
                // Over the glyph: the whole circle, its text centred.
                s.position = Position::Absolute;
                s.inset.left = LengthPercentageAuto::length(0.0);
                s.inset.top = LengthPercentageAuto::length(0.0);
                s.size = taffy::Size { width: Dimension::percent(1.0), height: Dimension::percent(1.0) };
                s.align_items = AlignItems::CENTER;
                s.justify_content = JustifyContent::CENTER;
                ui.with_parent(b, |ui| {
                    let t = ui.add_auto_node("text");
                    let label = Label {
                        text: (start, end),
                        role: TextRole::Caption2,
                        color: ColorRole::Label,
                        emphasized: true,
                        align: TextAlign::Center,
                    };
                    drop(Builder::new(ui, t, label));
                });
            }
        });
    }
}

impl<M> Widget<M> for MediaSlider<'_, M> {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, response: &mut Response) {
        let slider = ui.theme().theme.controls.slider.clone();
        let media = ui.theme().theme.controls.media.clone();
        let thickness = self.thickness.unwrap_or(slider.track_height);
        let style = ui.style_mut(node);
        style.position = Position::Relative;
        if style.size.width == Dimension::auto() && style.flex_grow == 0.0 {
            style.flex_grow = 1.0;
            style.flex_shrink = 1.0;
            style.min_size.width = LengthPercentageAuto::length(2.0 * thickness);
        }
        if style.size.height == Dimension::auto() {
            style.size.height = Dimension::length(thickness * media.track_hover_scale.max(1.0));
        }

        // Input: a press jumps to the pointer, a drag follows it.
        let rect = response.rect;
        let mut value = self.value.clamp(0.0, 1.0);
        let before = value;
        let at = |x: f32| if rect.w > 0.0 { ((x - rect.x) / rect.w).clamp(0.0, 1.0) } else { before };
        let events = &response.events;
        if events.pressed
            && let Some(p) = ui.pointer()
        {
            value = at(p[0]);
        }
        if let Some(drag) = events.drag {
            value = at(drag.pos[0]);
        }
        for chord in &events.keys {
            value = match plain_key(chord) {
                Some("Left" | "Down") => (value - slider.key_step_share).max(0.0),
                Some("Right" | "Up") => (value + slider.key_step_share).min(1.0),
                Some("Home") => 0.0,
                Some("End") => 1.0,
                _ => continue,
            };
            ui.consume_key(chord);
        }
        if (value - *self.value).abs() > f32::EPSILON {
            *self.value = value;
            ui.mark_changed();
            ui.invalidate();
            if let Some(msg) = self.on_change.take() {
                ui.send(msg);
            }
        }

        // The track: thicker while hovered or held.
        let key = response.key;
        let grip = if held(ui, key) { 1.0 } else { interaction(ui, node).hover };
        let grow = ui.with_parent(node, |ui| ui.animated("grow", grip, MotionToken::HoverIn));
        let h = thickness * (1.0 + (media.track_hover_scale.max(1.0) - 1.0) * grow.clamp(0.0, 1.0));
        let shown = *self.value;
        ui.with_parent(node, |ui| {
            let track = ui.add_auto_node("track");
            ui.node_mut(track).corner = Corner::Capsule;
            let s = ui.style_mut(track);
            s.position = Position::Absolute;
            s.inset.left = LengthPercentageAuto::length(0.0);
            s.inset.right = LengthPercentageAuto::length(0.0);
            s.inset.top = LengthPercentageAuto::percent(0.5);
            s.margin.top = LengthPercentageAuto::length(-0.5 * h);
            s.size.height = Dimension::length(h);
            let rest = Ink::from(ColorRole::Label).opacity(media.track_rest_opacity);
            ui.paint(track, PaintOp::Fill { color: rest, inset: 0.0 });
            if shown > 0.0 {
                ui.with_parent(track, |ui| {
                    let fill = ui.add_auto_node("fill");
                    ui.node_mut(fill).corner = Corner::Capsule;
                    let s = ui.style_mut(fill);
                    s.size =
                        taffy::Size { width: Dimension::percent(shown), height: Dimension::percent(1.0) };
                    s.min_size.width = LengthPercentageAuto::length(h);
                    ui.paint(fill, PaintOp::Fill { color: ColorRole::Label.into(), inset: 0.0 });
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Scheme};

    use super::*;
    use crate::draw::{Level, Prim};
    use crate::input::{InputEvent, PointerButton};
    use crate::theme::KitTheme;
    use crate::ui::FrameInfo;

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Msg {
        Play,
        Seek,
    }

    fn info(time: f32) -> FrameInfo {
        FrameInfo { viewport: [400.0, 200.0], scale: 1.0, time }
    }

    #[test]
    fn a_media_button_is_a_clear_circle_with_a_light_glyph_in_either_scheme() {
        for scheme in [Scheme::Light, Scheme::Dark] {
            let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&Config::default(), scheme));
            let build = |ui: &mut Ui<Msg>| {
                ui.row("bar", |ui| {
                    ui.media_button("play", Icon::Play, MediaSize::Play).transport().on_click(Msg::Play);
                });
            };
            ui.frame(info(0.0), build);
            let r = ui.rect_of(Ui::<Msg>::key_for("bar/play")).expect("play");
            assert_eq!((r.w, r.h), (82.0, 82.0));
            let glass = &ui.draw_list().layer(Level::CHROME).glass;
            assert_eq!(glass.shapes.len(), 1);
            assert_eq!(glass.shapes[0].variant, axion_glass::Variant::Clear);
            let glyph = ui
                .draw_list()
                .prims()
                .find_map(|p| match p {
                    Prim::Icon { color, .. } => Some(*color),
                    _ => None,
                })
                .expect("glyph");
            assert!(glyph[0] > 0.9 && glyph[1] > 0.9 && glyph[2] > 0.9, "{scheme:?}: white glyph {glyph:?}");
            ui.push_input(InputEvent::PointerMoved([40.0, 40.0]));
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
            ui.frame(info(0.1), build);
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
            ui.frame(info(0.2), build);
            assert_eq!(ui.drain_messages().collect::<Vec<_>>(), [Msg::Play]);
        }
    }

    #[test]
    fn the_track_jumps_to_a_press_and_follows_a_drag() {
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Dark));
        let mut value = 0.25;
        let build = |ui: &mut Ui<Msg>, value: &mut f32| {
            ui.row("bar", |ui| {
                ui.media_slider("track", value).track(6.0).height(28.0).on_change(Msg::Seek);
            })
            .width(200.0);
        };
        ui.frame(info(0.0), |ui| build(ui, &mut value));
        ui.push_input(InputEvent::PointerMoved([150.0, 14.0]));
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.frame(info(0.1), |ui| build(ui, &mut value));
        assert!((value - 0.75).abs() < 1e-3, "{value}");
        ui.push_input(InputEvent::PointerMoved([50.0, 14.0]));
        ui.frame(info(0.2), |ui| build(ui, &mut value));
        assert!((value - 0.25).abs() < 1e-3, "{value}");
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        ui.frame(info(0.3), |ui| build(ui, &mut value));
        assert!(ui.drain_messages().all(|m| m == Msg::Seek));
    }
}

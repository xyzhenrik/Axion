//! Media controls over video (the fullscreen player, Picture in Picture, the Playlist's
//! player): Liquid Glass circles and a timeline track. Sizes come from `controls.overlay_button`
//! and `controls.media`.
//!
//! ```ignore
//! // A glass circle with a glyph (transport glyphs are filled).
//! ui.media_button("play", Icon::Pause, MediaSize::Play).transport().on_click(Msg::Toggle);
//! ui.media_button("back", Icon::SkipBack, MediaSize::Skip).badge("10").transport();
//! ui.media_button("pip", Icon::PictureInPicture, MediaSize::Custom(side));
//! // A glass capsule holding other controls.
//! ui.media_capsule("bar", |ui| { /* … */ }).width(400.0);
//! // A timeline or volume track, 0–1; `.track(thickness)` and a height for the grab area.
//! ui.media_slider("timeline", &mut at).track(6.0).height(28.0).on_change(Msg::Seek);
//! ```
//!
//! - The glass is regular glass that follows the appearance (dark chrome: dark glass, white
//!   labels; light chrome: light glass, dark labels), blurring the video behind it; the clear
//!   lens shows only while a button is pressed. Flat mode fills it as other chrome.
//! - Hover is the glass's shine around the pointer (`controls.hover_shine`); pressing adds
//!   nothing; a click bounces the circle if `controls.buttons.click_bounce` is on.
//! - The track is white over a dim rest (`track_rest_opacity`); it grows by
//!   `track_hover_scale` while hovered or held. A press jumps to the pointer, a drag follows
//!   it; arrow keys step by `controls.slider.key_step_share`, Home and End go to the ends.

use axion_anim::MotionToken;
use axion_icons::{Icon, Weight};
use taffy::{AlignItems, Dimension, FlexDirection, JustifyContent, LengthPercentageAuto, Position};

use crate::controls::button::bounce;
use crate::controls::common::{glass_feedback, interaction, swap_glyph};
use crate::controls::switch::{held, plain_key};
use crate::key::{IntoKey, KeyId};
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
    /// Turns once when clicked: -1 anticlockwise (skip back), 1 clockwise (forward), 0 never.
    turn: f32,
}

/// The badge's text sizes, largest first.
const BADGE_ROLES: [TextRole; 4] =
    [TextRole::Subheadline, TextRole::Footnote, TextRole::Caption1, TextRole::Caption2];

/// A media track bound to an `f32` in 0–1 (see the module docs).
pub struct MediaSlider<'a, M> {
    value: &'a mut f32,
    thickness: Option<f32>,
    on_change: Option<M>,
    /// A dot this wide (pt) at the played end.
    knob: Option<f32>,
    /// The dot grows in only while the track is hovered or held.
    knob_on_hover: bool,
    /// The track and dot are drawn in this colour instead of the label colour (over a picture,
    /// where the app picks light or dark ink by what is behind).
    ink: Option<Ink>,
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
        // Regular glass that follows the appearance; the lens only while pressed.
        n.glass = Some(GlassSpec::new(1));
        n.glass_appearance = true;
        Builder::new(self, node, MediaButton { icon, size, weight: Weight::Regular, badge: None, turn: 0.0 })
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
        n.glass = Some(GlassSpec::new(1));
        n.glass_appearance = true;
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
        Builder::new(
            self,
            node,
            MediaSlider {
                value,
                thickness: None,
                on_change: None,
                knob: None,
                knob_on_hover: false,
                ink: None,
            },
        )
    }

    /// Whether a flyout that opens while the pointer is over its `anchor` (a button) or over
    /// the flyout itself (both keys as drawn last frame) is open now. It stays `grace` seconds
    /// after the pointer left both, and as long as `keep` is true (a drag on its slider). Call
    /// it every frame, before building the flyout; it asks for the frames the grace needs.
    pub fn hover_flyout(&mut self, anchor: KeyId, flyout: KeyId, grace: f32, keep: bool) -> bool {
        let now = self.time();
        let pointer = self.pointer();
        let Some(was_open) = self.state(anchor).map(|s| s.slots[1] > 0.5) else { return false };
        let inside = |r: Option<axion_glass::Rect>, p: [f32; 2]| {
            r.is_some_and(|r| p[0] >= r.x && p[0] <= r.x + r.w && p[1] >= r.y && p[1] <= r.y + r.h)
        };
        let a = self.visual_rect_of(anchor);
        let f = self.visual_rect_of(flyout).filter(|_| was_open);
        // The gap between the two counts as inside, so crossing it never closes the flyout.
        let bridge = a.zip(f).map(|(a, f)| {
            let (x0, y0) = (a.x.min(f.x), a.y.min(f.y));
            let (x1, y1) = ((a.x + a.w).max(f.x + f.w), (a.y + a.h).max(f.y + f.h));
            axion_glass::Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
        });
        let over = pointer.is_some_and(|p| inside(a, p) || inside(bridge, p)) || keep;
        let Some(state) = self.state_mut(anchor) else { return false };
        if over {
            state.slots[2] = now;
        }
        let open = over || (was_open && now - state.slots[2] < grace);
        state.slots[1] = if open { 1.0 } else { 0.0 };
        if open && !over {
            self.mark_animating();
        }
        open
    }

    /// The diameter of a media circle of `size` (pt).
    pub fn media_diameter(&self, size: MediaSize) -> f32 {
        let t = &self.theme().theme.controls.overlay_button;
        match size {
            MediaSize::Small | MediaSize::Corner => t.size,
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

    /// The glyph turns once about its centre when clicked (`motion.skip_turn`), clockwise for
    /// `forward`, the other way otherwise; the badge stays upright.
    pub fn turns(mut self, forward: bool) -> Self {
        self.widget_mut().turn = if forward { 1.0 } else { -1.0 };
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
    /// The track's thickness at rest (pt); default `controls.media.slider_track`.
    pub fn track(mut self, thickness: f32) -> Self {
        self.widget_mut().thickness = Some(thickness.max(1.0));
        self
    }

    /// A small dot `diameter` pt wide where the played part ends (the Now Playing card).
    pub fn knob(mut self, diameter: f32) -> Self {
        self.widget_mut().knob = Some(diameter.max(1.0));
        self
    }

    /// Like [`knob`](Self::knob), but the dot shows only while the track is hovered or held
    /// (it grows in with the track).
    pub fn hover_knob(mut self, diameter: f32) -> Self {
        let w = self.widget_mut();
        w.knob = Some(diameter.max(1.0));
        w.knob_on_hover = true;
        self
    }

    /// Draws the track and dot in `ink` (the track's unplayed part at `track_rest_opacity` of it).
    pub fn ink(mut self, ink: Ink) -> Self {
        self.widget_mut().ink = Some(ink);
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
        // A glyph with seconds inside (skip) is drawn larger: its ring holds the text.
        let share = if self.badge.is_some() {
            ui.theme().theme.controls.media.badge_glyph_share
        } else {
            ui.theme().theme.controls.overlay_button.glyph_share
        };
        let glyph = side * share;
        let style = ui.style_mut(node);
        style.size = taffy::Size { width: Dimension::length(side), height: Dimension::length(side) };
        style.flex_shrink = 0.0;
        // The containing block of the badge.
        style.position = Position::Relative;
        style.align_items = AlignItems::CENTER;
        style.justify_content = JustifyContent::CENTER;
        let state = interaction(ui, node);
        glass_feedback(ui, node, state);
        if state.pressed
            && let Some(glass) = &mut ui.node_mut(node).glass
        {
            glass.variant = axion_glass::Variant::Clear;
        }
        if response.press_began() {
            bounce(ui, node);
        }
        // The turn after a click: the node's own value counts the turns, its fraction is how far
        // the glyph is round.
        let degrees = if self.turn != 0.0 {
            let motion = ui.motion(MotionToken::SkipTurn);
            let state = ui.node_state(node);
            if response.clicked() {
                let target = state.value.target().round() + 1.0;
                state.value.animate_to(target, motion);
            }
            let (value, moving) = (state.value.value(), state.value.is_animating());
            if moving {
                ui.mark_animating();
            }
            value.rem_euclid(1.0) * 360.0 * self.turn
        } else {
            0.0
        };
        let (icon, weight, badge) = (self.icon, self.weight, self.badge);
        ui.with_parent(node, |ui| {
            let n = ui.add_auto_node("glyph");
            let s = ui.style_mut(n);
            s.size = taffy::Size { width: Dimension::length(glyph), height: Dimension::length(glyph) };
            s.flex_shrink = 0.0;
            ui.node_mut(n).role = Role::Image;
            if degrees.abs() > 0.5 {
                let color = ColorRole::Label.into();
                ui.paint(n, PaintOp::IconTurned { icon, weight, size: glyph, color, degrees });
            } else {
                swap_glyph(ui, node, n, icon, weight, glyph, ColorRole::Label.into());
            }
            // The seconds inside the ring: the largest text that fits the ring's opening (its
            // inner width is about `badge_share` of the glyph), none when even the smallest
            // does not (a tiny Picture in Picture window).
            let role = badge.and_then(|(start, end)| {
                let text = ui.arena.text(start, end).to_owned();
                let room = glyph * ui.theme().theme.controls.media.badge_share;
                BADGE_ROLES.into_iter().find(|&role| ui.measure_text(&text, role, true, None)[0] <= room)
            });
            if let (Some((start, end)), Some(role)) = (badge, role) {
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
                        role,
                        color: ColorRole::Label,
                        emphasized: true,
                        align: TextAlign::Center,
                        ink: None,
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
        let thickness = self.thickness.unwrap_or(media.slider_track);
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
            let main = self.ink.unwrap_or(ColorRole::Label.into());
            let rest = main.opacity(media.track_rest_opacity);
            ui.paint(track, PaintOp::Fill { color: rest, inset: 0.0 });
            if shown > 0.0 {
                ui.with_parent(track, |ui| {
                    let fill = ui.add_auto_node("fill");
                    ui.node_mut(fill).corner = Corner::Capsule;
                    let s = ui.style_mut(fill);
                    s.size =
                        taffy::Size { width: Dimension::percent(shown), height: Dimension::percent(1.0) };
                    s.min_size.width = LengthPercentageAuto::length(h);
                    ui.paint(fill, PaintOp::Fill { color: main, inset: 0.0 });
                });
            }
        });
        let knob = self.knob.map(|d| if self.knob_on_hover { d * grow.clamp(0.0, 1.0) } else { d });
        if let Some(d) = knob.filter(|&d| d > 0.5) {
            ui.with_parent(node, |ui| {
                let knob = ui.add_auto_node("knob");
                ui.node_mut(knob).corner = Corner::Circle;
                let s = ui.style_mut(knob);
                s.position = Position::Absolute;
                s.inset.left = LengthPercentageAuto::percent(shown.clamp(0.0, 1.0));
                s.inset.top = LengthPercentageAuto::percent(0.5);
                s.margin.left = LengthPercentageAuto::length(-0.5 * d);
                s.margin.top = LengthPercentageAuto::length(-0.5 * d);
                s.size = taffy::Size { width: Dimension::length(d), height: Dimension::length(d) };
                ui.paint(
                    knob,
                    PaintOp::Fill { color: self.ink.unwrap_or(ColorRole::Label.into()), inset: 0.0 },
                );
            });
        }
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
    fn a_media_button_is_regular_glass_that_follows_the_appearance() {
        for scheme in [Scheme::Light, Scheme::Dark] {
            let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&Config::default(), scheme));
            let build = |ui: &mut Ui<Msg>| {
                ui.row("bar", |ui| {
                    ui.media_button("play", Icon::Play, MediaSize::Play).transport().on_click(Msg::Play);
                });
            };
            ui.frame(info(0.0), build);
            let r = ui.rect_of(Ui::<Msg>::key_for("bar/play")).expect("play");
            assert_eq!((r.w, r.h), (64.0, 64.0));
            let glass = &ui.draw_list().layer(Level::CHROME).glass;
            assert_eq!(glass.shapes.len(), 1);
            assert_eq!(glass.shapes[0].variant, axion_glass::Variant::Regular, "{scheme:?}");
            let glyph = ui
                .draw_list()
                .prims()
                .find_map(|p| match p {
                    Prim::Icon { color, .. } => Some(*color),
                    _ => None,
                })
                .expect("glyph");
            let light = glyph[0] > 0.9 && glyph[1] > 0.9 && glyph[2] > 0.9;
            assert_eq!(light, scheme == Scheme::Dark, "{scheme:?}: white glyph on dark glass only {glyph:?}");
            ui.push_input(InputEvent::PointerMoved([32.0, 32.0]));
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
            ui.frame(info(0.1), build);
            // The lens shows while pressed.
            let glass = &ui.draw_list().layer(Level::CHROME).glass;
            assert_eq!(glass.shapes[0].variant, axion_glass::Variant::Clear, "{scheme:?}");
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
            ui.frame(info(0.2), build);
            assert_eq!(ui.drain_messages().collect::<Vec<_>>(), [Msg::Play]);
        }
    }

    #[test]
    fn the_overlay_buttons_are_30_pt() {
        let ui: Ui<Msg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Dark));
        for size in [MediaSize::Small, MediaSize::Corner] {
            assert_eq!(ui.media_diameter(size), 30.0);
        }
    }

    /// The player's volume: a round button that never changes size, and a slider pill that pops
    /// out while the pointer is over the button or the pill.
    fn volume(ui: &mut Ui<Msg>, value: &mut f32, muted: &mut bool) {
        let button = Ui::<Msg>::key_for("volume/mute");
        let pill = Ui::<Msg>::key_for("pill");
        let open = ui.hover_flyout(button, pill, 0.25, false);
        ui.row("volume", |ui| {
            let icon = if *muted { Icon::Muted } else { Icon::Volume };
            if ui.media_button("mute", icon, MediaSize::Corner).clicked() {
                *muted = !*muted;
            }
        })
        .at([300.0, 20.0]);
        if open {
            ui.media_capsule("pill", |ui| {
                ui.media_slider("slider", value).track(4.0).height(30.0);
            })
            .at([160.0, 20.0])
            .width(132.0)
            .height(30.0)
            .padding_x(15.0);
        }
    }

    #[test]
    fn the_volume_button_keeps_its_size_and_the_pill_opens_and_closes() {
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Dark));
        let (mut value, mut muted) = (0.5, false);
        let pill = Ui::<Msg>::key_for("pill");
        let button = Ui::<Msg>::key_for("volume/mute");
        let mut t = 0.0;
        let mut frame = |ui: &mut Ui<Msg>, dt: f32| {
            t += dt;
            ui.frame(FrameInfo { viewport: [400.0, 100.0], scale: 1.0, time: t }, |ui| {
                volume(ui, &mut value, &mut muted)
            });
        };
        frame(&mut ui, 0.0);
        let rest = ui.rect_of(button).expect("button");
        assert_eq!((rest.w, rest.h), (30.0, 30.0));
        assert!(ui.rect_of(pill).is_none(), "no pill at rest");
        // Hover: the button does not grow, the pill pops out.
        ui.push_input(InputEvent::PointerMoved([315.0, 35.0]));
        for _ in 0..4 {
            frame(&mut ui, 0.1);
        }
        let hovered = ui.rect_of(button).expect("button");
        assert_eq!((hovered.w, hovered.h), (30.0, 30.0), "no growth on hover");
        assert!(ui.rect_of(pill).is_some(), "the pill is open");
        // Across the gap to the pill: still open.
        ui.push_input(InputEvent::PointerMoved([200.0, 35.0]));
        for _ in 0..4 {
            frame(&mut ui, 0.1);
        }
        assert!(ui.visual_rect_of(pill).is_some_and(|r| r.w > 100.0), "open over the pill");
        // Away: closes after the grace.
        ui.push_input(InputEvent::PointerMoved([50.0, 90.0]));
        frame(&mut ui, 0.1);
        assert!(ui.state(button).is_some_and(|s| s.slots[1] > 0.5), "the grace keeps it for a moment");
        for _ in 0..6 {
            frame(&mut ui, 0.1);
        }
        assert!(ui.state(button).is_some_and(|s| s.slots[1] < 0.5), "closed after the grace");
    }

    #[test]
    fn clicking_the_volume_button_toggles_mute() {
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Dark));
        let (mut value, mut muted) = (0.5, false);
        let mut t = 0.0;
        for step in 0..4 {
            t += 0.1;
            match step {
                0 => ui.push_input(InputEvent::PointerMoved([315.0, 35.0])),
                1 => {
                    ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true })
                }
                2 => ui
                    .push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false }),
                _ => {}
            }
            ui.frame(FrameInfo { viewport: [400.0, 100.0], scale: 1.0, time: t }, |ui| {
                volume(ui, &mut value, &mut muted)
            });
        }
        assert!(muted, "one click mutes");
    }

    #[test]
    fn a_skip_button_turns_once_in_its_direction_and_comes_to_rest() {
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Dark));
        let build = |ui: &mut Ui<Msg>| {
            ui.row("bar", |ui| {
                ui.media_button("back", Icon::SkipBack, MediaSize::Skip).transport().badge("10").turns(false);
            });
        };
        let rotation = |ui: &Ui<Msg>| {
            ui.draw_list()
                .prims()
                .find_map(|p| match p {
                    Prim::Icon { icon: Icon::SkipBack, rotation, .. } => Some(*rotation),
                    _ => None,
                })
                .expect("glyph")
        };
        ui.frame(info(0.0), build);
        assert_eq!(rotation(&ui), 0.0);
        assert!(ui.draw_list().prims().any(|p| matches!(p, Prim::Text { .. })), "the badge shows");
        ui.push_input(InputEvent::PointerMoved([28.0, 28.0]));
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.frame(info(0.05), build);
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        ui.frame(info(0.1), build);
        ui.frame(info(0.2), build);
        let mid = rotation(&ui);
        assert!(mid < -1.0 && mid > -360.0, "anticlockwise while turning: {mid}");
        for i in 0..20 {
            ui.frame(info(0.3 + 0.1 * i as f32), build);
        }
        assert_eq!(rotation(&ui), 0.0, "at rest upright");
    }

    #[test]
    fn a_knob_sits_where_the_track_has_played_to() {
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Dark));
        let mut value = 0.5;
        ui.frame(info(0.0), |ui| {
            ui.row("bar", |ui| {
                ui.media_slider("track", &mut value).track(3.0).knob(9.0).height(18.0);
            })
            .width(200.0);
        });
        assert!(ui.draw_list().layers().iter().all(|l| l.glass.shapes.is_empty()), "no glass");
        let knob = ui
            .draw_list()
            .prims()
            .filter_map(|p| match p {
                Prim::Rect { rect, .. } if (rect.w - 9.0).abs() < 0.5 && (rect.h - 9.0).abs() < 0.5 => {
                    Some(*rect)
                }
                _ => None,
            })
            .next()
            .expect("knob");
        assert!((knob.center()[0] - 100.0).abs() < 1.0, "{knob:?}");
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

    /// The thickest track the slider draws: the filled rounded bars across its width.
    fn thickest_track(ui: &Ui<Msg>) -> f32 {
        ui.draw_list()
            .prims()
            .filter_map(|p| match p {
                Prim::Rect { rect, .. } if rect.w > 20.0 => Some(rect.h),
                _ => None,
            })
            .fold(0.0, f32::max)
    }

    #[test]
    fn a_pressed_slider_track_swells_to_at_most_the_hover_scale() {
        // The volume of the Picture in Picture window: a 4 pt track in a 30 pt row grows to
        // 6 pt while held, never to the row's (or the knob's) height.
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Dark));
        let mut value = 0.5;
        let scale = ui.theme().theme.controls.media.track_hover_scale;
        let build = |ui: &mut Ui<Msg>, value: &mut f32| {
            ui.row("bar", |ui| {
                ui.media_slider("slider", value).track(4.0).hover_knob(12.0).height(30.0);
            })
            .at([20.0, 20.0])
            .width(160.0)
            .height(30.0);
        };
        ui.frame(info(0.0), |ui| build(ui, &mut value));
        assert_eq!(thickest_track(&ui), 4.0, "rest");
        ui.push_input(InputEvent::PointerMoved([60.0, 35.0]));
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        for i in 1..8 {
            ui.frame(info(i as f32 * 0.1), |ui| build(ui, &mut value));
        }
        let held = thickest_track(&ui);
        assert!(held <= 4.0 * scale + 0.01 && held >= 4.0, "held track {held} pt");
        assert!(held <= 6.01, "held track {held} pt");
    }
}

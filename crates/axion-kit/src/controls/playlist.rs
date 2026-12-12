//! Flat media lists and player buttons (the Playlist page, like the Music app's lists): a
//! grouped list whose rows carry a thumbnail, round buttons for the player, and the badge on a
//! thumbnail. Sizes come from `controls.playlist`. Never glass.
//!
//! ```ignore
//! ui.grouped_list("videos", |ui| {
//!     for (i, v) in videos.iter().enumerate() {
//!         ui.grouped_row(("video", v.id), |ui| {
//!             ui.column("thumb", |ui| {
//!                 ui.picture("picture", v.image).cover(v.size).width(w).height(h);
//!                 ui.picture_badge("badge", &[Icon::Download]);
//!             });
//!             ui.label(&v.title);
//!         })
//!         .separator(i > 0)
//!         .selected(v.selected)
//!         .on_click(Msg::Play(v.id));
//!     }
//! });
//! ui.round_button("play", Icon::Play, RoundSize::Play).filled().transport().on_click(Msg::Play);
//! ui.round_button("shuffle", Icon::Shuffle, RoundSize::Small).on(shuffle).on_click(Msg::Shuffle);
//! ```
//!
//! - **Grouped list:** a rounded box (`box_radius`) in the grouped-box colour; rows are
//!   `row_height` tall with `row_padding_x` at the sides and `row_gap` between their parts. A
//!   row's `.separator(true)` draws a hairline at its top, starting where the row's text starts
//!   (after the thumbnail). Hover is the shine; `.selected(true)` is the grey selection.
//! - **Round buttons:** circles of `small_button`, `button`, `play_button` or `overlay_button`,
//!   the glyph `glyph_share` of that. Borderless until hovered (the shine); `.filled()` gives
//!   them a grey disc, `.veil()` a dark one (over a picture); `.on(true)` paints the glyph in
//!   the accent (shuffle, repeat, a sleep timer that runs).
//! - **Badge:** a dark capsule at a thumbnail's bottom left with small white glyphs. Its parent
//!   must be the thumbnail's box (it is placed absolutely inside it).

use axion_icons::{Icon, Weight};
use taffy::{
    AlignItems, Dimension, FlexDirection, JustifyContent, LengthPercentage, LengthPercentageAuto, Position,
};

use crate::controls::common::shine;
use crate::key::IntoKey;
use crate::node::{Corner, Ink, NodeId, PaintOp, Role, Sense, Shine};
use crate::response::{Builder, Container, Response, Widget};
use crate::theme::ColorRole;
use crate::ui::Ui;

/// A grouped list: rows in a rounded box (see [`Ui::grouped_list`]).
pub struct GroupedList;

/// One row of a grouped list (see [`Ui::grouped_row`]).
#[derive(Debug, Default)]
pub struct GroupedRow {
    selected: bool,
    separator: bool,
}

/// How large a round button is (`controls.playlist`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoundSize {
    /// Shuffle, repeat, sleep, the corner buttons.
    Small,
    /// Previous and next.
    Medium,
    /// Play and pause in the transport row.
    Play,
    /// The play button over a picture.
    Overlay,
}

/// A flat round button with a glyph (see the module docs).
#[derive(Debug)]
pub struct RoundButton {
    icon: Icon,
    size: RoundSize,
    weight: Weight,
    on: bool,
    filled: bool,
    veil: bool,
}

impl<M> Ui<M> {
    /// A grouped list of `rows`; see [`crate::controls::playlist`].
    pub fn grouped_list(
        &mut self,
        key: impl IntoKey,
        rows: impl FnOnce(&mut Ui<M>),
    ) -> Builder<'_, M, GroupedList> {
        let node = self.add_node(&key);
        let radius = self.theme().theme.controls.playlist.box_radius;
        let n = self.node_mut(node);
        n.corner = Corner::Radius(radius);
        n.clip = true;
        let style = self.style_mut(node);
        style.flex_direction = FlexDirection::Column;
        style.align_items = AlignItems::STRETCH;
        style.flex_shrink = 0.0;
        self.paint(node, PaintOp::Fill { color: ColorRole::GroupedBox.into(), inset: 0.0 });
        self.with_parent(node, rows);
        Builder::new(self, node, GroupedList)
    }

    /// A row of a grouped list with `content` laid out left to right.
    pub fn grouped_row(
        &mut self,
        key: impl IntoKey,
        content: impl FnOnce(&mut Ui<M>),
    ) -> Builder<'_, M, GroupedRow> {
        let node = self.add_node(&key);
        let t = self.theme().theme.controls.playlist.clone();
        let n = self.node_mut(node);
        n.sense |= Sense::CLICK | Sense::FOCUS;
        n.role = Role::Button;
        let style = self.style_mut(node);
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::CENTER;
        style.position = Position::Relative;
        style.flex_shrink = 0.0;
        style.size.height = Dimension::length(t.row_height);
        let pad = LengthPercentage::length(t.row_padding_x);
        style.padding.left = pad;
        style.padding.right = pad;
        let gap = LengthPercentage::length(t.row_gap);
        style.gap = taffy::Size { width: gap, height: gap };
        self.with_parent(node, content);
        Builder::new(self, node, GroupedRow::default())
    }

    /// A flat round button with `icon`; see [`crate::controls::playlist`].
    pub fn round_button(
        &mut self,
        key: impl IntoKey,
        icon: Icon,
        size: RoundSize,
    ) -> Builder<'_, M, RoundButton> {
        let node = self.add_node(&key);
        let n = self.node_mut(node);
        n.sense |= Sense::CLICK | Sense::FOCUS;
        n.role = Role::Button;
        n.corner = Corner::Circle;
        let widget =
            RoundButton { icon, size, weight: Weight::Regular, on: false, filled: false, veil: false };
        Builder::new(self, node, widget)
    }

    /// The diameter of a round button of `size` (pt).
    pub fn round_diameter(&self, size: RoundSize) -> f32 {
        let t = &self.theme().theme.controls.playlist;
        match size {
            RoundSize::Small => t.small_button,
            RoundSize::Medium => t.button,
            RoundSize::Play => t.play_button,
            RoundSize::Overlay => t.overlay_button,
        }
    }

    /// The badge at a thumbnail's bottom left: a dark capsule with `icons` in white.
    pub fn picture_badge(&mut self, key: impl IntoKey, icons: &[Icon]) -> Builder<'_, M, Container> {
        let node = self.add_node(&key);
        let t = self.theme().theme.controls.playlist.clone();
        let n = self.node_mut(node);
        n.corner = Corner::Capsule;
        n.over_media = true;
        let style = self.style_mut(node);
        style.position = Position::Absolute;
        style.inset.left = LengthPercentageAuto::length(t.badge_inset);
        style.inset.bottom = LengthPercentageAuto::length(t.badge_inset);
        style.size.height = Dimension::length(t.badge_height);
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::CENTER;
        let pad = LengthPercentage::length(t.badge_padding);
        style.padding.left = pad;
        style.padding.right = pad;
        let gap = LengthPercentage::length(t.badge_padding / 2.0);
        style.gap = taffy::Size { width: gap, height: gap };
        self.paint(node, PaintOp::Fill { color: Ink::Rgba([0.0, 0.0, 0.0, t.badge_opacity]), inset: 0.0 });
        self.with_parent(node, |ui| {
            for &icon in icons {
                let g = ui.add_auto_node("glyph");
                let s = ui.style_mut(g);
                s.size = taffy::Size {
                    width: Dimension::length(t.badge_glyph),
                    height: Dimension::length(t.badge_glyph),
                };
                s.flex_shrink = 0.0;
                ui.node_mut(g).role = Role::Image;
                let color = ColorRole::Label.into();
                ui.paint(g, PaintOp::Icon { icon, weight: Weight::Bold, size: t.badge_glyph, color });
            }
        });
        Builder::new(self, node, Container)
    }
}

impl<M> Widget<M> for GroupedList {}

impl<M, W: Widget<M>> Builder<'_, M, W> {
    /// The box that `.overlay()` children and a [`Ui::picture_badge`] are placed in.
    pub fn overlay_host(mut self) -> Self {
        let node = self.node();
        self.ui().style_mut(node).position = Position::Relative;
        self
    }

    /// Lies over the whole of its parent (an `.overlay_host()`), out of the flow: a loading
    /// ring or a play button over a picture.
    pub fn overlay(mut self) -> Self {
        let node = self.node();
        let style = self.ui().style_mut(node);
        style.position = Position::Absolute;
        style.inset.left = LengthPercentageAuto::length(0.0);
        style.inset.top = LengthPercentageAuto::length(0.0);
        style.size = taffy::Size { width: Dimension::percent(1.0), height: Dimension::percent(1.0) };
        self
    }
}

impl<M> Builder<'_, M, GroupedRow> {
    /// Shows the row as selected (grey fill).
    pub fn selected(mut self, selected: bool) -> Self {
        self.widget_mut().selected = selected;
        self
    }

    /// A hairline at the row's top, from where its text starts (every row but the first).
    pub fn separator(mut self, separator: bool) -> Self {
        self.widget_mut().separator = separator;
        self
    }
}

impl<M> Widget<M> for GroupedRow {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, _response: &mut Response) {
        let t = ui.theme().theme.controls.playlist.clone();
        if self.selected {
            ui.paint(node, PaintOp::Fill { color: ColorRole::Fill2.into(), inset: 0.0 });
        }
        shine(ui, node, Shine::Own);
        if self.separator {
            // From the text: past the side padding, the thumbnail and the gap after it.
            let start = t.row_padding_x + t.thumb_width + t.row_gap;
            ui.with_parent(node, |ui| {
                let sep = ui.add_node(&"separator");
                let style = ui.style_mut(sep);
                style.position = Position::Absolute;
                style.inset.top = LengthPercentageAuto::length(0.0);
                style.inset.left = LengthPercentageAuto::length(start);
                style.inset.right = LengthPercentageAuto::length(0.0);
                style.size.height = Dimension::length(t.separator_width);
                ui.paint(sep, PaintOp::Fill { color: ColorRole::Separator.into(), inset: 0.0 });
            });
        }
    }
}

impl<M> Builder<'_, M, RoundButton> {
    /// A transport glyph (play, pause, previous, next): drawn filled.
    pub fn transport(mut self) -> Self {
        self.widget_mut().weight = Weight::Fill;
        self
    }

    /// The glyph in the accent: the setting it stands for is on.
    pub fn on(mut self, on: bool) -> Self {
        self.widget_mut().on = on;
        self
    }

    /// A grey disc under the glyph.
    pub fn filled(mut self) -> Self {
        self.widget_mut().filled = true;
        self
    }

    /// A dark disc under a white glyph (over a picture).
    pub fn veil(mut self) -> Self {
        self.widget_mut().veil = true;
        self
    }
}

impl<M> Widget<M> for RoundButton {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, _response: &mut Response) {
        let side = ui.round_diameter(self.size);
        let t = ui.theme().theme.controls.playlist.clone();
        let glyph = side * t.glyph_share;
        let style = ui.style_mut(node);
        style.size = taffy::Size { width: Dimension::length(side), height: Dimension::length(side) };
        style.flex_shrink = 0.0;
        style.align_items = AlignItems::CENTER;
        style.justify_content = JustifyContent::CENTER;
        if self.veil {
            ui.node_mut(node).over_media = true;
            ui.paint(
                node,
                PaintOp::Fill { color: Ink::Rgba([0.0, 0.0, 0.0, t.overlay_opacity]), inset: 0.0 },
            );
        } else if self.filled {
            ui.paint(node, PaintOp::Fill { color: ColorRole::Fill2.into(), inset: 0.0 });
        }
        shine(ui, node, Shine::Own);
        let (icon, weight) = (self.icon, self.weight);
        let color = if self.on { ColorRole::Accent } else { ColorRole::Label };
        ui.with_parent(node, |ui| {
            let n = ui.add_auto_node("glyph");
            let s = ui.style_mut(n);
            s.size = taffy::Size { width: Dimension::length(glyph), height: Dimension::length(glyph) };
            s.flex_shrink = 0.0;
            ui.node_mut(n).role = Role::Image;
            ui.paint(n, PaintOp::Icon { icon, weight, size: glyph, color: color.into() });
        });
    }
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Scheme};

    use super::*;
    use crate::draw::Prim;
    use crate::input::{InputEvent, PointerButton};
    use crate::theme::KitTheme;
    use crate::ui::FrameInfo;

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Msg {
        Row(u32),
        Play,
    }

    fn screen(ui: &mut Ui<Msg>) {
        ui.column("page", |ui| {
            ui.grouped_list("list", |ui| {
                for i in 0..3u32 {
                    ui.grouped_row(("row", i), |ui| {
                        ui.label("Video");
                    })
                    .separator(i > 0)
                    .selected(i == 2)
                    .on_click(Msg::Row(i));
                }
            });
            ui.round_button("play", Icon::Play, RoundSize::Play).filled().transport().on_click(Msg::Play);
        })
        .width(300.0);
    }

    #[test]
    fn rows_have_the_token_height_separators_and_click() {
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let t = Config::default().controls.playlist;
        let info = |time| FrameInfo { viewport: [300.0, 400.0], scale: 1.0, time };
        ui.frame(info(0.0), screen);
        ui.frame(info(0.1), screen);
        let rect = |ui: &Ui<Msg>, path: &str| ui.rect_of(Ui::<Msg>::key_for(path)).expect(path);
        let row = rect(&ui, "page/list/row-1");
        assert_eq!(row.h, t.row_height);
        assert!(ui.rect_of(Ui::<Msg>::key_for("page/list/row-0/separator")).is_none());
        let sep = rect(&ui, "page/list/row-1/separator");
        assert_eq!(sep.x, row.x + t.row_padding_x + t.thumb_width + t.row_gap);
        let play = rect(&ui, "page/play");
        assert_eq!((play.w, play.h), (t.play_button, t.play_button));
        assert!(ui.draw_list().layers().iter().all(|l| l.glass.shapes.is_empty()), "never glass");
        assert!(ui.draw_list().prims().any(|p| matches!(p, Prim::Icon { .. })));
        ui.push_input(InputEvent::PointerMoved(row.center()));
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.frame(info(0.2), screen);
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        ui.frame(info(0.3), screen);
        assert_eq!(ui.drain_messages().collect::<Vec<_>>(), [Msg::Row(1)]);
    }
}

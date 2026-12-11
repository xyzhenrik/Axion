//! Category tiles (Apple's Passwords app): rounded cards in rows of a sidebar, each with a
//! coloured glyph circle, a count and a title. Never glass.
//!
//! ```ignore
//! ui.tile_row("first", |ui| {
//!     ui.category_tile("all", tr("All"), Icon::Key, Hue::Blue)
//!         .count(219)
//!         .selected(category == Category::All)
//!         .on_click(Msg::Category(Category::All));
//!     ui.tile_space();                              // an empty cell keeps the column width
//! });
//! ```
//!
//! - **Rows** put their tiles side by side, `controls.passwords.tile_gap` apart; every tile (and
//!   [`Ui::tile_space`]) takes an equal share of the row's width.
//! - **A tile** is `tile_height` tall with radius `tile_radius`: the glyph (white on a circle of
//!   the tile's hue) top left, the count top right (bold), the title bottom left (bold,
//!   secondary). Unselected it is the label colour at `tile_fill`.
//! - **Selection:** the accent with white text; the circle turns white with the glyph in the
//!   hue. In a window that is not in front the accent turns the sidebar's grey.
//! - **Hover and press:** the kit's usual wash (`controls.toolbar.hover_fill`).

use axion_icons::{Icon, Weight};
use taffy::{AlignItems, Dimension, FlexDirection, JustifyContent, LengthPercentage};

use crate::controls::common::{interaction, wash};
use crate::controls::picker::Hue;
use crate::key::IntoKey;
use crate::node::{Corner, Ink, NodeId, PaintOp, Role, Sense, TextAlign};
use crate::response::{Builder, Label, Response, Widget};
use crate::theme::{ColorRole, TextRole, rgba};
use crate::ui::Ui;

/// A row of tiles (see [`Ui::tile_row`]).
pub struct TileRow;

/// One category tile (see [`Ui::category_tile`]).
pub struct CategoryTile {
    title: (u32, u32),
    icon: Icon,
    hue: Hue,
    count: Option<(u32, u32)>,
    selected: bool,
}

impl<M> Ui<M> {
    /// A row of category tiles; see [`crate::controls::tiles`].
    pub fn tile_row(&mut self, key: impl IntoKey, tiles: impl FnOnce(&mut Ui<M>)) -> Builder<'_, M, TileRow> {
        let node = self.add_node(&key);
        let gap = self.theme().theme.controls.passwords.tile_gap;
        let style = self.style_mut(node);
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::STRETCH;
        style.flex_shrink = 0.0;
        let g = LengthPercentage::length(gap);
        style.gap = taffy::Size { width: g, height: g };
        self.with_parent(node, tiles);
        Builder::new(self, node, TileRow)
    }

    /// A tile: `title`, a glyph on a circle of `hue`, and what `.count(..)` adds.
    pub fn category_tile(
        &mut self,
        key: impl IntoKey,
        title: &str,
        icon: Icon,
        hue: Hue,
    ) -> Builder<'_, M, CategoryTile> {
        let node = self.add_node(&key);
        let title = self.push_text(title);
        let n = self.node_mut(node);
        n.sense |= Sense::CLICK | Sense::FOCUS;
        n.role = Role::Button;
        Builder::new(self, node, CategoryTile { title, icon, hue, count: None, selected: false })
    }

    /// An empty cell of a tile row (keeps the other tiles at their share of the width).
    pub fn tile_space(&mut self) -> Builder<'_, M, crate::Element> {
        let node = self.add_auto_node("tile-space");
        let padding = self.theme().theme.controls.passwords.tile_padding;
        let style = self.style_mut(node);
        // The same padding as a tile: flex basis 0 still counts it.
        let pad = LengthPercentage::length(padding);
        style.padding = taffy::Rect { left: pad, right: pad, top: pad, bottom: pad };
        style.flex_grow = 1.0;
        style.flex_basis = Dimension::length(0.0);
        style.min_size.width = taffy::LengthPercentageAuto::length(0.0);
        Builder::new(self, node, crate::Element)
    }
}

impl<M> Widget<M> for TileRow {}

impl<M> Builder<'_, M, CategoryTile> {
    /// The number shown top right.
    pub fn count(mut self, count: usize) -> Self {
        let text = self.ui().push_text(&count.to_string());
        self.widget_mut().count = Some(text);
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.widget_mut().selected = selected;
        self
    }
}

impl<M> Widget<M> for CategoryTile {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, _response: &mut Response) {
        let tokens = ui.theme().theme.controls.passwords.clone();
        let colors = ui.theme().theme.colors;
        let hover_fill = ui.theme().theme.controls.toolbar.hover_fill;
        ui.node_mut(node).corner = Corner::Radius(tokens.tile_radius);
        let style = ui.style_mut(node);
        style.flex_direction = FlexDirection::Column;
        style.justify_content = JustifyContent::SPACE_BETWEEN;
        style.flex_grow = 1.0;
        style.flex_basis = Dimension::length(0.0);
        style.min_size.width = taffy::LengthPercentageAuto::length(0.0);
        style.size.height = Dimension::length(tokens.tile_height);
        let pad = LengthPercentage::length(tokens.tile_padding);
        style.padding = taffy::Rect { left: pad, right: pad, top: pad, bottom: pad };

        let accent = self.selected && ui.window_active();
        let fill = match (self.selected, accent) {
            (true, true) => Ink::from(ColorRole::Accent),
            (true, false) => Ink::Rgba(rgba(colors.sidebar_selection)),
            _ => Ink::from(ColorRole::Label).opacity(tokens.tile_fill),
        };
        ui.paint(node, PaintOp::Fill { color: fill, inset: 0.0 });
        if !self.selected {
            let look = interaction(ui, node);
            wash(ui, node, look, hover_fill);
        }
        let hue = Ink::Rgba(rgba(self.hue.color(&colors)));
        let white = Ink::Rgba(rgba(colors.on_accent));
        let (circle, glyph) = if accent { (white, hue) } else { (hue, white) };
        let text = if accent { ColorRole::OnAccent } else { ColorRole::Label };
        let title_color = if accent { ColorRole::OnAccent } else { ColorRole::SecondaryLabel };
        let (title, count, icon) = (self.title, self.count, self.icon);
        ui.with_parent(node, |ui| {
            let top = ui.add_node(&"top");
            let style = ui.style_mut(top);
            style.flex_direction = FlexDirection::Row;
            style.align_items = AlignItems::CENTER;
            style.justify_content = JustifyContent::SPACE_BETWEEN;
            ui.with_parent(top, |ui| {
                let n = ui.add_node(&"icon");
                ui.node_mut(n).corner = Corner::Circle;
                let style = ui.style_mut(n);
                style.size.width = Dimension::length(tokens.tile_icon);
                style.size.height = Dimension::length(tokens.tile_icon);
                style.flex_shrink = 0.0;
                ui.paint(n, PaintOp::Fill { color: circle, inset: 0.0 });
                let size = tokens.tile_icon * ui.theme().theme.controls.sidebar.icon_glyph_share;
                ui.paint(n, PaintOp::Icon { icon, weight: Weight::Fill, size, color: glyph });
                if let Some(count) = count {
                    let n = ui.add_auto_node("label");
                    drop(Builder::new(
                        ui,
                        n,
                        Label {
                            text: count,
                            role: TextRole::Title2,
                            color: text,
                            emphasized: true,
                            align: TextAlign::End,
                        },
                    ));
                }
            });
            let n = ui.add_auto_node("label");
            drop(Builder::new(
                ui,
                n,
                Label {
                    text: title,
                    role: TextRole::Body,
                    color: title_color,
                    emphasized: true,
                    align: TextAlign::Start,
                },
            ));
        });
    }
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Scheme};

    use crate::controls::picker::Hue;
    use crate::{FrameInfo, Icon, InputEvent, KitTheme, PointerButton, Ui};

    fn screen(ui: &mut Ui<u32>) {
        ui.column("side", |ui| {
            ui.tile_row("a", |ui| {
                ui.category_tile("all", "All", Icon::Key, Hue::Blue).count(3).selected(true).on_click(0);
                ui.category_tile("cards", "Cards", Icon::Card, Hue::Green).count(1).on_click(1);
            });
            ui.tile_row("b", |ui| {
                ui.category_tile("notes", "Notes", Icon::Note, Hue::Yellow).count(0).on_click(2);
                ui.tile_space();
            });
        })
        .width(240.0);
    }

    #[test]
    fn tiles_share_the_row_and_click() {
        let mut ui: Ui<u32> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let info = FrameInfo { viewport: [400.0, 400.0], scale: 1.0, time: 0.0 };
        ui.frame(info, screen);
        ui.frame(info, screen);
        let rect = |ui: &Ui<u32>, p: &str| ui.rect_of(Ui::<u32>::key_for(p)).expect(p);
        let (all, cards, notes) =
            (rect(&ui, "side/a/all"), rect(&ui, "side/a/cards"), rect(&ui, "side/b/notes"));
        assert_eq!(all.w, cards.w);
        assert_eq!(all.w, notes.w, "an empty cell keeps the width");
        assert_eq!(all.h, Config::default().controls.passwords.tile_height);
        ui.push_input(InputEvent::PointerMoved(cards.center()));
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.frame(FrameInfo { time: 0.01, ..info }, screen);
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        ui.frame(FrameInfo { time: 0.02, ..info }, screen);
        assert_eq!(ui.drain_messages().collect::<Vec<_>>(), vec![1]);
    }
}

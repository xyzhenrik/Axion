//! Sidebars (spec §3.12, §5.1): Golden Gate's edge-to-edge pane with sections of items. Never
//! glass (in 27 only the controls on it are). (WP-C6)
//!
//! ```ignore
//! ui.sidebar("panes", |ui| {
//!     ui.sidebar_section("system", |ui| {
//!         ui.sidebar_item("general", tr("General"))
//!             .icon_tile(Icon::Gear, Swatch::Hue(Hue::Graphite))
//!             .selected(pane == Pane::General)
//!             .on_click(Msg::Pane(Pane::General));
//!         ui.sidebar_item("downloads", tr("Downloads")).icon(Icon::DownloadSimple).badge("3");
//!     })
//!     .header(tr("Browser"));
//! });
//! ```
//!
//! - **Sidebar:** `layout.sidebar_width` wide (272), the sidebar background, full height. Put a
//!   search field and a [`Ui::scroll_view`] in it as needed.
//! - **Items:** one row per item (`controls.sidebar` small / medium / large; medium and large
//!   rows are at least `selection_height` apart), the highlight inset `selection_inset` from the
//!   sidebar's sides and `row_gap` shorter than the pitch (gutters between rows) with radius
//!   `selection_radius`. Icons are coloured squircle tiles
//!   (`icon_tile`) or accent glyphs (`icon`).
//! - **Selection:** the accent with white, semibold text (System Settings), or the neutral grey
//!   of `.grey_selection()` (Safari). In a window that is not in front the accent turns grey.
//! - **Hover:** the shine (`controls.hover_shine`) on rows that are not selected; a press adds
//!   nothing.

use axion_icons::{Icon, Weight};
use taffy::{AlignItems, Dimension, FlexDirection, LengthPercentage, LengthPercentageAuto};

use crate::controls::common::shine;
use crate::controls::picker::Swatch;
use crate::key::IntoKey;
use crate::node::{Corner, Ink, NodeId, PaintOp, Role, Sense, Shine};
use crate::response::{Builder, Label, Response, Widget};
use crate::theme::{ColorRole, TextRole, rgba};
use crate::ui::Ui;

/// Row size of sidebar items (spec §3.12).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidebarSize {
    Small,
    #[default]
    Medium,
    Large,
}

/// A sidebar pane (see [`Ui::sidebar`]).
pub struct Sidebar;

/// A group of items with an optional header (see [`Ui::sidebar_section`]).
pub struct SidebarSection {
    header: NodeId,
}

/// One item of a sidebar (see [`Ui::sidebar_item`]).
pub struct SidebarItem {
    label: (u32, u32),
    icon: Option<(Icon, Option<Swatch>)>,
    badge: Option<(u32, u32)>,
    selected: bool,
    grey: bool,
    size: SidebarSize,
}

impl<M> Ui<M> {
    /// The sidebar pane; see [`crate::controls::sidebar`].
    pub fn sidebar(
        &mut self,
        key: impl IntoKey,
        children: impl FnOnce(&mut Ui<M>),
    ) -> Builder<'_, M, Sidebar> {
        let node = self.add_node(&key);
        let width = self.theme().layout.sidebar_width;
        let top = self.theme().theme.controls.sidebar.padding_top;
        let style = self.style_mut(node);
        style.flex_direction = FlexDirection::Column;
        style.align_items = AlignItems::STRETCH;
        style.size.width = Dimension::length(width);
        style.flex_shrink = 0.0;
        style.padding.top = LengthPercentage::length(top);
        self.paint(node, PaintOp::Fill { color: ColorRole::SidebarBackground.into(), inset: 0.0 });
        self.with_parent(node, children);
        Builder::new(self, node, Sidebar)
    }

    /// A group of sidebar items; `.header(..)` names it.
    pub fn sidebar_section(
        &mut self,
        key: impl IntoKey,
        items: impl FnOnce(&mut Ui<M>),
    ) -> Builder<'_, M, SidebarSection> {
        let node = self.add_node(&key);
        let style = self.style_mut(node);
        style.flex_direction = FlexDirection::Column;
        style.align_items = AlignItems::STRETCH;
        style.flex_shrink = 0.0;
        let header = self.with_parent(node, |ui| {
            let header = ui.add_node(&"header");
            ui.style_mut(header).flex_direction = FlexDirection::Row;
            items(ui);
            header
        });
        Builder::new(self, node, SidebarSection { header })
    }

    /// An item: its label, and what `.icon(..)`, `.icon_tile(..)`, `.badge(..)` add.
    pub fn sidebar_item(&mut self, key: impl IntoKey, label: &str) -> Builder<'_, M, SidebarItem> {
        let node = self.add_node(&key);
        let label = self.push_text(label);
        let n = self.node_mut(node);
        n.sense |= Sense::CLICK | Sense::FOCUS;
        n.role = Role::Button;
        let item = SidebarItem {
            label,
            icon: None,
            badge: None,
            selected: false,
            grey: false,
            size: SidebarSize::Medium,
        };
        Builder::new(self, node, item)
    }
}

impl<M> Widget<M> for Sidebar {}

impl<M> Builder<'_, M, SidebarSection> {
    /// The section's name above its items (body size, semibold, secondary: 13 pt, a little over
    /// macOS's 11 like the rest of the browser's sidebar).
    pub fn header(mut self, text: &str) -> Self {
        let header = self.widget_mut().header;
        let tokens = self.ui().theme().theme.controls.sidebar.clone();
        let style = self.ui().style_mut(header);
        style.margin.top = LengthPercentageAuto::length(tokens.header_gap);
        style.padding.left = LengthPercentage::length(tokens.selection_inset + tokens.item_padding);
        style.padding.right = LengthPercentage::length(tokens.selection_inset + tokens.item_padding);
        style.min_size.height = LengthPercentageAuto::length(tokens.small.height);
        style.align_items = AlignItems::CENTER;
        self.ui().with_parent(header, |ui| {
            ui.label(text).text_role(TextRole::Body).emphasized().secondary();
        });
        self
    }
}

impl<M> Widget<M> for SidebarSection {}

impl<M> Builder<'_, M, SidebarItem> {
    /// A glyph in the accent colour before the label.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.widget_mut().icon = Some((icon, None));
        self
    }

    /// A white glyph on a coloured squircle (System Settings).
    pub fn icon_tile(mut self, icon: Icon, color: Swatch) -> Self {
        self.widget_mut().icon = Some((icon, Some(color)));
        self
    }

    /// A count or short text at the right.
    pub fn badge(mut self, text: &str) -> Self {
        let text = self.ui().push_text(text);
        self.widget_mut().badge = Some(text);
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.widget_mut().selected = selected;
        self
    }

    /// Selects with the neutral grey instead of the accent (Safari's sidebar).
    pub fn grey_selection(mut self) -> Self {
        self.widget_mut().grey = true;
        self
    }

    pub fn row_size(mut self, size: SidebarSize) -> Self {
        self.widget_mut().size = size;
        self
    }
}

impl<M> Widget<M> for SidebarItem {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, _response: &mut Response) {
        ui.set_a11y_selected(node, self.selected);
        let tokens = ui.theme().theme.controls.sidebar.clone();
        let colors = ui.theme().theme.colors;
        let (row, role) = match self.size {
            SidebarSize::Small => (tokens.small, TextRole::Subheadline),
            SidebarSize::Medium => (tokens.medium, TextRole::SettingsSidebar),
            SidebarSize::Large => (tokens.large, TextRole::Title3),
        };
        let height = match self.size {
            SidebarSize::Small => row.height,
            _ => row.height.max(tokens.settings_row_height),
        };
        // The highlight leaves `row_gap` between neighbouring rows (gutters above and below,
        // as `selection_inset` leaves at the sides).
        let highlight = (tokens.settings_row_height - tokens.row_gap).max(0.0).min(height);
        let style = ui.style_mut(node);
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::CENTER;
        style.size.height = Dimension::length(height);
        style.flex_shrink = 0.0;
        style.padding.left = LengthPercentage::length(tokens.selection_inset);
        style.padding.right = LengthPercentage::length(tokens.selection_inset);

        let accent = self.selected && !self.grey && ui.window_active();
        let fill = if self.selected {
            Some(if accent {
                Ink::from(ColorRole::Accent)
            } else {
                Ink::Rgba(rgba(colors.sidebar_selection))
            })
        } else {
            None
        };
        let text_color = if accent { ColorRole::OnAccent } else { ColorRole::Label };
        let (label, badge, icon) = (self.label, self.badge, self.icon);
        let selected = self.selected;
        ui.with_parent(node, |ui| {
            let cell = ui.add_node(&"cell");
            ui.node_mut(cell).corner = Corner::Radius(tokens.selection_radius);
            let style = ui.style_mut(cell);
            style.flex_direction = FlexDirection::Row;
            style.align_items = AlignItems::CENTER;
            style.flex_grow = 1.0;
            style.size.height = Dimension::length(highlight);
            let pad = LengthPercentage::length(tokens.item_padding);
            style.padding.left = pad;
            style.padding.right = pad;
            let gap = LengthPercentage::length(tokens.icon_gap);
            style.gap = taffy::Size { width: gap, height: gap };
            if let Some(color) = fill {
                ui.paint(cell, PaintOp::Fill { color, inset: 0.0 });
            }
            // The hover shine (not on the selection, which has its own fill); the cell takes the
            // hover so the light stays inside its rounded shape.
            if !selected {
                ui.node_mut(cell).sense |= Sense::HOVER;
                shine(ui, cell, Shine::Own);
            }
            ui.with_parent(cell, |ui| {
                if let Some((glyph, tile)) = icon {
                    let side = tokens.settings_tile_size;
                    let n = ui.add_node(&"icon");
                    let style = ui.style_mut(n);
                    style.size.width = Dimension::length(side);
                    style.size.height = Dimension::length(side);
                    style.flex_shrink = 0.0;
                    let size = side * tokens.icon_glyph_share;
                    match tile {
                        Some(swatch) => {
                            ui.node_mut(n).corner = Corner::Radius(tokens.settings_tile_radius);
                            let color = match swatch {
                                Swatch::Hue(h) => rgba(h.color(&colors)),
                                Swatch::Color(c) => rgba(c),
                                Swatch::Multicolor => rgba(colors.hues.blue),
                            };
                            ui.paint(n, PaintOp::Fill { color: Ink::Rgba(color), inset: 0.0 });
                            let white = Ink::Rgba(rgba(colors.on_accent));
                            ui.paint(
                                n,
                                PaintOp::Icon { icon: glyph, weight: Weight::Fill, size, color: white },
                            );
                        }
                        None => {
                            let color = if accent { ColorRole::OnAccent } else { ColorRole::Accent };
                            let color = color.into();
                            ui.paint(n, PaintOp::Icon { icon: glyph, weight: Weight::Regular, size, color });
                        }
                    }
                }
                let text = ui.add_auto_node("label");
                ui.style_mut(text).flex_shrink = 1.0;
                drop(Builder::new(
                    ui,
                    text,
                    Label {
                        text: label,
                        role,
                        color: text_color,
                        emphasized: selected,
                        align: crate::node::TextAlign::Start,
                        ink: None,
                    },
                ));
                if let Some(badge) = badge {
                    let spacer = ui.add_auto_node("spacer");
                    ui.style_mut(spacer).flex_grow = 1.0;
                    let n = ui.add_auto_node("label");
                    let color = if accent { ColorRole::OnAccent } else { ColorRole::SecondaryLabel };
                    drop(Builder::new(
                        ui,
                        n,
                        Label {
                            text: badge,
                            role,
                            color,
                            emphasized: false,
                            align: crate::node::TextAlign::End,
                            ink: None,
                        },
                    ));
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Scheme};

    use crate::controls::picker::{Hue, Swatch};
    use crate::{FrameInfo, Icon, InputEvent, KitTheme, PointerButton, Prim, Ui};

    fn screen(ui: &mut Ui<u32>, selected: u32) {
        ui.sidebar("side", |ui| {
            ui.sidebar_section("a", |ui| {
                for i in 0..3u32 {
                    ui.sidebar_item(("item", i), "Item")
                        .icon_tile(Icon::Gear, Swatch::Hue(Hue::Graphite))
                        .selected(i == selected)
                        .on_click(i);
                }
            })
            .header("Section");
        });
    }

    #[test]
    fn items_are_a_selection_height_apart_and_click() {
        let mut ui: Ui<u32> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let info = FrameInfo { viewport: [400.0, 400.0], scale: 1.0, time: 0.0 };
        ui.frame(info, |ui| screen(ui, 0));
        ui.frame(info, |ui| screen(ui, 0));
        let rect = |ui: &Ui<u32>, p: &str| ui.rect_of(Ui::<u32>::key_for(p)).expect(p);
        // 272 wide, rows `settings_row_height` apart (42; about 10 % over the browser
        // sidebar's 38).
        assert_eq!(rect(&ui, "side").w, 272.0);
        let (a, b) = (rect(&ui, "side/a/item-0"), rect(&ui, "side/a/item-1"));
        assert_eq!(b.y - a.y, Config::default().controls.sidebar.settings_row_height);
        let cell = rect(&ui, "side/a/item-0/cell");
        assert_eq!((cell.x, cell.w), (10.0, 252.0));
        let tokens = Config::default().controls.sidebar;
        assert_eq!(cell.h, tokens.settings_row_height - tokens.row_gap);
        ui.push_input(InputEvent::PointerMoved(b.center()));
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.frame(FrameInfo { time: 0.01, ..info }, |ui| screen(ui, 0));
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        ui.frame(FrameInfo { time: 0.02, ..info }, |ui| screen(ui, 0));
        assert_eq!(ui.drain_messages().collect::<Vec<_>>(), vec![1]);
    }

    #[test]
    fn hovered_rows_fill_in_their_cell_and_keep_it_while_pressed() {
        let mut ui: Ui<u32> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Dark));
        let info = |time| FrameInfo { viewport: [400.0, 400.0], scale: 1.0, time };
        ui.frame(info(0.0), |ui| screen(ui, 0));
        let cell = ui.rect_of(Ui::<u32>::key_for("side/a/item-1/cell")).expect("cell");
        let fills = |ui: &Ui<u32>| ui.draw_list().prims().filter(|p| matches!(p, Prim::Rect { .. })).count();
        let spot = |ui: &Ui<u32>| {
            ui.draw_list().prims().any(|p| matches!(p, Prim::Shadow { offset_y, .. } if *offset_y == 0.0))
        };
        let in_cell = |ui: &Ui<u32>| {
            ui.draw_list().prims().any(|p| matches!(p, Prim::Rect { rect, .. } if (rect.x, rect.y, rect.w, rect.h) == (cell.x, cell.y, cell.w, cell.h)))
        };
        let rest = fills(&ui);
        assert!(!in_cell(&ui));
        let p = [cell.x + 30.0, cell.y + 10.0];
        ui.push_input(InputEvent::PointerMoved(p));
        ui.frame(info(0.1), |ui| screen(ui, 0));
        ui.frame(info(1.0), |ui| screen(ui, 0));
        assert!(in_cell(&ui), "a fill in the row's shape");
        assert!(!spot(&ui), "no shine on a flat row");
        assert_eq!(fills(&ui), rest + 1);
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.frame(info(1.1), |ui| screen(ui, 0));
        ui.frame(info(2.0), |ui| screen(ui, 0));
        assert!(in_cell(&ui), "pressing keeps the fill");
        assert_eq!(fills(&ui), rest + 1, "no press wash");

        // The selected row has no hover fill.
        let selected = ui.rect_of(Ui::<u32>::key_for("side/a/item-0/cell")).expect("cell");
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        ui.push_input(InputEvent::PointerMoved(selected.center()));
        ui.frame(info(2.1), |ui| screen(ui, 0));
        ui.frame(info(4.0), |ui| screen(ui, 0));
        assert!(!in_cell(&ui) && !spot(&ui));
    }
}

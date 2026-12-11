//! Grouped forms (spec §5.1): System Settings' content panes. Never glass. (WP-C6)
//!
//! ```ignore
//! ui.form("general", |ui| {
//!     ui.form_section("startup", |ui| {
//!         ui.form_row("open", tr("Axion opens with"), |ui| { ui.popup(…); });
//!         ui.form_switch("restore", tr("Restore windows"), &mut c.restore)
//!             .subtitle(tr("Reopens the windows of the last session."));
//!     })
//!     .header(tr("Startup"))
//!     .note(tr("Private windows are never restored."));
//!     ui.form_section("look", |ui| {
//!         ui.form_row("theme", tr("Appearance"), |ui| {
//!             ui.picture_picker("theme", &mut c.theme).option(…);
//!         })
//!         .align_top();
//!     });
//! });
//! ```
//!
//! - **Form:** a column with `controls.form.margin` (20) to the pane's edges and
//!   `section_gap` (10) between boxes.
//! - **Section:** an optional header (13 bold) above a rounded box (`box_radius` 10, the
//!   grouped-box colour), rows inside, separators between rows (`separator_width`, inset
//!   `separator_inset` on both sides) and an optional footnote under it.
//! - **Row:** at least `row_height` (37) tall, the title (and subtitle) at the left, the
//!   controls at the right. `.align_top()` is for tall controls (picture pickers): the title
//!   sits top left and the row pads by `row_padding_y`.

use taffy::{AlignItems, Dimension, FlexDirection, LengthPercentage, LengthPercentageAuto, Position};

use crate::key::IntoKey;
use crate::node::{Corner, NIL, NodeId, PaintOp};
use crate::response::{Builder, Response, Widget};
use crate::theme::{ColorRole, ControlSize, TextRole};
use crate::ui::Ui;

/// A form: a column of sections (see [`Ui::form`]).
pub struct Form;

/// One box of rows with its header and footnote (see [`Ui::form_section`]).
pub struct FormSection {
    header: NodeId,
    boxed: NodeId,
    has_header: bool,
}

/// A row of a form section (see [`Ui::form_row`]).
pub struct FormRow {
    title: NodeId,
    top: bool,
    subtitle: bool,
}

impl<M> Ui<M> {
    /// A grouped form: sections of rows; see [`crate::controls::form`].
    pub fn form(&mut self, key: impl IntoKey, children: impl FnOnce(&mut Ui<M>)) -> Builder<'_, M, Form> {
        let node = self.add_node(&key);
        let tokens = self.theme().theme.controls.form.clone();
        let style = self.style_mut(node);
        style.flex_direction = FlexDirection::Column;
        style.align_items = AlignItems::STRETCH;
        style.flex_shrink = 0.0;
        let pad = LengthPercentage::length(tokens.margin);
        style.padding = taffy::Rect { left: pad, right: pad, top: pad, bottom: pad };
        let gap = LengthPercentage::length(tokens.section_gap);
        style.gap = taffy::Size { width: gap, height: gap };
        self.with_parent(node, children);
        Builder::new(self, node, Form)
    }

    /// A box of rows; `.header(..)` and `.note(..)` add text above and below it.
    pub fn form_section(
        &mut self,
        key: impl IntoKey,
        rows: impl FnOnce(&mut Ui<M>),
    ) -> Builder<'_, M, FormSection> {
        let node = self.add_node(&key);
        let tokens = self.theme().theme.controls.form.clone();
        let style = self.style_mut(node);
        style.flex_direction = FlexDirection::Column;
        style.align_items = AlignItems::STRETCH;
        style.flex_shrink = 0.0;
        let (header, boxed) = self.with_parent(node, |ui| {
            let header = ui.add_node(&"header");
            ui.style_mut(header).flex_direction = FlexDirection::Row;
            let boxed = ui.add_node(&"box");
            let n = ui.node_mut(boxed);
            n.corner = Corner::Radius(tokens.box_radius);
            n.clip = true;
            let style = ui.style_mut(boxed);
            style.flex_direction = FlexDirection::Column;
            style.align_items = AlignItems::STRETCH;
            ui.paint(boxed, PaintOp::Fill { color: ColorRole::GroupedBox.into(), inset: 0.0 });
            ui.with_parent(boxed, rows);
            (header, boxed)
        });
        Builder::new(self, node, FormSection { header, boxed, has_header: false })
    }

    /// A row: `title` at the left, `controls` at the right.
    pub fn form_row(
        &mut self,
        key: impl IntoKey,
        title: &str,
        controls: impl FnOnce(&mut Ui<M>),
    ) -> Builder<'_, M, FormRow> {
        let node = self.add_node(&key);
        let tokens = self.theme().theme.controls.form.clone();
        let style = self.style_mut(node);
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::CENTER;
        style.position = Position::Relative;
        style.min_size.height = LengthPercentageAuto::length(tokens.row_height);
        let pad = LengthPercentage::length(tokens.row_padding_x);
        style.padding.left = pad;
        style.padding.right = pad;
        let gap = LengthPercentage::length(tokens.control_gap);
        style.gap = taffy::Size { width: gap, height: gap };
        let title_node = self.with_parent(node, |ui| {
            let column = ui.add_node(&"title");
            let style = ui.style_mut(column);
            style.flex_direction = FlexDirection::Column;
            style.flex_grow = 1.0;
            style.flex_shrink = 1.0;
            // Long titles wrap instead of pushing the controls out.
            style.min_size.width = LengthPercentageAuto::length(0.0);
            let gap = LengthPercentage::length(tokens.label_gap);
            style.gap = taffy::Size { width: gap, height: gap };
            if !title.is_empty() {
                ui.with_parent(column, |ui| {
                    ui.label(title);
                });
            }
            let controls_node = ui.add_node(&"controls");
            let style = ui.style_mut(controls_node);
            style.flex_direction = FlexDirection::Row;
            style.align_items = AlignItems::CENTER;
            style.flex_shrink = 0.0;
            let gap = LengthPercentage::length(tokens.control_gap);
            style.gap = taffy::Size { width: gap, height: gap };
            ui.with_parent(controls_node, controls);
            column
        });
        Builder::new(self, node, FormRow { title: title_node, top: false, subtitle: false })
    }

    /// A row with a switch (mini, as System Settings uses them) bound to `value`.
    pub fn form_switch<'v>(
        &mut self,
        key: impl IntoKey,
        title: &str,
        value: &'v mut bool,
    ) -> Builder<'_, M, FormRow> {
        self.form_row(key, title, |ui| {
            ui.switch("switch", value).control_size(ControlSize::Mini);
        })
    }
}

impl<M> Builder<'_, M, FormSection> {
    /// The section's header above the box (13 bold).
    pub fn header(mut self, text: &str) -> Self {
        let header = self.widget_mut().header;
        self.ui().with_parent(header, |ui| {
            ui.label(text).text_role(TextRole::Headline);
        });
        self.widget_mut().has_header = true;
        self
    }

    /// A footnote under the box (secondary, 11).
    pub fn note(mut self, text: &str) -> Self {
        let node = self.node();
        let tokens = self.ui().theme().theme.controls.form.clone();
        self.ui().with_parent(node, |ui| {
            let note = ui.add_node(&"note");
            let style = ui.style_mut(note);
            style.margin.top = LengthPercentageAuto::length(tokens.note_gap);
            style.padding.left = LengthPercentage::length(tokens.row_padding_x);
            style.padding.right = LengthPercentage::length(tokens.row_padding_x);
            ui.with_parent(note, |ui| {
                ui.label(text).text_role(TextRole::Subheadline).secondary();
            });
        });
        self
    }
}

impl<M> Widget<M> for Form {}

impl<M> Widget<M> for FormSection {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, _response: &mut Response) {
        let tokens = ui.theme().theme.controls.form.clone();
        if self.has_header {
            // A header after another section gets extra room above it.
            let parent = ui.node(node).parent;
            let first = parent != NIL && ui.arena.node(parent).first_child == node.0;
            let style = ui.style_mut(self.header);
            style.margin.bottom = LengthPercentageAuto::length(tokens.header_gap);
            if !first {
                style.margin.top = LengthPercentageAuto::length(tokens.header_top);
            }
        }
        // Separators between rows, inset on both sides.
        let rows: Vec<u32> = ui.arena.children(self.boxed.0).skip(1).collect();
        for row in rows {
            let row = NodeId(row);
            ui.style_mut(row).position = Position::Relative;
            ui.with_parent(row, |ui| {
                let sep = ui.add_node(&"separator");
                let style = ui.style_mut(sep);
                style.position = Position::Absolute;
                style.inset.top = LengthPercentageAuto::length(0.0);
                style.inset.left = LengthPercentageAuto::length(tokens.separator_inset);
                style.inset.right = LengthPercentageAuto::length(tokens.separator_inset);
                style.size.height = Dimension::length(tokens.separator_width);
                ui.paint(sep, PaintOp::Fill { color: ColorRole::Separator.into(), inset: 0.0 });
            });
        }
    }
}

impl<M> Builder<'_, M, FormRow> {
    /// A second line under the title (secondary, 11).
    pub fn subtitle(mut self, text: &str) -> Self {
        let title = self.widget_mut().title;
        self.ui().with_parent(title, |ui| {
            ui.label(text).text_role(TextRole::Subheadline).secondary();
        });
        self.widget_mut().subtitle = true;
        self
    }

    /// Title at the top left, the controls top right (picture pickers, lists).
    pub fn align_top(mut self) -> Self {
        self.widget_mut().top = true;
        self
    }
}

impl<M> Widget<M> for FormRow {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, _response: &mut Response) {
        let tokens = ui.theme().theme.controls.form.clone();
        let style = ui.style_mut(node);
        if self.top {
            style.align_items = AlignItems::FLEX_START;
        }
        if self.top || self.subtitle {
            let pad = LengthPercentage::length(tokens.row_padding_y);
            style.padding.top = pad;
            style.padding.bottom = pad;
        }
    }
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Scheme};

    use crate::{FrameInfo, KitTheme, Prim, Ui};

    fn screen(ui: &mut Ui<()>) {
        let mut on = true;
        ui.form("f", |ui| {
            ui.form_section("a", |ui| {
                ui.form_row("one", "One", |_| {});
                ui.form_switch("two", "Two", &mut on);
                ui.form_row("three", "Three", |_| {}).subtitle("More words");
            })
            .header("Header")
            .note("A note");
            ui.form_section("b", |ui| {
                ui.form_row("four", "Four", |_| {});
            })
            .header("Second");
        })
        .width(400.0);
    }

    #[test]
    fn spec_metrics() {
        let mut ui: Ui<()> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let info = FrameInfo { viewport: [400.0, 600.0], scale: 2.0, time: 0.0 };
        ui.frame(info, screen);
        ui.frame(info, screen);
        let rect = |path: &str| ui.rect_of(Ui::<()>::key_for(path)).expect(path);
        let boxed = rect("f/a/box");
        assert_eq!((boxed.x, boxed.w), (20.0, 360.0), "20 margin: {boxed:?}");
        assert_eq!(rect("f/a/box/one").h, 37.0);
        assert_eq!(rect("f/a/box/two").h, 37.0);
        assert!(rect("f/a/box/three").h > 37.0);
        let sep = rect("f/a/box/two/separator");
        assert_eq!((sep.x, sep.w, sep.y), (30.0, 340.0, rect("f/a/box/two").y));
        assert!(ui.rect_of(Ui::<()>::key_for("f/a/box/one/separator")).is_none());
        // The second box's header has room above it.
        let gap = rect("f/b/header").y - (rect("f/a/note").y + rect("f/a/note").h);
        assert_eq!(gap, 20.0);
        // The box is drawn with radius 10 (px at scale 2).
        let px = |v: f32| v * 2.0;
        let found = ui.draw_list().layers().iter().flat_map(|l| l.prims.iter()).any(|p| {
            matches!(*p, Prim::Rect { rect, radius, .. }
                if rect.w == px(boxed.w) && rect.h == px(boxed.h) && radius == px(10.0))
        });
        assert!(found, "box fill with radius 10");
    }
}

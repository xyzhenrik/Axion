//! Grouped forms: iOS-style inset grouped lists (Settings) and their compact macOS-sized
//! variant (sheets, print, Passwords). Never glass.
//!
//! ```ignore
//! ui.inset_form("general", |ui| {
//!     ui.form_section("startup", |ui| {
//!         ui.form_row("open", tr("Axion opens with"), |ui| { ui.popup(…).plain(); });
//!         ui.form_switch("restore", tr("Restore windows"), &mut c.restore);
//!         ui.form_nav_row("fonts", tr("Fonts"), None).on_click(Msg::Fonts);
//!         ui.form_action_row("tour", tr("Show Welcome Tour")).on_click(Msg::Tour);
//!     })
//!     .header(tr("Startup"))
//!     .note(tr("Private windows are never restored."));
//!     ui.form_section("look", |ui| {
//!         ui.form_row("theme", "", |ui| {
//!             ui.picture_picker("theme", &mut c.theme).radio().option(…);
//!         })
//!         .centered();
//!     });
//! });
//! ```
//!
//! - **Inset form** ([`Ui::inset_form`], iOS Settings): a column with `controls.form.margin`
//!   (20) to the pane's edges and `section_gap` (24) between cards. The pane behind it is
//!   [`Ui::grouped_background`]; the cards are white (light) or a raised grey (dark).
//! - **Section:** an optional caption (grey, 15 semibold) above a card (`box_radius` 24), rows
//!   inside, hairline separators between rows (`separator_width`, inset `separator_inset` on
//!   both sides) and an optional footnote (grey, 13) under it.
//! - **Row:** at least `row_height` (54) tall, the title (17 regular) at the left, the controls
//!   at the right. `.centered()` centres the controls in a tall row (picture cards); nav rows
//!   end in a grey value and a chevron, action rows are accent text.
//! - **Compact form** ([`Ui::form`]): the same parts at macOS sizes (`compact_*` tokens, 13 pt
//!   text, grey boxes); inside a sheet every form is compact.

use axion_config::Scheme;
use taffy::{
    AlignItems, Dimension, FlexDirection, JustifyContent, LengthPercentage, LengthPercentageAuto, Position,
};

use crate::key::IntoKey;
use crate::node::{Corner, NIL, NodeId, PaintOp, Role, Sense};
use crate::response::{Builder, Response, Widget};
use crate::theme::{ColorRole, TextRole};
use crate::ui::Ui;
use axion_icons::{Icon, Weight};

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
    controls: NodeId,
    top: bool,
    centered: bool,
    subtitle: bool,
}

/// The metrics and roles of the current form kind (inset or compact).
struct Metrics {
    inset: bool,
    margin: f32,
    section_gap: f32,
    header_top: f32,
    header_gap: f32,
    box_radius: f32,
    row_height: f32,
    pad_x: f32,
    pad_y: f32,
    min_pad_y: f32,
    label_gap: f32,
    control_gap: f32,
    separator_width: f32,
    note_gap: f32,
    chevron: f32,
    title: TextRole,
    caption: TextRole,
    note: TextRole,
    cell: ColorRole,
}

fn metrics<M>(ui: &Ui<M>) -> Metrics {
    let t = &ui.theme().theme.controls.form;
    let inset = ui.inset_form;
    let dark = ui.theme().theme.scheme == Scheme::Dark;
    Metrics {
        inset,
        margin: if inset { t.inset_margin } else { t.margin },
        section_gap: if inset { t.section_gap } else { t.compact_section_gap },
        header_top: t.header_top,
        header_gap: t.header_gap,
        box_radius: if inset { t.box_radius } else { t.compact_box_radius },
        row_height: if inset { t.row_height } else { t.compact_row_height },
        pad_x: if inset { t.row_padding_x } else { t.compact_padding_x },
        pad_y: if inset { t.row_padding_y } else { t.compact_padding_y },
        min_pad_y: if inset { t.min_padding_y } else { 0.0 },
        label_gap: t.label_gap,
        control_gap: t.control_gap,
        separator_width: t.separator_width,
        note_gap: t.note_gap,
        chevron: t.chevron_size,
        title: if inset { TextRole::FormTitle } else { TextRole::Body },
        caption: if inset { TextRole::FormCaption } else { TextRole::Headline },
        note: if inset { TextRole::FormNote } else { TextRole::Subheadline },
        cell: match (inset, dark) {
            (true, false) => ColorRole::ContentBackground,
            _ => ColorRole::GroupedBox,
        },
    }
}

impl<M> Ui<M> {
    /// A compact grouped form (macOS sizes); see [`crate::controls::form`].
    pub fn form(&mut self, key: impl IntoKey, children: impl FnOnce(&mut Ui<M>)) -> Builder<'_, M, Form> {
        let node = self.add_node(&key);
        let m = metrics(self);
        let style = self.style_mut(node);
        style.flex_direction = FlexDirection::Column;
        style.align_items = AlignItems::STRETCH;
        style.flex_shrink = 0.0;
        let pad = LengthPercentage::length(m.margin);
        style.padding = taffy::Rect { left: pad, right: pad, top: pad, bottom: pad };
        let gap = LengthPercentage::length(m.section_gap);
        style.gap = taffy::Size { width: gap, height: gap };
        self.with_parent(node, children);
        Builder::new(self, node, Form)
    }

    /// An iOS inset grouped form (Settings): large rows on rounded cards over
    /// [`Ui::grouped_background`].
    pub fn inset_form(
        &mut self,
        key: impl IntoKey,
        children: impl FnOnce(&mut Ui<M>),
    ) -> Builder<'_, M, Form> {
        let before = std::mem::replace(&mut self.inset_form, true);
        let node = self.form(key, children).node();
        self.inset_form = before;
        Builder::new(self, node, Form)
    }

    /// The colour behind an inset form's cards (iOS' grouped background).
    pub fn grouped_background(&self) -> ColorRole {
        match self.theme().theme.scheme {
            Scheme::Light => ColorRole::WindowBackground,
            Scheme::Dark => ColorRole::ContentBackground,
        }
    }

    /// A box of rows; `.header(..)` and `.note(..)` add text above and below it.
    pub fn form_section(
        &mut self,
        key: impl IntoKey,
        rows: impl FnOnce(&mut Ui<M>),
    ) -> Builder<'_, M, FormSection> {
        let node = self.add_node(&key);
        let m = metrics(self);
        let style = self.style_mut(node);
        style.flex_direction = FlexDirection::Column;
        style.align_items = AlignItems::STRETCH;
        style.flex_shrink = 0.0;
        let (header, boxed) = self.with_parent(node, |ui| {
            let header = ui.add_node(&"header");
            let style = ui.style_mut(header);
            style.flex_direction = FlexDirection::Row;
            style.padding.left = LengthPercentage::length(m.pad_x);
            style.padding.right = LengthPercentage::length(m.pad_x);
            let boxed = ui.add_node(&"box");
            let n = ui.node_mut(boxed);
            n.corner = Corner::Radius(m.box_radius);
            n.clip = true;
            let style = ui.style_mut(boxed);
            style.flex_direction = FlexDirection::Column;
            style.align_items = AlignItems::STRETCH;
            ui.paint(boxed, PaintOp::Fill { color: m.cell.into(), inset: 0.0 });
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
        let (node, row) = self.form_row_parts(&key, title, controls);
        Builder::new(self, node, row)
    }

    fn form_row_parts(
        &mut self,
        key: &impl IntoKey,
        title: &str,
        controls: impl FnOnce(&mut Ui<M>),
    ) -> (NodeId, FormRow) {
        let node = self.add_node(key);
        let m = metrics(self);
        let style = self.style_mut(node);
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::CENTER;
        style.position = Position::Relative;
        style.min_size.height = LengthPercentageAuto::length(m.row_height);
        let pad = LengthPercentage::length(m.pad_x);
        style.padding.left = pad;
        style.padding.right = pad;
        let gap = LengthPercentage::length(m.control_gap);
        style.gap = taffy::Size { width: gap, height: gap };
        let longest_word = title
            .split_whitespace()
            .map(|w| self.measure_text(w, m.title, false, None)[0])
            .fold(0.0_f32, f32::max)
            .ceil();
        let (title_node, controls_node) = self.with_parent(node, |ui| {
            let column = ui.add_node(&"title");
            let style = ui.style_mut(column);
            style.flex_direction = FlexDirection::Column;
            style.flex_grow = 1.0;
            style.flex_shrink = 1.0;
            // Long titles wrap instead of pushing the controls out, but never inside a word: the
            // title keeps the room of its longest word (a narrow window squeezes the controls
            // first).
            style.min_size.width = LengthPercentageAuto::length(longest_word);
            let gap = LengthPercentage::length(m.label_gap);
            style.gap = taffy::Size { width: gap, height: gap };
            if !title.is_empty() {
                ui.with_parent(column, |ui| {
                    ui.label(title).text_role(m.title);
                });
            }
            let controls_node = ui.add_node(&"controls");
            let style = ui.style_mut(controls_node);
            style.flex_direction = FlexDirection::Row;
            style.align_items = AlignItems::CENTER;
            style.flex_shrink = 0.0;
            let gap = LengthPercentage::length(m.control_gap);
            style.gap = taffy::Size { width: gap, height: gap };
            ui.with_parent(controls_node, controls);
            (column, controls_node)
        });
        let row = FormRow {
            title: title_node,
            controls: controls_node,
            top: false,
            centered: false,
            subtitle: false,
        };
        (node, row)
    }

    /// A row with a switch bound to `value`: the regular switch in an inset form (most of the
    /// row's height), the compact one in a compact form.
    pub fn form_switch(
        &mut self,
        key: impl IntoKey,
        title: &str,
        value: &mut bool,
    ) -> Builder<'_, M, FormRow> {
        let inset = self.inset_form;
        self.form_row(key, title, |ui| {
            let switch = ui.switch("switch", value);
            if !inset {
                switch.compact();
            }
        })
    }

    /// A row that opens something (a sub-page, a list): the title, then `value` in grey and a
    /// chevron at the right. Give it `.on_click(..)`.
    pub fn form_nav_row(
        &mut self,
        key: impl IntoKey,
        title: &str,
        value: Option<&str>,
    ) -> Builder<'_, M, FormRow> {
        let m = metrics(self);
        let (node, row) = self.form_row_parts(&key, title, |ui| {
            if let Some(value) = value {
                ui.label(value).text_role(m.title).secondary().shrink(1.0);
            }
            ui.form_chevron("chevron");
        });
        let n = self.node_mut(node);
        n.role = Role::Button;
        n.sense |= Sense::CLICK | Sense::FOCUS;
        Builder::new(self, node, row)
    }

    /// The grey chevron at the end of a nav row (for rows drawn by hand).
    pub fn form_chevron(&mut self, key: impl IntoKey) {
        let m = metrics(self);
        let node = self.add_node(&key);
        let style = self.style_mut(node);
        style.size.width = Dimension::length(m.chevron);
        style.size.height = Dimension::length(m.chevron);
        style.flex_shrink = 0.0;
        let color = ColorRole::TertiaryLabel.into();
        self.paint(
            node,
            PaintOp::Icon { icon: Icon::ChevronRight, weight: Weight::Bold, size: m.chevron, color },
        );
    }

    /// A row that is one action in accent text ("New Profile"). Give it `.on_click(..)` (or
    /// ask `.clicked()`).
    pub fn form_action_row(&mut self, key: impl IntoKey, text: &str) -> Builder<'_, M, FormRow> {
        self.action_row(&key, text, ColorRole::Accent)
    }

    /// An action row in red ("Delete Account…").
    pub fn form_destructive_row(&mut self, key: impl IntoKey, text: &str) -> Builder<'_, M, FormRow> {
        self.action_row(&key, text, ColorRole::Destructive)
    }

    fn action_row(&mut self, key: &impl IntoKey, text: &str, color: ColorRole) -> Builder<'_, M, FormRow> {
        let m = metrics(self);
        let (node, row) = self.form_row_parts(key, "", |ui| {
            ui.label(text).text_role(m.title).color(color);
        });
        let n = self.node_mut(node);
        n.role = Role::Button;
        n.sense |= Sense::CLICK | Sense::FOCUS;
        // The text starts where titles start.
        self.style_mut(row.title).display = taffy::Display::None;
        self.style_mut(row.controls).flex_grow = 1.0;
        Builder::new(self, node, row)
    }
}

impl<M> Builder<'_, M, FormSection> {
    /// The section's caption above the box (grey).
    pub fn header(mut self, text: &str) -> Self {
        let header = self.widget_mut().header;
        let m = metrics(self.ui());
        self.ui().with_parent(header, |ui| {
            let label = ui.label(text).text_role(m.caption);
            if m.inset { drop(label.secondary().emphasized()) } else { drop(label) }
        });
        self.widget_mut().has_header = true;
        self
    }

    /// Controls in the caption's place (after the caption, if any), centred on its line: a
    /// search field over a list. A caption before them takes the room they leave.
    pub fn header_with(mut self, content: impl FnOnce(&mut Ui<M>)) -> Self {
        let header = self.widget_mut().header;
        let m = metrics(self.ui());
        let ui = self.ui();
        let style = ui.style_mut(header);
        style.align_items = AlignItems::CENTER;
        let gap = LengthPercentage::length(m.control_gap);
        style.gap = taffy::Size { width: gap, height: gap };
        ui.with_parent(header, |ui| {
            // A caption already there grows; the controls follow it.
            let first = ui.arena.node(header.0).first_child;
            if first != NIL {
                let style = ui.style_mut(NodeId(first));
                style.flex_grow = 1.0;
                style.flex_shrink = 1.0;
            }
            content(ui);
        });
        self.widget_mut().has_header = true;
        self
    }

    /// A footnote under the box (grey).
    pub fn note(mut self, text: &str) -> Self {
        let node = self.node();
        let m = metrics(self.ui());
        self.ui().with_parent(node, |ui| {
            let note = ui.add_node(&"note");
            let style = ui.style_mut(note);
            style.margin.top = LengthPercentageAuto::length(m.note_gap);
            // A column that stretches its text to the card's width: long notes wrap there
            // (big text sizes, narrow panels) instead of running past the card's edge.
            style.flex_direction = FlexDirection::Column;
            style.align_items = AlignItems::STRETCH;
            style.padding.left = LengthPercentage::length(m.pad_x);
            style.padding.right = LengthPercentage::length(m.pad_x);
            ui.with_parent(note, |ui| {
                ui.label(text).text_role(m.note).secondary();
            });
        });
        self
    }
}

impl<M> Widget<M> for Form {}

impl<M> Widget<M> for FormSection {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, _response: &mut Response) {
        let m = metrics(ui);
        if self.has_header {
            // A header after another section gets extra room above it.
            let parent = ui.node(node).parent;
            let first = parent != NIL && ui.arena.node(parent).first_child == node.0;
            let style = ui.style_mut(self.header);
            style.margin.bottom = LengthPercentageAuto::length(m.header_gap);
            if !first {
                style.margin.top = LengthPercentageAuto::length(m.header_top);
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
                style.inset.left = LengthPercentageAuto::length(m.pad_x);
                style.inset.right = LengthPercentageAuto::length(m.pad_x);
                style.size.height = Dimension::length(m.separator_width);
                ui.paint(sep, PaintOp::Fill { color: ColorRole::Separator.into(), inset: 0.0 });
            });
        }
    }
}

impl<M> Builder<'_, M, FormRow> {
    /// A second line under the title (secondary).
    pub fn subtitle(mut self, text: &str) -> Self {
        let title = self.widget_mut().title;
        let m = metrics(self.ui());
        self.ui().with_parent(title, |ui| {
            ui.label(text).text_role(m.note).secondary();
        });
        self.widget_mut().subtitle = true;
        self
    }

    /// A second line under the title in `color` (a status: red for an error).
    pub fn subtitle_colored(mut self, text: &str, color: ColorRole) -> Self {
        let title = self.widget_mut().title;
        let m = metrics(self.ui());
        self.ui().with_parent(title, |ui| {
            ui.label(text).text_role(m.note).color(color);
        });
        self.widget_mut().subtitle = true;
        self
    }

    /// The title text in `color` (a status that is no fixed label, red for an error), for a row
    /// made with an empty title.
    pub fn title_colored(mut self, text: &str, color: ColorRole) -> Self {
        let title = self.widget_mut().title;
        let m = metrics(self.ui());
        self.ui().with_parent(title, |ui| {
            ui.label(text).text_role(m.title).color(color);
        });
        self
    }

    /// Title at the top left, the controls top right (lists).
    pub fn align_top(mut self) -> Self {
        self.widget_mut().top = true;
        self
    }

    /// The controls may shrink (to their own minimum) when the row is narrow, instead of
    /// pushing out of the box: a row of dots.
    pub fn shrinking_controls(mut self) -> Self {
        let controls = self.widget_mut().controls;
        let style = self.ui().style_mut(controls);
        style.flex_shrink = 1.0;
        style.min_size.width = LengthPercentageAuto::length(0.0);
        self
    }

    /// The controls centred across the row, padded above and below (picture cards).
    pub fn centered(mut self) -> Self {
        self.widget_mut().centered = true;
        self
    }
}

/// The interactive nodes under `id` (not looking inside them), at most `limit`.
fn controls_under<M>(ui: &Ui<M>, id: u32, out: &mut Vec<u32>, limit: usize) {
    for child in ui.arena.children(id) {
        if out.len() >= limit {
            return;
        }
        let n = ui.arena.node(child);
        if n.a11y.hidden {
            continue;
        }
        if n.sense.contains(Sense::FOCUS) || n.sense.contains(Sense::CLICK) {
            out.push(child);
        } else {
            controls_under(ui, child, out, limit);
        }
    }
}

impl<M> Widget<M> for FormRow {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, _response: &mut Response) {
        // Screen readers: a row's only control is named by the row's title (a switch, a
        // pop-up button, a field), and the title is not read a second time beside it.
        let mut controls = Vec::new();
        controls_under(ui, self.controls.0, &mut controls, 2);
        let title =
            ui.arena.children(self.title.0).find(|&c| ui.arena.node(c).role == Role::Label).and_then(|c| {
                ui.arena.ops(c).find_map(|op| match op {
                    PaintOp::Text { start, end, .. } => Some((c, (start, end))),
                    _ => None,
                })
            });
        if let ([control], Some((label, range))) = (controls.as_slice(), title) {
            let a = &mut ui.arena.node_mut(*control).a11y;
            if a.name.is_none() || a.name == a.placeholder {
                a.name = Some(range);
                ui.arena.node_mut(label).a11y.hidden = true;
            }
        }
        let m = metrics(ui);
        if self.centered {
            // No title column: the controls are centred in the whole row.
            ui.style_mut(self.title).display = taffy::Display::None;
            let style = ui.style_mut(self.controls);
            style.flex_grow = 1.0;
            // Never wider than the row: the cards wrap (or shrink) instead of leaving the box.
            style.flex_shrink = 1.0;
            style.min_size.width = LengthPercentageAuto::length(0.0);
            style.justify_content = JustifyContent::CENTER;
        }
        let style = ui.style_mut(node);
        if self.top {
            style.align_items = AlignItems::FLEX_START;
        }
        let pad = if self.top || self.subtitle || self.centered { m.pad_y } else { m.min_pad_y };
        let pad = LengthPercentage::length(pad);
        style.padding.top = pad;
        style.padding.bottom = pad;
    }
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Scheme};

    use crate::{FrameInfo, Prim, Ui};

    fn screen(ui: &mut Ui<()>, inset: bool) {
        let mut on = true;
        let body = |ui: &mut Ui<()>| {
            ui.form_section("a", |ui| {
                ui.form_row("one", "One", |_| {});
                ui.form_switch("two", "Two", &mut on);
                ui.form_row("three", "Three", |_| {}).subtitle("More words");
            })
            .header("Header")
            .note("A note");
            ui.form_section("b", |ui| {
                ui.form_row("four", "Four", |_| {});
                ui.form_nav_row("five", "Five", Some("Value"));
                ui.form_action_row("six", "Six");
            })
            .header("Second");
        };
        if inset { ui.inset_form("f", body) } else { ui.form("f", body) }.width(400.0);
    }

    fn built(inset: bool) -> Ui<()> {
        let mut ui: Ui<()> = Ui::new(crate::KitTheme::from_config(&Config::default(), Scheme::Light));
        let info = FrameInfo { viewport: [400.0, 600.0], scale: 2.0, time: 0.0 };
        ui.frame(info, |ui| screen(ui, inset));
        ui.frame(info, |ui| screen(ui, inset));
        ui
    }

    #[test]
    fn inset_metrics() {
        let ui = built(true);
        let t = Config::default().controls.form;
        let rect = |path: &str| ui.rect_of(Ui::<()>::key_for(path)).expect(path);
        let boxed = rect("f/a/box");
        assert_eq!((boxed.x, boxed.w), (t.inset_margin, 400.0 - 2.0 * t.inset_margin), "{boxed:?}");
        for row in ["f/a/box/one", "f/a/box/two", "f/b/box/four", "f/b/box/five", "f/b/box/six"] {
            assert!(rect(row).h >= t.row_height, "{row}: {:?}", rect(row));
        }
        assert_eq!(rect("f/a/box/one").h, t.row_height);
        assert!(rect("f/a/box/three").h > t.row_height);
        let sep = rect("f/a/box/two/separator");
        let inset = t.row_padding_x;
        assert_eq!((sep.x, sep.w, sep.y), (boxed.x + inset, boxed.w - 2.0 * inset, rect("f/a/box/two").y));
        assert!(ui.rect_of(Ui::<()>::key_for("f/a/box/one/separator")).is_none());
        // The second box's caption has room above it.
        let gap = rect("f/b/header").y - (rect("f/a/note").y + rect("f/a/note").h);
        assert_eq!(gap, t.section_gap + t.header_top);
        // The nav row's chevron sits at the row's right end.
        let chevron = rect("f/b/box/five/controls/chevron");
        assert_eq!(chevron.x + chevron.w, boxed.x + boxed.w - t.row_padding_x);
        // The box is drawn with the large radius (px at scale 2).
        let px = |v: f32| v * 2.0;
        let found = ui.draw_list().layers().iter().flat_map(|l| l.prims.iter()).any(|p| {
            matches!(*p, Prim::Rect { rect, radius, .. }
                if rect.w == px(boxed.w) && rect.h == px(boxed.h) && radius == px(t.box_radius))
        });
        assert!(found, "box fill with radius {}", t.box_radius);
    }

    #[test]
    fn compact_metrics() {
        let ui = built(false);
        let t = Config::default().controls.form;
        let rect = |path: &str| ui.rect_of(Ui::<()>::key_for(path)).expect(path);
        assert_eq!(rect("f/a/box/one").h, t.compact_row_height);
        let sep = rect("f/a/box/two/separator");
        assert_eq!(sep.x, t.margin + t.compact_padding_x);
    }
}

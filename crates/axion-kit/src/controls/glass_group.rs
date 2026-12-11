//! Toolbar buttons and the glass group they share (spec §3.2, §3.14). (WP-C1)
//!
//! # Usage
//!
//! ```ignore
//! // One glass capsule (36 tall) for several cells, a thin divider between them.
//! ui.glass_group("nav", |ui| {
//!     ui.toolbar_button("back", Icon::ChevronLeft).on_click(Msg::Back);
//!     ui.toolbar_button("forward", Icon::ChevronRight).enabled(can_go_forward);
//! })
//! .dividers();
//!
//! // Alone, a toolbar button is its own glass circle (or capsule, with a label).
//! ui.toolbar_button("share", Icon::Share).on_click(Msg::Share);
//! ui.toolbar_button("done", Icon::Check).label("Done").prominent().on_click(Msg::Done);
//! ```
//!
//! Hovering a cell washes it with the label colour (`controls.toolbar.hover_fill`), pressing
//! deepens the wash (`press_fill`) and lights the group's glass at the press point; a click
//! bounces the whole capsule. Sizes come from `[layout]` (`capsule_height`,
//! `toolbar_cell_width`) and `controls.toolbar`.

use axion_icons::{Icon, Weight};
use taffy::{
    AlignItems, Dimension, FlexDirection, JustifyContent, LengthPercentage, LengthPercentageAuto, Position,
};

use crate::controls::button::bounce;
use crate::controls::common::{interaction, prominent_glass, wash};
use crate::key::IntoKey;
use crate::node::{Corner, GlassSpec, NIL, NodeId, PaintOp, Role, Sense, TextAlign};
use crate::response::{Builder, Label, Response, Widget};
use crate::theme::{ColorRole, TextRole};
use crate::ui::Ui;

/// One glass capsule holding toolbar cells (see the module docs).
#[derive(Debug, Default)]
pub struct GlassGroup {
    dividers: bool,
}

/// A toolbar button: a cell of a [`GlassGroup`], or alone its own glass (see the module docs).
#[derive(Debug, Default)]
pub struct ToolbarButton {
    icon: Option<Icon>,
    label: Option<(u32, u32)>,
    prominent: bool,
    /// The glyph's colour instead of the label colour.
    ink: Option<crate::node::Ink>,
    /// A thin progress line under the glyph (0-1).
    progress: Option<f32>,
}

impl<M> Ui<M> {
    /// A glass capsule whose toolbar buttons share it.
    pub fn glass_group(
        &mut self,
        key: impl IntoKey,
        cells: impl FnOnce(&mut Ui<M>),
    ) -> Builder<'_, M, GlassGroup> {
        let node = self.add_node(&key);
        let height = self.theme().layout.capsule_height;
        let n = self.node_mut(node);
        n.glass = Some(GlassSpec::new(1));
        n.corner = Corner::Capsule;
        n.bounce = true;
        n.role = Role::Group;
        let style = self.style_mut(node);
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::CENTER;
        style.flex_shrink = 0.0;
        style.size.height = Dimension::length(height);
        self.with_parent(node, cells);
        Builder::new(self, node, GlassGroup::default())
    }

    /// A toolbar button with a glyph; see the module docs.
    pub fn toolbar_button(&mut self, key: impl IntoKey, icon: Icon) -> Builder<'_, M, ToolbarButton> {
        let node = self.add_node(&key);
        let n = self.node_mut(node);
        n.sense |= Sense::CLICK | Sense::FOCUS;
        n.role = Role::Button;
        Builder::new(self, node, ToolbarButton { icon: Some(icon), ..ToolbarButton::default() })
    }
}

impl<M> Builder<'_, M, GlassGroup> {
    /// Thin dividers between the cells (`controls.toolbar.divider_width`, inset
    /// `divider_inset`), like Safari's back/forward capsule.
    pub fn dividers(mut self) -> Self {
        self.widget_mut().dividers = true;
        self
    }
}

impl<M> Builder<'_, M, ToolbarButton> {
    /// Text after the glyph (the button grows into a capsule).
    pub fn label(mut self, text: &str) -> Self {
        let text = self.ui().push_text(text);
        self.widget_mut().label = Some(text);
        self
    }

    /// Only the text, no glyph.
    pub fn text_only(mut self) -> Self {
        self.widget_mut().icon = None;
        self
    }

    /// Accent glass (a standalone button only: the primary action of the toolbar).
    pub fn prominent(mut self) -> Self {
        self.widget_mut().prominent = true;
        self
    }

    /// Draws the glyph in `ink` (a state colour: Shields on, a recording indicator).
    pub fn ink(mut self, ink: impl Into<crate::node::Ink>) -> Self {
        self.widget_mut().ink = Some(ink.into());
        self
    }

    /// A thin accent line under the glyph showing `progress` (0-1), like Safari's downloads
    /// button while a download runs.
    pub fn progress(mut self, progress: Option<f32>) -> Self {
        self.widget_mut().progress = progress.map(|p| p.clamp(0.0, 1.0));
        self
    }
}

impl<M> Widget<M> for GlassGroup {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, _response: &mut Response) {
        if !self.dividers {
            return;
        }
        let t = &ui.theme().theme.controls.toolbar;
        let (width, inset) = (t.divider_width, t.divider_inset);
        let height = (ui.theme().layout.capsule_height - 2.0 * inset).max(0.0);
        // A divider sits on the left edge of every cell but the first; it fades while a cell
        // next to it shows its wash.
        let mut prev = NIL;
        let mut cell = ui.arena.node(node.0).first_child;
        while cell != NIL {
            let next = ui.arena.node(cell).next_sibling;
            if prev != NIL {
                let left = interaction(ui, NodeId(prev));
                let right = interaction(ui, NodeId(cell));
                let wash = left.hover.max(left.press).max(right.hover).max(right.press).clamp(0.0, 1.0);
                ui.with_parent(NodeId(cell), |ui| {
                    let d = ui.add_auto_node("divider");
                    let style = ui.style_mut(d);
                    style.position = Position::Absolute;
                    style.inset.left = LengthPercentageAuto::length(-0.5 * width);
                    style.inset.top = LengthPercentageAuto::length(inset);
                    style.size =
                        taffy::Size { width: Dimension::length(width), height: Dimension::length(height) };
                    let color = crate::node::Ink::from(ColorRole::Separator).opacity(1.0 - wash);
                    ui.paint(d, PaintOp::Fill { color, inset: 0.0 });
                });
            }
            prev = cell;
            cell = next;
        }
    }
}

impl<M> Widget<M> for ToolbarButton {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, response: &mut Response) {
        let layout = &ui.theme().layout;
        let (height, cell) = (layout.capsule_height, layout.toolbar_cell_width);
        let glyph = ui.theme().theme.controls.toolbar.glyph_size;
        let (hover_fill, press_fill) = {
            let t = &ui.theme().theme.controls.toolbar;
            (t.hover_fill, t.press_fill)
        };
        // Text starts where a glyph would: the glyph's margin in its cell.
        let margin = 0.5 * (cell - glyph);
        let parent = ui.node(node).parent;
        let group = (parent != NIL && ui.arena.node(parent).glass.is_some()).then_some(NodeId(parent));

        let style = ui.style_mut(node);
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::CENTER;
        style.justify_content = JustifyContent::CENTER;
        style.flex_shrink = 0.0;
        style.size.height = Dimension::length(height);
        if self.label.is_none() {
            style.size.width = Dimension::length(cell);
        } else {
            let pad = LengthPercentage::length(margin);
            style.padding.left = pad;
            style.padding.right = pad;
            let gap = LengthPercentage::length(0.5 * margin);
            style.gap = taffy::Size { width: gap, height: gap };
        }
        let round = if self.label.is_none() { Corner::Circle } else { Corner::Capsule };
        ui.node_mut(node).corner = round;

        let state = interaction(ui, node);
        let prominent = self.prominent && group.is_none();
        match group {
            Some(group) => {
                // A cell: the wash; the group's glass lights up and bounces.
                wash(ui, node, state, hover_fill, press_fill);
                if state.pressed {
                    let press_in = ui.motion(axion_anim::MotionToken::PressIn);
                    let point = ui.node_state(node).press_point;
                    let s = ui.node_state(group);
                    s.press_point = point;
                    s.press.animate_to(1.0, press_in);
                    ui.mark_animating();
                }
                if response.clicked() {
                    bounce(ui, group);
                }
            }
            None => {
                let n = ui.node_mut(node);
                n.glass = Some(n.glass.unwrap_or_else(|| GlassSpec::new(1)));
                n.bounce = true;
                if prominent {
                    prominent_glass(ui, node, ColorRole::Accent, state);
                } else {
                    wash(ui, node, state, hover_fill, press_fill);
                }
                if response.clicked() {
                    bounce(ui, node);
                }
            }
        }

        let ink = if prominent { ColorRole::OnAccent } else { ColorRole::Label };
        let glyph_ink = self.ink.unwrap_or_else(|| ink.into());
        let (icon, label, progress) = (self.icon, self.label, self.progress);
        let (bar_h, bar_inset) = {
            let a = &ui.theme().theme.controls.text_field.address;
            (a.progress_height, a.progress_inset)
        };
        ui.with_parent(node, |ui| {
            if let Some(icon) = icon {
                let n = ui.add_auto_node("icon");
                let s = ui.style_mut(n);
                s.size = taffy::Size { width: Dimension::length(glyph), height: Dimension::length(glyph) };
                s.flex_shrink = 0.0;
                ui.node_mut(n).role = Role::Image;
                ui.paint(n, PaintOp::Icon { icon, weight: Weight::Regular, size: glyph, color: glyph_ink });
            }
            if let Some(p) = progress {
                // Under the glyph, as wide as the glyph's margin leaves.
                let track = ui.add_auto_node("progress");
                ui.node_mut(track).corner = Corner::Capsule;
                let s = ui.style_mut(track);
                s.position = Position::Absolute;
                s.inset.left = LengthPercentageAuto::length(margin);
                s.inset.right = LengthPercentageAuto::length(margin);
                s.inset.bottom = LengthPercentageAuto::length(0.5 * bar_inset);
                s.size.height = Dimension::length(bar_h);
                ui.paint(track, PaintOp::Fill { color: ColorRole::Fill1.into(), inset: 0.0 });
                ui.with_parent(track, |ui| {
                    let bar = ui.add_auto_node("bar");
                    ui.node_mut(bar).corner = Corner::Capsule;
                    let s = ui.style_mut(bar);
                    s.size = taffy::Size { width: Dimension::percent(p), height: Dimension::percent(1.0) };
                    ui.paint(bar, PaintOp::Fill { color: ColorRole::Accent.into(), inset: 0.0 });
                });
            }
            if let Some(text) = label {
                let n = ui.add_auto_node("label");
                let widget = Label {
                    text,
                    role: TextRole::Chrome,
                    color: ink,
                    emphasized: false,
                    align: TextAlign::Center,
                };
                drop(Builder::new(ui, n, widget));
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

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Msg {
        Back,
        Forward,
        Share,
    }

    fn info(time: f32) -> FrameInfo {
        FrameInfo { viewport: [600.0, 200.0], scale: 1.0, time }
    }

    fn toolbar(ui: &mut Ui<Msg>) {
        ui.row("bar", |ui| {
            ui.glass_group("nav", |ui| {
                ui.toolbar_button("back", Icon::ChevronLeft).on_click(Msg::Back);
                ui.toolbar_button("forward", Icon::ChevronRight).on_click(Msg::Forward);
            })
            .dividers();
            ui.toolbar_button("share", Icon::Share).on_click(Msg::Share);
        })
        .gap(8.0);
    }

    fn key(path: &str) -> crate::KeyId {
        Ui::<Msg>::key_for(path)
    }

    #[test]
    fn a_group_is_one_capsule_of_cells() {
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        ui.frame(info(0.0), toolbar);
        // Read from the tokens: the toolbar's sizes are a user preference (raised over macOS's).
        let (cell, h) = (ui.theme().layout.toolbar_cell_width, ui.theme().layout.capsule_height);
        let inset = ui.theme().theme.controls.toolbar.divider_inset;
        let nav = ui.rect_of(key("bar/nav")).expect("nav");
        assert_eq!((nav.w, nav.h), (2.0 * cell, h), "two cells, the divider takes no room");
        let share = ui.rect_of(key("bar/share")).expect("share");
        assert_eq!((share.x, share.w, share.h), (2.0 * cell + 8.0, cell, h));
        let glass = &ui.draw_list().layer(Level::CHROME).glass;
        assert_eq!(glass.shapes.len(), 2, "one per group and one for the lone button");
        let divider = ui
            .draw_list()
            .prims()
            .find_map(|p| match p {
                Prim::Rect { rect, .. } if rect.w <= 1.0 => Some(*rect),
                _ => None,
            })
            .expect("divider");
        assert_eq!((divider.x, divider.y, divider.h), (cell - 0.5, inset, h - 2.0 * inset));
    }

    #[test]
    fn hover_washes_the_cell_and_press_lights_and_bounces_the_group() {
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        ui.frame(info(0.0), toolbar);
        let (cell, h) = (ui.theme().layout.toolbar_cell_width, ui.theme().layout.capsule_height);
        ui.push_input(InputEvent::PointerMoved([1.5 * cell, 0.5 * h]));
        ui.frame(info(0.1), toolbar);
        ui.frame(info(1.0), toolbar);
        let hover_fill = ui.theme().theme.controls.toolbar.hover_fill;
        let label = ui.theme().color(ColorRole::Label)[3];
        let wash = ui.draw_list().prims().find_map(|p| match p {
            Prim::Rect { rect, color, .. } if rect.w == cell => Some((*rect, color[3])),
            _ => None,
        });
        let (rect, alpha) = wash.expect("wash");
        assert_eq!(rect.x, cell, "on the forward cell");
        assert!((alpha - hover_fill * label).abs() < 1e-3, "{alpha}");

        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.frame(info(1.1), toolbar);
        ui.frame(info(1.3), toolbar);
        let shape = ui.draw_list().layer(Level::CHROME).glass.shapes[0];
        let press = shape.press.expect("the group glows");
        assert!(press.strength > 0.5 && press.point[0] > cell, "{press:?}");
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        ui.frame(info(1.35), toolbar);
        assert_eq!(ui.drain_messages().collect::<Vec<_>>(), [Msg::Forward]);
        ui.frame(info(1.4), toolbar);
        let w = ui.draw_list().layer(Level::CHROME).glass.shapes[0].rect.w;
        assert!(w > 2.0 * cell, "the capsule bounces: {w}");
    }
}

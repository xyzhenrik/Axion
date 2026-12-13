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
//! Hovering a cell lights the glass around the pointer (`controls.hover_shine`); pressing adds
//! nothing; a click bounces the whole capsule if `controls.buttons.click_bounce` is on. Sizes
//! come from `[layout]` (`capsule_height`, `toolbar_cell_width`) and `controls.toolbar`.
//!
//! Two shape changes stay animated (by key, from what the kit kept of the last frame):
//! - **Split:** a cell that comes into an existing capsule emerges from its neighbour while the
//!   capsule grows, and slides back into it when it goes (`motion.split`). The capsule's frame
//!   follows only such a change; a window resize moves it at once.
//! - **Swap:** a button whose glyph changes (reload ↔ stop) stays where it is, swells briefly
//!   and cross-swaps the glyph (`motion.swap`, `motion.swap_swell`).
//!
//! Reduce Motion: both at once.

use axion_icons::{Icon, Weight};
use taffy::{
    AlignItems, Dimension, FlexDirection, JustifyContent, LengthPercentage, LengthPercentageAuto, Position,
};

use crate::controls::button::bounce;
use crate::controls::common::{interaction, prominent_glass, shine, split_children, swap_glyph};
use crate::key::IntoKey;
use crate::node::{Corner, GlassSpec, NIL, NodeId, PaintOp, Role, Sense, Shine, TextAlign};
use crate::response::{Builder, Label, Response, Widget};
use crate::theme::{ColorRole, TextRole};
use crate::ui::Ui;

/// One glass capsule holding toolbar cells (see the module docs).
#[derive(Debug, Default)]
pub struct GlassGroup {
    dividers: bool,
    /// The capsule's height instead of the toolbar's (`.diameter(..)`).
    height: Option<f32>,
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
    /// A round button of this diameter instead of the toolbar's capsule height (the glyph
    /// scales with it).
    diameter: Option<f32>,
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

    /// A smaller (or larger) capsule `diameter` pt tall; give its buttons the same
    /// `.diameter(..)` (a panel's back/forward pill beside its round close button).
    pub fn diameter(mut self, diameter: f32) -> Self {
        let node = self.node();
        self.ui().style_mut(node).size.height = Dimension::length(diameter);
        self.widget_mut().height = Some(diameter);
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

    /// A round glyph button of `diameter` pt instead of the toolbar size; the glyph scales
    /// with it (the close button of a panel's corner).
    pub fn diameter(mut self, diameter: f32) -> Self {
        self.widget_mut().diameter = Some(diameter);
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
        // A cell that comes or goes splits off its neighbour (`motion.split`).
        split_children(ui, node);
        if !self.dividers {
            return;
        }
        let t = &ui.theme().theme.controls.toolbar;
        let (width, inset) = (t.divider_width, t.divider_inset);
        let capsule = self.height.unwrap_or(ui.theme().layout.capsule_height);
        let height = (capsule - 2.0 * inset).max(0.0);
        // A divider sits on the left edge of every cell but the first.
        let mut prev = NIL;
        let mut cell = ui.arena.node(node.0).first_child;
        while cell != NIL {
            let next = ui.arena.node(cell).next_sibling;
            if prev != NIL {
                ui.with_parent(NodeId(cell), |ui| {
                    let d = ui.add_auto_node("divider");
                    let style = ui.style_mut(d);
                    style.position = Position::Absolute;
                    style.inset.left = LengthPercentageAuto::length(-0.5 * width);
                    style.inset.top = LengthPercentageAuto::length(inset);
                    style.size =
                        taffy::Size { width: Dimension::length(width), height: Dimension::length(height) };
                    let color = crate::node::Ink::from(ColorRole::Separator);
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
        let (mut height, mut cell) = (layout.capsule_height, layout.toolbar_cell_width);
        let mut glyph = ui.theme().theme.controls.toolbar.glyph_size;
        if let Some(d) = self.diameter.filter(|d| *d > 0.0) {
            glyph *= d / height;
            (height, cell) = (d, d);
        }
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
            Some(group) if ui.node(group).no_shine => {
                // A button inside a field: it swells itself (the field never does) and the
                // field's glass lights up around it only while it is pressed.
                shine(ui, node, Shine::Container);
                ui.node_mut(node).bounce = true;
                if response.press_began() {
                    bounce(ui, node);
                }
            }
            Some(group) => {
                // A cell: the group's glass lights up around the pointer (and swells).
                shine(ui, node, Shine::Container);
                if response.press_began() {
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
                    shine(ui, node, Shine::Own);
                }
                if response.press_began() {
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
                swap_glyph(ui, node, n, icon, Weight::Regular, glyph, glyph_ink);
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
                    ink: None,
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
    fn hover_lights_the_group_glass_at_the_pointer_and_a_press_pulses_and_swells() {
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        ui.frame(info(0.0), toolbar);
        let (cell, h) = (ui.theme().layout.toolbar_cell_width, ui.theme().layout.capsule_height);
        let rests = fills(&ui);
        let p = [1.5 * cell, 0.5 * h];
        ui.push_input(InputEvent::PointerMoved(p));
        ui.frame(info(0.1), toolbar);
        ui.frame(info(1.0), toolbar);
        let shapes = &ui.draw_list().layer(Level::CHROME).glass.shapes;
        let shine = shapes[0].press.expect("the group's glass lights up");
        assert_eq!((shine.point, shine.strength), (p, 1.0));
        assert!(shapes[1].press.is_none(), "not the lone button");
        assert_eq!(fills(&ui), rests, "no wash");

        // The light follows the pointer within the group.
        let q = [0.5 * cell, 0.5 * h];
        ui.push_input(InputEvent::PointerMoved(q));
        ui.frame(info(1.01), toolbar);
        ui.frame(info(2.0), toolbar);
        let shine = ui.draw_list().layer(Level::CHROME).glass.shapes[0].press.expect("shine");
        assert!((shine.point[0] - q[0]).abs() < 0.1, "{shine:?}");

        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.frame(info(2.1), toolbar);
        ui.frame(info(2.16), toolbar);
        let pressed = ui.draw_list().layer(Level::CHROME).glass.shapes[0];
        let pulse = pressed.press.expect("still lit");
        assert!(pulse.strength > shine.strength, "a held button's shine pulses: {pulse:?}");
        assert!(pressed.rect.w > 2.0 * cell, "the group swells: {:?}", pressed.rect);
        // (Its divider swells with it; no fill is added.)
        assert_eq!(fills(&ui).len(), rests.len(), "no press wash");
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        ui.frame(info(2.35), toolbar);
        assert_eq!(ui.drain_messages().collect::<Vec<_>>(), [Msg::Back]);
        ui.frame(info(4.0), toolbar);
        let settled = ui.draw_list().layer(Level::CHROME).glass.shapes[0];
        assert_eq!(settled.rect.w, 2.0 * cell, "settles back");
        assert_eq!(settled.press.map(|p| p.strength), Some(1.0), "back to the hover shine");

        // Leaving fades it out.
        ui.push_input(InputEvent::PointerMoved([500.0, 150.0]));
        ui.frame(info(2.5), toolbar);
        ui.frame(info(4.0), toolbar);
        assert!(ui.draw_list().layer(Level::CHROME).glass.shapes[0].press.is_none(), "faded out");
    }

    #[test]
    fn flat_mode_fills_the_hovered_cell_without_a_shine() {
        let mut config = Config::default();
        config.glass.style = axion_config::GlassStyle::Flat;
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&config, Scheme::Dark));
        ui.frame(info(0.0), toolbar);
        let (cell, h) = (ui.theme().layout.toolbar_cell_width, ui.theme().layout.capsule_height);
        ui.push_input(InputEvent::PointerMoved([1.5 * cell, 0.5 * h]));
        ui.frame(info(0.1), toolbar);
        ui.frame(info(1.0), toolbar);
        let prims: Vec<_> = ui.draw_list().prims().copied().collect();
        assert!(!prims.iter().any(|p| matches!(p, Prim::Shadow { offset_y, .. } if *offset_y == 0.0)));
        let opacity = ui.theme().theme.controls.hover_fill.opacity_dark;
        let hit = prims.iter().any(|p| {
            matches!(p, Prim::Rect { rect, color, .. }
                if (rect.x, rect.w) == (cell, cell) && (color[3] - opacity * ui.theme().color(ColorRole::Label)[3]).abs() < 1e-3)
        });
        assert!(hit, "the cell's own fill: {prims:?}");
    }

    fn fills(ui: &Ui<Msg>) -> Vec<Prim> {
        ui.draw_list().prims().filter(|p| matches!(p, Prim::Rect { .. })).copied().collect()
    }

    /// A capsule of `cells` cells (back, forward, home), right-aligned in a 600 pt bar.
    fn capsule(ui: &mut Ui<Msg>, cells: usize) {
        ui.row("bar", |ui| {
            ui.spacer();
            ui.glass_group("nav", |ui| {
                ui.toolbar_button("back", Icon::ChevronLeft).on_click(Msg::Back);
                if cells > 1 {
                    ui.toolbar_button("forward", Icon::ChevronRight).on_click(Msg::Forward);
                }
                if cells > 2 {
                    ui.toolbar_button("home", Icon::House);
                }
            });
        })
        .width(600.0);
    }

    fn icons(ui: &Ui<Msg>) -> Vec<(Icon, crate::Rect, f32)> {
        ui.draw_list()
            .prims()
            .filter_map(|p| match p {
                Prim::Icon { icon, rect, color, .. } => Some((*icon, *rect, color[3])),
                _ => None,
            })
            .collect()
    }

    fn chrome_glass(ui: &Ui<Msg>) -> crate::Rect {
        ui.draw_list().layer(Level::CHROME).glass.shapes[0].rect
    }

    /// One glass button becoming two: the new cell comes out of the one before it while the
    /// capsule grows (`motion.split`), and slides back into it when it goes. Reduce Motion: at
    /// once.
    #[test]
    fn a_new_cell_splits_off_its_neighbour_and_goes_back_into_it() {
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let cell = ui.theme().layout.toolbar_cell_width;
        for t in [0.0, 0.5] {
            ui.frame(info(t), |ui| capsule(ui, 1));
        }
        let one = chrome_glass(&ui);
        assert_eq!((one.x, one.w), (600.0 - cell, cell));
        // The second cell appears: at first it lies on the first, faint; the capsule still has
        // its old frame.
        ui.frame(info(0.6), |ui| capsule(ui, 2));
        let glass = chrome_glass(&ui);
        assert!((glass.w - cell).abs() < 2.0 && (glass.x - one.x).abs() < 2.0, "{glass:?}");
        let i = icons(&ui);
        let back = i.iter().find(|x| x.0 == Icon::ChevronLeft).expect("back");
        let fwd = i.iter().find(|x| x.0 == Icon::ChevronRight).expect("forward");
        assert!((fwd.1.x - back.1.x).abs() < 2.0, "emerges from back: {back:?} {fwd:?}");
        assert!(fwd.2 < 0.2, "faint at first: {fwd:?}");
        // Half way: the capsule is growing to the left, the new cell on its way out.
        for k in 1..=6 {
            ui.frame(info(0.6 + k as f32 / 120.0), |ui| capsule(ui, 2));
        }
        let glass = chrome_glass(&ui);
        assert!(glass.w > cell + 4.0 && glass.w < 2.0 * cell - 4.0, "growing: {glass:?}");
        // Settled: two cells side by side in a capsule twice as wide.
        ui.frame(info(1.6), |ui| capsule(ui, 2));
        ui.frame(info(2.0), |ui| capsule(ui, 2));
        let glass = chrome_glass(&ui);
        assert_eq!((glass.x, glass.w), (600.0 - 2.0 * cell, 2.0 * cell));
        let i = icons(&ui);
        let back = i.iter().find(|x| x.0 == Icon::ChevronLeft).expect("back");
        let fwd = i.iter().find(|x| x.0 == Icon::ChevronRight).expect("forward");
        assert!((fwd.1.x - back.1.x - cell).abs() < 0.01 && fwd.2 == back.2, "{back:?} {fwd:?}");

        // It goes: the capsule shrinks, the cell slides back into its neighbour and fades.
        ui.frame(info(3.0), |ui| capsule(ui, 1));
        for k in 1..=6 {
            ui.frame(info(3.0 + k as f32 / 120.0), |ui| capsule(ui, 1));
        }
        let glass = chrome_glass(&ui);
        assert!(glass.w > cell + 4.0 && glass.w < 2.0 * cell - 4.0, "shrinking: {glass:?}");
        let i = icons(&ui);
        let back = i.iter().find(|x| x.0 == Icon::ChevronLeft).expect("back");
        let fwd = i.iter().find(|x| x.0 == Icon::ChevronRight).expect("the leaving cell");
        assert!(fwd.1.x - back.1.x < cell - 4.0 && fwd.2 < 0.8 * back.2, "{back:?} {fwd:?}");
        ui.frame(info(4.0), |ui| capsule(ui, 1));
        ui.frame(info(4.5), |ui| capsule(ui, 1));
        assert_eq!(chrome_glass(&ui).w, cell);
        assert!(!icons(&ui).iter().any(|x| x.0 == Icon::ChevronRight), "gone");

        // A capsule that appears with all its cells does not split; a resize moves it at once.
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        ui.frame(info(0.0), |ui| capsule(ui, 3));
        assert_eq!(chrome_glass(&ui).w, 3.0 * cell);
        let i = icons(&ui);
        assert!(i.iter().all(|x| x.2 == i[0].2 && x.2 > 0.5));

        // Reduce Motion: at once.
        let mut config = Config::default();
        config.preferences.accessibility.reduce_motion = true;
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&config, Scheme::Light));
        ui.frame(info(0.0), |ui| capsule(ui, 1));
        ui.frame(info(0.5), |ui| capsule(ui, 2));
        assert_eq!(chrome_glass(&ui).w, 2.0 * cell);
        let i = icons(&ui);
        let fwd = i.iter().find(|x| x.0 == Icon::ChevronRight).expect("forward");
        assert!(fwd.2 > 0.5 && (fwd.1.x - (600.0 - cell)).abs() < cell, "{fwd:?}");
    }

    /// A button whose glyph changes keeps its place: it swells (`motion.swap_swell`) and the
    /// glyphs cross-swap, then it settles. Reduce Motion: the glyph changes at once.
    #[test]
    fn a_changed_glyph_swaps_in_place_with_a_swell() {
        let bar = |icon: Icon| {
            move |ui: &mut Ui<Msg>| {
                ui.row("bar", |ui| {
                    ui.toolbar_button("reload", icon).on_click(Msg::Share);
                })
                .padding(20.0);
            }
        };
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        for t in [0.0, 0.5] {
            ui.frame(info(t), bar(Icon::ArrowClockwise));
        }
        let rest = chrome_glass(&ui);
        ui.frame(info(1.0), bar(Icon::X));
        let mut peak: f32 = 0.0;
        let mut both = false;
        for k in 1..=24 {
            ui.frame(info(1.0 + k as f32 / 120.0), bar(Icon::X));
            let g = chrome_glass(&ui);
            assert!((g.center()[0] - rest.center()[0]).abs() < 0.01, "in place: {g:?}");
            assert!((g.center()[1] - rest.center()[1]).abs() < 0.01, "in place: {g:?}");
            peak = peak.max(g.w / rest.w);
            let i = icons(&ui);
            both |= i.len() == 2
                && i.iter().any(|x| x.0 == Icon::ArrowClockwise)
                && i.iter().any(|x| x.0 == Icon::X);
        }
        let swell = ui.theme().theme.motion.swap_swell;
        assert!(peak > 1.0 + 0.8 * (swell - 1.0) && peak <= swell + 0.001, "swells: {peak}");
        assert!(both, "the glyphs cross-swap");
        ui.frame(info(2.0), bar(Icon::X));
        ui.frame(info(2.5), bar(Icon::X));
        assert_eq!(chrome_glass(&ui), rest, "settles back");
        let i = icons(&ui);
        assert_eq!(i.len(), 1);
        assert_eq!(i[0].0, Icon::X);

        // Reduce Motion: no swell, no cross-swap.
        let mut config = Config::default();
        config.preferences.accessibility.reduce_motion = true;
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&config, Scheme::Light));
        ui.frame(info(0.0), bar(Icon::ArrowClockwise));
        ui.frame(info(0.5), bar(Icon::X));
        assert_eq!(chrome_glass(&ui), rest);
        let i = icons(&ui);
        assert_eq!((i.len(), i[0].0), (1, Icon::X));
    }
}

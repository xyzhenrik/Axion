//! Picture pickers and accent dots (spec §5.2): System Settings' visual choices. (WP-C6)
//!
//! ```ignore
//! ui.picture_picker("theme", &mut c.appearance.theme)
//!     .option(ThemeMode::Light, tr("Light"), Picture::WindowLight)
//!     .option(ThemeMode::Dark, tr("Dark"), Picture::WindowDark)
//!     .option(ThemeMode::Auto, tr("Auto"), Picture::WindowAuto);
//! ui.picture_picker("tabs", &mut c.tabs.layout)
//!     .picture_size(PictureSize::Large)                      // before the options
//!     .option(TabLayout::Separate, tr("Separate"), Picture::TabsSeparate)
//!     .option(TabLayout::Compact, tr("Compact"), Picture::TabsCompact);
//! ui.accent_dots("accent", &mut accent)
//!     .dot(Accent::Multicolor, Swatch::Multicolor, tr("Multicolor"))
//!     .dot(Accent::Blue, Swatch::Hue(Hue::Blue), tr("Blue"));
//! ```
//!
//! - **Picture picker:** cards (`controls.picker.regular` 104 × 70, or `.large` 124 × 82)
//!   `card_gap` apart, each with its label below (11 pt; the chosen one bold in the label
//!   colour, the others secondary). The chosen card gets an accent ring (`ring_width` 3) with a
//!   `ring_gap` (1) gap; the others a light hairline. Click, or Tab and Space, chooses.
//!   `.radio()` (iOS Settings): 15 pt labels with a round mark under each (an empty ring, or
//!   the accent with a check).
//! - **Pictures** are drawn from the theme (miniature windows over an accent-tinted desktop),
//!   or an image the app registered with the compositor ([`Picture::Image`]).
//! - **Accent dots:** Ø `dot_size` (24) at `dot_pitch` (36); the chosen dot gets a ring in its
//!   own colour and its name centred below it.

use axion_config::{Color, Scheme, SystemColors};
use taffy::{
    AlignItems, Dimension, FlexDirection, JustifyContent, LengthPercentage, LengthPercentageAuto, Position,
};

use crate::key::IntoKey;
use crate::node::{Corner, Ink, NodeId, PaintOp, Role, Sense, Shine, TextAlign};
use crate::response::{Builder, Widget};
use crate::theme::{ColorRole, TextRole, rgba};
use crate::ui::Ui;

/// What a picture card shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Picture {
    /// A light window over the desktop.
    WindowLight,
    /// A dark window over the desktop.
    WindowDark,
    /// Half light, half dark.
    WindowAuto,
    /// A toolbar with a tab bar under it.
    TabsSeparate,
    /// Tabs in the toolbar row.
    TabsCompact,
    /// Axion's own window frame: window buttons in the toolbar.
    FrameAxion,
    /// The desktop's frame: a title bar above the toolbar.
    FrameSystem,
    /// Axion's window buttons at the left end of the toolbar.
    ButtonsLeft,
    /// Axion's window buttons at the right end of the toolbar.
    ButtonsRight,
    /// An image registered with the compositor under this id, filling the card.
    Image(u64),
    /// A window whose page shows this glyph in the accent colour: for choices without a
    /// picture of their own (what opens at start, a mode).
    Glyph(axion_icons::Icon),
}

/// Card size of a picture picker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PictureSize {
    /// Appearance cards (`controls.picker.regular`).
    #[default]
    Regular,
    /// Tab layout cards (`controls.picker.large`).
    Large,
}

/// A system hue (spec §3.10), in the current scheme's variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hue {
    Blue,
    Purple,
    Pink,
    Red,
    Orange,
    Yellow,
    Green,
    Graphite,
    Mint,
    Teal,
    Cyan,
    Indigo,
}

impl Hue {
    pub fn color(self, colors: &SystemColors) -> Color {
        let h = &colors.hues;
        match self {
            Hue::Blue => h.blue,
            Hue::Purple => h.purple,
            Hue::Pink => h.pink,
            Hue::Red => h.red,
            Hue::Orange => h.orange,
            Hue::Yellow => h.yellow,
            Hue::Green => h.green,
            Hue::Graphite => h.graphite,
            Hue::Mint => h.mint,
            Hue::Teal => h.teal,
            Hue::Cyan => h.cyan,
            Hue::Indigo => h.indigo,
        }
    }
}

/// What an accent dot shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Swatch {
    Hue(Hue),
    /// A colour as given (custom accents).
    Color(Color),
    /// Stripes of the system hues ("Multicolor").
    Multicolor,
}

/// The hues of the multicolour dot, left to right.
const MULTICOLOR: [Hue; 6] = [Hue::Red, Hue::Orange, Hue::Yellow, Hue::Green, Hue::Blue, Hue::Purple];

/// What [`Builder::option_with`] draws over a card: told whether the card is hovered.
type Overlay<'o, M> = &'o mut dyn FnMut(&mut Ui<M>, bool);

/// A picker of picture cards bound to a value (see [`Ui::picture_picker`]).
pub struct PicturePicker<'a, T, M> {
    value: &'a mut T,
    size: PictureSize,
    /// iOS: a round choice mark under each label.
    radio: bool,
    on_change: Option<M>,
    count: u32,
}

/// A row of accent dots bound to a value (see [`Ui::accent_dots`]).
pub struct AccentDots<'a, T, M> {
    value: &'a mut T,
    on_change: Option<M>,
    count: u32,
    /// Whether the chosen dot's name shows under it (else the caller shows it elsewhere).
    captions: bool,
}

impl<M> Ui<M> {
    /// Picture cards choosing a value; add them with `.option(..)`.
    pub fn picture_picker<'a, T: PartialEq + Clone>(
        &mut self,
        key: impl IntoKey,
        value: &'a mut T,
    ) -> Builder<'_, M, PicturePicker<'a, T, M>> {
        let node = self.add_node(&key);
        let gap = self.theme().theme.controls.picker.card_gap;
        let style = self.style_mut(node);
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::FLEX_START;
        // Never wider than its parent: the cards' labels wrap (big text) instead of pushing
        // the last card out of the card around the row.
        style.flex_shrink = 1.0;
        style.max_size.width = LengthPercentageAuto::percent(1.0);
        // Cards that do not fit side by side (big text, a small window) wrap to a second line.
        style.flex_wrap = taffy::FlexWrap::Wrap;
        style.justify_content = JustifyContent::CENTER;
        let gap = LengthPercentage::length(gap);
        style.gap = taffy::Size { width: gap, height: gap };
        Builder::new(
            self,
            node,
            PicturePicker { value, size: PictureSize::Regular, radio: false, on_change: None, count: 0 },
        )
    }

    /// Colour dots choosing a value; add them with `.dot(..)`.
    pub fn accent_dots<'a, T: PartialEq + Clone>(
        &mut self,
        key: impl IntoKey,
        value: &'a mut T,
    ) -> Builder<'_, M, AccentDots<'a, T, M>> {
        let node = self.add_node(&key);
        let style = self.style_mut(node);
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::FLEX_START;
        style.flex_shrink = 1.0;
        // A narrow row wraps the dots (right-aligned lines) instead of pushing them out; the
        // lines are far enough apart for the selection ring.
        style.flex_wrap = taffy::FlexWrap::Wrap;
        style.justify_content = JustifyContent::FLEX_END;
        let t = self.theme().theme.controls.picker.clone();
        let line_gap = 2.0 * (t.ring_gap + t.dot_ring_width) + 2.0;
        let style = self.style_mut(node);
        style.gap =
            taffy::Size { width: LengthPercentage::length(0.0), height: LengthPercentage::length(line_gap) };
        Builder::new(self, node, AccentDots { value, on_change: None, count: 0, captions: true })
    }
}

/// Takes the clicks of a choice node; true if it was chosen now.
fn chosen<M>(ui: &mut Ui<M>, node: NodeId) -> bool {
    let key = ui.node_key(node);
    let enabled = ui.node(node).enabled;
    let events = ui.take_events(key);
    enabled && events.clicks > 0
}

/// After a choice changed the bound value: marks the config dirty and sends `msg`.
fn changed<M>(ui: &mut Ui<M>, msg: Option<M>) {
    ui.mark_changed();
    ui.invalidate();
    if let Some(msg) = msg {
        ui.send(msg);
    }
}

/// An absolutely placed node at `rect` (pt, in the parent) with a corner.
fn place<M>(ui: &mut Ui<M>, key: &impl IntoKey, rect: [f32; 4], corner: Corner) -> NodeId {
    let node = ui.add_node(key);
    ui.node_mut(node).corner = corner;
    let style = ui.style_mut(node);
    style.position = Position::Absolute;
    style.inset.left = LengthPercentageAuto::length(rect[0]);
    style.inset.top = LengthPercentageAuto::length(rect[1]);
    style.size.width = Dimension::length(rect[2]);
    style.size.height = Dimension::length(rect[3]);
    node
}

/// A ring outside a `size` box with corner radius `radius`: `gap` away, `width` wide.
fn ring<M>(
    ui: &mut Ui<M>,
    key: &impl IntoKey,
    size: [f32; 2],
    radius: Option<f32>,
    gap: f32,
    width: f32,
    ink: Ink,
) {
    let out = gap + width;
    let corner = match radius {
        Some(r) => Corner::Radius(r + out),
        None => Corner::Circle,
    };
    let node = place(ui, key, [-out, -out, size[0] + 2.0 * out, size[1] + 2.0 * out], corner);
    ui.paint(node, PaintOp::Stroke { color: ink, width, inset: 0.5 * width });
}

impl<'a, M, T: PartialEq + Clone> Builder<'_, M, PicturePicker<'a, T, M>> {
    /// Regular (appearance) or large (tab layout) cards; call before the options.
    pub fn picture_size(mut self, size: PictureSize) -> Self {
        self.widget_mut().size = size;
        self
    }

    /// Pushes `msg` when the user picks another card.
    pub fn on_change(mut self, msg: M) -> Self {
        self.widget_mut().on_change = Some(msg);
        self
    }

    /// iOS style: labels in the label colour with a round choice mark under each (an empty
    /// ring, or the accent with a check); call before the options.
    pub fn radio(mut self) -> Self {
        self.widget_mut().radio = true;
        self
    }

    /// A card choosing `value`, with its picture and its label below.
    pub fn option(self, value: T, label: &str, picture: Picture) -> Self {
        self.add_option(value, label, picture, None)
    }

    /// [`Self::option`] with more drawn over the card (a delete button on a hovered card):
    /// `overlay` builds into the card's frame (`size` pt, place children absolutely) and is told
    /// whether the pointer is over the card or anything of the overlay.
    pub fn option_with(
        self,
        value: T,
        label: &str,
        picture: Picture,
        mut overlay: impl FnMut(&mut Ui<M>, bool),
    ) -> Self {
        self.add_option(value, label, picture, Some(&mut overlay))
    }

    fn add_option(
        mut self,
        value: T,
        label: &str,
        picture: Picture,
        overlay: Option<Overlay<'_, M>>,
    ) -> Self {
        let parent = self.node();
        let index = self.widget_mut().count;
        self.widget_mut().count += 1;
        let tokens = self.ui().theme().theme.controls.picker.clone();
        let card = match self.widget_mut().size {
            PictureSize::Regular => tokens.regular,
            PictureSize::Large => tokens.large,
        };
        let size = [card.width, card.height];
        let (item, clicked) = self.ui().with_parent(parent, |ui| {
            // The whole cell (card, label, mark and the padding around them) is the one button
            // of this choice: one hit area, one hover fill, one focus ring.
            let item = ui.add_node(&("option", index));
            let n = ui.node_mut(item);
            n.sense |= Sense::CLICK | Sense::FOCUS;
            n.role = Role::Radio;
            n.corner = Corner::Radius(card.radius + tokens.cell_pad);
            let style = ui.style_mut(item);
            style.flex_direction = FlexDirection::Column;
            style.align_items = AlignItems::CENTER;
            // The cell gives way to its neighbours down to the picture's width (the label wraps).
            style.flex_shrink = 1.0;
            style.min_size.width = LengthPercentageAuto::length(size[0] + 2.0 * tokens.cell_pad);
            let gap = LengthPercentage::length(tokens.label_gap);
            style.gap = taffy::Size { width: gap, height: gap };
            // The padding grows the hit area and the layout gives it back (negative margin).
            let pad = LengthPercentage::length(tokens.cell_pad);
            style.padding = taffy::Rect { left: pad, right: pad, top: pad, bottom: pad };
            let out = LengthPercentageAuto::length(-tokens.cell_pad);
            style.margin = taffy::Rect { left: out, right: out, top: out, bottom: out };
            let clicked = chosen(ui, item);
            cell_feedback(ui, item, &tokens);
            ui.with_parent(item, |ui| {
                let frame = ui.add_node(&"frame");
                if overlay.is_some() {
                    // Hovering the card or the overlay (its children) hovers the frame.
                    ui.node_mut(frame).sense |= Sense::HOVER;
                }
                let style = ui.style_mut(frame);
                style.position = Position::Relative;
                style.size.width = Dimension::length(size[0]);
                style.size.height = Dimension::length(size[1]);
                style.flex_shrink = 0.0;
                ui.with_parent(frame, |ui| {
                    let card_node = ui.add_node(&"card");
                    let n = ui.node_mut(card_node);
                    n.corner = Corner::Radius(card.radius);
                    n.clip = true;
                    let style = ui.style_mut(card_node);
                    style.size.width = Dimension::length(size[0]);
                    style.size.height = Dimension::length(size[1]);
                    style.position = Position::Relative;
                    ui.with_parent(card_node, |ui| {
                        draw_picture(ui, picture, size, card.radius);
                    });
                });
            });
            (item, clicked)
        });
        if clicked && *self.widget_mut().value != value {
            *self.widget_mut().value = value.clone();
            let msg = self.widget_mut().on_change.take();
            changed(self.ui(), msg);
        }
        let selected = *self.widget_mut().value == value;
        // Screen readers: the chosen card is the checked choice.
        self.ui().set_a11y_toggled(item, selected);
        let radio = self.widget_mut().radio;
        self.ui().with_parent(item, |ui| {
            let frame = ui.arena.children(item.0).next().map(NodeId);
            if let Some(frame) = frame {
                ui.with_parent(frame, |ui| {
                    if selected {
                        let accent = Ink::from(ColorRole::Accent);
                        ring(ui, &"ring", size, Some(card.radius), tokens.ring_gap, card.ring_width, accent);
                    } else {
                        // A hairline just outside the card, round with its corners.
                        let hairline = Ink::from(ColorRole::Separator);
                        let width = tokens.hairline_width;
                        ring(ui, &"ring", size, Some(card.radius), 0.0, width, hairline);
                    }
                    if let Some(overlay) = overlay {
                        let key = ui.node_key(frame);
                        let hovered = ui.state(key).is_some_and(|s| s.is_hovered());
                        overlay(ui, hovered);
                    }
                });
            }
            if radio {
                ui.label(label).text_role(TextRole::FormValue).align_text(TextAlign::Center);
                radio_mark(ui, &tokens, selected);
            } else if label.is_empty() {
                // A picture without a caption: no empty line (and gap) below it, so the hover
                // fill hugs the card instead of reaching past it.
            } else {
                let mut text = ui.label(label).text_role(TextRole::Subheadline).align_text(TextAlign::Center);
                text = if selected { text.emphasized() } else { text.secondary() };
                drop(text);
            }
        });
        self
    }
}

impl<M, T: PartialEq + Clone> Widget<M> for PicturePicker<'_, T, M> {}

/// The hover and press feedback of a choice cell: a soft flat fill over the whole cell
/// (`controls.hover_fill`), stronger while pressed (`picker.cell_press_fill`).
fn cell_feedback<M>(ui: &mut Ui<M>, item: NodeId, tokens: &axion_config::Picker) {
    let key = ui.node_key(item);
    let press = ui.state(key).map_or(0.0, |s| s.press());
    ui.node_mut(item).shine = Some(Shine::Own);
    if press > 0.0 {
        let fill = &ui.theme().theme.controls.hover_fill;
        let opacity = match ui.theme().theme.scheme {
            Scheme::Dark => fill.opacity_dark,
            _ => fill.opacity_light,
        };
        // The hover fill is drawn on its own; this adds the rest of the press fill.
        let extra = opacity * (tokens.cell_press_fill - 1.0) * press;
        ui.paint(item, PaintOp::Fill { color: Ink::from(ColorRole::Label).opacity(extra), inset: 0.0 });
    }
}

/// The round choice mark under a card's label: an empty ring, or the accent with a check.
fn radio_mark<M>(ui: &mut Ui<M>, tokens: &axion_config::Picker, selected: bool) {
    let d = tokens.radio_size;
    let mark = ui.add_node(&"radio");
    ui.node_mut(mark).corner = Corner::Circle;
    let style = ui.style_mut(mark);
    style.size.width = Dimension::length(d);
    style.size.height = Dimension::length(d);
    style.flex_shrink = 0.0;
    style.margin.top = LengthPercentageAuto::length(tokens.radio_gap - tokens.label_gap);
    if selected {
        ui.paint(mark, PaintOp::Fill { color: ColorRole::Accent.into(), inset: 0.0 });
        let check = Ink::from(ColorRole::OnAccent);
        let icon = axion_icons::Icon::Check;
        ui.paint(
            mark,
            PaintOp::Icon { icon, weight: axion_icons::Weight::Bold, size: 0.6 * d, color: check },
        );
    } else {
        let width = tokens.radio_ring_width;
        let ring = Ink::from(ColorRole::TertiaryLabel);
        ui.paint(mark, PaintOp::Stroke { color: ring, width, inset: 0.5 * width });
    }
}

impl<'a, M, T: PartialEq + Clone> Builder<'_, M, AccentDots<'a, T, M>> {
    /// Pushes `msg` when the user picks another dot.
    pub fn on_change(mut self, msg: M) -> Self {
        self.widget_mut().on_change = Some(msg);
        self
    }

    /// Whether the chosen dot's name shows under it (default); without, the dots are one
    /// dot tall and the caller shows the name (a form row's value text). Call before `.dot(..)`.
    pub fn captions(mut self, on: bool) -> Self {
        self.widget_mut().captions = on;
        self
    }

    /// A dot choosing `value`; `label` shows under it while it is chosen.
    pub fn dot(mut self, value: T, swatch: Swatch, label: &str) -> Self {
        let parent = self.node();
        let index = self.widget_mut().count;
        self.widget_mut().count += 1;
        let tokens = self.ui().theme().theme.controls.picker.clone();
        let caption = self.ui().theme().text_style(TextRole::Subheadline);
        let colors = self.ui().theme().theme.colors;
        let d = tokens.dot_size;
        let captions = self.widget_mut().captions;
        // Screen readers: each dot is a named choice, the chosen one checked.
        let was_chosen = *self.widget_mut().value == value;
        let name = self.ui().push_text(label);
        let (slot, clicked) = self.ui().with_parent(parent, |ui| {
            let slot = ui.add_node(&("dot", index));
            let style = ui.style_mut(slot);
            style.position = Position::Relative;
            style.size.width = Dimension::length(tokens.dot_pitch);
            let below = if captions { tokens.label_gap + caption.leading } else { 0.0 };
            style.size.height = Dimension::length(d + below);
            style.flex_shrink = 0.0;
            style.flex_direction = FlexDirection::Row;
            style.justify_content = JustifyContent::CENTER;
            style.align_items = AlignItems::FLEX_START;
            ui.with_parent(slot, |ui| {
                let dot = ui.add_node(&"swatch");
                let n = ui.node_mut(dot);
                n.sense |= Sense::CLICK | Sense::FOCUS;
                n.role = Role::Radio;
                n.a11y.toggled = Some(was_chosen);
                n.a11y.name = Some(name);
                n.corner = Corner::Circle;
                n.clip = true;
                let style = ui.style_mut(dot);
                style.size.width = Dimension::length(d);
                style.size.height = Dimension::length(d);
                style.position = Position::Relative;
                style.flex_shrink = 0.0;
                let clicked = chosen(ui, dot);
                match swatch {
                    Swatch::Multicolor => {
                        let band = d / MULTICOLOR.len() as f32;
                        ui.with_parent(dot, |ui| {
                            for (i, hue) in MULTICOLOR.iter().enumerate() {
                                let stripe = place(
                                    ui,
                                    &("band", i as u32),
                                    [band * i as f32, 0.0, band, d],
                                    Corner::Square,
                                );
                                ui.paint(
                                    stripe,
                                    PaintOp::Fill { color: Ink::Rgba(rgba(hue.color(&colors))), inset: 0.0 },
                                );
                            }
                        });
                    }
                    other => {
                        let color = swatch_color(other, &colors);
                        ui.paint(dot, PaintOp::Fill { color: Ink::Rgba(color), inset: 0.0 });
                    }
                }
                ui.with_parent(dot, |ui| {
                    // A faint rim keeps light dots apart from a light background.
                    let rim = place(ui, &"rim", [0.0, 0.0, d, d], Corner::Circle);
                    let width = tokens.hairline_width;
                    ui.paint(
                        rim,
                        PaintOp::Stroke { color: ColorRole::Separator.into(), width, inset: 0.5 * width },
                    );
                });
                (slot, clicked)
            })
        });
        if clicked && *self.widget_mut().value != value {
            *self.widget_mut().value = value.clone();
            let msg = self.widget_mut().on_change.take();
            changed(self.ui(), msg);
        }
        if *self.widget_mut().value == value {
            let ink = match swatch {
                Swatch::Multicolor => Ink::from(ColorRole::Accent),
                other => Ink::Rgba(swatch_color(other, &colors)),
            };
            self.ui().with_parent(slot, |ui| {
                // Centred in the slot, whatever width the row left it.
                let holder = ui.add_node(&"ring-holder");
                let style = ui.style_mut(holder);
                style.position = Position::Absolute;
                style.size.width = Dimension::length(d);
                style.size.height = Dimension::length(d);
                style.inset.left = LengthPercentageAuto::percent(0.5);
                style.margin.left = LengthPercentageAuto::length(-0.5 * d);
                style.inset.top = LengthPercentageAuto::length(0.0);
                ui.node_mut(holder).corner = Corner::Circle;
                ui.with_parent(holder, |ui| {
                    ring(ui, &"ring", [d, d], None, tokens.ring_gap, tokens.dot_ring_width, ink)
                });
                if !captions {
                    return;
                }
                let w = tokens.dot_label_width;
                let name = place(
                    ui,
                    &"name",
                    [0.5 * (tokens.dot_pitch - w), d + tokens.label_gap, w, caption.leading],
                    Corner::Square,
                );
                ui.with_parent(name, |ui| {
                    ui.label(label)
                        .text_role(TextRole::Subheadline)
                        .align_text(TextAlign::Center)
                        .fill_width();
                });
            });
        }
        self
    }
}

impl<M, T: PartialEq + Clone> Widget<M> for AccentDots<'_, T, M> {}

fn swatch_color(swatch: Swatch, colors: &SystemColors) -> [f32; 4] {
    match swatch {
        Swatch::Hue(hue) => rgba(hue.color(colors)),
        Swatch::Color(c) => rgba(c),
        Swatch::Multicolor => rgba(colors.hues.blue),
    }
}

// ---------------------------------------------------------------------------------------------
// Pictures: miniature windows drawn from the theme. Geometry is in shares of the card (an
// illustration, not a control metric).

/// The window inside a card: left and top edge, and corner radius, as shares of the card height.
const WINDOW_LEFT: f32 = 0.16;
const WINDOW_TOP: f32 = 0.2;
const WINDOW_RADIUS: f32 = 0.1;
/// Bar height, window-button diameter and pitch, as shares of the card height.
const BAR: f32 = 0.2;
const LIGHT: f32 = 0.075;
const LIGHT_PITCH: f32 = 0.11;
/// Sidebar width as a share of the card width.
const SIDEBAR: f32 = 0.24;
/// A glyph picture's glyph, as a share of the card height.
const GLYPH: f32 = 0.42;
/// How much of the accent tints the desktop behind the window.
const DESKTOP_TINT: f32 = 0.55;

/// The colours of the light and the dark scheme, whatever the appearance.
fn palettes<M>(ui: &Ui<M>) -> (SystemColors, SystemColors) {
    let theme = ui.theme();
    match theme.theme.scheme {
        Scheme::Light => (theme.theme.colors, theme.flipped),
        Scheme::Dark => (theme.flipped, theme.theme.colors),
    }
}

fn ink(c: Color) -> Ink {
    Ink::Rgba(rgba(c))
}

fn fill<M>(ui: &mut Ui<M>, key: &impl IntoKey, rect: [f32; 4], corner: Corner, color: Ink) -> NodeId {
    let node = place(ui, key, rect, corner);
    ui.paint(node, PaintOp::Fill { color, inset: 0.0 });
    node
}

/// Paints `picture` into the current parent (the card), `size` pt.
fn draw_picture<M>(ui: &mut Ui<M>, picture: Picture, size: [f32; 2], radius: f32) {
    let [w, h] = size;
    let (light, dark) = palettes(ui);
    if let Picture::Image(id) = picture {
        let image = place(ui, &"image", [0.0, 0.0, w, h], Corner::Radius(radius));
        ui.paint(image, PaintOp::Image { id, opacity: 1.0 });
        return;
    }
    // The desktop (the accent over a neutral) only where the window leaves it: the band above
    // the window, the band left of it and under the window's rounded corner. Nothing is drawn
    // twice at the card's rounded edge, so no colour fringes along it.
    let (x, y, r) = (WINDOW_LEFT * h, WINDOW_TOP * h, WINDOW_RADIUS * h);
    for (i, rect) in [[0.0, 0.0, w, y], [0.0, y, x, h - y], [x, y, r, r]].into_iter().enumerate() {
        let desk = fill(ui, &("desktop", i as u32), rect, Corner::Square, ColorRole::WindowBackground.into());
        ui.paint(
            desk,
            PaintOp::Fill { color: Ink::from(ColorRole::Accent).opacity(DESKTOP_TINT), inset: 0.0 },
        );
    }
    let current = if ui.theme().theme.scheme == Scheme::Dark { dark } else { light };
    let whole = w + r;
    match picture {
        Picture::WindowLight => window(ui, &"window", size, whole, &light, Chrome::Sidebar),
        Picture::WindowDark => window(ui, &"window", size, whole, &dark, Chrome::Sidebar),
        Picture::WindowAuto => {
            // The light window's right end hides under the dark half (which starts at the
            // middle with a straight edge), so the two never overlap at the card's corner.
            window(ui, &"window", size, 0.5 * w + r, &light, Chrome::Sidebar);
            dark_half(ui, size, &dark);
        }
        Picture::TabsSeparate => window(ui, &"window", size, whole, &current, Chrome::SeparateTabs),
        Picture::TabsCompact => window(ui, &"window", size, whole, &current, Chrome::CompactTabs),
        Picture::FrameAxion | Picture::ButtonsLeft => {
            window(ui, &"window", size, whole, &current, Chrome::Toolbar)
        }
        Picture::ButtonsRight => window(ui, &"window", size, whole, &current, Chrome::ToolbarRight),
        Picture::FrameSystem => window(ui, &"window", size, whole, &current, Chrome::TitleBar),
        Picture::Glyph(icon) => {
            window(ui, &"window", size, whole, &current, Chrome::Page);
            // Centred in the window's page, below its toolbar.
            let top = (WINDOW_TOP + BAR) * h;
            let left = WINDOW_LEFT * h;
            let page = place(ui, &"glyph", [left, top, w - left, h - top], Corner::Square);
            let color = Ink::from(ColorRole::Accent);
            let weight = axion_icons::Weight::Regular;
            ui.paint(page, PaintOp::Icon { icon, weight, size: GLYPH * h, color });
        }
        Picture::Image(_) => {}
    }
}

/// What the miniature window shows at its top.
#[derive(Clone, Copy, PartialEq)]
enum Chrome {
    Sidebar,
    SeparateTabs,
    CompactTabs,
    Toolbar,
    /// A toolbar with the window buttons at its right end.
    ToolbarRight,
    TitleBar,
    /// A toolbar over an empty page (a glyph is drawn on it).
    Page,
}

/// The two lines of text in a sidebar window's content: left edge, top and width (card pt).
fn content_lines(w: f32, h: f32) -> [[f32; 4]; 2] {
    let bar = BAR * h;
    let left = WINDOW_LEFT * h + SIDEBAR * w + 0.5 * bar;
    let line =
        |i: usize, share: f32| [left, WINDOW_TOP * h + bar * (1.2 + 0.6 * i as f32), share * w, 0.18 * bar];
    [line(0, 0.45), line(1, 0.3)]
}

/// Auto's right half: the dark window's content from the card's middle on (its sidebar and
/// buttons lie in the left half), with a straight edge at the middle.
fn dark_half<M>(ui: &mut Ui<M>, [w, h]: [f32; 2], colors: &SystemColors) {
    let (y, r) = (WINDOW_TOP * h, WINDOW_RADIUS * h);
    let mid = 0.5 * w;
    fill(ui, &"dark", [mid, y, w + r - mid, h + r - y], Corner::Square, ink(colors.content_background));
    let grey = ink(colors.label.with_alpha(0.18));
    for (i, [left, top, width, height]) in content_lines(w, h).into_iter().enumerate() {
        let start = left.max(mid);
        if left + width > start {
            fill(
                ui,
                &("dark-line", i as u32),
                [start, top, left + width - start, height],
                Corner::Capsule,
                grey,
            );
        }
    }
}

/// A miniature window in `colors` from its place near the card's top left corner to `right`
/// (card pt), cut by the card's edge at the bottom (and at the right). Its own fill is the
/// colour of its top (the sidebar or the toolbar), so nothing inside it needs clipping: the
/// parts under its bars start below its rounded corner.
fn window<M>(
    ui: &mut Ui<M>,
    key: &impl IntoKey,
    [w, h]: [f32; 2],
    right: f32,
    colors: &SystemColors,
    chrome: Chrome,
) {
    let (x, y) = (WINDOW_LEFT * h, WINDOW_TOP * h);
    let r = WINDOW_RADIUS * h;
    let (ww, wh) = ((right - x).max(0.0), h + r - y);
    let top_color = match chrome {
        Chrome::Sidebar => colors.sidebar_background,
        _ => colors.window_background,
    };
    let win = fill(ui, key, [x, y, ww, wh], Corner::Radius(r), ink(top_color));
    let bar = BAR * h;
    let lights = [colors.hues.red, colors.hues.yellow, colors.hues.green];
    let grey = |a: f32| ink(colors.label.with_alpha(a));
    ui.with_parent(win, |ui| {
        let d = LIGHT * h;
        let pitch = LIGHT_PITCH * h;
        let draw_lights = |ui: &mut Ui<M>, x0: f32, cy: f32, colours: [Color; 3]| {
            for (i, c) in colours.into_iter().enumerate() {
                let cx = x0 + pitch * i as f32;
                fill(ui, &("light", i as u32), [cx - 0.5 * d, cy - 0.5 * d, d, d], Corner::Circle, ink(c));
            }
        };
        match chrome {
            Chrome::Sidebar => {
                // The content beside the sidebar (its corner is the sidebar's straight edge).
                let side = SIDEBAR * w;
                fill(
                    ui,
                    &"content",
                    [side, 0.0, (ww - side).max(0.0), wh],
                    Corner::Square,
                    ink(colors.content_background),
                );
                draw_lights(ui, 0.5 * bar, 0.5 * bar, lights);
                // Two lines of text in the content.
                for (i, [left, top, width, height]) in content_lines(w, h).into_iter().enumerate() {
                    let rect = [left - x, top - y, width.min((right - left).max(0.0)), height];
                    fill(ui, &("line", i as u32), rect, Corner::Capsule, grey(0.18));
                }
            }
            Chrome::Toolbar
            | Chrome::ToolbarRight
            | Chrome::TitleBar
            | Chrome::SeparateTabs
            | Chrome::CompactTabs
            | Chrome::Page => {
                let mut top = 0.0;
                if chrome == Chrome::TitleBar {
                    // The desktop's title bar with its buttons at the right.
                    let greys = [colors.label.with_alpha(0.3); 3];
                    draw_lights(ui, w - x - 2.5 * pitch, 0.5 * bar, greys);
                    fill(ui, &"title-line", [0.0, bar, ww, 0.04 * bar], Corner::Square, grey(0.12));
                    top = bar;
                }
                // The visible right end of the bar (the window runs on under the card's edge).
                let visible = w - x;
                match chrome {
                    Chrome::TitleBar => {}
                    Chrome::ToolbarRight => {
                        draw_lights(ui, visible - 0.5 * bar - 2.0 * pitch, top + 0.5 * bar, lights)
                    }
                    _ => draw_lights(ui, 0.5 * bar, top + 0.5 * bar, lights),
                }
                let field_left =
                    if chrome == Chrome::ToolbarRight { 0.5 * bar } else { 0.5 * bar + 3.0 * pitch };
                match chrome {
                    Chrome::CompactTabs => {
                        // Tabs in the toolbar row: the active one a light pill.
                        let tab = 0.24 * w;
                        for i in 0..3u32 {
                            let left = field_left + tab * i as f32;
                            let color = if i == 0 { ink(colors.content_background) } else { grey(0.06) };
                            fill(
                                ui,
                                &("tab", i),
                                [left, top + 0.2 * bar, tab - 0.1 * bar, 0.6 * bar],
                                Corner::Capsule,
                                color,
                            );
                        }
                    }
                    _ => {
                        let field = [field_left, top + 0.22 * bar, 0.45 * w, 0.56 * bar];
                        fill(ui, &"field", field, Corner::Capsule, grey(0.08));
                    }
                }
                top += bar;
                if chrome == Chrome::SeparateTabs {
                    let tab = 0.3 * w;
                    for i in 0..3u32 {
                        let left = 0.25 * bar + tab * i as f32;
                        let color = if i == 0 { ink(colors.content_background) } else { grey(0.05) };
                        fill(
                            ui,
                            &("tab", i),
                            [left, top + 0.1 * bar, tab - 0.1 * bar, 0.55 * bar],
                            Corner::Capsule,
                            color,
                        );
                    }
                    top += 0.75 * bar;
                }
                // The page under the bars (it starts below the window's rounded corner).
                fill(
                    ui,
                    &"page",
                    [0.0, top, ww, (wh - top).max(0.0)],
                    Corner::Square,
                    ink(colors.content_background),
                );
                fill(ui, &"bar-line", [0.0, top, ww, 0.04 * bar], Corner::Square, grey(0.12));
                let lines: &[f32] = if chrome == Chrome::Page { &[] } else { &[0.5, 0.35] };
                for (i, &share) in lines.iter().enumerate() {
                    let line_top = top + bar * (0.5 + 0.6 * i as f32);
                    fill(
                        ui,
                        &("line", i as u32),
                        [0.5 * bar, line_top, share * w, 0.18 * bar],
                        Corner::Capsule,
                        grey(0.18),
                    );
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Scheme};

    use super::*;
    use crate::{FrameInfo, InputEvent, KitTheme, PointerButton};

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Mode {
        Light,
        Dark,
    }

    fn build(ui: &mut Ui<()>, mode: &mut Mode, dot: &mut u8) {
        ui.picture_picker("p", mode).option(Mode::Light, "Light", Picture::WindowLight).option(
            Mode::Dark,
            "Dark",
            Picture::WindowDark,
        );
        ui.accent_dots("d", dot).dot(0, Swatch::Multicolor, "Multicolor").dot(
            1,
            Swatch::Hue(Hue::Blue),
            "Blue",
        );
    }

    #[test]
    fn clicking_a_card_or_a_dot_chooses_it() {
        let mut ui: Ui<()> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let (mut mode, mut dot) = (Mode::Light, 0u8);
        let mut t = 0.0;
        let mut frame = |ui: &mut Ui<()>, mode: &mut Mode, dot: &mut u8| {
            t += 0.01;
            ui.frame(FrameInfo { viewport: [400.0, 300.0], scale: 1.0, time: t }, |ui| build(ui, mode, dot));
        };
        frame(&mut ui, &mut mode, &mut dot);
        frame(&mut ui, &mut mode, &mut dot);
        let rect = |ui: &Ui<()>, path: &str| ui.rect_of(Ui::<()>::key_for(path)).expect(path);
        let t = Config::default().controls.picker;
        let card = rect(&ui, "p/option-1/frame/card");
        assert_eq!((card.w, card.h), (t.regular.width, t.regular.height));
        // The chosen card has its ring around it, `ring_gap` away.
        let ring = rect(&ui, "p/option-0/frame/ring");
        let out = 2.0 * (t.ring_gap + t.regular.ring_width);
        assert_eq!((ring.w, ring.h), (t.regular.width + out, t.regular.height + out));
        for pressed in [true, false] {
            ui.push_input(InputEvent::PointerMoved(card.center()));
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed });
            frame(&mut ui, &mut mode, &mut dot);
        }
        assert_eq!(mode, Mode::Dark);
        let blue = rect(&ui, "d/dot-1/swatch");
        assert_eq!(blue.w, t.dot_size);
        for pressed in [true, false] {
            ui.push_input(InputEvent::PointerMoved(blue.center()));
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed });
            frame(&mut ui, &mut mode, &mut dot);
        }
        assert_eq!(dot, 1);
    }

    /// Presses and releases the pointer at `at`, one frame each.
    fn click_at(ui: &mut Ui<()>, at: [f32; 2], mode: &mut Mode, radio: bool, t: &mut f32) {
        for pressed in [true, false] {
            ui.push_input(InputEvent::PointerMoved(at));
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed });
            *t += 0.01;
            ui.frame(FrameInfo { viewport: [500.0, 300.0], scale: 1.0, time: *t }, |ui| {
                ui.row("pad", |ui| {
                    let mut p = ui.picture_picker("p", mode);
                    if radio {
                        p = p.radio();
                    }
                    drop(p.option(Mode::Light, "Light", Picture::WindowLight).option(
                        Mode::Dark,
                        "Dark",
                        Picture::WindowDark,
                    ));
                })
                .padding(30.0);
            });
        }
    }

    #[test]
    fn the_whole_cell_is_one_button() {
        for radio in [false, true] {
            let mut ui: Ui<()> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
            let (mut mode, mut t) = (Mode::Light, 0.0);
            click_at(&mut ui, [-100.0, -100.0], &mut mode, radio, &mut t);
            click_at(&mut ui, [-100.0, -100.0], &mut mode, radio, &mut t);
            let rect = |ui: &Ui<()>, path: &str| ui.rect_of(Ui::<()>::key_for(path)).expect(path);
            let cell = rect(&ui, "pad/p/option-1");
            let frame = rect(&ui, "pad/p/option-1/frame");
            assert!(cell.w > frame.w && cell.h > frame.h, "the cell is bigger than the card");
            let mut spots = vec![
                [cell.x + 6.0, cell.y + 6.0],
                [cell.x + cell.w - 6.0, cell.y + cell.h - 6.0],
                [frame.x + frame.w / 2.0, frame.y + frame.h + 3.0],
                [frame.x + frame.w / 2.0, cell.y + cell.h - 2.0],
                [frame.x + 2.0, frame.y + frame.h / 2.0],
            ];
            if radio {
                spots.push(rect(&ui, "pad/p/option-1/radio").center());
            }
            // The label sits under the card.
            spots.push([frame.x + frame.w / 2.0, frame.y + frame.h + 14.0]);
            for spot in spots {
                mode = Mode::Light;
                click_at(&mut ui, spot, &mut mode, radio, &mut t);
                assert_eq!(
                    mode,
                    Mode::Dark,
                    "radio={radio}: a click at {spot:?} in {cell:?} chooses the card"
                );
            }
            // Next to the cell nothing is chosen.
            mode = Mode::Light;
            let outside = [cell.x - 3.0, cell.y + cell.h / 2.0];
            click_at(&mut ui, outside, &mut mode, radio, &mut t);
            assert_eq!(mode, Mode::Light);
        }
    }
}

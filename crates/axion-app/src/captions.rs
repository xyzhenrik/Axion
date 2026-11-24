//! The captions Axion's own players draw over the video (fullscreen and Picture in Picture):
//! the cue text the bridge reads from the enabled text track (or the site's caption overlay),
//! in a bottom-centred dark box. Chromium's own cue rendering lives in the controls Axion hides,
//! so it is not available there.

use axion_config::{Color, Config};
use axion_ui::taffy::prelude::*;
use axion_ui::{Align, Background, Paint, TextStyle, Ui, Widget};

/// Caption lines shown at most (more cue lines than this are dropped from the top).
const MAX_LINES: usize = 4;
/// Line height relative to the font size.
const LINE_RATIO: f32 = 1.3;
/// Padding around the text, relative to the font size.
const PAD_X: f32 = 0.5;
const PAD_Y: f32 = 0.25;
/// Corner radius, relative to the font size.
const RADIUS: f32 = 0.35;

pub struct CaptionBox {
    /// Fills the picture; holds the box at its bottom centre. Takes no clicks.
    layer: NodeId,
    boxed: NodeId,
    lines: [NodeId; MAX_LINES],
    /// What is shown now (to touch the labels only on a change).
    shown: String,
    /// The font size and wrap width the labels were set up for.
    set_up: Option<(f32, u32, f32)>,
}

impl CaptionBox {
    /// Builds the layer as a child of `parent` (an absolutely placed, picture-sized node, or the
    /// UI root).
    pub fn build(ui: &mut Ui, parent: NodeId) -> Self {
        let layer = ui.add(
            parent,
            Widget::container(),
            Style {
                position: Position::Absolute,
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::FLEX_END,
                align_items: AlignItems::CENTER,
                ..Default::default()
            },
        );
        let boxed = ui.add(
            layer,
            Widget::container().with_background(Background::Fill(Paint::Fixed(Color::rgb(0x000000)), 0.75)),
            Style {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::CENTER,
                flex_shrink: 1.0,
                min_size: Size { width: length(0.0), height: auto() },
                ..Default::default()
            },
        );
        let lines = std::array::from_fn(|_| {
            let label = ui.add_label(
                boxed,
                "",
                TextStyle::Body,
                Style { min_size: Size { width: length(0.0), height: auto() }, ..Default::default() },
            );
            ui.set_label_align(label, Align::Center);
            if let Some(w) = ui.widget_mut(label) {
                w.set_paint(Paint::Fixed(Color::rgb(0xffffff)));
            }
            ui.set_visible(label, false);
            label
        });
        ui.set_visible(layer, false);
        Self { layer, boxed, lines, shown: String::new(), set_up: None }
    }

    pub fn layer(&self) -> NodeId {
        self.layer
    }

    /// Hides the captions.
    pub fn hide(&mut self, ui: &mut Ui) {
        ui.set_visible(self.layer, false);
    }

    /// Shows `text` (cue lines separated by `\n`; empty hides) in a box at the bottom of the
    /// layer, `bottom` logical px above its lower edge, at most `max_width` (logical px) wide,
    /// with the font size `size`.
    pub fn show(&mut self, ui: &mut Ui, config: &Config, text: &str, size: f32, max_width: f32, bottom: f32) {
        let media = &config.media;
        let text = text.trim();
        if !media.captions || text.is_empty() || max_width < 40.0 {
            ui.set_visible(self.layer, false);
            return;
        }
        let size = size.max(6.0);
        let line = size * LINE_RATIO;
        let wrap = media.caption_max_lines.clamp(1, 6) as usize;
        let max_width = max_width.max(40.0);
        let opacity = media.caption_background_opacity.clamp(0.0, 1.0);
        let key = (size, wrap as u32, max_width);
        if self.set_up != Some(key) {
            self.set_up = Some(key);
            self.shown.clear();
            for label in self.lines {
                ui.set_label_size(label, size, line);
                ui.set_label_lines(label, wrap);
                let mut style = ui.style(label);
                style.max_size = Size { width: length(max_width - 2.0 * PAD_X * size), height: auto() };
                ui.set_style(label, style);
            }
            let mut style = ui.style(self.boxed);
            style.padding = Rect {
                left: length(PAD_X * size),
                right: length(PAD_X * size),
                top: length(PAD_Y * size),
                bottom: length(PAD_Y * size),
            };
            style.max_size = Size { width: length(max_width), height: auto() };
            ui.set_style(self.boxed, style);
            if let Some(w) = ui.widget_mut(self.boxed) {
                w.radius = RADIUS * size;
            }
        }
        // Lines of this cue; a cue with more than fit loses its first ones.
        let all: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        let all = &all[all.len().saturating_sub(MAX_LINES)..];
        let joined = all.join("\n");
        if joined != self.shown {
            self.shown = joined;
            for (i, label) in self.lines.iter().enumerate() {
                match all.get(i) {
                    Some(l) => {
                        ui.set_text(*label, l);
                        ui.set_visible(*label, true);
                    }
                    None => ui.set_visible(*label, false),
                }
            }
        }
        if let Some(w) = ui.widget_mut(self.boxed) {
            w.background = Background::Fill(Paint::Fixed(Color::rgb(0x000000)), opacity);
        }
        let mut layer = ui.style(self.layer);
        let want = Rect { left: length(0.0), right: length(0.0), top: length(0.0), bottom: length(0.0) };
        let padding =
            Rect { left: length(0.0), right: length(0.0), top: length(0.0), bottom: length(bottom) };
        if layer.padding != padding || layer.inset != want {
            layer.padding = padding;
            ui.set_style(self.layer, layer);
        }
        ui.set_visible(self.layer, true);
    }
}

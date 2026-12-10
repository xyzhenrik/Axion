//! The loading indicator of the players (Playlist, fullscreen player, Picture in Picture):
//! a turning ring (Phosphor `loader-circle`) on a disc. It shows while a video loads or
//! buffers (`Player::loading`).

use axion_compositor::Icon;
use axion_config::Config;
use axion_ui::taffy::prelude::*;
use axion_ui::{Background, CAPSULE, Paint, SurfaceLevel, Ui, Widget};

/// The ring's size relative to its disc.
const RING_RATIO: f32 = 0.5;

pub struct Spinner {
    root: NodeId,
    glyph: NodeId,
    angle: f32,
}

impl Spinner {
    /// A disc of `side` logical px under `parent` (a flex container: it is laid out by it).
    pub fn build(ui: &mut Ui, parent: NodeId, side: f32) -> Self {
        let root = ui.add(
            parent,
            Widget::container()
                .with_radius(CAPSULE)
                .with_background(Background::Surface(SurfaceLevel::Thick)),
            Style {
                size: Size { width: length(side), height: length(side) },
                flex_shrink: 0.0,
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                ..Default::default()
            },
        );
        let glyph = ui.add(
            root,
            Widget::icon(Icon::LoaderCircle, side * RING_RATIO).with_paint(Paint::Label),
            Style::default(),
        );
        ui.set_visible(root, false);
        Self { root, glyph, angle: 0.0 }
    }

    /// The disc's frame on screen (logical px, after layout).
    #[cfg(test)]
    pub fn frame(&self, ui: &Ui) -> axion_compositor::Rect {
        ui.frame(self.root)
    }

    /// Turns the ring; `want` is whether something is loading. Returns whether the disc is
    /// shown.
    pub fn update(&mut self, ui: &mut Ui, config: &Config, want: bool, dt: f32) -> bool {
        let shown = want && config.media.loading_indicator;
        ui.set_visible(self.root, shown);
        if !shown {
            return false;
        }
        // Icons are rasterized for -180..180 degrees: keep the angle in that range.
        let turn = 360.0 / config.media.loading_spin_seconds.max(0.2);
        self.angle += turn * dt;
        if self.angle > 180.0 {
            self.angle -= 360.0;
        }
        if let Some(w) = ui.widget_mut(self.glyph) {
            w.rotation = self.angle;
        }
        true
    }
}

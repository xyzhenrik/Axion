//! The small "Restart" pill that stays in the window after "Later" was chosen in the restart
//! notice (`general.restart_hint_pill`): a capsule under the toolbar's right end that
//! opens the notice again. A plane of its own above the page; it claims its space, so toasts and
//! popovers keep clear of it.

use axion_compositor::{Icon, Rect as Frame};
use axion_i18n::tr;
use axion_ui::taffy::prelude::*;
use axion_ui::{ActionId, Background, CAPSULE, Paint, SurfaceLevel, TextStyle, Ui, Widget};
use glam::Vec2;

/// The pill's click id (free: see `action_ids`).
const ACTION: ActionId = ActionId(9260);
const HEIGHT: f32 = 30.0;
const GAP_BELOW_ANCHOR: f32 = 8.0;
/// Kept free at the window's right edge.
const WINDOW_MARGIN: f32 = 12.0;

pub struct RestartPill {
    root: NodeId,
    shown: bool,
    /// Where the pill was last placed (to avoid restyling every frame).
    placed: Option<(f32, f32)>,
}

impl RestartPill {
    pub fn build(ui: &mut Ui) -> Self {
        let root = ui.add(
            ui.root(),
            Widget::container()
                .with_action(ACTION)
                .with_radius(CAPSULE)
                .with_background(Background::Tinted(SurfaceLevel::Thin, Paint::Accent)),
            Style {
                position: Position::Absolute,
                size: Size { width: auto(), height: length(HEIGHT) },
                padding: Rect {
                    left: length(12.0),
                    right: length(14.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                gap: Size { width: length(6.0), height: length(0.0) },
                ..Default::default()
            },
        );
        ui.add(root, Widget::icon(Icon::Reload, 14.0).with_paint(Paint::OnAccent), Style::default());
        let label = ui.add_label(root, tr("Restart"), TextStyle::Callout, Style::default());
        if let Some(w) = ui.widget_mut(label) {
            w.set_paint(Paint::OnAccent);
        }
        ui.claim_space(root);
        ui.set_visible(root, false);
        Self { root, shown: false, placed: None }
    }

    /// Whether `id` is the pill's click id.
    pub fn owns(&self, id: ActionId) -> bool {
        id == ACTION
    }

    /// Shows or hides the pill.
    pub fn set_shown(&mut self, ui: &mut Ui, shown: bool) {
        if shown == self.shown {
            return;
        }
        self.shown = shown;
        self.placed = None;
        ui.set_visible(self.root, shown);
    }

    /// Keeps the pill in place: `anchor` is the toolbar's right-most button, `window` the
    /// window size (logical px). Call every frame.
    pub fn update(&mut self, ui: &mut Ui, anchor: Frame, window: Vec2) {
        if !self.shown {
            return;
        }
        // Right-aligned with the anchor, kept inside the window.
        let right = (window.x - (anchor.origin.x + anchor.size.x)).max(WINDOW_MARGIN);
        let top = anchor.origin.y + anchor.size.y + GAP_BELOW_ANCHOR;
        if self.placed != Some((right, top)) {
            let mut style = ui.style(self.root);
            style.inset = Rect { left: auto(), right: length(right), top: length(top), bottom: auto() };
            ui.set_style(self.root, style);
            self.placed = Some((right, top));
        }
    }
}

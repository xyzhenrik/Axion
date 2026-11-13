//! The tab volume popover: drips out of the speaker in the address field of a tab that plays
//! sound (or is muted) and holds a slider for that tab's volume, with the speaker's mute
//! toggle beside it. The slider drives every media element of the page through the bridge
//! (see `axion_media::Command::page_volume`); the toggle mutes the tab as the speaker did
//! before. `media.tab_volume_slider` turns it off (the speaker then mutes right away).

use std::time::{Duration, Instant};

use axion_compositor::{Icon, Rect as Frame};
use axion_config::Config;
use axion_ui::taffy::prelude::*;
use axion_ui::{ActionId, Background, CAPSULE, GlassLevel, Paint, TextStyle, Ui, Widget};
use glam::Vec2;

use crate::popover::Popover;

const ACTION_BASE: u32 = 9900;
const MUTE: ActionId = ActionId(ACTION_BASE);
const WIDTH: f32 = 272.0;
const PADDING: f32 = 6.0;
const INSET: f32 = 12.0;
const GAP: f32 = 10.0;
const GAP_BELOW_ANCHOR: f32 = 14.0;
const RADIUS: f32 = 24.0;
const ROW: f32 = 36.0;
const PERCENT_WIDTH: f32 = 40.0;
/// After the slider moved, the page's reports still carry the old volume for a moment.
const SETTLE: Duration = Duration::from_millis(600);

/// What a click in the popover asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Mute or unmute the tab.
    Mute,
}

pub struct VolumePopover {
    popover: Popover,
    slider: NodeId,
    icon: NodeId,
    percent: NodeId,
    set_at: Option<Instant>,
}

impl VolumePopover {
    /// `parent` is the toolbar, so the popover's glass merges with it.
    pub fn build(ui: &mut Ui, parent: NodeId) -> Self {
        let popover = Popover::build(
            ui,
            parent,
            RADIUS,
            Style {
                size: Size { width: length(WIDTH), height: auto() },
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                gap: Size { width: length(GAP), height: length(0.0) },
                padding: Rect {
                    left: length(PADDING + INSET),
                    right: length(PADDING + INSET),
                    top: length(PADDING + 6.0),
                    bottom: length(PADDING + 6.0),
                },
                ..Default::default()
            },
        );
        let plate = popover.root();
        // The speaker: a pure glass button, no plate behind it.
        let mute = ui.add(
            plate,
            Widget::container()
                .with_action(MUTE)
                .with_radius(CAPSULE)
                .with_background(Background::Glass(GlassLevel::Thin))
                .with_button_tint(),
            Style {
                size: Size { width: length(ROW), height: length(ROW - 4.0) },
                flex_shrink: 0.0,
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                ..Default::default()
            },
        );
        let icon = ui.add(mute, Widget::icon(Icon::Volume, 18.0).with_paint(Paint::Label), Style::default());
        let slider = ui.add(
            plate,
            Widget::line_slider(1.0),
            Style {
                flex_grow: 1.0,
                min_size: Size { width: length(40.0), height: length(ROW) },
                ..Default::default()
            },
        );
        let percent = ui.add_label(
            plate,
            "100%",
            TextStyle::Callout,
            Style {
                size: Size { width: length(PERCENT_WIDTH), height: auto() },
                flex_shrink: 0.0,
                ..Default::default()
            },
        );
        if let Some(w) = ui.widget_mut(percent) {
            w.set_paint(Paint::Secondary);
        }
        Self { popover, slider, icon, percent, set_at: None }
    }

    pub fn is_open(&self) -> bool {
        self.popover.is_open()
    }

    /// The slider node, whose value changes set the tab's volume.
    pub fn slider(&self) -> NodeId {
        self.slider
    }

    /// Opens below `anchor` (the address field's speaker).
    pub fn open(&mut self, ui: &mut Ui, config: &Config, anchor: Frame, window_width: f32, state: State) {
        self.set_at = None;
        self.show(ui, state);
        let height = 2.0 * (PADDING + 6.0) + ROW;
        let left = (anchor.origin.x + anchor.size.x / 2.0 - WIDTH / 2.0)
            .clamp(8.0, (window_width - WIDTH - 8.0).max(8.0));
        let target = Frame::new(left, anchor.origin.y + anchor.size.y + GAP_BELOW_ANCHOR, WIDTH, height);
        self.popover.open(ui, config, anchor, target);
    }

    /// The slider moved to `value`: for a moment the page's own reports do not override it.
    pub fn touched(&mut self, ui: &mut Ui, value: f32) {
        self.set_at = Some(Instant::now());
        ui.set_text(self.percent, &percent(value));
    }

    /// Shows the tab's state: the slider (unless it is being moved), the speaker and the percentage.
    pub fn show(&mut self, ui: &mut Ui, state: State) {
        let adjusting =
            ui.dragging() == Some(self.slider) || self.set_at.is_some_and(|t| t.elapsed() < SETTLE);
        let volume = state.volume.clamp(0.0, 1.0);
        if !adjusting {
            ui.set_value(self.slider, volume);
        }
        let silent = state.muted || volume <= 0.0;
        ui.set_icon(self.icon, if silent { Icon::Muted } else { Icon::Volume });
        if !adjusting {
            ui.set_text(self.percent, &percent(volume));
        }
    }

    pub fn close(&mut self, ui: &mut Ui, config: &Config) {
        self.popover.close(ui, config);
    }

    pub fn animate(&mut self, ui: &mut Ui, dt: f32) {
        self.popover.animate(ui, dt);
    }

    pub fn contains(&self, ui: &Ui, p: Vec2) -> bool {
        self.popover.contains(ui, p)
    }

    pub fn action(&self, action: ActionId) -> Option<Action> {
        action_of(action)
    }
}

fn action_of(action: ActionId) -> Option<Action> {
    (action == MUTE).then_some(Action::Mute)
}

/// What the popover shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    /// 0-1.
    pub volume: f32,
    pub muted: bool,
}

fn percent(volume: f32) -> String {
    format!("{}%", (volume.clamp(0.0, 1.0) * 100.0).round() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentages_are_rounded_and_clamped() {
        assert_eq!(percent(0.0), "0%");
        assert_eq!(percent(0.456), "46%");
        assert_eq!(percent(1.7), "100%");
        assert_eq!(percent(-1.0), "0%");
    }

    #[test]
    fn the_mute_button_is_the_only_action() {
        assert_eq!(action_of(MUTE), Some(Action::Mute));
        assert_eq!(action_of(ActionId(ACTION_BASE + 1)), None);
    }
}

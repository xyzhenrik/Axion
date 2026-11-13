//! The tab media popover: drips out of the speaker in the address field of a tab that plays
//! sound, is muted or has a player with something to choose (and, from the `media_menu` key, as a
//! glass overlay over a page in fullscreen, where the address bar is hidden). It holds a slider
//! for that tab's volume with the speaker's mute toggle beside it, and below it one row per
//! function the page's own player offers: Quality, Captions, Audio and Speed, each showing its
//! current choice. A row opens that function's list (the same rows the fullscreen player's menus
//! list, see `crate::player::menu_rows`); choosing one sends it through the media bridge and
//! returns to the first page. The slider drives every media element of the page through the
//! bridge (see `axion_media::Command::page_volume`). `media.tab_volume_slider` turns the
//! slider popover off (the speaker then mutes right away).

use std::time::{Duration, Instant};

use axion_compositor::{Icon, Rect as Frame};
use axion_config::Config;
use axion_ui::taffy::prelude::*;
use axion_ui::{ActionId, Background, CAPSULE, GlassLevel, Paint, TextStyle, Ui, Widget};
use glam::Vec2;

use crate::player::{MenuKind, MenuRow};
use crate::popover::Popover;

/// Ids per popover: the toolbar's one and the overlay's one share the block (see `action_ids`).
pub const SPAN: u32 = 50;
const MUTE: u32 = 0;
const BACK: u32 = 1;
const OPEN: u32 = 2;
const CHOICE: u32 = 10;
/// The most rows of a list (the ids of the span allow it).
const MAX_CHOICES: usize = (SPAN - CHOICE) as usize;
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
    /// Open the list of a function.
    Open(MenuKind),
    /// Back from a list to the first page.
    Back,
    /// Choose row `n` of the open list.
    Choose(usize),
}

/// A function the page's player offers, with what it is set to now.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub kind: MenuKind,
    pub value: String,
}

/// What the popover shows.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    /// 0-1.
    pub volume: f32,
    pub muted: bool,
    /// The functions the player offers (first page).
    pub entries: Vec<Entry>,
    /// The rows of the open list (empty on the first page).
    pub rows: Vec<MenuRow>,
}

/// What the list of nodes below the volume row was built from.
#[derive(Clone, Debug, PartialEq)]
struct Built {
    menu: Option<MenuKind>,
    entries: Vec<Entry>,
    rows: Vec<MenuRow>,
}

pub struct VolumePopover {
    popover: Popover,
    base: u32,
    volume_row: NodeId,
    slider: NodeId,
    icon: NodeId,
    percent: NodeId,
    list: NodeId,
    set_at: Option<Instant>,
    /// The open list (`None`: the first page).
    menu: Option<MenuKind>,
    built: Option<Built>,
    /// Where it opens (left edge and top, logical px).
    origin: Vec2,
    /// The rows of the open list, for `Choose`.
    rows: Vec<MenuRow>,
}

fn column() -> Style {
    Style { flex_direction: FlexDirection::Column, ..Default::default() }
}

fn row_style(gap: f32) -> Style {
    Style {
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::CENTER,
        gap: Size { width: length(gap), height: length(0.0) },
        ..Default::default()
    }
}

impl VolumePopover {
    /// `parent` is the toolbar, so the popover's glass merges with it; with `overlay` it is the
    /// window's root and a card of its own (it opens over a page whose toolbar is hidden).
    /// `base` is the first of its [`SPAN`] action ids.
    pub fn build(ui: &mut Ui, parent: NodeId, base: u32, overlay: bool) -> Self {
        let mut popover = Popover::build(
            ui,
            parent,
            RADIUS,
            Style {
                size: Size { width: length(WIDTH), height: auto() },
                flex_direction: FlexDirection::Column,
                padding: Rect {
                    left: length(PADDING),
                    right: length(PADDING),
                    top: length(PADDING + 6.0),
                    bottom: length(PADDING + 6.0),
                },
                ..Default::default()
            },
        );
        if overlay {
            popover = popover.unjoined();
        }
        let plate = popover.root();
        let volume_row = ui.add(
            plate,
            Widget::container(),
            Style {
                padding: Rect {
                    left: length(INSET),
                    right: length(INSET),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                size: Size { width: auto(), height: length(ROW) },
                ..row_style(GAP)
            },
        );
        // The speaker: a pure glass button, no plate behind it.
        let mute = ui.add(
            volume_row,
            Widget::container()
                .with_action(ActionId(base + MUTE))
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
            volume_row,
            Widget::line_slider(1.0),
            Style {
                flex_grow: 1.0,
                min_size: Size { width: length(40.0), height: length(ROW) },
                ..Default::default()
            },
        );
        let percent = ui.add_label(
            volume_row,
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
        let list = ui.add(plate, Widget::container(), column());
        Self {
            popover,
            base,
            volume_row,
            slider,
            icon,
            percent,
            list,
            set_at: None,
            menu: None,
            built: None,
            origin: Vec2::ZERO,
            rows: Vec::new(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.popover.is_open()
    }

    /// The slider node, whose value changes set the tab's volume.
    pub fn slider(&self) -> NodeId {
        self.slider
    }

    /// The function whose list is open (`None`: the first page).
    pub fn menu(&self) -> Option<MenuKind> {
        self.menu
    }

    /// Opens below `anchor` (the address field's speaker, or a spot at the top of the window).
    pub fn open(&mut self, ui: &mut Ui, config: &Config, anchor: Frame, window_width: f32, state: &State) {
        self.set_at = None;
        self.menu = None;
        self.built = None;
        let left = (anchor.origin.x + anchor.size.x / 2.0 - WIDTH / 2.0)
            .clamp(8.0, (window_width - WIDTH - 8.0).max(8.0));
        self.origin = Vec2::new(left, anchor.origin.y + anchor.size.y + GAP_BELOW_ANCHOR);
        self.show(ui, state);
        self.popover.open(ui, config, anchor, self.frame(state));
    }

    /// Where it opens to, for the content `state` makes.
    fn frame(&self, state: &State) -> Frame {
        let rows = if self.menu.is_some() { state.rows.len().min(MAX_CHOICES) } else { state.entries.len() };
        let content = ROW * (1 + rows) as f32;
        Frame::new(self.origin.x, self.origin.y, WIDTH, 2.0 * (PADDING + 6.0) + content)
    }

    /// Opens the list of `kind` (or goes back to the first page with `None`); the browser then
    /// shows the state with that list's rows.
    pub fn set_menu(&mut self, menu: Option<MenuKind>) {
        self.menu = menu;
    }

    /// The slider moved to `value`: for a moment the page's own reports do not override it.
    pub fn touched(&mut self, ui: &mut Ui, value: f32) {
        self.set_at = Some(Instant::now());
        ui.set_text(self.percent, &percent(value));
    }

    /// Shows the tab's state: the slider (unless it is being moved), the speaker, the
    /// percentage, and the rows below (rebuilt only when they changed).
    pub fn show(&mut self, ui: &mut Ui, state: &State) {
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
        let built = Built { menu: self.menu, entries: state.entries.clone(), rows: state.rows.clone() };
        if self.built.as_ref() != Some(&built) {
            self.rebuild(ui, state);
            self.built = Some(built);
            if self.is_open() {
                self.popover.retarget(ui, self.frame(state));
            }
        }
    }

    fn rebuild(&mut self, ui: &mut Ui, state: &State) {
        ui.clear_children(self.list);
        ui.set_visible(self.volume_row, self.menu.is_none());
        match self.menu {
            None => {
                self.rows.clear();
                for entry in &state.entries {
                    let i = MenuKind::ALL.iter().position(|&k| k == entry.kind).unwrap_or(0) as u32;
                    self.entry_row(ui, entry, ActionId(self.base + OPEN + i));
                }
            }
            Some(kind) => {
                self.rows = state.rows.iter().take(MAX_CHOICES).cloned().collect();
                let back = self.item(ui, ActionId(self.base + BACK));
                ui.add(back, Widget::icon(Icon::Back, 14.0).with_paint(Paint::Secondary), Style::default());
                ui.add_label(back, kind.title(), TextStyle::BodyEmphasis, shrinking());
                for (i, entry) in self.rows.clone().iter().enumerate() {
                    let item = self.item(ui, ActionId(self.base + CHOICE + i as u32));
                    let slot = ui.add(
                        item,
                        Widget::container(),
                        Style {
                            size: Size { width: length(16.0), height: length(16.0) },
                            flex_shrink: 0.0,
                            ..Default::default()
                        },
                    );
                    if entry.checked {
                        ui.add(
                            slot,
                            Widget::icon(Icon::Check, 16.0).with_paint(Paint::Label),
                            Style::default(),
                        );
                    }
                    ui.add_label(item, &entry.label, TextStyle::Body, shrinking());
                }
            }
        }
    }

    /// One tappable row of the list: no plate, the row lights up under the pointer.
    fn item(&self, ui: &mut Ui, action: ActionId) -> NodeId {
        ui.add(
            self.list,
            Widget::container().with_action(action).with_radius(10.0),
            Style {
                size: Size { width: auto(), height: length(ROW) },
                padding: Rect {
                    left: length(INSET),
                    right: length(INSET),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                ..row_style(8.0)
            },
        )
    }

    /// A first-page row: the function's icon, its name, what it is set to, a chevron.
    fn entry_row(&self, ui: &mut Ui, entry: &Entry, action: ActionId) {
        let item = self.item(ui, action);
        ui.add(item, Widget::icon(icon_of(entry.kind), 18.0).with_paint(Paint::Label), Style::default());
        ui.add_label(
            item,
            entry.kind.short_title(),
            TextStyle::Body,
            Style { flex_grow: 1.0, ..shrinking() },
        );
        let value = ui.add_label(
            item,
            &entry.value,
            TextStyle::Callout,
            Style { flex_shrink: 0.0, ..Default::default() },
        );
        if let Some(w) = ui.widget_mut(value) {
            w.set_paint(Paint::Secondary);
        }
        ui.add(item, Widget::icon(Icon::ChevronRight, 14.0).with_paint(Paint::Secondary), Style::default());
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
        action_of(self.base, action)
    }

    /// The row a `Choose(n)` picks (what choosing it sends).
    pub fn choice(&self, n: usize) -> Option<&MenuRow> {
        self.rows.get(n)
    }
}

fn shrinking() -> Style {
    Style { flex_shrink: 1.0, min_size: Size { width: length(0.0), height: auto() }, ..Default::default() }
}

fn icon_of(kind: MenuKind) -> Icon {
    match kind {
        MenuKind::Quality => Icon::Settings,
        MenuKind::Captions => Icon::Captions,
        MenuKind::Audio => Icon::Media,
        MenuKind::Speed => Icon::Gauge,
    }
}

fn action_of(base: u32, action: ActionId) -> Option<Action> {
    let n = action.0.checked_sub(base).filter(|&n| n < SPAN)?;
    match n {
        MUTE => Some(Action::Mute),
        BACK => Some(Action::Back),
        n if (OPEN..OPEN + MenuKind::ALL.len() as u32).contains(&n) => {
            Some(Action::Open(MenuKind::ALL[(n - OPEN) as usize]))
        }
        n if n >= CHOICE => Some(Action::Choose((n - CHOICE) as usize)),
        _ => None,
    }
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
    fn ids_map_to_actions_inside_their_span_only() {
        let base = 9900;
        assert_eq!(action_of(base, ActionId(base + MUTE)), Some(Action::Mute));
        assert_eq!(action_of(base, ActionId(base + BACK)), Some(Action::Back));
        assert_eq!(action_of(base, ActionId(base + OPEN)), Some(Action::Open(MenuKind::Quality)));
        assert_eq!(action_of(base, ActionId(base + OPEN + 3)), Some(Action::Open(MenuKind::Speed)));
        assert_eq!(action_of(base, ActionId(base + OPEN + 4)), None);
        assert_eq!(action_of(base, ActionId(base + CHOICE + 2)), Some(Action::Choose(2)));
        assert_eq!(action_of(base, ActionId(base + SPAN)), None);
        assert_eq!(action_of(base, ActionId(base - 1)), None);
    }
}

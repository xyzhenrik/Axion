//! The glass sheet pages' dialogs appear in: JavaScript alert / confirm / prompt, "Leave site?",
//! HTTP logins, the certificate error interstitial and the client certificate picker. One card
//! over the dimmed window whose content is rebuilt for every dialog (see [`SheetView`]); what
//! each dialog says comes from `crate::browser::dialogs`, the pure rules (queueing, flood
//! protection, message cutting) are here and tested.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use axion_compositor::{Icon, Rect as Frame};
use axion_config::{Color, Config};
use axion_engine::{DialogId, ViewId};
use axion_physics::{Animated, Spring};
use axion_ui::taffy::prelude::*;
use axion_ui::{ActionId, Background, CAPSULE, GlassLevel, Paint, TextStyle, Ui, UiEvent, Widget};
use glam::Vec2;

/// Action ids of the sheet (see `action_ids::RANGES`): the backdrop, up to [`MAX_BUTTONS`]
/// buttons, the toggle row, and up to [`MAX_CHOICES`] list rows.
const BASE: u32 = 9270;
const BACKDROP: ActionId = ActionId(BASE);
const BUTTON_BASE: u32 = BASE + 1;
const TOGGLE: ActionId = ActionId(BASE + 8);
const CHOICE_BASE: u32 = BASE + 10;
pub const MAX_BUTTONS: usize = 4;
pub const MAX_CHOICES: usize = 16;

const WIDTH: f32 = 420.0;
const WIDE: f32 = 500.0;
const RADIUS: f32 = 24.0;
const START_SCALE: f32 = 0.88;
const BACKDROP_DIM: f32 = 0.231;
const BADGE: f32 = 52.0;
const ICON_SIZE: f32 = 28.0;
const FIELD_HEIGHT: f32 = 40.0;
const BUTTON_HEIGHT: f32 = 42.0;
const ROW_HEIGHT: f32 = 48.0;
const WARNING: Color = Color::rgb(0xD0362B);

/// How a button looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Accent,
    Plain,
    /// Red glass.
    Destructive,
}

#[derive(Clone, Debug)]
pub struct ButtonSpec {
    pub text: String,
    pub tone: Tone,
}

impl ButtonSpec {
    pub fn new(text: impl Into<String>, tone: Tone) -> Self {
        Self { text: text.into(), tone }
    }
}

#[derive(Clone, Debug, Default)]
pub struct FieldSpec {
    pub placeholder: String,
    /// A password: dots, with an eye.
    pub secret: bool,
    pub text: String,
}

/// One row of a list the user picks from.
#[derive(Clone, Debug)]
pub struct ChoiceSpec {
    pub title: String,
    pub subtitle: String,
}

/// What the sheet shows.
#[derive(Clone, Debug, Default)]
pub struct SheetView {
    pub icon: Option<Icon>,
    pub warning: bool,
    pub title: String,
    /// Paragraphs under the title (the page's message first).
    pub lines: Vec<String>,
    /// A panel of "name  value" rows (certificate details).
    pub details: Vec<(String, String)>,
    pub fields: Vec<FieldSpec>,
    pub choices: Vec<ChoiceSpec>,
    pub selected: Option<usize>,
    /// A check row ("Don't show more dialogs") and whether it is ticked.
    pub toggle: Option<(String, bool)>,
    pub buttons: Vec<ButtonSpec>,
    /// Buttons one above the other (long labels, three or more).
    pub stacked: bool,
    pub wide: bool,
}

/// A click in the sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetAction {
    Button(usize),
    Choice(usize),
    Toggle,
    /// The dimmed window around the card.
    Backdrop,
}

pub struct DialogSheet {
    root: NodeId,
    card: NodeId,
    open: bool,
    appear: Animated<f32>,
    view: SheetView,
    fields: Vec<NodeId>,
    toggle_check: Option<NodeId>,
    toggled: bool,
}

fn paragraph(ui: &mut Ui, parent: NodeId, text: &str, style: TextStyle, lines: usize) -> NodeId {
    let label = ui.add_label(parent, text, style, Style::default());
    ui.set_label_lines(label, lines);
    if style == TextStyle::Footnote
        && let Some(w) = ui.widget_mut(label)
    {
        w.set_paint(Paint::Secondary);
    }
    label
}

fn margin_top(v: f32) -> Rect<LengthPercentageAuto> {
    Rect { left: length(0.0), right: length(0.0), top: length(v), bottom: length(0.0) }
}

impl DialogSheet {
    pub fn build(ui: &mut Ui) -> Self {
        let root = ui.add(
            ui.root(),
            Widget::container()
                .with_background(Background::Fill(Paint::Fixed(Color::rgb(0x000000)), BACKDROP_DIM))
                .without_feedback()
                .with_action(BACKDROP),
            Style {
                position: Position::Absolute,
                inset: Rect { left: length(0.0), right: length(0.0), top: length(0.0), bottom: length(0.0) },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                ..Default::default()
            },
        );
        let card = ui.add(
            root,
            Widget::container()
                .with_background(Background::Glass(GlassLevel::Thick))
                .as_popup()
                .with_radius(RADIUS),
            Style {
                size: Size { width: length(WIDTH), height: auto() },
                max_size: Size { width: percent(0.94), height: percent(0.94) },
                flex_direction: FlexDirection::Column,
                gap: Size { width: length(0.0), height: length(10.0) },
                padding: Rect {
                    left: length(22.0),
                    right: length(22.0),
                    top: length(22.0),
                    bottom: length(20.0),
                },
                ..Default::default()
            },
        );
        ui.claim_space(card);
        ui.set_visible(root, false);
        Self {
            root,
            card,
            open: false,
            appear: Animated::new(0.0, Spring::SNAPPY),
            view: SheetView::default(),
            fields: Vec::new(),
            toggle_check: None,
            toggled: false,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The action of `id`, if it is one of the sheet's.
    pub fn action(&self, id: ActionId) -> Option<SheetAction> {
        action_of(id)
    }

    pub fn view(&self) -> &SheetView {
        &self.view
    }

    /// The text typed into field `i`.
    pub fn field_text(&self, ui: &Ui, i: usize) -> String {
        self.fields.get(i).and_then(|f| ui.field_text(*f)).unwrap_or_default().to_owned()
    }

    pub fn field(&self, i: usize) -> Option<NodeId> {
        self.fields.get(i).copied()
    }

    /// Whether the toggle row is ticked.
    pub fn toggled(&self) -> bool {
        self.toggled
    }

    pub fn flip_toggle(&mut self, ui: &mut Ui) {
        self.toggled = !self.toggled;
        if let Some(check) = self.toggle_check {
            ui.set_visible(check, self.toggled);
        }
    }

    /// Moves the list's selection (the sheet is rebuilt).
    pub fn select(&mut self, ui: &mut Ui, i: usize) -> Vec<UiEvent> {
        let mut view = self.view.clone();
        view.selected = Some(i);
        view.toggle = view.toggle.map(|(t, _)| (t, self.toggled));
        self.show_inner(ui, view, None)
    }

    /// Shows `view`: opens the sheet, or replaces its content while it is open. Returns the
    /// events of focusing the first field.
    pub fn show(&mut self, ui: &mut Ui, config: &Config, view: SheetView) -> Vec<UiEvent> {
        self.show_inner(ui, view, Some(config))
    }

    fn show_inner(&mut self, ui: &mut Ui, view: SheetView, config: Option<&Config>) -> Vec<UiEvent> {
        self.toggled = view.toggle.as_ref().is_some_and(|(_, on)| *on);
        self.view = view;
        self.rebuild(ui);
        if let Some(config) = config
            && !self.open
        {
            self.open = true;
            self.appear.spring = if config.glass.reduce_motion {
                Spring::new(0.15, 1.0)
            } else {
                Spring::new(
                    config.motion.snappy.response * config.motion.speed,
                    config.glass.damping(config.motion.snappy.damping),
                )
            };
            self.appear.snap(0.0);
            self.appear.target = 1.0;
            ui.set_visible(self.root, true);
        }
        match self.fields.first() {
            Some(first) => ui.focus(*first),
            None => ui.blur(),
        }
    }

    pub fn close(&mut self, ui: &mut Ui) {
        self.open = false;
        self.appear.target = 0.0;
        let _ = ui.blur();
    }

    fn rebuild(&mut self, ui: &mut Ui) {
        let view = self.view.clone();
        ui.clear_children(self.card);
        self.fields.clear();
        self.toggle_check = None;
        let card = self.card;
        let mut style = ui.style(card);
        style.size.width = length(if view.wide { WIDE } else { WIDTH });
        ui.set_style(card, style);
        let tint = if view.warning { Paint::Fixed(WARNING) } else { Paint::Accent };
        if let Some(icon) = view.icon {
            let badge = ui.add(
                card,
                Widget::container().with_background(Background::Fill(tint, 0.16)).with_radius(CAPSULE),
                Style {
                    size: Size { width: length(BADGE), height: length(BADGE) },
                    flex_shrink: 0.0,
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    ..Default::default()
                },
            );
            ui.add(badge, Widget::icon(icon, ICON_SIZE).with_paint(tint), Style::default());
        }
        paragraph(ui, card, &view.title, TextStyle::BodyEmphasis, 3);
        for line in &view.lines {
            paragraph(ui, card, line, TextStyle::Footnote, 14);
        }
        if !view.details.is_empty() {
            let panel = ui.add(
                card,
                Widget::container().with_background(Background::Fill(Paint::Label, 0.06)).with_radius(12.0),
                Style {
                    flex_direction: FlexDirection::Column,
                    gap: Size { width: length(0.0), height: length(6.0) },
                    padding: Rect {
                        left: length(12.0),
                        right: length(12.0),
                        top: length(10.0),
                        bottom: length(10.0),
                    },
                    ..Default::default()
                },
            );
            for (name, value) in &view.details {
                let row = ui.add(
                    panel,
                    Widget::container(),
                    Style { flex_direction: FlexDirection::Column, ..Default::default() },
                );
                paragraph(ui, row, name, TextStyle::Footnote, 1);
                paragraph(ui, row, value, TextStyle::Callout, 3);
            }
        }
        for spec in &view.fields {
            let field_box = ui.add(
                card,
                Widget::container().with_background(Background::Fill(Paint::Label, 0.07)).with_radius(12.0),
                Style {
                    size: Size { width: percent(1.0), height: length(FIELD_HEIGHT) },
                    flex_shrink: 0.0,
                    padding: Rect {
                        left: length(12.0),
                        right: length(8.0),
                        top: length(0.0),
                        bottom: length(0.0),
                    },
                    align_items: AlignItems::CENTER,
                    ..Default::default()
                },
            );
            let field = ui.add_text_field(
                field_box,
                &spec.placeholder,
                TextStyle::Body,
                Style {
                    flex_grow: 1.0,
                    size: Size { width: auto(), height: length(22.0) },
                    ..Default::default()
                },
            );
            if spec.secret {
                crate::eye::add(ui, field_box, field);
            }
            ui.set_field_text(field, &spec.text);
            self.fields.push(field);
        }
        for (i, choice) in view.choices.iter().enumerate().take(MAX_CHOICES) {
            let selected = view.selected == Some(i);
            let background = if selected {
                Background::TintedGlass(GlassLevel::Thin, Paint::Accent)
            } else {
                Background::Glass(GlassLevel::Thin)
            };
            let row = ui.add(
                card,
                Widget::container()
                    .with_action(ActionId(CHOICE_BASE + i as u32))
                    .with_radius(16.0)
                    .with_background(background),
                Style {
                    size: Size { width: percent(1.0), height: length(ROW_HEIGHT) },
                    flex_shrink: 0.0,
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::CENTER,
                    padding: Rect {
                        left: length(14.0),
                        right: length(14.0),
                        top: length(0.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
            );
            let title = paragraph(ui, row, &choice.title, TextStyle::Callout, 1);
            let subtitle = paragraph(ui, row, &choice.subtitle, TextStyle::Footnote, 1);
            if selected {
                for label in [title, subtitle] {
                    if let Some(w) = ui.widget_mut(label) {
                        w.set_paint(Paint::OnAccent);
                    }
                }
            }
        }
        if let Some((text, on)) = &view.toggle {
            let row = ui.add(
                card,
                Widget::container().with_action(TOGGLE).with_radius(CAPSULE),
                Style {
                    size: Size { width: percent(1.0), height: length(32.0) },
                    flex_shrink: 0.0,
                    align_items: AlignItems::CENTER,
                    gap: Size { width: length(10.0), height: length(0.0) },
                    ..Default::default()
                },
            );
            let boxed = ui.add(
                row,
                Widget::container().with_background(Background::Glass(GlassLevel::Thin)).with_radius(7.0),
                Style {
                    size: Size { width: length(22.0), height: length(22.0) },
                    flex_shrink: 0.0,
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    ..Default::default()
                },
            );
            let check =
                ui.add(boxed, Widget::icon(Icon::Check, 15.0).with_paint(Paint::Accent), Style::default());
            ui.set_visible(check, *on);
            self.toggle_check = Some(check);
            paragraph(ui, row, text, TextStyle::Footnote, 2);
        }
        if !view.buttons.is_empty() {
            let buttons = ui.add(
                card,
                Widget::container(),
                Style {
                    flex_direction: if view.stacked { FlexDirection::Column } else { FlexDirection::Row },
                    margin: margin_top(8.0),
                    gap: if view.stacked {
                        Size { width: length(0.0), height: length(8.0) }
                    } else {
                        Size { width: length(10.0), height: length(0.0) }
                    },
                    ..Default::default()
                },
            );
            for (i, spec) in view.buttons.iter().enumerate().take(MAX_BUTTONS) {
                button(ui, buttons, ActionId(BUTTON_BASE + i as u32), spec);
            }
        }
    }

    /// Advances the appear / disappear animation. Call every frame.
    pub fn animate(&mut self, ui: &mut Ui, dt: f32) {
        if !ui.is_visible(self.root) {
            return;
        }
        self.appear.step(dt);
        let k = self.appear.value.clamp(0.0, 1.2);
        if !self.open && k < 0.01 {
            ui.set_visible(self.root, false);
            return;
        }
        ui.set_opacity(self.root, k.min(1.0));
        let frame = ui.frame(self.card);
        if frame.size.x > 0.0 {
            let scale = START_SCALE + (1.0 - START_SCALE) * k;
            let size = frame.size * scale;
            let origin = frame.origin + (frame.size - size) / 2.0;
            ui.set_visual_frame(self.card, Some(Frame { origin, size: size.max(Vec2::ONE) }));
        }
    }
}

/// A full-glass capsule button: tinted for the primary action, red for a destructive one.
fn button(ui: &mut Ui, parent: NodeId, action: ActionId, spec: &ButtonSpec) {
    let background = match spec.tone {
        Tone::Accent => Background::TintedGlass(GlassLevel::Thin, Paint::Accent),
        Tone::Plain => Background::Glass(GlassLevel::Thin),
        Tone::Destructive => Background::TintedGlass(GlassLevel::Thin, Paint::Fixed(WARNING)),
    };
    let node = ui.add(
        parent,
        Widget::container().with_action(action).with_radius(CAPSULE).with_background(background),
        Style {
            flex_grow: 1.0,
            flex_basis: length(0.0),
            flex_shrink: 0.0,
            min_size: Size { width: length(0.0), height: length(BUTTON_HEIGHT) },
            padding: Rect { left: length(12.0), right: length(12.0), top: length(0.0), bottom: length(0.0) },
            justify_content: JustifyContent::CENTER,
            align_items: AlignItems::CENTER,
            ..Default::default()
        },
    );
    let label = ui.add_label(node, &spec.text, TextStyle::BodyEmphasis, Style::default());
    ui.set_label_lines(label, 1);
    match spec.tone {
        Tone::Accent => {
            if let Some(w) = ui.widget_mut(label) {
                w.set_paint(Paint::OnAccent);
            }
        }
        Tone::Destructive => {
            if let Some(w) = ui.widget_mut(label) {
                w.set_paint(Paint::OnColor(WARNING));
            }
        }
        Tone::Plain => {}
    }
}

/// The sheet's action for `id`.
fn action_of(id: ActionId) -> Option<SheetAction> {
    match id.0 {
        _ if id == BACKDROP => Some(SheetAction::Backdrop),
        _ if id == TOGGLE => Some(SheetAction::Toggle),
        n if (BUTTON_BASE..BUTTON_BASE + MAX_BUTTONS as u32).contains(&n) => {
            Some(SheetAction::Button((n - BUTTON_BASE) as usize))
        }
        n if (CHOICE_BASE..CHOICE_BASE + MAX_CHOICES as u32).contains(&n) => {
            Some(SheetAction::Choice((n - CHOICE_BASE) as usize))
        }
        _ => None,
    }
}

// ---- pure rules -------------------------------------------------------------------------

/// Cuts a page's dialog text to `max` characters (on a character boundary), marking the cut.
pub fn cut_message(text: &str, max: usize) -> String {
    let max = max.max(1);
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(max).collect();
    cut.push('…');
    cut
}

/// "example.com" out of an origin or URL, for the dialog's title.
pub fn origin_host(origin: &str) -> String {
    let rest = origin.split_once("://").map_or(origin, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    authority.to_owned()
}

/// Counts the dialogs a view opens in a row, to offer "prevent more dialogs" once a page
/// overdoes it.
#[derive(Debug, Default)]
pub struct FloodGuard {
    recent: VecDeque<Instant>,
    /// Dialogs of this view are dismissed unseen until the page navigates.
    muted: bool,
}

impl FloodGuard {
    /// A dialog is about to be shown at `now`: whether the sheet should offer to stop more
    /// (`after` dialogs within `window`; `after == 0` never offers).
    pub fn record(&mut self, now: Instant, after: u32, window: Duration) -> bool {
        while self.recent.front().is_some_and(|t| now.duration_since(*t) > window) {
            self.recent.pop_front();
        }
        self.recent.push_back(now);
        after > 0 && self.recent.len() > after as usize
    }

    pub fn mute(&mut self) {
        self.muted = true;
    }

    pub fn is_muted(&self) -> bool {
        self.muted
    }

    /// The page navigated: a new page starts clean.
    pub fn reset(&mut self) {
        self.recent.clear();
        self.muted = false;
    }
}

/// The dialogs waiting for the sheet (it shows one at a time).
#[derive(Debug, Default)]
pub struct DialogQueue<T> {
    items: VecDeque<(ViewId, DialogId, T)>,
}

impl<T> DialogQueue<T> {
    pub fn new() -> Self {
        Self { items: VecDeque::new() }
    }

    pub fn push(&mut self, view: ViewId, id: DialogId, item: T) {
        self.items.push_back((view, id, item));
    }

    /// The first dialog of `view` (shown when its tab is the active one), if any.
    pub fn first_of(&self, view: ViewId) -> Option<&(ViewId, DialogId, T)> {
        self.items.iter().find(|(v, ..)| *v == view)
    }

    pub fn take(&mut self, view: ViewId, id: DialogId) -> Option<T> {
        let at = self.items.iter().position(|(v, i, _)| *v == view && *i == id)?;
        self.items.remove(at).map(|(_, _, t)| t)
    }

    /// Removes every dialog of `view`.
    pub fn take_view(&mut self, view: ViewId) -> Vec<(DialogId, T)> {
        let mut gone = Vec::new();
        let mut kept = VecDeque::new();
        for (v, id, item) in self.items.drain(..) {
            if v == view {
                gone.push((id, item));
            } else {
                kept.push_back((v, id, item));
            }
        }
        self.items = kept;
        gone
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_messages_are_cut_on_characters() {
        assert_eq!(cut_message("short", 10), "short");
        assert_eq!(cut_message("äöüäöü", 3), "äöü…");
        assert_eq!(cut_message("abc", 0), "a…");
    }

    #[test]
    fn hosts_of_origins() {
        assert_eq!(origin_host("https://example.com"), "example.com");
        assert_eq!(origin_host("https://example.com:8443/path?q"), "example.com:8443");
        assert_eq!(origin_host("example.com"), "example.com");
        assert_eq!(origin_host(""), "");
    }

    #[test]
    fn flood_guard_offers_after_n_dialogs_in_the_window() {
        let mut g = FloodGuard::default();
        let t0 = Instant::now();
        let w = Duration::from_secs(10);
        assert!(!g.record(t0, 3, w));
        assert!(!g.record(t0 + Duration::from_secs(1), 3, w));
        assert!(!g.record(t0 + Duration::from_secs(2), 3, w));
        assert!(g.record(t0 + Duration::from_secs(3), 3, w));
        // Old dialogs fall out of the window.
        assert!(!g.record(t0 + Duration::from_secs(30), 3, w));
        // Zero never offers.
        let mut g = FloodGuard::default();
        for i in 0..10 {
            assert!(!g.record(t0 + Duration::from_millis(i), 0, w));
        }
        g.mute();
        assert!(g.is_muted());
        g.reset();
        assert!(!g.is_muted());
    }

    #[test]
    fn queue_keeps_order_and_removes_by_view() {
        let mut q = DialogQueue::new();
        q.push(ViewId(1), DialogId(1), "a");
        q.push(ViewId(2), DialogId(2), "b");
        q.push(ViewId(1), DialogId(3), "c");
        assert_eq!(q.first_of(ViewId(1)).map(|f| f.2), Some("a"));
        assert_eq!(q.first_of(ViewId(2)).map(|f| f.2), Some("b"));
        assert_eq!(q.take(ViewId(2), DialogId(2)), Some("b"));
        assert_eq!(q.take(ViewId(2), DialogId(2)), None);
        let gone = q.take_view(ViewId(1));
        assert_eq!(gone.len(), 2);
        assert!(q.is_empty());
    }

    #[test]
    fn sheet_actions_round_trip() {
        let sheet_ids = |n| ActionId(n);
        assert_eq!(action_of(sheet_ids(BASE)), Some(SheetAction::Backdrop));
        assert_eq!(action_of(sheet_ids(BUTTON_BASE + 2)), Some(SheetAction::Button(2)));
        assert_eq!(action_of(sheet_ids(CHOICE_BASE + 15)), Some(SheetAction::Choice(15)));
        assert_eq!(action_of(sheet_ids(CHOICE_BASE + 16)), None);
        assert_eq!(action_of(TOGGLE), Some(SheetAction::Toggle));
    }
}

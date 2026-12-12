//! A dropdown list: a popover over a picker button (the interface language, the language pages
//! are translated into, a web page's `<select>`) that holds a scrollable list with the current
//! choice ticked and a search field on top. Like a macOS pop-up button it opens with the current
//! choice lying exactly over the button (under the pointer), moved and scrolled only as far as
//! the window needs. Up / Down move the highlight, Enter chooses it, Escape closes the list,
//! typing filters it.
//!
//! It is built on [`Popover`] in a plane of its own above Settings. Rows carry the action ids their
//! owner gives them, so a click arrives as an ordinary `UiEvent::Clicked` for the owner's own
//! action; [`Dropdown::owns`] lets the browser close the list when one of its rows was clicked.

use axion_compositor::{Icon, Rect as Frame};
use axion_config::Config;
use axion_i18n::tr;
use axion_ui::taffy::prelude::*;
use axion_ui::{ActionId, Background, CAPSULE, Paint, TextStyle, Ui, UiEvent, Widget};
use glam::Vec2;

use crate::popover::Popover;

const RADIUS: f32 = 22.0;
const PADDING: f32 = 8.0;
const ROW_HEIGHT: f32 = 36.0;
const ROW_RADIUS: f32 = 12.0;
const FIELD_HEIGHT: f32 = 36.0;
const FIELD_GAP: f32 = 6.0;
const MIN_WIDTH: f32 = 260.0;
const TICK: f32 = 16.0;
/// The keyboard highlight (accent at this opacity).
const HIGHLIGHT_OPACITY: f32 = 0.14;

/// One row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DropdownItem {
    pub label: String,
    /// The click id of the row (its owner's action for this choice).
    pub action: ActionId,
    /// The current choice: ticked, and the list opens scrolled to it.
    pub selected: bool,
    /// Shown dimmed and not choosable (a disabled `<option>`).
    pub disabled: bool,
    /// A caption row (an `<optgroup>`'s label): not choosable, never highlighted.
    pub heading: bool,
}

impl Default for DropdownItem {
    fn default() -> Self {
        Self { label: String::new(), action: ActionId(0), selected: false, disabled: false, heading: false }
    }
}

impl DropdownItem {
    /// Whether the row can be highlighted and chosen.
    pub fn selectable(&self) -> bool {
        !self.disabled && !self.heading
    }
}

pub struct Dropdown {
    popover: Popover,
    field: NodeId,
    viewport: NodeId,
    list: NodeId,
    items: Vec<DropdownItem>,
    /// The rows that match the query, as indices into `items`.
    shown: Vec<usize>,
    /// The highlighted row, as an index into `shown`.
    highlighted: usize,
    scroll: f32,
    /// The query the list is filtered with.
    query: String,
    visible_rows: usize,
    anchor: Frame,
    window: Vec2,
    /// Centred on the anchor's centre line instead of starting at its left edge (the tour's
    /// language button stands in the middle of the sheet).
    centred: bool,
    /// The search box on top (the language pickers); a web page's `<select>` has none.
    field_box: NodeId,
    searchable: bool,
    /// The list is as wide as its longest label needs (within `ui.select_*_width`), not only
    /// as wide as the button.
    fit_labels: bool,
    min_width: f32,
    max_width: f32,
    /// What was typed lately to jump to a row, and how long ago (seconds).
    typed: String,
    typed_idle: f32,
    type_ahead_secs: f32,
    /// The top edge chosen when the list opened over its button: filtering keeps it there.
    top: Option<f32>,
}

/// Width of one character of a label, estimated for sizing a list to its longest label.
const CHAR_WIDTH: f32 = 8.0;

/// The row type-ahead jumps to: the first selectable row at or after `from` (wrapping) whose
/// label starts with `typed` (case-insensitive). `rows` is (label, selectable).
pub fn type_ahead_match(rows: &[(&str, bool)], from: usize, typed: &str) -> Option<usize> {
    let typed = typed.to_lowercase();
    if typed.is_empty() || rows.is_empty() {
        return None;
    }
    (0..rows.len())
        .map(|k| (from + k) % rows.len())
        .find(|&i| rows[i].1 && rows[i].0.trim_start().to_lowercase().starts_with(&typed))
}

/// The indices of the `labels` that contain every word of `query` (case-insensitive).
pub fn filter(labels: &[&str], query: &str) -> Vec<usize> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    labels
        .iter()
        .enumerate()
        .filter(|(_, label)| {
            let label = label.to_lowercase();
            words.iter().all(|w| label.contains(w))
        })
        .map(|(i, _)| i)
        .collect()
}

/// The scroll that shows row `row` (rows of `ROW_HEIGHT` in a viewport of `view` px, `rows` in
/// all) with the least movement from `scroll`.
pub fn scroll_to_show(scroll: f32, row: usize, rows: usize, view: f32) -> f32 {
    let (top, bottom) = (row as f32 * ROW_HEIGHT, (row + 1) as f32 * ROW_HEIGHT);
    let max = (rows as f32 * ROW_HEIGHT - view).max(0.0);
    let scroll = if top < scroll {
        top
    } else if bottom > scroll + view {
        bottom - view
    } else {
        scroll
    };
    scroll.clamp(0.0, max)
}

/// The scroll that puts row `row` in the middle of the viewport (as far as the list allows).
pub fn scroll_to_centre(row: usize, rows: usize, view: f32) -> f32 {
    let max = (rows as f32 * ROW_HEIGHT - view).max(0.0);
    ((row as f32 + 0.5) * ROW_HEIGHT - view / 2.0).clamp(0.0, max)
}

/// The next selectable row from `from` in direction `delta` (+-1), or `from` if there is none.
pub fn step_selectable(from: usize, delta: isize, selectable: &[bool]) -> usize {
    let mut i = from as isize + delta;
    while i >= 0 && (i as usize) < selectable.len() {
        if selectable[i as usize] {
            return i as usize;
        }
        i += delta;
    }
    from
}

impl Dropdown {
    /// Builds the (closed) dropdown as a plane of its own on the root of `ui`: build it after
    /// the sheets it opens over, before the planes that must stay above it.
    pub fn build(ui: &mut Ui) -> Self {
        let root = ui.root();
        let popover = Popover::build(
            ui,
            root,
            RADIUS,
            Style {
                flex_direction: FlexDirection::Column,
                padding: Rect {
                    left: length(PADDING),
                    right: length(PADDING),
                    top: length(PADDING),
                    bottom: length(PADDING),
                },
                gap: Size { width: length(0.0), height: length(FIELD_GAP) },
                ..Default::default()
            },
        );
        let card = popover.root();
        let field_box = ui.add(
            card,
            Widget::container().with_radius(CAPSULE).with_background(Background::Fill(Paint::Label, 0.07)),
            Style {
                size: Size { width: percent(1.0), height: length(FIELD_HEIGHT) },
                flex_shrink: 0.0,
                padding: Rect {
                    left: length(12.0),
                    right: length(12.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                align_items: AlignItems::CENTER,
                gap: Size { width: length(8.0), height: length(0.0) },
                ..Default::default()
            },
        );
        ui.add(field_box, Widget::icon(Icon::Search, 16.0).with_paint(Paint::Secondary), Style::default());
        let field = ui.add_text_field(
            field_box,
            tr("Search"),
            TextStyle::Body,
            Style {
                flex_grow: 1.0,
                size: Size { width: auto(), height: length(22.0) },
                ..Default::default()
            },
        );
        let viewport = ui.add(
            card,
            Widget::container().with_clip(),
            Style {
                size: Size { width: percent(1.0), height: length(ROW_HEIGHT) },
                flex_shrink: 0.0,
                flex_direction: FlexDirection::Column,
                overflow: axion_ui::taffy::Point {
                    x: axion_ui::taffy::Overflow::Hidden,
                    y: axion_ui::taffy::Overflow::Hidden,
                },
                ..Default::default()
            },
        );
        let list = ui.add(
            viewport,
            Widget::container(),
            Style { flex_direction: FlexDirection::Column, flex_shrink: 0.0, ..Default::default() },
        );
        Self {
            popover,
            field,
            viewport,
            list,
            items: Vec::new(),
            shown: Vec::new(),
            highlighted: 0,
            scroll: 0.0,
            query: String::new(),
            visible_rows: 8,
            anchor: Frame::default(),
            window: Vec2::ZERO,
            centred: false,
            field_box,
            searchable: true,
            fit_labels: false,
            min_width: MIN_WIDTH,
            max_width: f32::MAX,
            typed: String::new(),
            typed_idle: 0.0,
            type_ahead_secs: 1.0,
            top: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.popover.is_open()
    }

    /// The list's card.
    pub fn node(&self) -> axion_ui::taffy::NodeId {
        self.popover.root()
    }

    /// Whether the next lists are centred on their button (else they start at its left edge).
    pub fn set_centred(&mut self, centred: bool) {
        self.centred = centred;
    }

    /// Draws the list above every other plane (over the welcome tour, a modal plane of its own).
    pub fn raise(&self, ui: &mut Ui) {
        self.popover.raise(ui);
    }

    /// Puts the list back below `above` (a plane that must stay over it, like the alert) and
    /// above the sheets it normally opens over (Settings).
    pub fn lower_below(&self, ui: &mut Ui, above: axion_ui::taffy::NodeId) {
        let root = ui.root();
        let mut planes = ui.children(root);
        let own = [self.popover.root()];
        planes.retain(|n| !own.contains(n));
        let at = planes.iter().position(|&n| n == above).unwrap_or(planes.len());
        planes.splice(at..at, own);
        ui.set_children(root, &planes);
    }

    pub fn contains(&self, ui: &Ui, p: Vec2) -> bool {
        self.popover.contains(ui, p)
    }

    /// Whether `action` is the id of a row of the open list.
    pub fn owns(&self, action: ActionId) -> bool {
        self.is_open() && self.items.iter().any(|i| i.selectable() && i.action == action)
    }

    /// Opens the list below `anchor` (the picker button), scrolled to the current choice.
    /// Returns the focus events of the search field.
    pub fn open(
        &mut self,
        ui: &mut Ui,
        config: &Config,
        anchor: Frame,
        window: Vec2,
        items: Vec<DropdownItem>,
    ) -> Vec<UiEvent> {
        self.searchable = true;
        self.fit_labels = false;
        self.min_width = MIN_WIDTH;
        self.max_width = f32::MAX;
        self.open_inner(ui, config, anchor, window, items)
    }

    /// Opens the list of a web page's `<select>` below (or above) its control: no search box,
    /// as wide as the longest label needs, rows that are disabled or headings skipped by the
    /// highlight. Type-ahead jumps to a row (see [`Dropdown::type_ahead`]).
    pub fn open_select(
        &mut self,
        ui: &mut Ui,
        config: &Config,
        anchor: Frame,
        window: Vec2,
        items: Vec<DropdownItem>,
    ) {
        self.searchable = false;
        self.fit_labels = true;
        self.min_width = config.ui.select_min_width.max(1.0);
        self.max_width = config.ui.select_max_width.max(self.min_width);
        self.type_ahead_secs = config.ui.select_type_ahead_ms as f32 / 1000.0;
        self.centred = false;
        let _ = self.open_inner(ui, config, anchor, window, items);
    }

    fn open_inner(
        &mut self,
        ui: &mut Ui,
        config: &Config,
        anchor: Frame,
        window: Vec2,
        items: Vec<DropdownItem>,
    ) -> Vec<UiEvent> {
        self.typed.clear();
        let mut style = ui.style(self.field_box);
        style.display = if self.searchable { Display::Flex } else { Display::None };
        ui.set_style(self.field_box, style);
        self.items = items;
        self.anchor = anchor;
        self.window = window;
        self.visible_rows = config.ui.dropdown_visible_rows.max(1) as usize;
        self.query.clear();
        ui.set_field_text(self.field, "");
        self.shown = (0..self.items.len()).collect();
        self.highlighted = self
            .items
            .iter()
            .position(|i| i.selected && i.selectable())
            .or_else(|| self.items.iter().position(DropdownItem::selectable))
            .unwrap_or(0);
        self.rebuild(ui);
        self.scroll = scroll_to_centre(self.highlighted, self.shown.len(), self.view_height());
        // The current choice over the button (macOS pop-up buttons).
        self.top = None;
        let height = self.target().size.y;
        let field = if self.searchable { FIELD_HEIGHT + FIELD_GAP } else { 0.0 };
        let row_centre = PADDING + field + (self.highlighted as f32 + 0.5) * ROW_HEIGHT;
        let (top, scroll) = over_anchor(
            self.anchor.center().y,
            row_centre,
            height,
            self.window.y,
            self.scroll,
            self.max_scroll(),
        );
        self.top = Some(top);
        self.scroll = scroll;
        self.apply_scroll(ui);
        let target = self.target();
        self.popover.open(ui, target);
        if self.searchable { ui.focus(self.field) } else { Vec::new() }
    }

    pub fn close(&mut self, ui: &mut Ui) {
        if self.popover.is_open() {
            self.popover.close(ui);
            let _ = ui.blur();
        }
    }

    /// The viewport's height: the rows that match (at most the configured number), or one row
    /// for "No matches".
    fn view_height(&self) -> f32 {
        self.shown.len().clamp(1, self.visible_rows) as f32 * ROW_HEIGHT
    }

    fn target(&self) -> Frame {
        let mut width = self.anchor.size.x.max(self.min_width);
        if self.fit_labels {
            let longest = self.items.iter().map(|i| i.label.chars().count()).max().unwrap_or(0) as f32;
            let wanted = longest * CHAR_WIDTH + 2.0 * PADDING + 24.0 + TICK + 16.0;
            width = width.max(wanted).min(self.max_width).min((self.window.x - 16.0).max(self.min_width));
        }
        let field = if self.searchable { FIELD_HEIGHT + FIELD_GAP } else { 0.0 };
        let height = 2.0 * PADDING + field + self.view_height();
        let mut frame = below_start(self.anchor, self.window, width, height, GAP_TO_ANCHOR);
        if let Some(top) = self.top {
            // Over the button: the rows' highlight lines up with its left edge.
            let max_left = (self.window.x - width - WINDOW_MARGIN).max(WINDOW_MARGIN);
            frame.origin.x = (self.anchor.origin.x - PADDING).clamp(WINDOW_MARGIN, max_left);
            let max_top = (self.window.y - height - WINDOW_MARGIN).max(WINDOW_MARGIN);
            frame.origin.y = top.clamp(WINDOW_MARGIN, max_top);
        }
        if self.centred {
            let margin = 8.0;
            let left = (self.anchor.center().x - width / 2.0)
                .clamp(margin, (self.window.x - width - margin).max(margin));
            frame.origin.x = left;
        }
        frame
    }

    /// Builds the rows of the matching items.
    fn rebuild(&mut self, ui: &mut Ui) {
        ui.clear_children(self.list);
        if self.shown.is_empty() {
            let label = ui.add_label(
                self.list,
                tr("No matches"),
                TextStyle::Body,
                Style {
                    size: Size { width: percent(1.0), height: length(ROW_HEIGHT) },
                    padding: Rect {
                        left: length(12.0),
                        right: length(12.0),
                        top: length(8.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
            );
            if let Some(w) = ui.widget_mut(label) {
                w.set_paint(Paint::Secondary);
            }
        }
        for (k, &i) in self.shown.iter().enumerate() {
            let item = &self.items[i];
            let widget = Widget::container().with_radius(ROW_RADIUS);
            let widget = if item.selectable() { widget.with_action(item.action) } else { widget };
            let row = ui.add(
                self.list,
                widget,
                Style {
                    size: Size { width: percent(1.0), height: length(ROW_HEIGHT) },
                    flex_shrink: 0.0,
                    padding: Rect {
                        left: length(12.0),
                        right: length(12.0),
                        top: length(0.0),
                        bottom: length(0.0),
                    },
                    align_items: AlignItems::CENTER,
                    gap: Size { width: length(8.0), height: length(0.0) },
                    ..Default::default()
                },
            );
            let label = ui.add_label(
                row,
                &item.label,
                TextStyle::Body,
                Style {
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    min_size: Size { width: length(0.0), height: auto() },
                    ..Default::default()
                },
            );
            ui.set_label_lines(label, 1);
            if (item.heading || item.disabled)
                && let Some(w) = ui.widget_mut(label)
            {
                w.set_paint(Paint::Secondary);
            }
            if item.selected {
                ui.add(row, Widget::icon(Icon::Check, TICK).with_paint(Paint::Accent), Style::default());
            }
            let _ = k;
        }
        let mut style = ui.style(self.viewport);
        style.size = Size { width: percent(1.0), height: length(self.view_height()) };
        ui.set_style(self.viewport, style);
        self.paint_highlight(ui);
    }

    fn paint_highlight(&self, ui: &mut Ui) {
        let rows = ui.children(self.list);
        // "No matches" is the only child of an empty list.
        if self.shown.is_empty() {
            return;
        }
        for (k, row) in rows.into_iter().enumerate() {
            if let Some(w) = ui.widget_mut(row) {
                w.background = if k == self.highlighted && self.is_selectable_row(k) {
                    Background::Fill(Paint::Accent, HIGHLIGHT_OPACITY)
                } else {
                    Background::None
                };
            }
        }
    }

    fn apply_scroll(&self, ui: &mut Ui) {
        let mut style = ui.style(self.list);
        style.margin =
            Rect { left: length(0.0), right: length(0.0), top: length(-self.scroll), bottom: length(0.0) };
        ui.set_style(self.list, style);
    }

    fn max_scroll(&self) -> f32 {
        (self.shown.len() as f32 * ROW_HEIGHT - self.view_height()).max(0.0)
    }

    /// The wheel: `dy` > 0 scrolls up.
    pub fn scroll_by(&mut self, ui: &mut Ui, dy: f32) {
        self.scroll = (self.scroll - dy).clamp(0.0, self.max_scroll());
        self.apply_scroll(ui);
    }

    fn is_selectable_row(&self, k: usize) -> bool {
        self.shown.get(k).is_some_and(|&i| self.items[i].selectable())
    }

    /// Up / Down: moves the highlight (and scrolls it into view).
    pub fn move_highlight(&mut self, ui: &mut Ui, delta: isize) {
        let selectable: Vec<bool> = (0..self.shown.len()).map(|k| self.is_selectable_row(k)).collect();
        self.highlighted = step_selectable(self.highlighted, delta, &selectable);
        self.show_highlight(ui);
    }

    /// Home / End: the first or last selectable row.
    pub fn highlight_edge(&mut self, ui: &mut Ui, last: bool) {
        let n = self.shown.len();
        let found = if last {
            (0..n).rev().find(|&k| self.is_selectable_row(k))
        } else {
            (0..n).find(|&k| self.is_selectable_row(k))
        };
        if let Some(k) = found {
            self.highlighted = k;
            self.show_highlight(ui);
        }
    }

    /// Typed text jumps to the next row whose label starts with what was typed lately (a
    /// `<select>`'s type-ahead). Returns whether a row matched.
    pub fn type_ahead(&mut self, ui: &mut Ui, text: &str) -> bool {
        if self.searchable || text.chars().all(char::is_control) {
            return false;
        }
        self.typed.push_str(text);
        self.typed_idle = 0.0;
        let rows: Vec<(&str, bool)> = (0..self.shown.len())
            .map(|k| (self.items[self.shown[k]].label.as_str(), self.is_selectable_row(k)))
            .collect();
        // One letter pressed again and again cycles through the rows that start with it.
        let first = self.typed.chars().next();
        let repeated = self.typed.chars().all(|c| Some(c) == first);
        let from = if repeated { self.highlighted + 1 } else { self.highlighted };
        let typed: String = if repeated { self.typed.chars().take(1).collect() } else { self.typed.clone() };
        match type_ahead_match(&rows, from, &typed) {
            Some(k) => {
                self.highlighted = k;
                self.show_highlight(ui);
                true
            }
            None => false,
        }
    }

    /// Whether type-ahead is under way (Space then belongs to the typed text, not to "choose").
    pub fn is_typing(&self) -> bool {
        !self.typed.is_empty()
    }

    fn show_highlight(&mut self, ui: &mut Ui) {
        self.scroll = scroll_to_show(self.scroll, self.highlighted, self.shown.len(), self.view_height());
        self.apply_scroll(ui);
        self.paint_highlight(ui);
    }

    /// The highlighted row's action (Enter).
    pub fn chosen(&self) -> Option<ActionId> {
        self.shown.get(self.highlighted).map(|&i| &self.items[i]).filter(|i| i.selectable()).map(|i| i.action)
    }

    /// Follows the search field and the type-ahead timeout; call every frame.
    pub fn update(&mut self, ui: &mut Ui, dt: f32) {
        self.typed_idle += dt;
        if self.typed_idle > self.type_ahead_secs {
            self.typed.clear();
        }
        if self.popover.is_open() && self.searchable {
            let typed = ui.field_text(self.field).unwrap_or_default().to_owned();
            if typed != self.query {
                self.query = typed;
                self.refilter(ui);
            }
        }
    }

    fn refilter(&mut self, ui: &mut Ui) {
        let labels: Vec<&str> = self.items.iter().map(|i| i.label.as_str()).collect();
        self.shown = filter(&labels, &self.query);
        // The first match is the one Enter takes.
        self.highlighted = (0..self.shown.len()).find(|&k| self.is_selectable_row(k)).unwrap_or(0);
        self.scroll = 0.0;
        self.rebuild(ui);
        self.apply_scroll(ui);
        let target = self.target();
        self.popover.retarget(ui, target);
    }
}

/// Between the list and its button (logical px), before it is placed over it.
const GAP_TO_ANCHOR: f32 = 8.0;

/// Places a list of `height` so that its row whose centre lies `row_centre` below the list's
/// top (unscrolled) sits on `anchor_y` (the button's centre line): returns the list's top and
/// its scroll. Where the window's edge (`window_h`, with the margin) stops the list, the scroll
/// (`scroll`, at most `max_scroll`) makes up for what it can, so the row stays under the
/// pointer as far as possible.
pub fn over_anchor(
    anchor_y: f32,
    row_centre: f32,
    height: f32,
    window_h: f32,
    scroll: f32,
    max_scroll: f32,
) -> (f32, f32) {
    let wanted = anchor_y - (row_centre - scroll);
    let max_top = (window_h - height - WINDOW_MARGIN).max(WINDOW_MARGIN);
    let top = wanted.clamp(WINDOW_MARGIN, max_top);
    // Moved down by the clamp: scroll on by as much (the row moves up again), and back.
    let scroll = (scroll + (top - wanted)).clamp(0.0, max_scroll.max(0.0));
    (top, scroll)
}
/// Kept free at the window's edges.
const WINDOW_MARGIN: f32 = 8.0;

/// Where a list of `width` x `height` goes below `anchor`, left-aligned with it: flipped above it
/// when it would run off the window's bottom and fits there, else pushed up as far as it must.
fn below_start(anchor: Frame, window: Vec2, width: f32, height: f32, gap: f32) -> Frame {
    let max_left = (window.x - width - WINDOW_MARGIN).max(WINDOW_MARGIN);
    let left = anchor.origin.x.clamp(WINDOW_MARGIN, max_left);
    let below = anchor.origin.y + anchor.size.y + gap;
    let above = anchor.origin.y - gap - height;
    let top = if below + height + WINDOW_MARGIN <= window.y || above < WINDOW_MARGIN {
        let max_top = (window.y - height - WINDOW_MARGIN).max(WINDOW_MARGIN);
        below.min(max_top)
    } else {
        above
    };
    Frame::new(left, top, width, height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_matches_every_word_in_any_case() {
        let labels = ["English", "Deutsch (German)", "Español", "Português (Brasil)"];
        assert_eq!(filter(&labels, ""), [0, 1, 2, 3]);
        assert_eq!(filter(&labels, "eng"), [0]);
        assert_eq!(filter(&labels, "GER deu"), [1]);
        assert_eq!(filter(&labels, "pt"), Vec::<usize>::new());
        assert_eq!(filter(&labels, "ñ"), [2]);
    }

    #[test]
    fn the_list_scrolls_the_highlight_into_view() {
        let view = 5.0 * ROW_HEIGHT;
        // Already visible: no movement.
        assert_eq!(scroll_to_show(0.0, 3, 58, view), 0.0);
        // Below the view: the row ends at the bottom edge.
        assert_eq!(scroll_to_show(0.0, 7, 58, view), 8.0 * ROW_HEIGHT - view);
        // Above the view: the row starts at the top edge.
        assert_eq!(scroll_to_show(10.0 * ROW_HEIGHT, 4, 58, view), 4.0 * ROW_HEIGHT);
        // Never past the ends.
        assert_eq!(scroll_to_show(0.0, 57, 58, view), 53.0 * ROW_HEIGHT);
    }

    #[test]
    fn opening_centres_the_current_choice() {
        let view = 5.0 * ROW_HEIGHT;
        assert_eq!(scroll_to_centre(0, 58, view), 0.0);
        assert_eq!(scroll_to_centre(30, 58, view), 28.0 * ROW_HEIGHT);
        assert_eq!(scroll_to_centre(57, 58, view), 53.0 * ROW_HEIGHT);
        // A short list does not scroll at all.
        assert_eq!(scroll_to_centre(2, 3, 3.0 * ROW_HEIGHT), 0.0);
    }

    #[test]
    fn the_current_choice_opens_over_the_button() {
        // Room enough: the row's centre is the button's centre, no scroll.
        let (top, scroll) = over_anchor(300.0, 8.0 + 2.5 * ROW_HEIGHT, 200.0, 800.0, 0.0, 0.0);
        assert_eq!(top + 8.0 + 2.5 * ROW_HEIGHT, 300.0);
        assert_eq!(scroll, 0.0);
        // Near the top of the window: the list stops at the margin and scrolls instead.
        let row = 8.0 + 6.5 * ROW_HEIGHT;
        let (top, scroll) = over_anchor(60.0, row, 300.0, 800.0, 0.0, 10.0 * ROW_HEIGHT);
        assert_eq!(top, WINDOW_MARGIN);
        assert_eq!(top + row - scroll, 60.0, "still under the pointer");
        // Near the bottom with a scrolled list: it scrolls back.
        let low = 8.0 + 8.5 * ROW_HEIGHT;
        let (top, scroll) = over_anchor(780.0, low, 300.0, 800.0, 6.0 * ROW_HEIGHT, 10.0 * ROW_HEIGHT);
        assert_eq!(top, 800.0 - 300.0 - WINDOW_MARGIN);
        assert!(scroll < 6.0 * ROW_HEIGHT);
        assert_eq!(top + low - scroll, 780.0);
        // Nothing to scroll: as close as the window allows.
        let (top, scroll) = over_anchor(10.0, row, 300.0, 800.0, 0.0, 0.0);
        assert_eq!((top, scroll), (WINDOW_MARGIN, 0.0));
    }

    #[test]
    fn opened_lists_lie_over_their_button_on_the_choice() {
        let config = Config::default();
        let (mut ui, mut dropdown) = built();
        let anchor = Frame::new(400.0, 300.0, 200.0, 36.0);
        let _ = dropdown.open(&mut ui, &config, anchor, Vec2::new(1200.0, 800.0), items(5, 3));
        let frame = dropdown.target();
        let row = PADDING + FIELD_HEIGHT + FIELD_GAP + 3.5 * ROW_HEIGHT - dropdown.scroll;
        assert!((frame.origin.y + row - anchor.center().y).abs() < 0.01);
        assert!(frame.origin.x <= anchor.origin.x && frame.origin.x + frame.size.x >= anchor.center().x);
    }

    #[test]
    fn the_highlight_stops_at_the_ends_and_skips_unchoosable_rows() {
        let all = [true; 5];
        assert_eq!(step_selectable(0, -1, &all), 0);
        assert_eq!(step_selectable(4, 1, &all), 4);
        assert_eq!(step_selectable(2, 1, &all), 3);
        assert_eq!(step_selectable(0, 1, &[]), 0);
        let some = [false, true, false, false, true, false];
        assert_eq!(step_selectable(1, 1, &some), 4);
        assert_eq!(step_selectable(4, -1, &some), 1);
        // Nothing choosable further on: the highlight stays.
        assert_eq!(step_selectable(4, 1, &some), 4);
    }

    #[test]
    fn type_ahead_finds_the_next_label_that_starts_with_the_text() {
        let rows = [("Apple", true), ("Avocado", true), ("Apricot", false), ("Banana", true)];
        assert_eq!(type_ahead_match(&rows, 0, "a"), Some(0));
        assert_eq!(type_ahead_match(&rows, 1, "a"), Some(1));
        // The disabled "Apricot" is skipped; the search wraps.
        assert_eq!(type_ahead_match(&rows, 2, "a"), Some(0));
        assert_eq!(type_ahead_match(&rows, 0, "AV"), Some(1));
        assert_eq!(type_ahead_match(&rows, 0, "ban"), Some(3));
        assert_eq!(type_ahead_match(&rows, 0, "x"), None);
        assert_eq!(type_ahead_match(&rows, 0, ""), None);
    }

    #[test]
    fn a_select_list_skips_headings_and_disabled_rows() {
        let config = Config::default();
        let (mut ui, mut dropdown) = built();
        let rows = |label: &str, k: u32, heading: bool, disabled: bool, selected: bool| DropdownItem {
            label: label.into(),
            action: ActionId(1200 + k),
            selected,
            disabled,
            heading,
        };
        let items = vec![
            rows("Fruit", 0, true, false, false),
            rows("Apple", 1, false, false, false),
            rows("Kale", 2, false, true, false),
            rows("Pear", 3, false, false, false),
        ];
        let anchor = Frame::new(100.0, 100.0, 80.0, 24.0);
        dropdown.open_select(&mut ui, &config, anchor, Vec2::new(1000.0, 700.0), items);
        // Opens on the first choosable row; there is no search box.
        assert_eq!(dropdown.chosen(), Some(ActionId(1201)));
        assert!(
            !dropdown.owns(ActionId(1200)) && !dropdown.owns(ActionId(1202)) && dropdown.owns(ActionId(1203))
        );
        dropdown.move_highlight(&mut ui, 1);
        assert_eq!(dropdown.chosen(), Some(ActionId(1203)));
        dropdown.highlight_edge(&mut ui, false);
        assert_eq!(dropdown.chosen(), Some(ActionId(1201)));
        assert!(dropdown.type_ahead(&mut ui, "p"));
        assert_eq!(dropdown.chosen(), Some(ActionId(1203)));
        assert!(dropdown.is_typing());
        // The typed text is forgotten after the configured time.
        dropdown.update(&mut ui, config.ui.select_type_ahead_ms as f32 / 1000.0 + 0.1);
        assert!(!dropdown.is_typing());
        // Wider than a short button: as wide as the minimum.
        assert!(dropdown.target().size.x >= config.ui.select_min_width);
    }

    fn built() -> (Ui, Dropdown) {
        let config = Config::default();
        let mut ui = Ui::new(axion_ui::Theme::new(&config, false), 1.0);
        let dropdown = Dropdown::build(&mut ui);
        (ui, dropdown)
    }

    fn items(n: usize, selected: usize) -> Vec<DropdownItem> {
        (0..n)
            .map(|i| DropdownItem {
                label: format!("Language {i}"),
                action: ActionId(1100 + i as u32),
                selected: i == selected,
                ..Default::default()
            })
            .collect()
    }

    #[test]
    fn opens_on_the_current_choice_and_chooses_with_the_keyboard() {
        let config = Config::default();
        let (mut ui, mut dropdown) = built();
        let anchor = Frame::new(400.0, 200.0, 200.0, 36.0);
        let _ = dropdown.open(&mut ui, &config, anchor, Vec2::new(1200.0, 800.0), items(58, 30));
        assert!(dropdown.is_open());
        assert_eq!(dropdown.chosen(), Some(ActionId(1130)));
        assert!(dropdown.scroll > 0.0, "scrolled to the current choice");
        assert!(dropdown.owns(ActionId(1100)) && !dropdown.owns(ActionId(5)));
        dropdown.move_highlight(&mut ui, 1);
        assert_eq!(dropdown.chosen(), Some(ActionId(1131)));
        dropdown.move_highlight(&mut ui, -3);
        assert_eq!(dropdown.chosen(), Some(ActionId(1128)));
        // Only the configured number of rows is visible; all 58 exist.
        assert_eq!(ui.children(dropdown.list).len(), 58);
        assert_eq!(dropdown.view_height(), config.ui.dropdown_visible_rows as f32 * ROW_HEIGHT);
    }

    #[test]
    fn typing_filters_and_the_first_match_is_chosen() {
        let config = Config::default();
        let (mut ui, mut dropdown) = built();
        let anchor = Frame::new(400.0, 200.0, 200.0, 36.0);
        let _ = dropdown.open(&mut ui, &config, anchor, Vec2::new(1200.0, 800.0), items(58, 0));
        ui.set_field_text(dropdown.field, "language 4");
        dropdown.update(&mut ui, 0.016);
        // Every label with a 4: 4, 14, 24, 34, 40 to 49, 54.
        assert_eq!(dropdown.shown.len(), 15);
        assert_eq!(dropdown.chosen(), Some(ActionId(1104)));
        ui.set_field_text(dropdown.field, "zzz");
        dropdown.update(&mut ui, 0.016);
        assert_eq!(dropdown.chosen(), None);
        dropdown.close(&mut ui);
        assert!(!dropdown.is_open());
    }
}

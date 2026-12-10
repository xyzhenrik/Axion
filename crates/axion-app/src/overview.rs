//! The tab overview: a grid of tab thumbnails over the dimmed window, with a search field and a
//! toolbar.

use axion_compositor::{Icon, IconWeight};
use axion_config::Color;
use axion_engine::ViewId;
use axion_i18n::{tr, tr_n};
use axion_ui::taffy::prelude::*;
use axion_ui::{ActionId, Background, CAPSULE, Paint, Shadow, SurfaceLevel, TextStyle, Ui, UiEvent, Widget};
use glam::Vec2;

use crate::favicons::{Favicons, favicon_node};
use crate::tabs::Tabs;
use crate::url::display_host;

const SELECT_BASE: u32 = 3000;
const CLOSE_BASE: u32 = 4000;
/// The header's buttons. Away from every other action range (the chrome's simple actions
/// used to share 20–27 with these, so its mute button opened a tab and the bars' mini pill
/// switched to private browsing).
const DONE: u32 = 9200;
const NEW_TAB: u32 = 9201;
const PRIVATE: u32 = 9202;
const NORMAL: u32 = 9203;
const SEARCH: u32 = 9205;
/// The Unlock button shown in place of locked private tabs.
const UNLOCK: u32 = 9206;

/// Layout from the design board, in logical pixels.
const TOP: f32 = 14.0;
const HEADER_HEIGHT: f32 = 44.0;
const HEADER_SIDE: f32 = 16.0;
const GRID_TOP: f32 = 84.0;
const SEGMENT_HEIGHT: f32 = 34.0;
const CIRCLE_GAP: f32 = 18.0;
const SIDE_MIN: f32 = 48.0;
const COLUMN_GAP: f32 = 40.0;
const ROW_GAP: f32 = 36.0;
const CARD_MIN_WIDTH: f32 = 300.0;
const CARD_MAX_WIDTH: f32 = 420.0;
const MAX_COLUMNS: usize = 4;
/// Thumbnail height / width (233 / 373 in the design).
const THUMB_ASPECT: f32 = 0.625;
const THUMB_RADIUS: f32 = 12.0;
const LABEL_HEIGHT: f32 = 32.0;
const GROUP_HEADER_HEIGHT: f32 = 32.0;
const LABEL_GAP: f32 = 12.0;
const TOOLBAR_BOTTOM: f32 = 32.0;
/// Width of the top bar's right group (three circles), mirrored on the left so the segmented
/// control stays centred.
const SIDE_GROUP_WIDTH: f32 = 3.0 * HEADER_HEIGHT + 2.0 * CIRCLE_GAP;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverviewAction {
    Select(usize),
    Close(usize),
    Done,
    NewTab,
    /// The segmented control moved: private or normal tabs.
    ShowPrivate,
    ShowNormal,
    ToggleSearch,
    /// Unlock the private tabs (the lock screen's password card opens).
    Unlock,
}

impl OverviewAction {
    fn id(self) -> ActionId {
        ActionId(match self {
            OverviewAction::Select(i) => SELECT_BASE + i as u32,
            OverviewAction::Close(i) => CLOSE_BASE + i as u32,
            OverviewAction::Done => DONE,
            OverviewAction::NewTab => NEW_TAB,
            OverviewAction::ShowPrivate => PRIVATE,
            OverviewAction::ShowNormal => NORMAL,
            OverviewAction::ToggleSearch => SEARCH,
            OverviewAction::Unlock => UNLOCK,
        })
    }

    pub fn from_id(id: ActionId) -> Option<Self> {
        Some(match id.0 {
            DONE => OverviewAction::Done,
            NEW_TAB => OverviewAction::NewTab,
            PRIVATE => OverviewAction::ShowPrivate,
            NORMAL => OverviewAction::ShowNormal,
            SEARCH => OverviewAction::ToggleSearch,
            UNLOCK => OverviewAction::Unlock,
            n if (CLOSE_BASE..CLOSE_BASE + 1000).contains(&n) => {
                OverviewAction::Close((n - CLOSE_BASE) as usize)
            }
            n if (SELECT_BASE..CLOSE_BASE).contains(&n) => OverviewAction::Select((n - SELECT_BASE) as usize),
            _ => return None,
        })
    }
}

/// One card: the thumbnail image, and which tab it shows.
struct Card {
    tab: usize,
    view: ViewId,
    image: NodeId,
}

pub struct Overview {
    open: bool,
    /// Closed since the last [`Overview::update`], which reports it once.
    just_closed: bool,
    root: NodeId,
    search: NodeId,
    search_box: NodeId,
    segments: NodeId,
    /// The segmented control inside `segments`: 0 private, 1 normal tabs.
    segmented: NodeId,
    /// (segment, its label)
    private_segment: (NodeId, NodeId),
    normal_segment: (NodeId, NodeId),
    grid: NodeId,
    /// A line in place of the cards (locked private tabs).
    note: NodeId,
    /// "No Results" shown when the search matches no tab.
    empty: (NodeId, NodeId),
    cards: Vec<Card>,
    scroll: f32,
    content_height: f32,
    window: Vec2,
}

fn fixed(color: Color) -> Paint {
    Paint::Fixed(color)
}

fn row_style(gap: f32) -> Style {
    Style {
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::CENTER,
        gap: Size { width: length(gap), height: length(0.0) },
        ..Default::default()
    }
}

/// A circle button of the top bar; `primary` is Safari's blue "done" checkmark.
fn circle_button(ui: &mut Ui, parent: NodeId, action: OverviewAction, icon: Icon, primary: bool) -> NodeId {
    let background = if primary {
        Background::Tinted(SurfaceLevel::Thin, Paint::Accent)
    } else {
        Background::Surface(SurfaceLevel::Thin)
    };
    let node = ui.add(
        parent,
        Widget::container().with_action(action.id()).with_radius(CAPSULE).with_background(background),
        Style {
            size: Size { width: length(HEADER_HEIGHT), height: length(HEADER_HEIGHT) },
            justify_content: JustifyContent::CENTER,
            ..row_style(0.0)
        },
    );
    let glyph = Widget::icon(icon, 20.0);
    let glyph = if primary {
        glyph.with_paint(fixed(Color::rgb(0xFFFFFF))).with_icon_weight(IconWeight::Bold)
    } else {
        glyph
    };
    ui.add(node, glyph, Style::default());
    node
}

/// One segment of the [Private | N Tabs] control; returns (segment, label).
fn segment(ui: &mut Ui, parent: NodeId, text: &str) -> (NodeId, NodeId) {
    let node = ui.add(
        parent,
        Widget::container(),
        Style {
            size: Size { width: auto(), height: length(SEGMENT_HEIGHT) },
            padding: Rect { left: length(16.0), right: length(16.0), top: length(0.0), bottom: length(0.0) },
            ..row_style(0.0)
        },
    );
    let label = ui.add_label(node, text, TextStyle::Callout, Style::default());
    (node, label)
}

/// A tab group's header across the grid: its colour, name and tab count. A click folds the
/// group's cards away, or brings them back.
fn group_header(ui: &mut Ui, grid: NodeId, group: &crate::tabs::TabGroup, count: usize) {
    let header = ui.add(
        grid,
        Widget::container().with_action(crate::chrome::ChromeAction::ToggleTabGroup(group.id).id()),
        Style {
            size: Size { width: percent(1.0), height: length(GROUP_HEADER_HEIGHT) },
            flex_shrink: 0.0,
            ..row_style(10.0)
        },
    );
    let chevron = if group.collapsed { Icon::ChevronRight } else { Icon::ChevronDown };
    ui.add(
        header,
        Widget::icon(chevron, 14.0).with_icon_weight(IconWeight::Bold).with_paint(Paint::Secondary),
        Style::default(),
    );
    ui.add(
        header,
        Widget::container()
            .with_background(Background::Fill(Paint::Fixed(group.color.color()), 1.0))
            .with_radius(CAPSULE),
        Style {
            size: Size { width: length(12.0), height: length(12.0) },
            flex_shrink: 0.0,
            ..Default::default()
        },
    );
    ui.add_label(header, &crate::chrome::group_title(group), TextStyle::Title2, Style::default());
    let counter = ui.add_label(header, &count.to_string(), TextStyle::Body, Style::default());
    if let Some(w) = ui.widget_mut(counter) {
        w.set_paint(Paint::Secondary);
    }
}

fn insets(left: f32, right: f32, top: f32, bottom: f32) -> Rect<LengthPercentageAuto> {
    Rect { left: length(left), right: length(right), top: length(top), bottom: length(bottom) }
}

impl Overview {
    pub fn build(ui: &mut Ui) -> Self {
        let root = ui.root();
        // A full-window surface with a dark veil over the browser.
        // An opaque backdrop (Safari): nothing of the window — sidebar, bars, page — shows
        // through; the page only appears as its card.
        let backdrop = ui.add(
            root,
            Widget::container().with_background(Background::Fill(Paint::Ground, 1.0)),
            Style { position: Position::Absolute, inset: insets(0.0, 0.0, 0.0, 0.0), ..Default::default() },
        );

        let grid = ui.add(
            backdrop,
            Widget::container(),
            Style {
                position: Position::Absolute,
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                gap: Size { width: length(COLUMN_GAP), height: length(ROW_GAP) },
                ..Default::default()
            },
        );

        let note_row = ui.add(
            backdrop,
            Widget::container(),
            Style {
                position: Position::Absolute,
                inset: insets(0.0, 0.0, GRID_TOP, 0.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                gap: Size { width: length(0.0), height: length(LABEL_GAP * 2.0) },
                ..Default::default()
            },
        );
        ui.add(note_row, Widget::icon(Icon::Lock, 34.0).with_paint(Paint::Secondary), Style::default());
        let note_label = ui.add_label(note_row, "", TextStyle::Title2, Style::default());
        if let Some(w) = ui.widget_mut(note_label) {
            w.set_paint(Paint::Secondary);
        }
        let unlock = ui.add(
            note_row,
            Widget::container()
                .with_action(ActionId(UNLOCK))
                .with_radius(CAPSULE)
                .with_background(Background::Fill(Paint::Accent, 1.0)),
            Style {
                size: Size { width: auto(), height: length(34.0) },
                padding: Rect {
                    left: length(18.0),
                    right: length(18.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                align_items: AlignItems::CENTER,
                ..Default::default()
            },
        );
        let unlock_label = ui.add_label(unlock, tr("Unlock"), TextStyle::Callout, Style::default());
        if let Some(w) = ui.widget_mut(unlock_label) {
            w.set_paint(Paint::Fixed(Color::rgb(0xFFFFFF)));
        }
        ui.set_visible(note_row, false);

        let empty_row = ui.add(
            backdrop,
            Widget::container(),
            Style {
                position: Position::Absolute,
                inset: insets(0.0, 0.0, GRID_TOP, 0.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                gap: Size { width: length(0.0), height: length(LABEL_GAP) },
                ..Default::default()
            },
        );
        ui.add(empty_row, Widget::icon(Icon::Search, 34.0).with_paint(Paint::Secondary), Style::default());
        let empty_label = ui.add_label(empty_row, "", TextStyle::Title2, Style::default());
        if let Some(w) = ui.widget_mut(empty_label) {
            w.set_paint(Paint::Secondary);
        }
        ui.set_visible(empty_row, false);

        // Top bar (Safari): sidebar · [Private | N Tabs] · new tab, search, done.
        let header = ui.add(
            backdrop,
            Widget::container(),
            Style {
                position: Position::Absolute,
                inset: Rect {
                    left: length(HEADER_SIDE),
                    right: length(HEADER_SIDE),
                    top: length(TOP),
                    bottom: auto(),
                },
                size: Size { width: auto(), height: length(HEADER_HEIGHT) },
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::SPACE_BETWEEN,
                ..Default::default()
            },
        );
        // Circles further apart than the merge distance stay separate drops.
        ui.add(
            header,
            Widget::container(),
            Style { size: Size { width: length(SIDE_GROUP_WIDTH), height: auto() }, ..Default::default() },
        );
        let centre = ui.add(
            header,
            Widget::container(),
            Style { flex_grow: 1.0, justify_content: JustifyContent::CENTER, ..row_style(0.0) },
        );
        let segments = ui.add(
            centre,
            Widget::container().with_background(Background::Surface(SurfaceLevel::Thin)).with_radius(CAPSULE),
            Style {
                size: Size { width: auto(), height: length(SEGMENT_HEIGHT + 6.0) },
                padding: Rect {
                    left: length(3.0),
                    right: length(3.0),
                    top: length(3.0),
                    bottom: length(3.0),
                },
                ..row_style(2.0)
            },
        );
        // Tap a segment, or hold the pill and slide it across (like a switch).
        let segmented = ui.add(segments, Widget::segmented(1), row_style(2.0));
        let private_segment = segment(ui, segmented, tr("Private"));
        let normal_segment = segment(ui, segmented, tr("Tabs"));
        let search_box = ui.add(
            centre,
            Widget::container().with_background(Background::Surface(SurfaceLevel::Thin)).with_radius(CAPSULE),
            Style {
                size: Size { width: length(360.0), height: length(SEGMENT_HEIGHT + 6.0) },
                max_size: Size { width: percent(1.0), height: auto() },
                flex_shrink: 1.0,
                padding: Rect {
                    left: length(14.0),
                    right: length(14.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                ..row_style(8.0)
            },
        );
        ui.add(search_box, Widget::icon(Icon::Search, 17.0).with_paint(Paint::Secondary), Style::default());
        let search = ui.add_text_field(
            search_box,
            tr("Search Tabs"),
            TextStyle::Body,
            Style {
                flex_grow: 1.0,
                size: Size { width: auto(), height: length(22.0) },
                ..Default::default()
            },
        );
        ui.set_visible(search_box, false);
        let right = ui.add(header, Widget::container(), row_style(CIRCLE_GAP));
        circle_button(ui, right, OverviewAction::NewTab, Icon::Plus, false);
        circle_button(ui, right, OverviewAction::ToggleSearch, Icon::Search, false);
        circle_button(ui, right, OverviewAction::Done, Icon::Check, true);

        ui.set_visible(backdrop, false);
        Self {
            open: false,
            just_closed: false,
            root: backdrop,
            search,
            search_box,
            segments,
            segmented,
            private_segment,
            normal_segment,
            grid,
            note: note_label,
            empty: (empty_row, empty_label),
            cards: Vec::new(),
            scroll: 0.0,
            content_height: 0.0,
            window: Vec2::ONE,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn search_field(&self) -> NodeId {
        self.search
    }

    /// Shows which group of tabs is listed: the selected segment is the lighter pill.
    pub fn set_mode(&mut self, ui: &mut Ui, private: bool, normal_count: usize) {
        ui.set_text(self.normal_segment.1, &tr_n("{n} Tab", "{n} Tabs", normal_count));
        ui.set_value(self.segmented, if private { 0.0 } else { 1.0 });
        for ((_, label), selected) in [(self.private_segment, private), (self.normal_segment, !private)] {
            if let Some(w) = ui.widget_mut(label) {
                w.set_paint(if selected { Paint::Label } else { Paint::Secondary });
            }
        }
    }

    /// Shows `text` (with a lock) where the cards would be, or the cards again (`None`).
    pub fn set_note(&mut self, ui: &mut Ui, text: Option<&str>) {
        ui.set_text(self.note, text.unwrap_or_default());
        if let Some(row) = ui.parent(self.note) {
            ui.set_visible(row, text.is_some());
        }
    }

    /// The segmented control's node and what a new value of it means.
    pub fn segment_action(&self, node: NodeId, value: f32) -> Option<OverviewAction> {
        (node == self.segmented).then_some(if value < 0.5 {
            OverviewAction::ShowPrivate
        } else {
            OverviewAction::ShowNormal
        })
    }

    /// Whether the search field is showing.
    pub fn is_searching(&self, ui: &Ui) -> bool {
        self.is_open() && ui.is_visible(self.search_box)
    }

    /// Whether `p` (logical px) is on the search field.
    pub fn search_contains(&self, ui: &Ui, p: Vec2) -> bool {
        ui.frame(self.search_box).contains(p)
    }

    /// Hides the overview (into locked private browsing, whose pages must not be seen) without
    /// reporting it as closed.
    pub fn close_instantly(&mut self, ui: &mut Ui) -> Vec<UiEvent> {
        self.open = false;
        self.just_closed = false;
        ui.set_visible(self.root, false);
        ui.blur()
    }

    /// Swaps the segmented control for the search field (and back). Returns the events of
    /// focusing it.
    pub fn toggle_search(&mut self, ui: &mut Ui) -> Vec<UiEvent> {
        let searching = !ui.is_visible(self.search_box);
        ui.set_visible(self.search_box, searching);
        ui.set_visible(self.segments, !searching);
        if searching {
            ui.focus(self.search)
        } else {
            ui.set_field_text(self.search, "");
            ui.blur()
        }
    }

    fn columns(&self) -> (usize, f32, f32) {
        let available = (self.window.x - 2.0 * SIDE_MIN).max(CARD_MIN_WIDTH);
        let mut columns = ((available + COLUMN_GAP) / (CARD_MIN_WIDTH + COLUMN_GAP)).floor() as usize;
        columns = columns.clamp(1, MAX_COLUMNS);
        let width = ((available - COLUMN_GAP * (columns - 1) as f32) / columns as f32).min(CARD_MAX_WIDTH);
        let grid_width = width * columns as f32 + COLUMN_GAP * (columns - 1) as f32;
        let side = (self.window.x - grid_width) / 2.0;
        (columns, width, side)
    }

    /// Rebuilds the cards for the tabs matching the search.
    pub fn rebuild(&mut self, ui: &mut Ui, tabs: &Tabs, favicons: &Favicons) {
        ui.clear_children(self.grid);
        self.cards.clear();
        let query = ui.field_text(self.search).unwrap_or_default().trim().to_lowercase();
        let (columns, width, side) = self.columns();
        let thumb_height = (width * THUMB_ASPECT).round();

        let mut grid_style = ui.style(self.grid);
        grid_style.inset = Rect {
            left: length(side),
            right: length(side),
            top: length(GRID_TOP - self.scroll),
            bottom: auto(),
        };
        ui.set_style(self.grid, grid_style);

        // Cards in sections: a header before each tab group's cards. `rows` counts the card
        // rows of the finished sections, `section` the cards of the open one.
        let (mut rows, mut section, mut headers, mut breaks) = (0usize, 0usize, 0usize, 0usize);
        let mut last_group: Option<u32> = None;
        for (i, tab) in tabs.all().iter().enumerate() {
            let label = tab.label();
            if !query.is_empty()
                && !label.to_lowercase().contains(&query)
                && !tab.url.to_lowercase().contains(&query)
            {
                continue;
            }
            if tab.group != last_group {
                last_group = tab.group;
                rows += section.div_ceil(columns.max(1));
                section = 0;
                if let Some(group) = tab.group.and_then(|id| tabs.group(id)) {
                    group_header(ui, self.grid, group, tabs.group_range(group.id).map_or(0, |r| r.len()));
                    headers += 1;
                } else {
                    // Tabs without a group after a group's: they start a line of their own.
                    ui.add(
                        self.grid,
                        Widget::container(),
                        Style {
                            size: Size { width: percent(1.0), height: length(0.0) },
                            flex_shrink: 0.0,
                            ..Default::default()
                        },
                    );
                    breaks += 1;
                }
            }
            // Folded away in a collapsed group (its header unfolds it).
            if !tabs.is_shown(i) {
                continue;
            }
            section += 1;
            let active = i == tabs.active_index();
            let card = ui.add(
                self.grid,
                Widget::container(),
                Style {
                    size: Size { width: length(width), height: auto() },
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::CENTER,
                    gap: Size { width: length(0.0), height: length(LABEL_GAP) },
                    ..Default::default()
                },
            );
            // A hairline around every card (Safari marks no current card).
            let _ = active;
            let ring = Background::Fill(Paint::Hairline, 1.0);
            let ring_width = 0.5;
            let frame = ui.add(
                card,
                Widget::container()
                    .with_background(ring)
                    .with_radius(THUMB_RADIUS + ring_width)
                    .with_shadow(Shadow { offset_y: 8.0, blur: 24.0, opacity: 0.18 })
                    .with_action(OverviewAction::Select(i).id()),
                Style {
                    size: Size {
                        width: length(width + 2.0 * ring_width),
                        height: length(thumb_height + 2.0 * ring_width),
                    },
                    padding: Rect {
                        left: length(ring_width),
                        right: length(ring_width),
                        top: length(ring_width),
                        bottom: length(ring_width),
                    },
                    margin: Rect {
                        left: length(-ring_width),
                        right: length(-ring_width),
                        top: length(-ring_width),
                        bottom: length(-ring_width),
                    },
                    ..Default::default()
                },
            );
            let thumb_size = Size { width: length(width), height: length(thumb_height) };
            let placeholder = ui.add(
                frame,
                Widget::container()
                    .with_background(Background::Fill(Paint::Ground, 1.0))
                    .with_radius(THUMB_RADIUS),
                Style { size: thumb_size, flex_shrink: 0.0, ..Default::default() },
            );
            // The thumbnail; the close button sits in its top-right corner as a child (taffy
            // resolves absolute children inside wrapping grids against the wrong box).
            let image = ui.add(
                placeholder,
                Widget::image().with_radius(THUMB_RADIUS),
                Style {
                    size: thumb_size,
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::START,
                    align_items: AlignItems::END,
                    padding: Rect {
                        left: length(8.0),
                        right: length(8.0),
                        top: length(8.0),
                        bottom: length(8.0),
                    },
                    ..Default::default()
                },
            );
            let close = ui.add(
                image,
                Widget::container()
                    .with_background(Background::Tinted(
                        SurfaceLevel::Thin,
                        Paint::Fixed(Color::rgb(0x6E6E73)),
                    ))
                    .with_radius(CAPSULE)
                    .with_action(OverviewAction::Close(i).id()),
                Style {
                    size: Size { width: length(24.0), height: length(24.0) },
                    flex_shrink: 0.0,
                    align_items: AlignItems::CENTER,
                    justify_content: JustifyContent::CENTER,
                    ..Default::default()
                },
            );
            ui.add(
                close,
                Widget::icon(Icon::Close, 12.0)
                    .with_icon_weight(IconWeight::Bold)
                    .with_paint(Paint::OnColor(Color::rgb(0x6E6E73))),
                Style::default(),
            );

            let pill = ui.add(
                card,
                Widget::container(),
                Style {
                    size: Size { width: auto(), height: length(LABEL_HEIGHT) },
                    max_size: Size { width: length(width), height: auto() },
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    gap: Size { width: length(8.0), height: length(0.0) },
                    padding: Rect {
                        left: length(8.0),
                        right: length(14.0),
                        top: length(0.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
            );
            favicon_node(ui, pill, &tab.url, 16.0, favicons);
            let title = if label.is_empty() { display_host(&tab.url) } else { label };
            let text = ui.add_label(
                pill,
                &title,
                TextStyle::Footnote,
                Style {
                    flex_shrink: 1.0,
                    min_size: Size { width: length(0.0), height: auto() },
                    ..Default::default()
                },
            );
            let _ = text;
            self.cards.push(Card { tab: i, view: tab.view, image });
        }
        rows += section.div_ceil(columns.max(1));
        let lines = rows + headers + breaks;
        self.content_height = rows as f32 * (thumb_height + LABEL_GAP + LABEL_HEIGHT)
            + headers as f32 * GROUP_HEADER_HEIGHT
            + lines.saturating_sub(1) as f32 * ROW_GAP;
        // Fewer cards than before (a closed tab, a narrower search): never stay scrolled past
        // the end of the content.
        let max = self.max_scroll();
        if self.scroll > max {
            self.scroll = max;
            let mut style = ui.style(self.grid);
            style.inset.top = length(GRID_TOP - max);
            ui.set_style(self.grid, style);
        }
        // Searching with no match: say so instead of showing a bare window.
        let none = !query.is_empty() && self.cards.is_empty();
        let text = if none { tr("No Results").to_string() } else { String::new() };
        ui.set_text(self.empty.1, &text);
        ui.set_visible(self.empty.0, none);
    }

    fn max_scroll(&self) -> f32 {
        let visible = self.window.y - GRID_TOP - TOOLBAR_BOTTOM;
        (self.content_height - visible).max(0.0)
    }

    /// Opens the overview.
    pub fn open(&mut self, ui: &mut Ui, tabs: &Tabs, favicons: &Favicons, window: Vec2) -> Vec<UiEvent> {
        self.window = window;
        self.scroll = 0.0;
        ui.set_field_text(self.search, "");
        self.rebuild(ui, tabs, favicons);
        ui.set_visible(self.root, true);
        ui.layout();
        self.open = true;
        self.just_closed = false;
        // Search starts hidden behind its button (Safari).
        ui.set_visible(self.search_box, false);
        ui.set_visible(self.segments, true);
        ui.blur()
    }

    /// Closes the overview.
    pub fn close(&mut self, ui: &mut Ui) -> Vec<UiEvent> {
        if !self.open {
            return Vec::new();
        }
        self.open = false;
        self.just_closed = true;
        ui.set_visible(self.root, false);
        ui.blur()
    }

    pub fn scroll_by(&mut self, ui: &mut Ui, dy: f32) {
        let max = self.max_scroll();
        let scroll = (self.scroll - dy).clamp(0.0, max);
        if scroll != self.scroll {
            self.scroll = scroll;
            let mut style = ui.style(self.grid);
            style.inset.top = length(GRID_TOP - scroll);
            ui.set_style(self.grid, style);
        }
    }

    pub fn resize(&mut self, ui: &mut Ui, tabs: &Tabs, favicons: &Favicons, window: Vec2) {
        if self.is_open() && window != self.window {
            self.window = window;
            self.rebuild(ui, tabs, favicons);
        }
    }

    /// The first tab matching the search, for Enter in the search field.
    pub fn first_match(&self) -> Option<usize> {
        self.cards.first().map(|c| c.tab)
    }

    /// Refreshes thumbnails. `frame_of` gives a view's latest frame. Returns `true` once after
    /// the overview closed.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        mut frame_of: impl FnMut(ViewId) -> Option<(wgpu::TextureView, (u32, u32))>,
    ) -> bool {
        if !self.open {
            return std::mem::take(&mut self.just_closed);
        }
        for card in &self.cards {
            ui.set_image(card.image, frame_of(card.view));
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_ids_round_trip() {
        for action in [
            OverviewAction::Select(3),
            OverviewAction::Close(2),
            OverviewAction::Done,
            OverviewAction::NewTab,
            OverviewAction::ShowPrivate,
            OverviewAction::ShowNormal,
            OverviewAction::ToggleSearch,
            OverviewAction::Unlock,
        ] {
            assert_eq!(OverviewAction::from_id(action.id()), Some(action));
        }
    }
}

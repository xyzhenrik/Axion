//! The rows of a "search everything" list: under the address field and in the Search Everything
//! panel (`everything.rs`). Sections have small headers; the Top Hit is a bigger row with the
//! site below the title; the part of the text the query matched is bold; open tabs end in
//! "Switch to Tab" with an arrow; the highlighted row (↑/↓) is in the accent, the hovered one filled.

use std::ops::Range;

use axion_i18n::tr;
use axion_kit::{ColorRole, Icon, Sense, TextRole, Ui};

use super::Msg as ScreenMsg;
use crate::suggestions::{Kind, Section, Suggestion};

/// One row as shown.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    pub kind: Kind,
    pub section: Section,
    /// The text of the first line (the address for a page without a title).
    pub title: String,
    pub url: String,
    /// Bookmark folder, Settings pane, command group.
    pub detail: String,
    /// The site after the title or under it (pages with a title).
    pub host: String,
    /// The parts of `title` and `host` the query matched.
    pub title_marks: Vec<Range<usize>>,
    pub host_marks: Vec<Range<usize>>,
    pub favicon: Option<u64>,
    /// A command's shortcut, written the macOS way.
    pub shortcut: Option<String>,
}

impl Row {
    /// A row without matches marked or an icon (tests).
    #[cfg(test)]
    pub(crate) fn plain(kind: Kind, section: Section, title: &str, url: &str) -> Self {
        Self {
            kind,
            section,
            title: title.to_owned(),
            url: url.to_owned(),
            detail: String::new(),
            host: String::new(),
            title_marks: Vec::new(),
            host_marks: Vec::new(),
            favicon: None,
            shortcut: None,
        }
    }

    /// The row for `s`; `query` is what was typed, `favicon` the page's icon in the kit.
    pub(crate) fn of(s: &Suggestion, query: &str, favicon: Option<u64>, shortcut: Option<String>) -> Self {
        let page = s.is_page();
        let title = if s.title.is_empty() && page { s.url.clone() } else { s.title.clone() };
        let host = if page && !s.title.is_empty() && s.kind != Kind::Search {
            axion_kit::controls::address_field::display_host(&s.url).to_owned()
        } else {
            String::new()
        };
        let marked = |text: &str| {
            if matches!(s.kind, Kind::Search | Kind::Address) {
                Vec::new()
            } else {
                axion_store::search::highlight(text, query)
            }
        };
        Self {
            kind: s.kind,
            section: s.section,
            title_marks: marked(&title),
            host_marks: marked(&host),
            title,
            url: s.url.clone(),
            detail: s.detail.clone(),
            host,
            favicon: page.then_some(favicon).flatten(),
            shortcut,
        }
    }
}

/// The fill of a row: the keyboard-highlighted one (↑/↓) in the accent, the one under the pointer
/// in the flat hover fill of list rows, the others none.
pub(crate) fn row_fill(highlighted: bool, hovered: bool) -> Option<ColorRole> {
    if highlighted {
        Some(ColorRole::Accent)
    } else if hovered {
        Some(ColorRole::Fill2)
    } else {
        None
    }
}

/// Whether the pointer is over row `i` of the list being built (as of the last frame).
fn row_hovered(ui: &Ui<ScreenMsg>, i: usize) -> bool {
    let key = ui.parent_key().child(&("row", i));
    ui.state(key).is_some_and(axion_kit::WidgetState::is_hovered)
}

/// The icon a row without a site icon shows.
fn kind_icon(kind: Kind, has_favicon: bool) -> Option<Icon> {
    match kind {
        Kind::Search => Some(Icon::MagnifyingGlass),
        Kind::Setting => Some(Icon::Gear),
        Kind::Command => Some(Icon::Keyboard),
        Kind::Download => Some(Icon::DownloadSimple),
        Kind::Playlist if !has_favicon => Some(Icon::Playlist),
        Kind::Bookmark if !has_favicon => Some(Icon::Bookmark),
        Kind::ReadingList if !has_favicon => Some(Icon::Glasses),
        _ if has_favicon => None,
        _ => Some(Icon::Globe),
    }
}

/// `text` in one line, the matched parts bold.
fn marked_text(
    ui: &mut Ui<ScreenMsg>,
    key: impl axion_kit::IntoKey,
    text: &str,
    marks: &[Range<usize>],
    role: TextRole,
    color: ColorRole,
) {
    ui.row(key, |ui| {
        let mut at = 0;
        let piece = |ui: &mut Ui<ScreenMsg>, range: Range<usize>, bold: bool| {
            if range.is_empty() {
                return;
            }
            let label = ui.label(&text[range]).text_role(role).color(color).shrink(0.0);
            if bold {
                label.emphasized();
            }
        };
        for m in marks {
            if m.start < at
                || m.end > text.len()
                || !text.is_char_boundary(m.start)
                || !text.is_char_boundary(m.end)
            {
                continue;
            }
            piece(ui, at..m.start, false);
            piece(ui, m.start..m.end, true);
            at = m.end;
        }
        piece(ui, at..text.len(), false);
    })
    .gap(0.0)
    .shrink(0.0);
}

/// The rows as a list: a header where the section changes, `on_click(i)` for a click on row `i`.
/// `selected` is the highlighted row. Rows are children of the current parent with the key
/// `("row", i)`.
pub(crate) fn rows_view(
    ui: &mut Ui<ScreenMsg>,
    rows: &[Row],
    selected: Option<usize>,
    on_click: impl Fn(usize) -> ScreenMsg,
) {
    let menu = ui.theme().theme.controls.menu.clone();
    let corner = axion_kit::Corner::Radius(menu.highlight_radius);
    let inset = menu.highlight_inset;
    let icon_size = ui.theme().theme.controls.tab_bar.favicon_size;
    ui.element("top").height(inset);
    let mut previous: Option<Section> = None;
    for (i, row) in rows.iter().enumerate() {
        if previous != Some(row.section) {
            previous = Some(row.section);
            ui.row(("header", i), |ui| {
                ui.label(row.section.title()).text_role(TextRole::Footnote).secondary().emphasized();
            })
            .height(24.0)
            .padding_x(10.0)
            .align(axion_kit::Align::Center);
        }
        let on = selected == Some(i);
        let hovered = row_hovered(ui, i);
        let top = row.section == Section::TopHit;
        let ink = if on { ColorRole::OnAccent } else { ColorRole::Label };
        let ink2 = if on { ColorRole::OnAccent } else { ColorRole::SecondaryLabel };
        let r = ui
            .row(("row", i), |ui| {
                match (kind_icon(row.kind, row.favicon.is_some()), row.favicon) {
                    (Some(icon), _) => drop(ui.icon(icon).color(ink2)),
                    (None, Some(id)) => {
                        let side = if top { icon_size * 1.25 } else { icon_size };
                        let n = ui.element("favicon").width(side).height(side).node();
                        ui.paint(n, axion_kit::PaintOp::Image { id, opacity: 1.0 });
                    }
                    (None, None) => {}
                }
                // One or two lines, clipped where the panel ends.
                let text = |ui: &mut Ui<ScreenMsg>| {
                    if top && !row.host.is_empty() {
                        ui.column("text", |ui| {
                            marked_text(ui, "title", &row.title, &row.title_marks, TextRole::Body, ink);
                            marked_text(ui, "host", &row.host, &row.host_marks, TextRole::Footnote, ink2);
                        })
                        .shrink(1.0)
                        .min_width(0.0)
                        .clip();
                    } else {
                        ui.row("text", |ui| {
                            marked_text(ui, "title", &row.title, &row.title_marks, TextRole::Body, ink);
                            if !row.host.is_empty() {
                                ui.label("-").text_role(TextRole::Footnote).color(ink2).shrink(0.0);
                                marked_text(ui, "host", &row.host, &row.host_marks, TextRole::Footnote, ink2);
                            }
                        })
                        .gap(6.0)
                        .shrink(1.0)
                        .min_width(0.0)
                        .clip();
                    }
                };
                text(ui);
                ui.spacer();
                if !row.detail.is_empty()
                    && matches!(row.kind, Kind::Bookmark | Kind::Setting | Kind::Command)
                {
                    ui.label(&row.detail).text_role(TextRole::Footnote).color(ink2).shrink(1.0);
                }
                if let Some(keys) = &row.shortcut {
                    ui.label(keys).text_role(TextRole::Footnote).color(ink2).shrink(0.0);
                }
                if row.kind == Kind::Tab {
                    ui.label(tr("Switch to Tab")).text_role(TextRole::Footnote).color(ink2).shrink(0.0);
                    ui.icon(Icon::ChevronRight).color(ink2);
                }
            })
            .height(if top { 44.0 } else { 28.0 })
            .gap(8.0)
            .padding_x(10.0)
            .sense(Sense::CLICK)
            .corner(corner);
        let r = match row_fill(on, hovered) {
            Some(color) => r.fill(color),
            None => r,
        };
        let response = r.response();
        if response.hovered {
            ui.set_cursor(axion_kit::CursorShape::Pointer);
        }
        if response.clicked() {
            ui.send(on_click(i));
        }
    }
    ui.element("bottom").height(inset);
}

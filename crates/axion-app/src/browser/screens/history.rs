//! The History sheet on the kit (E8, spec §3.8; `crate::list_sheet` holds its state): a title
//! with Select and Clear History, the search field, the entries under day headings that fold,
//! and Done; in selection mode a bar with the count, Select All / Deselect All, Delete and
//! Cancel. Rows: the site's icon (a checkbox while selecting), the title and the address or the
//! time, and a delete button on hover. A right click on a row opens the registry's row menu.
//!
//! The list is windowed: only the lines in view (plus `lists.overscan_rows`) are built; spacers
//! above and below stand for the rest, so the scroll view's content has the list's full
//! height. The scroll offset is the kit scroll view's; a new list (not a reload) gets a new
//! scroll view and starts at the top.

use axion_i18n::{tr, tr_fmt};
use axion_kit::controls::scroll::scroll_offset_of;
use axion_kit::{Align, ColorRole, Icon, PaintOp, TextRole, Ui, Weight};

use super::{Browser, Msg as ScreenMsg, WindowView};
use crate::list_sheet::{Click, LineView, SheetKind, Tri, line_offsets, visible_lines};

/// What the sheet sends.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    Click(Click),
    /// A right click on row `i` at a point (pt).
    RowMenu(usize, [f32; 2]),
}

/// A row as shown.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    pub index: usize,
    pub url: String,
    pub title: String,
    pub detail: String,
    pub favicon: Option<u64>,
    pub selected: bool,
    pub deletable: bool,
}

/// A line in view.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Line {
    Header { group: usize, label: String, open: bool, check: Tri },
    Row(Row),
}

/// The sheet as shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub open: bool,
    pub search: String,
    pub clear: Option<String>,
    pub message: Option<String>,
    /// The list is empty because nothing was ever saved (no search, not loading): an empty state.
    pub nothing_yet: bool,
    pub selecting: bool,
    pub selected: usize,
    pub all_selected: bool,
    /// The scroll view's generation (a new one starts at the top).
    pub epoch: u64,
    /// The height of the lines above the built ones, and below them.
    pub above: f32,
    pub below: f32,
    pub lines: Vec<(usize, Line)>,
    /// The checkboxes show on hover (`lists.hover_checkboxes`).
    pub hover_checkboxes: bool,
    /// The clear form, while it replaces the list.
    pub clearing: Option<ClearForm>,
}

/// The ranges the clear form offers, in the order of its segments.
pub(crate) const CLEAR_RANGES: [axion_config::ClearRange; 3] = [
    axion_config::ClearRange::LastDay,
    axion_config::ClearRange::LastWeek,
    axion_config::ClearRange::AllTime,
];

/// The clear form (Clear History...): what range goes, and whether cookies and the cache go too.
/// The segment starts on the least destructive range.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ClearForm {
    /// The selected segment of `CLEAR_RANGES`.
    pub segment: usize,
    pub cookies: bool,
    pub cache: bool,
}

impl ClearForm {
    pub fn range(&self) -> axion_config::ClearRange {
        CLEAR_RANGES[self.segment.min(CLEAR_RANGES.len() - 1)]
    }
}

/// The sheet's key.
pub(crate) const KEY: &str = "history-sheet";

/// The scroll view's key path for `epoch`.
fn scroll_path(epoch: u64) -> String {
    format!("{KEY}/body/scroll-{epoch}")
}

fn send(msg: Msg) -> ScreenMsg {
    ScreenMsg::History(msg)
}

/// The heights of a heading line and a row line (pt).
fn heights(b: &Browser) -> (f32, f32) {
    let c = &b.config.controls;
    (c.list.row_height, c.dialogs.list_row_height)
}

pub(crate) fn state(b: &Browser) -> State {
    let sheet = &b.history_sheet;
    if !sheet.is_open() {
        return State::default();
    }
    let (header_h, row_h) = heights(b);
    let epoch = sheet.scroll_epoch();
    // The lines' tops from last frame's scroll and view height.
    let ui = b.kit.ui_ref();
    let key = Ui::<ScreenMsg>::key_for(&scroll_path(epoch));
    // The list inside the scroll view starts `row_inset` below its top.
    let scroll = (scroll_offset_of(ui, key) - b.config.controls.list.row_inset).max(0.0);
    let height = ui.rect_of(key).map_or(b.config.controls.dialogs.list_height, |r| r.h);
    let offsets = line_offsets((0..sheet.line_count()).map(|i| sheet.is_header(i)), header_h, row_h);
    let y = offsets.last().copied().unwrap_or(0.0);
    let range = visible_lines(&offsets, scroll, height, b.config.lists.overscan_rows as usize, usize::MAX);
    let lines = range
        .clone()
        .filter_map(|i| {
            let line = match sheet.line(i)? {
                LineView::Header { group, label, open, check } => Line::Header { group, label, open, check },
                LineView::Row(index) => {
                    let item = sheet.item(index)?;
                    Line::Row(Row {
                        index,
                        url: item.url.clone(),
                        title: if item.title.trim().is_empty() {
                            item.url.clone()
                        } else {
                            item.title.clone()
                        },
                        detail: item.detail.clone(),
                        favicon: b.kit_favicon(&item.url),
                        selected: sheet.is_selected(index),
                        deletable: item.deletable,
                    })
                }
            };
            Some((i, line))
        })
        .collect();
    let above = offsets.get(range.start).copied().unwrap_or(0.0);
    let below = (y - offsets.get(range.end).copied().unwrap_or(y)).max(0.0);
    State {
        open: true,
        search: sheet.search_text().to_owned(),
        clear: sheet.clear_label().map(str::to_owned),
        message: sheet.message().map(str::to_owned),
        nothing_yet: sheet.is_nothing_yet(),
        selecting: sheet.is_selecting(),
        selected: sheet.selected_count(),
        all_selected: sheet.all_selected(),
        epoch,
        above,
        below,
        lines,
        hover_checkboxes: b.config.lists.hover_checkboxes,
        clearing: b.history_clear,
    }
}

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &mut State, window: &WindowView) {
    let d = ui.theme().theme.controls.dialogs.clone();
    let sh = ui.theme().theme.controls.sheet.clone();
    let width = d.list_width.min(window.size.x - 2.0 * (sh.inset + sh.padding)).max(0.0);
    let height = d.list_height.min(window.size.y - 2.0 * (sh.inset + sh.padding)).max(0.0);
    let mut open = s.open;
    let header_h = ui.theme().theme.controls.list.row_height;
    let (clear, message, selecting, selected, all_selected) =
        (s.clear.clone(), s.message.clone(), s.selecting, s.selected, s.all_selected);
    let nothing_yet = s.nothing_yet;
    let (epoch, above, below, hover_checks) = (s.epoch, s.above, s.below, s.hover_checkboxes);
    let lines = s.lines.clone();
    let search = &mut s.search;
    let clearing = &mut s.clearing;
    ui.sheet(KEY, &mut open, |ui| {
        if let Some(form) = clearing {
            clear_form(ui, form, width);
            return;
        }
        ui.column("body", |ui| {
            ui.row("head", |ui| {
                ui.label(SheetKind::History.title()).text_role(TextRole::Headline);
                ui.spacer();
                let label = if selecting { tr("Done Selecting") } else { tr("Select") };
                ui.button("select").label(label).on_click(send(Msg::Click(Click::Select)));
                if let Some(clear) = &clear {
                    ui.button("clear").label(clear).destructive().on_click(send(Msg::Click(Click::Clear)));
                }
            })
            .gap(d.line_gap)
            .align(Align::Center);
            ui.search_field("search", search).placeholder(tr("Search History")).fill_width();
            ui.scroll_view(("scroll", epoch), |ui| {
                ui.element("above").height(above).fill_width();
                ui.list("lines", |ui| {
                    for (i, line) in &lines {
                        match line {
                            Line::Header { group, label, open, check } => {
                                header(ui, *i, *group, label, *open, *check, selecting, header_h);
                            }
                            Line::Row(row) => row_line(ui, *i, row, selecting, hover_checks),
                        }
                    }
                });
                ui.element("below").height(below).fill_width();
            })
            .grow(1.0);
            if nothing_yet {
                ui.empty_state("none", Icon::History, tr("No History"), tr("Pages you visit appear here."));
            } else if let Some(message) = &message {
                ui.row("message", |ui| {
                    ui.spacer();
                    ui.label(message).secondary();
                    ui.spacer();
                });
            }
            ui.row("bar", |ui| {
                if selecting {
                    let any_selected = selected > 0;
                    let text = if selected == 0 {
                        tr("Select items").to_owned()
                    } else {
                        tr_fmt!("{count} selected", count = selected)
                    };
                    ui.label(&text).secondary();
                    ui.spacer();
                    let all = if all_selected { tr("Deselect All") } else { tr("Select All") };
                    ui.button("select-all").label(all).on_click(send(Msg::Click(Click::SelectAll)));
                    ui.button("cancel")
                        .label(tr("Cancel"))
                        .on_click(send(Msg::Click(Click::CancelSelection)));
                    ui.button("delete")
                        .label(tr("Delete"))
                        .destructive()
                        .enabled(any_selected)
                        .on_click(send(Msg::Click(Click::DeleteSelected)));
                } else {
                    ui.spacer();
                    ui.button("done")
                        .label(tr("Done"))
                        .default_button()
                        .on_click(send(Msg::Click(Click::Close)));
                }
            })
            .gap(d.line_gap * 2.0)
            .align(Align::Center);
        })
        .width(width)
        .height(height)
        .gap(d.line_gap * 2.0)
        .align(Align::Stretch);
    });
    if s.open && !open {
        ui.send(send(Msg::Click(Click::Close)));
    }
}

/// The clear form: the range as three segments, what else goes, Cancel and Clear History.
fn clear_form(ui: &mut Ui<ScreenMsg>, form: &mut ClearForm, width: f32) {
    let d = ui.theme().theme.controls.dialogs.clone();
    let names = [tr("Last Day"), tr("Last 7 Days"), tr("Everything")];
    ui.column("clear", |ui| {
        ui.label(tr("Clear History")).text_role(TextRole::Headline);
        ui.label(tr("Choose how far back the history goes. Downloads and bookmarks stay.")).secondary();
        ui.segmented("range", &mut form.segment, &names).fill_width();
        ui.checkbox("cookies", &mut form.cookies, tr("Also clear cookies and website data"));
        ui.checkbox("cache", &mut form.cache, tr("Also clear cached images and files"));
        ui.row("buttons", |ui| {
            ui.spacer();
            ui.button("cancel").label(tr("Cancel")).on_click(send(Msg::Click(Click::ClearCancel)));
            ui.button("confirm")
                .label(tr("Clear History"))
                .destructive()
                .default_button()
                .on_click(send(Msg::Click(Click::ClearConfirm)));
        })
        .gap(d.line_gap * 2.0)
        .align(Align::Center);
    })
    .width(width.min(d.list_width))
    .gap(d.line_gap * 2.0)
    .align(Align::Stretch);
}

/// A day's heading: its checkbox while selecting, the label, a chevron that folds it.
#[allow(clippy::too_many_arguments)]
fn header(
    ui: &mut Ui<ScreenMsg>,
    line: usize,
    group: usize,
    label: &str,
    open: bool,
    check: Tri,
    selecting: bool,
    height: f32,
) {
    ui.list_row(("line", line), |ui| {
        if selecting {
            let mut on = check == Tri::All;
            let was = on;
            ui.checkbox("check", &mut on, "").mixed(check == Tri::Some);
            if on != was {
                ui.send(send(Msg::Click(Click::GroupCheck(group))));
            }
        }
        ui.label(label).text_role(TextRole::Subheadline).emphasized().secondary();
        ui.spacer();
        ui.icon(if open { Icon::ChevronDown } else { Icon::ChevronRight }).color(ColorRole::TertiaryLabel);
    })
    // An exact height: the windowing counts every line as `height`, so the scroll range is the list.
    .height(height)
    .on_click(send(Msg::Click(Click::Group(group))));
}

/// An entry: icon or checkbox, title and detail, delete on hover.
fn row_line(ui: &mut Ui<ScreenMsg>, line: usize, row: &Row, selecting: bool, hover_checks: bool) {
    let d = ui.theme().theme.controls.dialogs.clone();
    let mut r = ui
        .list_row(("line", line), |ui| {
            if selecting && row.deletable {
                let mut on = row.selected;
                ui.checkbox("check", &mut on, "");
                if on != row.selected {
                    ui.send(send(Msg::Click(Click::Check(row.index))));
                }
            } else {
                let size = d.list_glyph;
                let n = ui.element("icon").width(size).height(size).shrink(0.0).node();
                match row.favicon {
                    Some(id) => ui.paint(n, PaintOp::Image { id, opacity: 1.0 }),
                    None => {
                        let ink = ColorRole::SecondaryLabel.into();
                        ui.paint(
                            n,
                            PaintOp::Icon { icon: Icon::Globe, weight: Weight::Regular, size, color: ink },
                        );
                    }
                }
            }
            ui.column("text", |ui| {
                ui.label(&row.title).shrink(1.0);
                if !row.detail.is_empty() {
                    ui.label(&row.detail).text_role(TextRole::Subheadline).secondary().shrink(1.0);
                }
            })
            .grow(1.0)
            .shrink(1.0)
            .min_width(0.0)
            .clip();
        })
        .height(d.list_row_height)
        .selected(selecting && row.selected);
    if row.deletable && !selecting {
        r = r.hover_actions(|ui| {
            if hover_checks {
                ui.button("select")
                    .icon(Icon::Check)
                    .borderless()
                    .tooltip(tr("Select"))
                    .on_click(send(Msg::Click(Click::Check(row.index))));
            }
            ui.button("delete")
                .icon(Icon::Close)
                .borderless()
                .tooltip(tr("Remove from History"))
                .on_click(send(Msg::Click(Click::Delete(row.index))));
        });
    }
    let r = r.on_click(send(Msg::Click(Click::Open(row.index)))).response();
    if let Some(p) = r.context_click() {
        ui.send(send(Msg::RowMenu(row.index, p)));
    }
}

impl Browser {
    /// The search field after a kit frame.
    pub(super) fn history_after_kit(&mut self, s: &State) {
        if s.open && self.history_sheet.is_open() {
            self.history_sheet.set_search_text(&s.search);
            if self.history_clear.is_some() {
                self.history_clear = s.clearing;
            }
        }
    }

    pub(super) fn history_message(&mut self, msg: Msg) {
        match msg {
            Msg::Click(click) => self.list_sheet_click(SheetKind::History, click),
            Msg::RowMenu(index, p) => {
                if let Some(url) = self.history_sheet.item_url(index).map(str::to_owned) {
                    let target = crate::context_registry::Target::Row {
                        list: crate::context_registry::ListKind::History,
                        index,
                        url,
                    };
                    self.open_registry_menu(target, glam::Vec2::new(p[0], p[1]));
                }
            }
        }
        self.kit.invalidate();
        self.idle_redraw_at = None;
    }
}

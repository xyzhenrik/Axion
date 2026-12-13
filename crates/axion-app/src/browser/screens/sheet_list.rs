//! What the list sheets share (Downloads and History): the sheet's size, the gaps of its column,
//! the day headings and the two-line row text, all from `controls.downloads` and `controls.list`
//! so the two sheets stay the same size with the same type and spacing.

use axion_kit::{KitTheme, TextRole, Ui};

use super::{Msg as ScreenMsg, WindowView};

/// The sheet's size: `controls.downloads.sheet_width/height`, at most the window less the
/// sheet's inset and padding around it.
pub(super) fn sheet_size(ui: &Ui<ScreenMsg>, window: &WindowView) -> (f32, f32) {
    let t = &ui.theme().theme.controls;
    let room = 2.0 * (t.sheet.inset + t.sheet.padding);
    (
        t.downloads.sheet_width.min(window.size.x - room).max(0.0),
        t.downloads.sheet_height.min(window.size.y - room).max(0.0),
    )
}

/// A list row's text inset: what the title, the day headings and the footer line up with.
pub(super) fn row_padding(ui: &Ui<ScreenMsg>) -> f32 {
    let list = &ui.theme().theme.controls.list;
    list.row_padding_x + list.row_inset
}

/// Between the sheet's title, list and footer.
pub(super) fn column_gap(ui: &Ui<ScreenMsg>) -> f32 {
    ui.theme().theme.controls.downloads.section_gap
}

/// Between the footer's buttons.
pub(super) fn footer_gap(ui: &Ui<ScreenMsg>) -> f32 {
    ui.theme().theme.controls.downloads.line_gap * 4.0
}

/// The padding left and right of a day heading's text: a list row's own, so the heading lines up
/// with the row glyphs and checkboxes under it.
pub(super) fn day_padding_x(ui: &Ui<ScreenMsg>) -> f32 {
    ui.theme().theme.controls.list.row_padding_x
}

/// The padding above and below a day heading's text.
pub(super) fn day_padding(ui: &Ui<ScreenMsg>) -> f32 {
    ui.theme().theme.controls.downloads.section_gap / 2.0
}

/// The height of a day heading (its text line and the padding around it), in pt.
pub(crate) fn day_height(theme: &KitTheme) -> f32 {
    theme.text_style(TextRole::Subheadline).leading + theme.theme.controls.downloads.section_gap
}

/// A list row's height (`controls.downloads.row_height`) and the glyph at its start.
pub(crate) fn row_metrics(theme: &KitTheme) -> (f32, f32) {
    let t = &theme.theme.controls.downloads;
    (t.row_height, t.icon_size)
}

/// A row's text: the first line in body text, then `between` (Downloads' progress capsule), and
/// the detail in subheadline text; every line is clipped to one line.
pub(super) fn text_lines(
    ui: &mut Ui<ScreenMsg>,
    first: &str,
    first_emphasized: bool,
    between: impl FnOnce(&mut Ui<ScreenMsg>),
    detail: &str,
) {
    let gap = ui.theme().theme.controls.downloads.line_gap;
    let line = ui.theme().text_style(TextRole::Body).leading;
    let small = ui.theme().text_style(TextRole::Subheadline).leading;
    ui.column("text", |ui| {
        ui.row("name", |ui| {
            let label = ui.label(first);
            drop(if first_emphasized { label.emphasized() } else { label });
        })
        .height(line)
        .min_width(0.0)
        .clip();
        between(ui);
        ui.row("detail", |ui| {
            ui.label(detail).text_role(TextRole::Subheadline).secondary();
        })
        .height(small)
        .min_width(0.0)
        .clip();
    })
    .grow(1.0)
    .shrink(1.0)
    .min_width(0.0)
    .gap(gap);
}

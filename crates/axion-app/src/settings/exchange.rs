//! General › Bookmarks and History: exporting and importing bookmarks (Netscape HTML, JSON)
//! and history (JSON, CSV) as files, with one status row for progress and the result.

use axion_i18n::tr_mark;
use axion_kit::Ui;

use super::schema::{Ctx, Section, button, custom, section, value_label};
use super::{ImportStatus, Msg, Outcome};

/// What a row of the section asks of the browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExchangeRequest {
    ExportBookmarks,
    ImportBookmarks,
    ExportHistory,
    ImportHistory,
}

/// The status row's content: progress while a job runs, then the result.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExchangeView {
    pub busy: bool,
    pub status: Option<ImportStatus>,
}

pub fn section_rows() -> Section {
    section(
        "exchange",
        tr_mark("Bookmarks and History"),
        vec![
            button(
                "exchange.export-bookmarks",
                tr_mark("Export Bookmarks"),
                tr_mark("Export Bookmarks…"),
                || Outcome::Exchange(ExchangeRequest::ExportBookmarks),
            )
            .words("backup html json netscape lesezeichen exportieren"),
            button(
                "exchange.import-bookmarks",
                tr_mark("Import Bookmarks"),
                tr_mark("Import Bookmarks…"),
                || Outcome::Exchange(ExchangeRequest::ImportBookmarks),
            )
            .words("restore html json netscape lesezeichen importieren"),
            button(
                "exchange.export-history",
                tr_mark("Export History"),
                tr_mark("Export History…"),
                || Outcome::Exchange(ExchangeRequest::ExportHistory),
            )
            .words("backup json csv verlauf exportieren"),
            button(
                "exchange.import-history",
                tr_mark("Import History"),
                tr_mark("Import History…"),
                || Outcome::Exchange(ExchangeRequest::ImportHistory),
            )
            .words("restore json csv verlauf importieren"),
            custom("exchange.status", "", status).when(|_, data| data.exchange.status.is_some()),
        ],
    )
    .note(tr_mark("The file name sets the format: .html or .json for bookmarks, .json or .csv for history."))
}

fn status(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let Some(status) = &ctx.data.exchange.status else { return };
    let text = status.text.clone();
    let error = status.error;
    ui.form_row("status", "", |ui| {
        if error {
            ui.label(&text).text_role(super::schema::VALUE_ROLE).color(axion_kit::ColorRole::Destructive);
        } else {
            value_label(ui, &text);
        }
    });
}

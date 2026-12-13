//! The city field and its suggestion list, shared by the start page's gear panel and Settings
//! (the state and the searching are [`crate::home::city`]'s; these only draw it).
//!
//! The field is a plain text field whose Up/Down belong to the app (the browser moves the
//! list's highlight, Return chooses, Esc closes: `Browser::city_key`). A row is clickable; the
//! highlighted one is shown selected. Below the rows a short line says what is going on: that
//! a search is under way, that nothing matched, or why it failed.

use axion_i18n::tr;
use axion_kit::{Align, TextRole, Ui};

use crate::home::city::CityView;

/// The key of the field (the browser looks for it to give Up/Down/Esc to the list).
pub const FIELD: &str = "city-field";

/// The text field. Edits go into `text` (compare it with the view's to see a change).
pub fn field<M>(ui: &mut Ui<M>, text: &mut String, submit: M) {
    ui.text_field(FIELD, text)
        .placeholder(tr("Search for a city"))
        .vertical_to_app()
        .on_submit(submit)
        .fill_width();
}

/// The rows under the field and the line after them (nothing at all while there is nothing to
/// say). `pick(i)` is what a click on row `i` sends.
pub fn results<M: 'static>(ui: &mut Ui<M>, view: &CityView, pick: impl Fn(usize) -> M) {
    if view.rows.is_empty() && view.message.is_none() && !view.searching {
        return;
    }
    ui.column("city-results", |ui| {
        if !view.rows.is_empty() {
            ui.list("list", |ui| {
                for (i, row) in view.rows.iter().enumerate() {
                    ui.list_row(("row", i as u64), |ui| {
                        ui.column("text", |ui| {
                            ui.label(&row.title).shrink(1.0).min_width(0.0);
                            if !row.detail.is_empty() {
                                ui.label(&row.detail)
                                    .text_role(TextRole::Footnote)
                                    .secondary()
                                    .shrink(1.0)
                                    .min_width(0.0);
                            }
                        })
                        .gap(0.0)
                        .shrink(1.0)
                        .min_width(0.0);
                    })
                    .height(if row.detail.is_empty() { 30.0 } else { 40.0 })
                    .selected(view.selected == Some(i))
                    .on_click(pick(i));
                }
            })
            .fill_width();
        }
        if let Some(message) = &view.message {
            ui.label(message).text_role(TextRole::Footnote).secondary().shrink(1.0);
        } else if view.searching && view.rows.is_empty() {
            ui.label(tr("Searching…")).text_role(TextRole::Footnote).secondary();
        }
    })
    .gap(4.0)
    .align(Align::Stretch)
    .fill_width();
}

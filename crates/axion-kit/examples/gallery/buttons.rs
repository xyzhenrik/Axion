//! Gallery page `buttons` (WP-C1).

use axion_kit::Ui;

use super::{Msg, State};

/// What this page binds its controls to (`state.buttons`).
#[derive(Debug, Default)]
pub struct PageState {}

pub fn page(ui: &mut Ui<Msg>, _state: &mut State) {
    ui.column("page", |ui| {
        ui.label("WP-C1: nothing here yet.").secondary();
    })
    .padding(20.0)
    .grow(1.0);
}

/// Runs before frame `frame` (120 Hz): script input (`ui.push_input(..)`) or state changes for
/// captures; `state.variant` holds `--variant`.
pub fn script(_ui: &mut Ui<Msg>, _state: &mut State, _frame: usize) {}

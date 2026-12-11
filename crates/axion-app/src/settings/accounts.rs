//! Settings › Account (the row on top of the sidebar): name, photo, colour dots, password,
//! switch account, delete (docs/macos plan §6.2). E6d fills it in.

use axion_i18n::tr_mark;
use axion_kit::Icon;
use axion_kit::controls::picker::Hue;

use super::schema::{Pane, PaneId};

pub fn pane() -> Pane {
    Pane::new(
        PaneId::Account,
        tr_mark("Account"),
        Icon::Person,
        Hue::Blue,
        tr_mark("Your name, picture and password on this device."),
        vec![],
    )
}

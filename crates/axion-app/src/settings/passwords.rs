//! Settings › Passwords: offer to save, autofill, open Passwords, import and export (docs/macos
//! plan §6.2). E6c fills it in.

use axion_i18n::tr_mark;
use axion_kit::Icon;
use axion_kit::controls::picker::Hue;

use super::schema::{Pane, PaneId};

pub fn pane() -> Pane {
    Pane::new(
        PaneId::Passwords,
        tr_mark("Passwords"),
        Icon::Key,
        Hue::Graphite,
        tr_mark("Saving and filling in passwords, import and export."),
        vec![],
    )
}

//! Settings › About: version, updates, release notes, the welcome tour and licences (docs/macos
//! plan §6.2). E6d fills it in.

use axion_i18n::tr_mark;
use axion_kit::Icon;
use axion_kit::controls::picker::Hue;

use super::schema::{Pane, PaneId};

pub fn pane() -> Pane {
    Pane::new(
        PaneId::About,
        tr_mark("About Axion"),
        Icon::Info,
        Hue::Graphite,
        tr_mark("Version, updates and release notes."),
        vec![],
    )
}

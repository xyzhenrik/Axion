//! Settings › Start Page: its sections and the background grid (docs/macos plan §6.2). E6b fills
//! it in.

use axion_i18n::tr_mark;
use axion_kit::Icon;
use axion_kit::controls::picker::Hue;

use super::schema::{Pane, PaneId};

pub fn pane() -> Pane {
    Pane::new(
        PaneId::StartPage,
        tr_mark("Start Page"),
        Icon::Home,
        Hue::Orange,
        tr_mark("What the start page shows and its background."),
        vec![],
    )
}

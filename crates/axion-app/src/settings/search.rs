//! Settings › Search: the default engine, the engine list and keywords, suggestions (docs/macos
//! plan §6.2). E6c fills it in.

use axion_i18n::tr_mark;
use axion_kit::Icon;
use axion_kit::controls::picker::Hue;

use super::schema::{Pane, PaneId};

pub fn pane() -> Pane {
    Pane::new(
        PaneId::Search,
        tr_mark("Search"),
        Icon::Search,
        Hue::Teal,
        tr_mark("The search engine, keywords and suggestions."),
        vec![],
    )
}

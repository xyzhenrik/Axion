//! Settings › Tabs: tab layout cards, new tabs in the background, closing tabs after a while,
//! the Memory Saver cards and its exceptions (docs/macos plan §6.2). E6b fills it in.

use axion_i18n::tr_mark;
use axion_kit::Icon;
use axion_kit::controls::picker::Hue;

use super::schema::{Pane, PaneId};

pub fn pane() -> Pane {
    Pane::new(
        PaneId::Tabs,
        tr_mark("Tabs"),
        Icon::TabOverview,
        Hue::Blue,
        tr_mark("How tabs look, open and close, and how they save memory."),
        vec![],
    )
}

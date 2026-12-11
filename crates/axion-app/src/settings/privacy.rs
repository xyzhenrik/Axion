//! Settings › Privacy & Shields: the Shields cards, popups, tracking, cookies, HTTPS, GPC,
//! private tabs, Clear Browsing Data and extensions (docs/macos plan §6.2). E6c fills it in.

use axion_i18n::tr_mark;
use axion_kit::Icon;
use axion_kit::controls::picker::Hue;

use super::schema::{Pane, PaneId};

pub fn pane() -> Pane {
    Pane::new(
        PaneId::Privacy,
        tr_mark("Privacy & Shields"),
        Icon::Hand,
        Hue::Blue,
        tr_mark("Shields, tracking, cookies and your browsing data."),
        vec![],
    )
}

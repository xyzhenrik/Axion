//! Settings › Appearance: Light/Dark/Auto cards, the Liquid Glass preview and slider, Effects
//! cards, accent dots, window frame cards, Colour in tab bar, text size (docs/macos plan §6.2).
//! E6b fills it in.

use axion_i18n::tr_mark;
use axion_kit::Icon;
use axion_kit::controls::picker::Hue;

use super::schema::{Pane, PaneId};

pub fn pane() -> Pane {
    Pane::new(
        PaneId::Appearance,
        tr_mark("Appearance"),
        Icon::CircleHalf,
        Hue::Indigo,
        tr_mark("Light or dark, Liquid Glass, accent colour and the window frame."),
        vec![],
    )
}

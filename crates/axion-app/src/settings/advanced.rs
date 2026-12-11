//! Settings › Advanced: Network & VPN, Hardware (GPU cards, hardware acceleration), Languages
//! and spelling, Fonts, Reader & Translate, Media, Keyboard, Developer tools, Reset (docs/macos
//! plan §6.2; E6d fills them in), and the keys that are only in `config.toml`.

use axion_i18n::tr_mark;
use axion_kit::Icon;
use axion_kit::controls::picker::Hue;

use super::schema::{CONFIG_FILE, CONFIG_FILE_NOTE, Pane, PaneId, config_file_rows, custom, section};

pub fn pane() -> Pane {
    Pane::new(
        PaneId::Advanced,
        tr_mark("Advanced"),
        Icon::Settings,
        Hue::Graphite,
        tr_mark("Network, hardware, languages, media, keyboard and the config file."),
        vec![
            section("config-file", CONFIG_FILE, vec![custom("config-keys", "", config_file_rows)])
                .note(CONFIG_FILE_NOTE),
        ],
    )
}

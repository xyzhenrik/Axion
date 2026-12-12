//! Settings › Languages & Fonts › Fonts: the families, sizes and fallback encoding of web pages
//! (Chromium's `webkit.webprefs.*` preferences).

use axion_config::Fonts;
use axion_i18n::{tr, tr_mark};

use super::advanced::FONTS;
use super::schema::{Bind, Section, bind, section, slider, text};

/// Smallest and largest text size the page accepts (px).
pub const SIZE_RANGE: (u32, u32) = (9, 72);
/// Largest minimum size (px).
pub const MINIMUM_MAX: u32 = 40;

/// The Chromium preferences a font setting produces, as (name, JSON). An empty family or
/// encoding is `null`: Chromium's default again.
pub fn font_prefs(fonts: &Fonts) -> Vec<(String, String)> {
    let text = |value: &str| {
        let value = value.trim();
        if value.is_empty() { "null".to_owned() } else { serde_json::Value::from(value).to_string() }
    };
    let size = |value: u32, default: u32| clamp_size(value, default).to_string();
    // "Zyyy" is the script every font family of the setting is stored under.
    let mut prefs = vec![
        ("webkit.webprefs.fonts.standard.Zyyy".to_owned(), text(&fonts.standard)),
        ("webkit.webprefs.fonts.serif.Zyyy".to_owned(), text(&fonts.serif)),
        ("webkit.webprefs.fonts.sansserif.Zyyy".to_owned(), text(&fonts.sans_serif)),
        ("webkit.webprefs.fonts.fixed.Zyyy".to_owned(), text(&fonts.fixed)),
        ("webkit.webprefs.default_font_size".to_owned(), size(fonts.size, 16)),
        ("webkit.webprefs.default_fixed_font_size".to_owned(), size(fonts.fixed_size, 13)),
        ("webkit.webprefs.minimum_font_size".to_owned(), fonts.minimum_size.min(MINIMUM_MAX).to_string()),
        ("intl.charset_default".to_owned(), text(&fonts.encoding)),
    ];
    prefs.shrink_to_fit();
    prefs
}

fn clamp_size(value: u32, default: u32) -> u32 {
    if value == 0 { default } else { value.clamp(SIZE_RANGE.0, SIZE_RANGE.1) }
}

/// A text encoding name Chromium knows by its usual spelling (`windows-1252`, `UTF-8`):
/// letters, digits and a few separators.
pub fn valid_encoding(name: &str) -> bool {
    let name = name.trim();
    name.is_empty()
        || (name.len() <= 32
            && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.')))
}

// ---------------------------------------------------------------------------------------------
// The page

/// The sections of Advanced › Fonts.
pub fn sections() -> Vec<Section> {
    vec![
        section(
            "families",
            tr_mark("Fonts of Web Pages"),
            vec![
                text(tr_mark("Standard font"), bind!(preferences.fonts.standard))
                    .placeholder(tr_mark("Default"))
                    .words("font schrift"),
                text(tr_mark("Serif font"), bind!(preferences.fonts.serif)).placeholder(tr_mark("Default")),
                text(tr_mark("Sans-serif font"), bind!(preferences.fonts.sans_serif))
                    .placeholder(tr_mark("Default")),
                text(tr_mark("Fixed-width font"), bind!(preferences.fonts.fixed))
                    .placeholder(tr_mark("Default"))
                    .words("monospace"),
            ],
        )
        .note(tr_mark("Type a font's name as the system knows it. Empty: Chromium's choice."))
        .page(FONTS),
        section(
            "sizes",
            "",
            vec![
                slider(tr_mark("Text size"), SIZE, SIZE_RANGE.0 as f32..=SIZE_RANGE.1 as f32, 1.0)
                    .value(pixels)
                    .words("font size schriftgröße"),
                slider(
                    tr_mark("Fixed-width text size"),
                    FIXED_SIZE,
                    SIZE_RANGE.0 as f32..=SIZE_RANGE.1 as f32,
                    1.0,
                )
                .value(pixels),
                slider(tr_mark("Minimum text size"), MINIMUM_SIZE, 0.0..=MINIMUM_MAX as f32, 1.0)
                    .value(minimum)
                    .words("smallest"),
                text(tr_mark("Text encoding"), ENCODING)
                    .placeholder(tr_mark("Default"))
                    .help(tr_mark("For pages that don't name theirs, such as windows-1252."))
                    .words("charset encoding"),
            ],
        )
        .page(FONTS),
    ]
}

/// A size in px as a slider moves it.
macro_rules! size_bind {
    ($field:ident) => {
        Bind {
            key: concat!("preferences.fonts.", stringify!($field)),
            get: |c| c.preferences.fonts.$field as f32,
            set: |c, v| c.preferences.fonts.$field = v.round().max(0.0) as u32,
        }
    };
}

const SIZE: Bind<f32> = size_bind!(size);
const FIXED_SIZE: Bind<f32> = size_bind!(fixed_size);
const MINIMUM_SIZE: Bind<f32> = size_bind!(minimum_size);

/// The encoding takes only what an encoding name can be.
const ENCODING: Bind<String> = Bind {
    key: "preferences.fonts.encoding",
    get: |c| c.preferences.fonts.encoding.clone(),
    set: |c, v| {
        if valid_encoding(&v) {
            c.preferences.fonts.encoding = v;
        }
    },
};

fn pixels(v: f32) -> String {
    format!("{v:.0} px")
}

fn minimum(v: f32) -> String {
    if v <= 0.0 { tr("None").to_owned() } else { pixels(v) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value<'a>(prefs: &'a [(String, String)], name: &str) -> &'a str {
        &prefs.iter().find(|(n, _)| n == name).unwrap().1
    }

    #[test]
    fn empty_families_reset_to_the_default() {
        let prefs = font_prefs(&Fonts::default());
        assert_eq!(value(&prefs, "webkit.webprefs.fonts.standard.Zyyy"), "null");
        assert_eq!(value(&prefs, "webkit.webprefs.default_font_size"), "16");
        assert_eq!(value(&prefs, "webkit.webprefs.minimum_font_size"), "0");
        assert_eq!(value(&prefs, "intl.charset_default"), "null");
    }

    #[test]
    fn families_are_json_strings_and_sizes_clamped() {
        let fonts = Fonts {
            standard: "Noto \"Sans\"".into(),
            size: 500,
            fixed_size: 2,
            minimum_size: 99,
            encoding: "windows-1252".into(),
            ..Fonts::default()
        };
        let prefs = font_prefs(&fonts);
        assert_eq!(value(&prefs, "webkit.webprefs.fonts.standard.Zyyy"), r#""Noto \"Sans\"""#);
        assert_eq!(value(&prefs, "webkit.webprefs.default_font_size"), "72");
        assert_eq!(value(&prefs, "webkit.webprefs.default_fixed_font_size"), "9");
        assert_eq!(value(&prefs, "webkit.webprefs.minimum_font_size"), "40");
        for (_, json) in &prefs {
            assert!(serde_json::from_str::<serde_json::Value>(json).is_ok(), "{json}");
        }
    }

    #[test]
    fn encodings() {
        assert!(valid_encoding(""));
        assert!(valid_encoding("windows-1252"));
        assert!(valid_encoding("ISO-8859-1"));
        assert!(!valid_encoding("utf 8"));
        assert!(!valid_encoding("x\"y"));
    }
}

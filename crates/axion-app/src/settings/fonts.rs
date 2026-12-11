//! Settings › Languages & Fonts › Fonts: the families, sizes and fallback encoding of web pages
//! (Chromium's `webkit.webprefs.*` preferences).

#![allow(dead_code)] // Logic of a pane E6b–d rebuild on the kit: unused until they do.

use axion_config::Fonts;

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

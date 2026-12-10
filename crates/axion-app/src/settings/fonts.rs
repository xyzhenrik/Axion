//! Settings › Languages & Fonts › Fonts: the families, sizes and fallback encoding of web pages
//! (Chromium's `webkit.webprefs.*` preferences).

use axion_config::Fonts;

use super::prefs::PrefAction;
use super::*;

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

impl SettingsSheet {
    /// The "Fonts" section of the Languages & Fonts page.
    pub(super) fn fonts_section(&mut self, ui: &mut Ui, config: &Config) {
        let f = &config.preferences.fonts;
        self.section(ui, tr("Fonts"));
        let families = [
            (tr("Standard font"), f.standard.as_str()),
            (tr("Serif font"), f.serif.as_str()),
            (tr("Sans-serif font"), f.sans_serif.as_str()),
            (tr("Fixed-width font"), f.fixed.as_str()),
        ];
        for (i, (label, value)) in families.into_iter().enumerate() {
            let row_node = self.row(ui, label);
            let field = text_field(ui, row_node, tr("Default"), 220.0, false);
            ui.set_field_text(field, value);
            self.prefs.fields.fonts[i] = Some(field);
        }
        let sizes = [
            (tr("Font size (px)"), f.size),
            (tr("Fixed-width size (px)"), f.fixed_size),
            (tr("Smallest text size (px)"), f.minimum_size),
        ];
        for (i, (label, value)) in sizes.into_iter().enumerate() {
            let row_node = self.row(ui, label);
            let field = text_field(ui, row_node, "", 70.0, false);
            ui.set_field_text(field, &value.to_string());
            self.prefs.fields.font_sizes[i] = Some(field);
        }
        let row_node = self.row(ui, tr("Fallback encoding"));
        let field = text_field(ui, row_node, tr("Default"), 160.0, false);
        ui.set_field_text(field, &f.encoding);
        self.prefs.fields.fonts[4] = Some(field);
        let row_node = self.button_row(ui);
        action_pill(ui, row_node, tr("Use Defaults"), SettingsAction::Prefs(PrefAction::ResetFonts));
        pill_button(ui, row_node, tr("Apply Fonts"), SettingsAction::Prefs(PrefAction::ApplyFonts), false);
        self.pref_status(ui);
        self.note(
            ui,
            tr("Leave a font empty for the page's or Chromium's own. Pages with their own fonts keep them; the smallest size also lifts text the page made tiny. The encoding is only a fallback for pages that don't name one."),
        );
    }

    pub(super) fn font_action(&mut self, ui: &mut Ui, action: PrefAction, config: &mut Config) -> Outcome {
        match action {
            PrefAction::ResetFonts => {
                config.preferences.fonts = Fonts::default();
                Outcome::Changed
            }
            PrefAction::ApplyFonts => {
                let fields = &self.prefs.fields;
                let text = |i: usize| self.pref_text(ui, fields.fonts[i]);
                let number = |i: usize| self.pref_text(ui, fields.font_sizes[i]).parse::<u32>();
                let (Ok(size), Ok(fixed_size), Ok(minimum_size)) = (number(0), number(1), number(2)) else {
                    self.prefs.status = Some(tr("Sizes are whole numbers of pixels.").to_owned());
                    return Outcome::Nothing;
                };
                let encoding = text(4);
                if !valid_encoding(&encoding) {
                    self.prefs.status =
                        Some(tr("That is not an encoding name. Try UTF-8 or windows-1252.").to_owned());
                    return Outcome::Nothing;
                }
                config.preferences.fonts = Fonts {
                    standard: text(0),
                    serif: text(1),
                    sans_serif: text(2),
                    fixed: text(3),
                    size: clamp_size(size, 16),
                    fixed_size: clamp_size(fixed_size, 13),
                    minimum_size: minimum_size.min(MINIMUM_MAX),
                    encoding,
                };
                Outcome::Changed
            }
            _ => Outcome::Nothing,
        }
    }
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

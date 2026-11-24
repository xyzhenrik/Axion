//! Web content accessibility: dark mode for web pages (Chromium's force dark mode) and caret
//! browsing, and the Chromium switches of the preference pages. Chromium reads them at start,
//! so they apply after a restart (the restart notice offers it).

use axion_config::Preferences;

use super::prefs::PrefToggle;
use super::*;

/// The Chromium switches the preference pages add to the command line: the preferred
/// languages (`Accept-Language` and `navigator.languages`; the preference of the running
/// profile is not read again by this Chromium), dark pages and caret browsing.
pub fn startup_switches(preferences: &Preferences) -> Vec<(String, Option<String>)> {
    let mut switches = Vec::new();
    let languages = super::languages::accept_languages(&preferences.languages.accept);
    if !languages.is_empty() {
        switches.push(("accept-lang".to_owned(), Some(languages)));
    }
    let a = &preferences.accessibility;
    if a.force_dark {
        // Darkens light pages by inverting their lightness; images and videos are left alone.
        switches.push((
            "blink-settings".to_owned(),
            Some("forceDarkModeEnabled=true,forceDarkModeImagePolicy=2".to_owned()),
        ));
    }
    if a.caret_browsing {
        switches.push(("enable-caret-browsing".to_owned(), None));
    }
    switches
}

impl SettingsSheet {
    /// The "Web content" section of the Appearance page.
    pub(super) fn accessibility_section(&mut self, ui: &mut Ui, config: &Config) {
        self.section(ui, tr("Web content"));
        self.pref_toggle(ui, config, PrefToggle::ForceDark);
        self.pref_toggle(ui, config, PrefToggle::CaretBrowsing);
        self.note(
            ui,
            tr("Dark mode turns light pages dark (pictures stay as they are); it can make some pages look odd. Caret browsing puts a text cursor on pages so you can select with the keyboard. Both apply after a restart."),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_add_no_switch() {
        assert!(startup_switches(&Preferences::default()).is_empty());
    }

    #[test]
    fn each_setting_adds_its_switch() {
        let mut p = Preferences::default();
        p.languages.accept = vec!["de-AT".into(), "fr".into()];
        assert_eq!(startup_switches(&p), [("accept-lang".to_owned(), Some("de-AT,de,fr".to_owned()))]);
        p.languages.accept.clear();
        p.accessibility.force_dark = true;
        let s = startup_switches(&p);
        assert_eq!(s.len(), 1);
        assert!(s[0].1.as_deref().unwrap().contains("forceDarkModeEnabled=true"));
        p.accessibility.caret_browsing = true;
        assert!(startup_switches(&p).iter().any(|(n, v)| n == "enable-caret-browsing" && v.is_none()));
    }
}

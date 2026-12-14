//! Web content accessibility: caret browsing, page accessibility for screen readers (always on
//! with `preferences.accessibility.enabled = "on"`) and the Chromium switches of the preference
//! pages.
//! Chromium reads them at start, so they apply after a restart (the restart notice offers it).
//! Dark mode for web pages (force dark) is applied live, per page, by the engine.

use axion_config::Preferences;

/// The Chromium switches the preference pages add to the command line: the preferred
/// languages (`Accept-Language` and `navigator.languages`; the preference of the running
/// profile is not read again by this Chromium) and caret browsing.
pub fn startup_switches(preferences: &Preferences) -> Vec<(String, Option<String>)> {
    let mut switches = Vec::new();
    let languages = super::languages::accept_languages(&preferences.languages.accept);
    if !languages.is_empty() {
        switches.push(("accept-lang".to_owned(), Some(languages)));
    }
    let a = &preferences.accessibility;
    // Force dark mode is not a switch: it is turned on per page while the browser runs (see
    // `Engine::set_force_dark`), so it needs no restart.
    if a.caret_browsing {
        switches.push(("enable-caret-browsing".to_owned(), None));
    }
    // Screen reader support always on: pages build their accessibility trees from the start
    // instead of when Chromium notices an assistive technology.
    if a.enabled == axion_config::AssistiveTech::On {
        switches.push(("force-renderer-accessibility".to_owned(), None));
    }
    switches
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
        // Force dark mode needs no switch: it is switched on per page, live.
        p.accessibility.force_dark = true;
        assert!(startup_switches(&p).is_empty());
        p.accessibility.caret_browsing = true;
        assert!(startup_switches(&p).iter().any(|(n, v)| n == "enable-caret-browsing" && v.is_none()));
        let renderer =
            |p: &Preferences| startup_switches(p).iter().any(|(n, _)| n == "force-renderer-accessibility");
        assert!(!renderer(&p), "auto leaves it to Chromium");
        p.accessibility.enabled = axion_config::AssistiveTech::On;
        assert!(renderer(&p));
    }
}

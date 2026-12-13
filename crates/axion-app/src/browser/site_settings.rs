//! The browser's side of the preference pages: it keeps the sites' own choices in the profile
//! and hands them, the defaults and the Chromium preferences (languages, spelling, fonts,
//! Secure DNS) to the engine, applies Energy Saver, and answers the pages' requests.
//! The rules and pages are in `crate::settings` (`site_settings`, `languages`, `fonts`,
//! `performance`...).

use axion_config::{ContentChoice, Preferences, ShieldLevel};
use axion_engine::{ContentKind, ContentValue, PermissionKind};

use super::*;
use crate::settings::{
    CONTENT_PREFIX, PrefsRequest, READER_AUTO_KEY, SHIELDS_KEY, SiteKind, SiteRow, SiteSources,
    TRANSLATE_AUTO_KEY, ZOOM_KEY, build_rows, origins,
};

/// How long a preference Chromium did not accept (it sets a profile up while the message loop
/// runs) is tried again.
const RETRY_EVERY: Duration = Duration::from_secs(2);
/// How many times.
const RETRIES: u32 = 30;

/// What Chromium's own default of a content setting is: a choice equal to it needs no entry.
fn engine_default(kind: ContentKind) -> ContentChoice {
    match kind {
        ContentKind::Popups | ContentKind::InsecureContent => ContentChoice::Block,
        _ => ContentChoice::Allow,
    }
}

/// The value to hand the engine for a choice (`None`: the site follows the default).
pub(crate) fn content_value(kind: ContentKind, choice: Option<ContentChoice>) -> ContentValue {
    match choice {
        None => ContentValue::Default,
        Some(c) if c == engine_default(kind) => ContentValue::Default,
        Some(c) => ContentValue::from_choice(Some(c.allows())),
    }
}

/// The Chromium preferences the settings produce, as (name, JSON).
pub(crate) fn chromium_prefs(
    preferences: &Preferences,
    interface: &str,
    routed: bool,
    pdf: axion_config::PdfViewer,
) -> Vec<(String, String)> {
    use crate::settings::{dns_prefs, font_prefs, spell_dictionaries};
    let l = &preferences.languages;
    let mut prefs = vec![
        ("browser.enable_spellchecking".to_owned(), l.spellcheck.to_string()),
        (
            "spellcheck.dictionaries".to_owned(),
            serde_json::Value::from(spell_dictionaries(l, interface)).to_string(),
        ),
        // Chromium's own switch for saving PDFs instead of showing them in its viewer.
        (
            "plugins.always_open_pdf_externally".to_owned(),
            (pdf == axion_config::PdfViewer::Download).to_string(),
        ),
    ];
    prefs.extend(font_prefs(&preferences.fonts));
    prefs.extend(dns_prefs(&preferences.secure_dns, routed));
    prefs
}

/// A field of [`Browser`]: what was handed to the engine, and the Energy Saver state.
#[derive(Default)]
pub(super) struct SitePrefs {
    /// The sites with settings of their own (what the popup rule and the pages use), and the
    /// process's generation of them they were read at (`Process::site_rows`).
    rows: Vec<SiteRow>,
    rows_seen: u64,
    /// The preferences and routing last handed to the engine.
    applied: Option<(Preferences, bool, axion_config::PdfViewer)>,
    /// Preferences Chromium did not accept yet, and when to try again.
    waiting: Vec<(String, String)>,
    retry_at: Option<Instant>,
    retries: u32,
    /// The defaults of the content settings last handed over.
    defaults_applied: Option<axion_config::SiteDefaults>,
    /// Dictionaries and custom words (see `spelling.rs`).
    pub(super) spell: super::spelling::SpellState,
    /// The Chromium switches of the preference pages this process was started with.
    pub(super) started_switches: Vec<crate::hardware::Switch>,
    battery: Option<bool>,
    battery_checked: Option<Instant>,
    energy_active: bool,
}

impl SitePrefs {
    /// The preferences are handed to the engine again at the next chance.
    pub(super) fn forget_applied(&mut self) {
        self.applied = None;
    }
}

impl Browser {
    /// At start: the sites' own choices go to the engine, and the rows to Settings.
    pub(super) fn start_site_prefs(&mut self) {
        self.site_prefs.started_switches = crate::settings::startup_switches(&self.config.preferences);
        self.site_prefs.rows = self.read_site_rows();
        self.site_prefs.rows_seen = self.process.site_rows.get();
        let rows = self.site_prefs.rows.clone();
        self.settings.set_site_rows(rows.clone());
        // (A second window of the process: the engine has the sites' choices and the
        // preferences from the first.)
        if self.drives_process() {
            for row in &rows {
                for (kind, choice) in &row.choices {
                    self.engine_site_choice(&row.host, *kind, Some(*choice));
                }
            }
        }
        self.publish_dictionary_rows();
        self.apply_preferences();
    }

    fn read_site_rows(&self) -> Vec<SiteRow> {
        let Some(store) = self.store.as_ref() else { return Vec::new() };
        build_rows(SiteSources {
            content: store
                .site_settings_prefixed(CONTENT_PREFIX)
                .inspect_err(|e| tracing::warn!("reading the sites' content settings failed: {e}"))
                .unwrap_or_default(),
            muted: self.muted_sites.borrow().iter().cloned().collect(),
            shields: store.site_settings(SHIELDS_KEY).unwrap_or_default(),
            zoom: store.site_settings(ZOOM_KEY).unwrap_or_default(),
            reader_auto: store
                .site_settings(READER_AUTO_KEY)
                .unwrap_or_default()
                .into_iter()
                .filter(|(_, v)| v == "1")
                .map(|(host, _)| host)
                .collect(),
            translate_auto: store.site_settings(TRANSLATE_AUTO_KEY).unwrap_or_default(),
        })
    }

    /// Re-reads the sites' settings and shows them in Settings.
    fn refresh_site_rows(&mut self) {
        self.site_prefs.rows = self.read_site_rows();
        let generation = self.process.site_rows.get() + 1;
        self.process.site_rows.set(generation);
        self.site_prefs.rows_seen = generation;
        self.settings.set_site_rows(self.site_prefs.rows.clone());
        self.refresh_settings();
    }

    /// Hands one site's choice to the engine (every address form of the site).
    fn engine_site_choice(&mut self, host: &str, kind: SiteKind, choice: Option<ContentChoice>) {
        let Some(content) = kind.engine() else { return };
        let value = content_value(content, choice);
        for origin in origins(host) {
            self.engine.set_content_setting(Some(&origin), content, value, false);
        }
    }

    /// The popup rule of the user's choices, if they made one (see `popup_decision`).
    pub(super) fn popup_decision(&self, page_url: &str) -> Option<bool> {
        crate::settings::popup_decision(&self.config, &self.site_prefs.rows, page_url)
    }

    /// Every tick: changed preferences go to the engine, Energy Saver follows the battery.
    pub(super) fn apply_preferences(&mut self) {
        self.spell_pump();
        // Another window of the process changed the sites' own settings: read them again.
        if self.site_prefs.rows_seen != self.process.site_rows.get() {
            self.site_prefs.rows = self.read_site_rows();
            self.site_prefs.rows_seen = self.process.site_rows.get();
            self.settings.set_site_rows(self.site_prefs.rows.clone());
        }
        // The engine's preferences are the process's: its driver window hands them over (a
        // change made in another window reaches it through the settings hub).
        if !self.drives_process() {
            self.energy_saver_tick();
            return;
        }
        let routed = self.config.network.default_connection != axion_net::Target::Direct;
        let current = (self.config.preferences.clone(), routed, self.config.pdf.viewer);
        if self.site_prefs.applied.as_ref() != Some(&current) {
            let mut prefs = chromium_prefs(
                &self.config.preferences,
                axion_i18n::language().tag(),
                routed,
                self.config.pdf.viewer,
            );
            // Only dictionaries that are installed: Chromium would download the others.
            self.spell_filter(&mut prefs);
            // Preferences that equal what the engine already has are sent again: Chromium
            // ignores a value that did not change.
            self.site_prefs.waiting = prefs;
            self.site_prefs.retries = 0;
            self.site_prefs.retry_at = Some(Instant::now());
            self.site_prefs.applied = Some(current);
        }
        if self.site_prefs.defaults_applied.as_ref() != Some(&self.config.preferences.site) {
            for kind in SiteKind::ALL {
                let Some(content) = kind.engine() else { continue };
                let choice = kind.default_of(&self.config);
                self.engine.set_content_setting(None, content, content_value(content, Some(choice)), false);
            }
            self.site_prefs.defaults_applied = Some(self.config.preferences.site.clone());
        }
        if let Some(at) = self.site_prefs.retry_at
            && Instant::now() >= at
        {
            let waiting = std::mem::take(&mut self.site_prefs.waiting);
            for (name, json) in waiting {
                if !self.engine.set_preference(&name, &json) {
                    self.site_prefs.waiting.push((name, json));
                }
            }
            self.site_prefs.retries += 1;
            // Names this Chromium doesn't know never get accepted: give up after a while.
            self.site_prefs.retry_at = (!self.site_prefs.waiting.is_empty()
                && self.site_prefs.retries < RETRIES)
                .then(|| Instant::now() + RETRY_EVERY);
            if self.site_prefs.retry_at.is_none() && !self.site_prefs.waiting.is_empty() {
                let names: Vec<&str> = self.site_prefs.waiting.iter().map(|(n, _)| n.as_str()).collect();
                tracing::info!(?names, "Chromium did not take these preferences");
                // This Chromium keeps Secure DNS in its browser-wide state, out of reach of
                // the profile preferences: the page says so.
                if names.contains(&"dns_over_https.mode") {
                    self.settings.set_secure_dns_available(false);
                }
                self.site_prefs.waiting.clear();
            }
        }
        self.energy_saver_tick();
    }

    /// Looks at the battery now and then and tells when Energy Saver switches.
    fn energy_saver_tick(&mut self) {
        let performance = &self.config.preferences.performance;
        let now = Instant::now();
        let every = Duration::from_secs(u64::from(performance.battery_check_seconds.max(1)));
        let due = self.site_prefs.battery_checked.is_none_or(|t| now.duration_since(t) >= every);
        if due {
            self.site_prefs.battery_checked = Some(now);
            if performance.energy_saver == axion_config::EnergySaver::OnBattery {
                let supplies =
                    crate::settings::read_supplies(std::path::Path::new("/sys/class/power_supply"));
                self.site_prefs.battery = crate::settings::on_battery(&supplies);
            }
        }
        let active = crate::settings::energy_saver_active(performance.energy_saver, self.site_prefs.battery);
        if active != self.site_prefs.energy_active {
            self.site_prefs.energy_active = active;
            tracing::info!(active, "Energy Saver");
            self.sync_frame_rate();
        }
    }

    /// The page frame rate with Energy Saver applied.
    pub(super) fn energy_capped_rate(&self, rate: u32) -> u32 {
        crate::settings::capped_rate(
            rate,
            self.config.preferences.performance.energy_saver_fps,
            self.site_prefs.energy_active,
        )
    }

    /// The URL a site's own settings are applied through.
    fn site_url(host: &str) -> String {
        format!("https://{host}/")
    }

    /// A request of the preference pages.
    pub(super) fn prefs_request(&mut self, request: PrefsRequest) {
        match request {
            PrefsRequest::Refresh => {}
            PrefsRequest::SetChoice { host, kind, allow } => self.set_site_choice(&host, kind, allow),
            PrefsRequest::SetShields { host, level } => self.set_site_shields(&host, level),
            PrefsRequest::ForgetZoom(host) => self.forget_site_zoom(&host),
            PrefsRequest::SetReaderAuto { host, on } => self.set_site_reader_auto(&host, on),
            PrefsRequest::ForgetTranslateAuto(host) => self.forget_site_translate_auto(&host),
            PrefsRequest::ResetSite(host) => self.reset_site(&host),
            PrefsRequest::AddWord(word) => self.engine.add_dictionary_word(&word),
            PrefsRequest::GetDictionary(code) => self.get_dictionary(&code),
            PrefsRequest::ResetAll => self.reset_all_site_settings(),
        }
        self.refresh_site_rows();
    }

    fn set_site_choice(&mut self, host: &str, kind: SiteKind, allow: Option<bool>) {
        if kind == SiteKind::Sound {
            // Sound is the existing per-site mute, and mutes the site's open tabs too.
            self.set_site_muted(&Self::site_url(host), allow == Some(false));
            return;
        }
        let choice = allow.map(|a| if a { ContentChoice::Allow } else { ContentChoice::Block });
        if let Some(store) = self.store.as_ref() {
            let value = choice.map(crate::settings::choice_value);
            if let Err(e) = store.set_site_setting(host, kind.store_key(), value) {
                tracing::warn!("saving a site's setting failed: {e}");
            }
        }
        self.engine_site_choice(host, kind, choice);
    }

    fn set_site_shields(&mut self, host: &str, level: Option<ShieldLevel>) {
        let level = crate::shields::level(level.unwrap_or(self.config.shields.default_level));
        self.shields.set_level(self.store.as_ref(), &Self::site_url(host), level, &self.config);
        self.tabs_changed = true;
    }

    fn set_site_reader_auto(&mut self, host: &str, on: bool) {
        if let Some(store) = self.store.as_ref()
            && let Err(e) = store.set_site_setting(host, READER_AUTO_KEY, on.then_some("1"))
        {
            tracing::warn!("saving a site's Reader setting failed: {e}");
        }
    }

    fn forget_site_translate_auto(&mut self, host: &str) {
        if let Some(store) = self.store.as_ref()
            && let Err(e) = store.set_site_setting(host, TRANSLATE_AUTO_KEY, None)
        {
            tracing::warn!("forgetting a site's translation choice failed: {e}");
        }
    }

    fn forget_site_zoom(&mut self, host: &str) {
        let default = SiteZoom::default_level(&self.config);
        self.site_zoom.borrow_mut().set(
            self.store.as_ref(),
            &self.config,
            &Self::site_url(host),
            default,
            true,
        );
        let views: Vec<ViewId> = self.tabs.all().iter().chain(self.parked.all()).map(|t| t.view).collect();
        for view in views {
            self.sync_tab_zoom(view);
        }
    }

    /// Forgets everything one site has of its own.
    fn reset_site(&mut self, host: &str) {
        for kind in SiteKind::ALL {
            if kind == SiteKind::Sound {
                self.set_site_muted(&Self::site_url(host), false);
            } else {
                self.set_site_choice(host, kind, None);
            }
        }
        self.set_site_shields(host, None);
        self.forget_site_zoom(host);
        if let Some(store) = self.store.as_ref()
            && let Err(e) =
                store.clear_site_settings(host, &[SHIELDS_KEY, ZOOM_KEY, READER_AUTO_KEY, TRANSLATE_AUTO_KEY])
        {
            tracing::warn!("forgetting a site's settings failed: {e}");
        }
        let remembered: Vec<(String, PermissionKind)> = self
            .permissions
            .model
            .borrow()
            .remembered()
            .into_iter()
            .filter(|(origin, _, _)| axion_store::site_host(origin).as_deref() == Some(host))
            .map(|(origin, kind, _)| (origin, kind))
            .collect();
        for entry in remembered {
            self.forget_site_permissions(Some(entry));
        }
    }

    /// "Reset Preferences": every site's own choices go (Shields levels and zoom of sites are
    /// the user's own exceptions and go with them), as do the remembered permissions.
    fn reset_all_site_settings(&mut self) {
        let hosts: Vec<String> = self.site_prefs.rows.iter().map(|r| r.host.clone()).collect();
        for host in hosts {
            self.reset_site(&host);
        }
        self.forget_site_permissions(None);
        self.site_prefs.applied = None;
        self.site_prefs.defaults_applied = None;
        self.settings.set_action_done(
            crate::settings::site_settings::RESET_DONE,
            u64::try_from(crate::browser::unix_now()).unwrap_or(0),
        );
        self.settings_outcome(Outcome::Changed);
    }

    /// Opens Settings on a site's details (the page info popover's "Site settings").
    pub(crate) fn open_site_settings(&mut self, origin: &str) {
        let Some(host) = axion_store::site_host(origin) else { return };
        self.settings.open_site_details(&host);
        self.refresh_site_rows();
        self.run(Action::OpenSettings);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_equal_to_chromiums_default_is_no_entry() {
        assert_eq!(content_value(ContentKind::Javascript, Some(ContentChoice::Allow)), ContentValue::Default);
        assert_eq!(content_value(ContentKind::Javascript, Some(ContentChoice::Block)), ContentValue::Block);
        assert_eq!(content_value(ContentKind::Popups, Some(ContentChoice::Block)), ContentValue::Default);
        assert_eq!(content_value(ContentKind::Popups, Some(ContentChoice::Allow)), ContentValue::Allow);
        assert_eq!(
            content_value(ContentKind::InsecureContent, Some(ContentChoice::Allow)),
            ContentValue::Allow
        );
        assert_eq!(content_value(ContentKind::Images, None), ContentValue::Default);
    }

    #[test]
    fn chromium_prefs_follow_the_settings() {
        let mut p = Preferences::default();
        let get = |prefs: &[(String, String)], name: &str| {
            prefs.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone())
        };
        let prefs = chromium_prefs(&p, "de", false, axion_config::PdfViewer::Inline);
        assert_eq!(get(&prefs, "browser.enable_spellchecking").as_deref(), Some("true"));
        assert_eq!(get(&prefs, "spellcheck.dictionaries").as_deref(), Some("[\"de-DE\"]"));
        assert_eq!(get(&prefs, "dns_over_https.mode").as_deref(), Some("\"automatic\""));
        assert_eq!(get(&prefs, "plugins.always_open_pdf_externally").as_deref(), Some("false"));
        p.languages.accept = vec!["fr-CA".into()];
        p.languages.spellcheck = false;
        let prefs = chromium_prefs(&p, "de", true, axion_config::PdfViewer::Download);
        assert_eq!(get(&prefs, "browser.enable_spellchecking").as_deref(), Some("false"));
        assert_eq!(get(&prefs, "dns_over_https.mode").as_deref(), Some("\"off\""));
        assert_eq!(get(&prefs, "plugins.always_open_pdf_externally").as_deref(), Some("true"));
        for (name, json) in &prefs {
            assert!(serde_json::from_str::<serde_json::Value>(json).is_ok(), "{name}: {json}");
        }
    }
}

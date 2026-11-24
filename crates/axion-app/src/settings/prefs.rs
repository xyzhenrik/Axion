//! The glue of the preference pages (Site Settings, Languages & Fonts, Startup & Search and the
//! sections in Tabs & Memory, Privacy, Appearance and General): their click ids, the toggles,
//! the text fields, and what the pages ask the browser to do.
//!
//! The pages themselves are in `site_settings.rs`, `languages.rs`, `fonts.rs`, `startup.rs`,
//! `search_engines.rs`, `performance.rs` and `accessibility.rs`.

use axion_config::ShieldLevel;

use super::site_settings::{SiteKind, SiteRow};
use super::*;

/// The ids of the pages' clicks, relative to Settings' base (see `action_ids.rs`).
const PREFS_BASE: u32 = 200_000;
/// Every action kind has this many ids.
const SPAN: u32 = 1000;

/// A click on one of the pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrefAction {
    // ---- Site Settings
    /// Allow or block a kind of content on every site.
    SiteDefault(SiteKind, bool),
    /// Open the details of the nth site of the list.
    OpenSite(usize),
    CloseSite,
    /// The shown site's own choice for a kind: `None` follows the default.
    SiteChoice(SiteKind, Option<bool>),
    /// The shown site's Shields level: `None` follows the default.
    SiteShields(Option<ShieldLevel>),
    ResetSite,
    ForgetSiteZoom,
    AddSite,
    /// Forget every custom choice of the nth site of the list.
    RemoveSite(usize),
    // ---- Languages & Fonts
    AddLanguage(usize),
    AddLanguageTyped,
    RemoveLanguage(usize),
    LanguageUp(usize),
    /// Turn the nth dictionary of the list on or off.
    SpellDictionary(usize),
    AddWord,
    RemoveWord(usize),
    ApplyFonts,
    ResetFonts,
    // ---- Startup & Search
    /// 0 the start page, 1 the last session, 2 specific pages.
    StartupMode(usize),
    AddStartupPage,
    RemoveStartupPage(usize),
    UseDefaultEngine(usize),
    UseCustomEngine(usize),
    AddEngine,
    RemoveEngine(usize),
    // ---- Performance, Secure DNS, reset
    /// 0 off, 1 on battery, 2 always.
    EnergySaver(usize),
    AddException,
    RemoveException(usize),
    /// 0 automatic, 1 off, 2 custom.
    DnsMode(usize),
    DnsProvider(usize),
    SaveDnsTemplate,
    ResetPreferences,
}

impl PrefAction {
    fn parts(self) -> (u32, u32) {
        let shield = |l: Option<ShieldLevel>| match l {
            None => 0,
            Some(ShieldLevel::Off) => 1,
            Some(ShieldLevel::Standard) => 2,
            Some(ShieldLevel::Aggressive) => 3,
        };
        let choice = |c: Option<bool>| match c {
            None => 0,
            Some(true) => 1,
            Some(false) => 2,
        };
        match self {
            PrefAction::SiteDefault(k, allow) => (1, k.index() as u32 * 2 + allow as u32),
            PrefAction::OpenSite(i) => (2, i as u32),
            PrefAction::CloseSite => (3, 0),
            PrefAction::SiteChoice(k, c) => (4, k.index() as u32 * 3 + choice(c)),
            PrefAction::SiteShields(l) => (5, shield(l)),
            PrefAction::ResetSite => (6, 0),
            PrefAction::ForgetSiteZoom => (7, 0),
            PrefAction::AddSite => (8, 0),
            PrefAction::RemoveSite(i) => (9, i as u32),
            PrefAction::AddLanguage(i) => (10, i as u32),
            PrefAction::AddLanguageTyped => (11, 0),
            PrefAction::RemoveLanguage(i) => (12, i as u32),
            PrefAction::LanguageUp(i) => (13, i as u32),
            PrefAction::SpellDictionary(i) => (14, i as u32),
            PrefAction::AddWord => (15, 0),
            PrefAction::RemoveWord(i) => (16, i as u32),
            PrefAction::ApplyFonts => (17, 0),
            PrefAction::ResetFonts => (18, 0),
            PrefAction::StartupMode(i) => (19, i as u32),
            PrefAction::AddStartupPage => (20, 0),
            PrefAction::RemoveStartupPage(i) => (21, i as u32),
            PrefAction::UseDefaultEngine(i) => (22, i as u32),
            PrefAction::UseCustomEngine(i) => (23, i as u32),
            PrefAction::AddEngine => (24, 0),
            PrefAction::RemoveEngine(i) => (25, i as u32),
            PrefAction::EnergySaver(i) => (26, i as u32),
            PrefAction::AddException => (27, 0),
            PrefAction::RemoveException(i) => (28, i as u32),
            PrefAction::DnsMode(i) => (29, i as u32),
            PrefAction::DnsProvider(i) => (30, i as u32),
            PrefAction::SaveDnsTemplate => (31, 0),
            PrefAction::ResetPreferences => (32, 0),
        }
    }

    /// The id relative to Settings' base.
    pub fn id(self) -> u32 {
        let (tag, arg) = self.parts();
        PREFS_BASE + tag * SPAN + arg.min(SPAN - 1)
    }

    pub fn from_id(n: u32) -> Option<Self> {
        let i = n.checked_sub(PREFS_BASE)?;
        let (tag, arg) = (i / SPAN, i % SPAN);
        let at = arg as usize;
        let shield = |a: u32| match a {
            0 => Some(None),
            1 => Some(Some(ShieldLevel::Off)),
            2 => Some(Some(ShieldLevel::Standard)),
            3 => Some(Some(ShieldLevel::Aggressive)),
            _ => None,
        };
        Some(match tag {
            1 => PrefAction::SiteDefault(SiteKind::from_index(at / 2)?, arg % 2 == 1),
            2 => PrefAction::OpenSite(at),
            3 => PrefAction::CloseSite,
            4 => PrefAction::SiteChoice(
                SiteKind::from_index(at / 3)?,
                match arg % 3 {
                    0 => None,
                    1 => Some(true),
                    _ => Some(false),
                },
            ),
            5 => PrefAction::SiteShields(shield(arg)?),
            6 => PrefAction::ResetSite,
            7 => PrefAction::ForgetSiteZoom,
            8 => PrefAction::AddSite,
            9 => PrefAction::RemoveSite(at),
            10 => PrefAction::AddLanguage(at),
            11 => PrefAction::AddLanguageTyped,
            12 => PrefAction::RemoveLanguage(at),
            13 => PrefAction::LanguageUp(at),
            14 => PrefAction::SpellDictionary(at),
            15 => PrefAction::AddWord,
            16 => PrefAction::RemoveWord(at),
            17 => PrefAction::ApplyFonts,
            18 => PrefAction::ResetFonts,
            19 => PrefAction::StartupMode(at),
            20 => PrefAction::AddStartupPage,
            21 => PrefAction::RemoveStartupPage(at),
            22 => PrefAction::UseDefaultEngine(at),
            23 => PrefAction::UseCustomEngine(at),
            24 => PrefAction::AddEngine,
            25 => PrefAction::RemoveEngine(at),
            26 => PrefAction::EnergySaver(at),
            27 => PrefAction::AddException,
            28 => PrefAction::RemoveException(at),
            29 => PrefAction::DnsMode(at),
            30 => PrefAction::DnsProvider(at),
            31 => PrefAction::SaveDnsTemplate,
            32 => PrefAction::ResetPreferences,
            _ => return None,
        })
    }
}

/// The switches of these pages (moved through `value_changed`, like the other toggles).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PrefToggle {
    Spellcheck,
    SearchKeywords,
    ForceDark,
    CaretBrowsing,
}

impl PrefToggle {
    pub fn get(self, config: &Config) -> bool {
        let p = &config.preferences;
        match self {
            PrefToggle::Spellcheck => p.languages.spellcheck,
            PrefToggle::SearchKeywords => p.search_engines.keywords,
            PrefToggle::ForceDark => p.accessibility.force_dark,
            PrefToggle::CaretBrowsing => p.accessibility.caret_browsing,
        }
    }

    pub fn set(self, config: &mut Config, on: bool) {
        let p = &mut config.preferences;
        match self {
            PrefToggle::Spellcheck => p.languages.spellcheck = on,
            PrefToggle::SearchKeywords => p.search_engines.keywords = on,
            PrefToggle::ForceDark => p.accessibility.force_dark = on,
            PrefToggle::CaretBrowsing => p.accessibility.caret_browsing = on,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PrefToggle::Spellcheck => tr("Check spelling"),
            PrefToggle::SearchKeywords => tr("Search with keywords (@google cats)"),
            PrefToggle::ForceDark => tr("Dark mode for web pages"),
            PrefToggle::CaretBrowsing => tr("Caret browsing (F7)"),
        }
    }
}

/// What the preference pages ask the browser to do (it owns the profile and the engine).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrefsRequest {
    /// The Site Settings page opened: send the sites with custom settings.
    Refresh,
    /// A site's own choice for `kind` (`None`: the default again).
    SetChoice {
        host: String,
        kind: SiteKind,
        allow: Option<bool>,
    },
    SetShields {
        host: String,
        level: Option<ShieldLevel>,
    },
    ForgetZoom(String),
    /// Forget everything this site has of its own (choices, Shields level, zoom, remembered
    /// permissions).
    ResetSite(String),
    /// Add a word to the spell checker's dictionary right now.
    AddWord(String),
    /// Reset the preferences, the search engine, startup and every site's own choices.
    ResetAll,
}

/// The text fields of the pages (rebuilt with the page).
#[derive(Default)]
pub(super) struct Fields {
    pub add_site: Option<NodeId>,
    pub language: Option<NodeId>,
    pub word: Option<NodeId>,
    pub fonts: [Option<NodeId>; 5],
    pub font_sizes: [Option<NodeId>; 3],
    pub startup_page: Option<NodeId>,
    pub engine: [Option<NodeId>; 3],
    pub exception: Option<NodeId>,
    pub dns_template: Option<NodeId>,
}

/// What the pages remember between rebuilds.
#[derive(Default)]
pub(super) struct PrefsView {
    /// Sites with custom settings (sent by the browser), by name.
    pub sites: Vec<SiteRow>,
    /// The site whose details show (Site Settings).
    pub detail: Option<String>,
    pub confirm_reset_site: bool,
    pub confirm_reset_all: bool,
    pub toggles: Vec<(NodeId, PrefToggle)>,
    pub fields: Fields,
    /// A line under a form (why an entry was refused).
    pub status: Option<String>,
    /// This Chromium has no Secure DNS preference to set (the browser found out).
    pub dns_unavailable: bool,
}

impl PrefsView {
    /// Forgets the confirmations when the page changes.
    pub fn clear_confirmations(&mut self) {
        self.confirm_reset_site = false;
        self.confirm_reset_all = false;
        self.status = None;
    }
}

impl SettingsSheet {
    /// The browser's list of sites with custom settings.
    pub fn set_site_rows(&mut self, rows: Vec<SiteRow>) {
        // A site without settings of its own still has a details page (every row "Default").
        self.prefs.sites = rows;
    }

    /// Whether this Chromium takes the Secure DNS preferences (`false`: the page says it
    /// doesn't).
    pub fn set_secure_dns_available(&mut self, available: bool) {
        self.prefs.dns_unavailable = !available;
    }

    /// Opens Settings on the details of one site (the page info popover's "Site settings").
    pub fn open_site_details(&mut self, host: &str) {
        self.prefs.detail = Some(host.to_owned());
        self.prefs.clear_confirmations();
        self.category = Category::SiteSettings;
    }

    /// What the text field holds, trimmed.
    pub(super) fn pref_text(&self, ui: &Ui, node: Option<NodeId>) -> String {
        node.and_then(|n| ui.field_text(n)).unwrap_or_default().trim().to_owned()
    }

    /// A toggle row of these pages.
    pub(super) fn pref_toggle(&mut self, ui: &mut Ui, config: &Config, toggle: PrefToggle) {
        let row_node = self.row(ui, toggle.label());
        let node = ui.add(row_node, Widget::toggle(toggle.get(config)), Style::default());
        self.prefs.toggles.push((node, toggle));
    }

    /// A toggle of these pages moved (`None`: it is not one of them).
    pub(super) fn pref_toggle_changed(
        &mut self,
        node: NodeId,
        value: f32,
        config: &mut Config,
    ) -> Option<Outcome> {
        let (_, toggle) = *self.prefs.toggles.iter().find(|(n, _)| *n == node)?;
        toggle.set(config, value > 0.5);
        Some(Outcome::Changed)
    }

    /// A small round glass button with a cross, for removing a list entry.
    pub(super) fn remove_button(&mut self, ui: &mut Ui, parent: NodeId, action: PrefAction) {
        let remove = ui.add(
            parent,
            Widget::container()
                .with_action(SettingsAction::Prefs(action).id())
                .with_radius(CAPSULE)
                .with_background(Background::Glass(GlassLevel::Thin)),
            Style {
                size: Size { width: length(28.0), height: length(28.0) },
                flex_shrink: 0.0,
                justify_content: JustifyContent::CENTER,
                ..row(0.0)
            },
        );
        ui.add(remove, Widget::icon(Icon::Close, 14.0).with_paint(Paint::Secondary), Style::default());
    }

    /// A secondary line in a row, grey.
    pub(super) fn pref_caption(&mut self, ui: &mut Ui, parent: NodeId, text: &str) {
        let label = ui.add_label(parent, text, TextStyle::Footnote, Style::default());
        if let Some(w) = ui.widget_mut(label) {
            w.set_paint(Paint::Secondary);
        }
    }

    /// The line under a form, if it has something to say.
    pub(super) fn pref_status(&mut self, ui: &mut Ui) {
        if let Some(text) = self.prefs.status.clone() {
            self.warning_note(ui, &text);
        }
    }

    pub(super) fn prefs_action(&mut self, ui: &mut Ui, action: PrefAction, config: &mut Config) -> Outcome {
        let confirming = matches!(action, PrefAction::ResetSite | PrefAction::ResetPreferences);
        if !confirming {
            self.prefs.confirm_reset_site = false;
            self.prefs.confirm_reset_all = false;
        }
        self.prefs.status = None;
        match action {
            PrefAction::SiteDefault(..)
            | PrefAction::OpenSite(_)
            | PrefAction::CloseSite
            | PrefAction::SiteChoice(..)
            | PrefAction::SiteShields(_)
            | PrefAction::ResetSite
            | PrefAction::ForgetSiteZoom
            | PrefAction::AddSite
            | PrefAction::RemoveSite(_) => self.site_action(ui, action, config),
            PrefAction::AddLanguage(_)
            | PrefAction::AddLanguageTyped
            | PrefAction::RemoveLanguage(_)
            | PrefAction::LanguageUp(_)
            | PrefAction::SpellDictionary(_)
            | PrefAction::AddWord
            | PrefAction::RemoveWord(_) => self.language_action(ui, action, config),
            PrefAction::ApplyFonts | PrefAction::ResetFonts => self.font_action(ui, action, config),
            PrefAction::StartupMode(_) | PrefAction::AddStartupPage | PrefAction::RemoveStartupPage(_) => {
                self.startup_action(ui, action, config)
            }
            PrefAction::UseDefaultEngine(_)
            | PrefAction::UseCustomEngine(_)
            | PrefAction::AddEngine
            | PrefAction::RemoveEngine(_) => self.engine_action(ui, action, config),
            PrefAction::EnergySaver(_)
            | PrefAction::AddException
            | PrefAction::RemoveException(_)
            | PrefAction::DnsMode(_)
            | PrefAction::DnsProvider(_)
            | PrefAction::SaveDnsTemplate => self.performance_action(ui, action, config),
            PrefAction::ResetPreferences => {
                self.prefs.confirm_reset_all = !self.prefs.confirm_reset_all;
                if self.prefs.confirm_reset_all {
                    return Outcome::Nothing;
                }
                config.preferences = axion_config::Preferences::default();
                let defaults = axion_config::Config::default();
                config.general.search_url = defaults.general.search_url;
                config.tabs.restore_session = defaults.tabs.restore_session;
                self.prefs.sites.clear();
                self.prefs.detail = None;
                Outcome::Prefs(PrefsRequest::ResetAll)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples() -> Vec<PrefAction> {
        let mut all = vec![
            PrefAction::CloseSite,
            PrefAction::ResetSite,
            PrefAction::ForgetSiteZoom,
            PrefAction::AddSite,
            PrefAction::AddLanguageTyped,
            PrefAction::AddWord,
            PrefAction::ApplyFonts,
            PrefAction::ResetFonts,
            PrefAction::AddStartupPage,
            PrefAction::AddEngine,
            PrefAction::AddException,
            PrefAction::SaveDnsTemplate,
            PrefAction::ResetPreferences,
        ];
        for kind in SiteKind::ALL {
            all.push(PrefAction::SiteDefault(kind, true));
            all.push(PrefAction::SiteDefault(kind, false));
            for c in [None, Some(true), Some(false)] {
                all.push(PrefAction::SiteChoice(kind, c));
            }
        }
        for l in [None, Some(ShieldLevel::Off), Some(ShieldLevel::Standard), Some(ShieldLevel::Aggressive)] {
            all.push(PrefAction::SiteShields(l));
        }
        for i in [0, 1, 7, 99] {
            all.extend([
                PrefAction::OpenSite(i),
                PrefAction::RemoveSite(i),
                PrefAction::AddLanguage(i),
                PrefAction::RemoveLanguage(i),
                PrefAction::LanguageUp(i),
                PrefAction::SpellDictionary(i),
                PrefAction::RemoveWord(i),
                PrefAction::StartupMode(i),
                PrefAction::RemoveStartupPage(i),
                PrefAction::UseDefaultEngine(i),
                PrefAction::UseCustomEngine(i),
                PrefAction::RemoveEngine(i),
                PrefAction::EnergySaver(i),
                PrefAction::RemoveException(i),
                PrefAction::DnsMode(i),
                PrefAction::DnsProvider(i),
            ]);
        }
        all
    }

    #[test]
    fn ids_round_trip_and_are_unique() {
        let all = samples();
        let mut seen = std::collections::HashSet::new();
        for action in &all {
            assert_eq!(PrefAction::from_id(action.id()), Some(*action), "{action:?}");
            assert!(seen.insert(action.id()), "{action:?} shares an id");
        }
    }

    #[test]
    fn foreign_ids_are_not_claimed() {
        assert_eq!(PrefAction::from_id(1800), None);
        assert_eq!(PrefAction::from_id(PREFS_BASE + 50 * SPAN), None);
        // A site kind or a Shields level out of range is no action.
        assert_eq!(PrefAction::from_id(PREFS_BASE + 5 * SPAN + 9), None);
        assert_eq!(PrefAction::from_id(PREFS_BASE + SPAN + 99), None);
    }
}

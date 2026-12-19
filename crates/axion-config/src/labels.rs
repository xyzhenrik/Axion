//! Human names for the settings keys: the categories (Settings panes), a label per key, the
//! group (box) it sits in, the choices of enumerated keys and the range of sliders. Frontends
//! that are not written in Rust (the SwiftUI apps, through `axion-ffi`) show these instead of
//! the key names; all texts are English sources of the translation catalog (`tr_mark`), so a
//! frontend translates them with the catalog.
//!
//! The rows mirror the desktop's Settings panes (`axion-app/src/settings/*.rs`) and its
//! "keys only in config.toml" list; a key without a row here gets the category `advanced`, its
//! section's title as group and a label made from its name (`labeled == false`). Keys of the
//! rendering-token sections ([`HIDDEN_SECTIONS`]) get no category: they are not settings a user
//! changes in a form.

use std::sync::OnceLock;

use axion_i18n::tr_mark;
use serde::Serialize;
use serde_json::Value;

use crate::{
    AssistiveTech, BackgroundRotation, ClockFormat, ContentChoice, ControlsSide, DnsMode, EnergySaver,
    ExternalInNewWindow, GlassStyle, GpuChoice, HttpsMode, PdfViewer, PermissionDefault, PhoneBarStyle,
    PlaylistSort, RemoveDownloads, ShieldLevel, TabBarStyle, ThemeMode, UiLanguage, UpdateChannel,
    WeatherPosition, WeatherUnits, WindowDecorations,
};

/// A Settings pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Category {
    /// Stable id (`start-page`), the same as the desktop's pane keys.
    pub id: &'static str,
    /// English title, a catalog key.
    pub title: &'static str,
}

/// The panes in the order a sidebar lists them.
pub const CATEGORIES: &[Category] = &[
    Category { id: "general", title: tr_mark("General") },
    Category { id: "appearance", title: tr_mark("Appearance") },
    Category { id: "tabs", title: tr_mark("Tabs") },
    Category { id: "start-page", title: tr_mark("Start Page") },
    Category { id: "privacy", title: tr_mark("Privacy & Shields") },
    Category { id: "passwords", title: tr_mark("Passwords") },
    Category { id: "websites", title: tr_mark("Websites") },
    Category { id: "media", title: tr_mark("Media") },
    Category { id: "search", title: tr_mark("Search") },
    Category { id: "keyboard", title: tr_mark("Keyboard") },
    Category { id: "account", title: tr_mark("Account") },
    Category { id: "about", title: tr_mark("About Axion") },
    Category { id: "advanced", title: tr_mark("Advanced") },
];

/// Sections that hold rendering tokens or internals of the desktop (wgpu) interface: their keys
/// get no category unless a row below names them.
pub const HIDDEN_SECTIONS: &[&str] =
    &["colors", "controls", "glass", "internal", "keymap", "layout", "motion", "radii", "theme", "toolbar"];

/// The title of each `config.toml` section, used as the group of keys without a row.
const SECTION_TITLES: &[(&str, &str)] = &[
    ("accounts", tr_mark("Accounts")),
    ("address", tr_mark("Address Field")),
    ("appearance", tr_mark("Appearance")),
    ("autofill", tr_mark("AutoFill")),
    ("clipboard", tr_mark("Clipboard")),
    ("command_palette", tr_mark("Command palette")),
    ("data", tr_mark("Website Data")),
    ("devtools", tr_mark("Developer tools")),
    ("downloads", tr_mark("Downloads")),
    ("extensions", tr_mark("Extensions")),
    ("find", tr_mark("Find")),
    ("general", tr_mark("General")),
    ("hardware", tr_mark("Hardware")),
    ("history", tr_mark("History")),
    ("home", tr_mark("Start Page")),
    ("import", tr_mark("Import")),
    ("input", tr_mark("Trackpad")),
    ("link_preview", tr_mark("Link Previews")),
    ("links", tr_mark("Links")),
    ("lists", tr_mark("Lists")),
    ("logging", tr_mark("Logging")),
    ("media", tr_mark("Media")),
    ("network", tr_mark("Network")),
    ("passkeys", tr_mark("Passkeys")),
    ("passwords", tr_mark("Passwords")),
    ("pdf", tr_mark("PDF")),
    ("permissions", tr_mark("Permissions")),
    ("playlist", tr_mark("Playlist")),
    ("preferences", tr_mark("Preferences")),
    ("print", tr_mark("Print")),
    ("privacy", tr_mark("Privacy")),
    ("reader", tr_mark("Reader")),
    ("safe_browsing", tr_mark("Safe Browsing")),
    ("screenshot", tr_mark("Screenshot")),
    ("search_everything", tr_mark("Search everything")),
    ("security", tr_mark("Security")),
    ("shields", tr_mark("Shields")),
    ("sidebar", tr_mark("Sidebar")),
    ("spellcheck", tr_mark("Spelling")),
    ("sync", tr_mark("Sync")),
    ("tabs", tr_mark("Tabs")),
    ("translation", tr_mark("Translation")),
    ("voice", tr_mark("Voice Input")),
    ("ui", tr_mark("Interface")),
    ("updates", tr_mark("Updates")),
    ("window", tr_mark("Windows")),
    ("zoom", tr_mark("Zoom")),
];

/// The English title of a `config.toml` section (`None` for a section without one).
pub fn section_title(section: &str) -> Option<&'static str> {
    SECTION_TITLES.iter().find(|(s, _)| *s == section).map(|(_, t)| *t)
}

/// One value of an enumerated key and its English name.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Choice {
    /// The value as written to `config.toml` (as JSON).
    pub value: Value,
    pub label: &'static str,
}

/// A slider's range.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct SliderRange {
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

/// Choices a picker gets from another key's list at run time, next to the fixed ones (the
/// user's own search engines next to Axion's: `general.search_url`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ChoicesFrom {
    /// The key that holds the list of tables (`preferences.search_engines.custom`).
    pub key: &'static str,
    /// The field of each table that names the choice.
    pub label: &'static str,
    /// The field of each table that is the value the key is set to.
    pub value: &'static str,
}

/// An editor for a key whose value is a list: a switch, a pick or a slider cannot change it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Editor {
    /// A list of text lines (sites, languages, words): add and remove entries.
    Strings,
    /// The user's own search engines (`name`, `keyword`, `url`) next to the built-in ones.
    SearchEngines,
}

/// Keys that hold a list of text lines: [`Editor::Strings`] edits them even without a row.
pub const STRING_LISTS: &[&str] = &[
    "autofill.sites_off",
    "media.ignored_media_sites",
    "media.trusted_player_sites",
    "preferences.accessibility.force_dark_sites_off",
    "preferences.languages.accept",
    "preferences.languages.custom_words",
    "preferences.languages.spellcheck_languages",
    "preferences.performance.memory_saver_exceptions",
    "preferences.startup.pages",
    "safe_browsing.exceptions",
    "shields.sign_in_hosts",
    "tabs.external_protocol_allow",
    "translation.always_languages",
    "translation.known_languages",
    "translation.never_sites",
];

/// The editor of `key` without a row of its own: the text lines editor for [`STRING_LISTS`].
pub fn default_editor(key: &str) -> Option<Editor> {
    STRING_LISTS.contains(&key).then_some(Editor::Strings)
}

/// The human side of one settings key.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct KeyLabel {
    pub key: &'static str,
    /// A [`Category::id`].
    pub category: &'static str,
    /// The English title of the box the row sits in (empty: the pane's first box).
    pub group: &'static str,
    /// English label.
    pub label: &'static str,
    /// The values a picker offers (empty: the key's kind decides the control).
    pub choices: Vec<Choice>,
    /// More choices, taken from a list in the user's settings (listed after the fixed ones).
    pub choices_from: Option<ChoicesFrom>,
    pub range: Option<SliderRange>,
    /// The key is edited with an editor of its own (a list).
    pub editor: Option<Editor>,
    /// The key describes the desktop (wgpu) interface or the Chromium engine and does nothing
    /// in the native Apple apps.
    pub desktop_only: bool,
    /// The key only matters to the iPhone and iPad apps (the Mac app and the desktop leave it out).
    pub mobile_only: bool,
    /// The key is not used by the iPhone and iPad apps (the Mac app and the desktop show it).
    pub not_on_mobile: bool,
}

fn row(key: &'static str, category: &'static str, group: &'static str, label: &'static str) -> KeyLabel {
    KeyLabel {
        key,
        category,
        group,
        label,
        choices: Vec::new(),
        choices_from: None,
        range: None,
        editor: None,
        desktop_only: false,
        mobile_only: false,
        not_on_mobile: false,
    }
}

/// A row of the desktop's "keys only in config.toml" list: shown under Advanced.
fn config_only(key: &'static str, label: &'static str) -> KeyLabel {
    let section = key.split('.').next().unwrap_or(key);
    row(key, "advanced", section_title(section).unwrap_or(tr_mark("Advanced")), label)
}

fn choice<T: Serialize>(value: T, label: &'static str) -> Choice {
    // The enums and numbers given here always serialize; a failure would show as `null`.
    Choice { value: serde_json::to_value(value).unwrap_or(Value::Null), label }
}

impl KeyLabel {
    fn choices(mut self, choices: Vec<Choice>) -> Self {
        self.choices = choices;
        self
    }

    fn choices_from(mut self, key: &'static str, label: &'static str, value: &'static str) -> Self {
        self.choices_from = Some(ChoicesFrom { key, label, value });
        self
    }

    fn editor(mut self, editor: Editor) -> Self {
        self.editor = Some(editor);
        self
    }

    fn range(mut self, min: f64, max: f64, step: f64) -> Self {
        self.range = Some(SliderRange { min, max, step });
        self
    }

    fn desktop_only(mut self) -> Self {
        self.desktop_only = true;
        self
    }
}

/// `general.language`: "System" and every language by its own name (names are not translated).
fn language_choices() -> Vec<Choice> {
    UiLanguage::ALL
        .into_iter()
        .map(|language| {
            let value = serde_json::to_value(language).unwrap_or(Value::Null);
            let label = match value.as_str().and_then(axion_i18n::Language::from_code) {
                Some(l) if language != UiLanguage::System => l.info().native_name,
                _ => tr_mark("System"),
            };
            Choice { value, label }
        })
        .collect()
}

/// The languages Apple's Translation framework translates into (the system offers more over
/// time; a language outside the list stays usable by editing `translation.target_language`).
/// An empty value is the interface language. English names; the apps show them translated.
const APPLE_TRANSLATION_TARGETS: [(&str, &str); 20] = [
    ("ar", tr_mark("Arabic")),
    ("zh", tr_mark("Chinese (Simplified)")),
    ("zht", tr_mark("Chinese (Traditional)")),
    ("nl", tr_mark("Dutch")),
    ("en", tr_mark("English")),
    ("fr", tr_mark("French")),
    ("de", tr_mark("German")),
    ("hi", tr_mark("Hindi")),
    ("id", tr_mark("Indonesian")),
    ("it", tr_mark("Italian")),
    ("ja", tr_mark("Japanese")),
    ("ko", tr_mark("Korean")),
    ("pl", tr_mark("Polish")),
    ("pt", tr_mark("Portuguese")),
    ("ru", tr_mark("Russian")),
    ("es", tr_mark("Spanish")),
    ("th", tr_mark("Thai")),
    ("tr", tr_mark("Turkish")),
    ("uk", tr_mark("Ukrainian")),
    ("vi", tr_mark("Vietnamese")),
];

/// `translation.target_language`: the interface language, then the languages above.
fn apple_translation_targets() -> Vec<Choice> {
    let mut choices = vec![choice("", tr_mark("Interface Language"))];
    choices.extend(APPLE_TRANSLATION_TARGETS.iter().map(|(code, name)| choice(*code, name)));
    choices
}

fn build() -> Vec<KeyLabel> {
    let ask = || {
        vec![
            choice(PermissionDefault::Ask, tr_mark("Ask")),
            choice(PermissionDefault::Block, tr_mark("Block")),
        ]
    };
    let allow = || {
        vec![choice(ContentChoice::Allow, tr_mark("Allow")), choice(ContentChoice::Block, tr_mark("Block"))]
    };
    let downloads = tr_mark("Downloads");
    let translation = tr_mark("Translation");
    let accessibility = tr_mark("Accessibility");
    let fonts = tr_mark("Fonts of Web Pages");
    let trackpad = tr_mark("Trackpad");
    let playlist = tr_mark("Playlist");
    let codecs = tr_mark("Protected Video and Codecs");
    let net_privacy = tr_mark("Privacy");
    let advanced = tr_mark("Advanced");
    let autofill = tr_mark("AutoFill");
    let passkeys = tr_mark("Passkeys");
    let tracking = tr_mark("Tracking");
    let safe = tr_mark("Safe Browsing");
    let cookies = tr_mark("Cookies and Website Data");
    let private = tr_mark("Private Browsing");
    let extensions = tr_mark("Extensions");
    let suggestions = tr_mark("Address Suggestions");
    let engines = tr_mark("Search Engines");
    let asks = tr_mark("When a Website Asks");
    let content = tr_mark("Website Content");
    let show = tr_mark("Show on Start Page");
    let background = tr_mark("Background");
    let sync = tr_mark("Sync");
    let websites = tr_mark("Websites");
    let mut rows = vec![
        // General
        row("general.homepage", "general", "", tr_mark("Homepage")),
        row("tabs.restore_session", "general", "", tr_mark("Reopen the last session")),
        row("window.restore_windows", "general", "", tr_mark("Reopen every window")),
        row("general.language", "general", "", tr_mark("Language")).choices(language_choices()),
        row("links.external_in_new_window", "general", "", tr_mark("Links from other apps")).choices(vec![
            choice(ExternalInNewWindow::FullscreenOnly, tr_mark("In a Tab, a Window in Fullscreen")),
            choice(ExternalInNewWindow::Never, tr_mark("Always in a Tab")),
            choice(ExternalInNewWindow::Always, tr_mark("Always in a Window")),
        ]),
        row("preferences.languages.spellcheck", "general", "", tr_mark("Check spelling")),
        row("translation.offer", "general", translation, tr_mark("Offer to translate pages")),
        row("translation.target_language", "general", translation, tr_mark("Translate pages into"))
            .choices(apple_translation_targets()),
        row(
            "translation.always_languages",
            "general",
            translation,
            tr_mark("Always translate these languages"),
        ),
        row(
            "translation.known_languages",
            "general",
            translation,
            tr_mark("Never translate these languages"),
        ),
        row("translation.bar_hide_seconds", "general", translation, tr_mark("Hide the translated bar after"))
            .range(0.0, 30.0, 1.0),
        row("network.navigation_timeout_seconds", "general", "", tr_mark("Stop waiting for a page after"))
            .range(0.0, 120.0, 5.0),
        row("downloads.directory", "general", downloads, tr_mark("Download folder")),
        row("downloads.ask_where_to_save", "general", downloads, tr_mark("Ask where to save each file")),
        row("downloads.open_safe_files", "general", downloads, tr_mark("Open safe files after downloading")),
        row(
            "downloads.notify_when_finished",
            "general",
            downloads,
            tr_mark("Notify when a download finishes"),
        ),
        row(
            "downloads.live_activity",
            "general",
            downloads,
            tr_mark("Show download progress on the Lock Screen"),
        ),
        row(
            "downloads.save_without_dialog",
            "general",
            downloads,
            tr_mark("Save to the download folder when there is no file dialog"),
        )
        .desktop_only(),
        row("downloads.remove_list_items", "general", downloads, tr_mark("Remove download list items"))
            .choices(vec![
                choice(RemoveDownloads::Manually, tr_mark("Manually")),
                choice(RemoveDownloads::AfterOneDay, tr_mark("After One Day")),
                choice(RemoveDownloads::OnQuit, tr_mark("When Axion Quits")),
            ]),
        row("pdf.viewer", "general", downloads, tr_mark("Open PDF files")).choices(vec![
            choice(PdfViewer::Inline, tr_mark("In a Tab")),
            choice(PdfViewer::Download, tr_mark("Download Them")),
        ]),
        // Appearance
        // The desktop's accent dots (the same eight colours, light scheme values); the native
        // Apple apps use the choice as the app-wide tint.
        row("appearance.accent", "appearance", "", tr_mark("Accent colour")).choices(vec![
            choice(crate::ACCENT_SWATCHES[0], tr_mark("Blue")),
            choice(crate::ACCENT_SWATCHES[1], tr_mark("Purple")),
            choice(crate::ACCENT_SWATCHES[2], tr_mark("Pink")),
            choice(crate::ACCENT_SWATCHES[3], tr_mark("Red")),
            choice(crate::ACCENT_SWATCHES[4], tr_mark("Orange")),
            choice(crate::ACCENT_SWATCHES[5], tr_mark("Yellow")),
            choice(crate::ACCENT_SWATCHES[6], tr_mark("Green")),
            choice(crate::ACCENT_SWATCHES[7], tr_mark("Graphite")),
        ]),
        row("appearance.theme", "appearance", "", tr_mark("Appearance"))
            .choices(vec![
                choice(ThemeMode::Light, tr_mark("Light")),
                choice(ThemeMode::Dark, tr_mark("Dark")),
                choice(ThemeMode::Auto, tr_mark("Auto")),
            ])
            // The Apple apps always follow the system appearance.
            .desktop_only(),
        // iPhone and iPad: the app's alternate icon follows Dark Mode (iOS announces each change).
        row(
            "appearance.icon_follows_dark_mode",
            "appearance",
            "",
            tr_mark("Dark app icon in Dark Mode (iOS shows a notice at each change)"),
        ),
        row("glass.style", "appearance", "", tr_mark("Effects"))
            .choices(vec![
                choice(GlassStyle::Liquid, tr_mark("Liquid Glass")),
                choice(GlassStyle::Flat, tr_mark("Flat")),
            ])
            .desktop_only(),
        row("window.decorations", "appearance", "", tr_mark("Window frame"))
            .choices(vec![
                choice(WindowDecorations::Custom, tr_mark("Axion")),
                choice(WindowDecorations::System, tr_mark("System")),
            ])
            .desktop_only(),
        row("window.controls_side", "appearance", "", tr_mark("Window buttons"))
            .choices(vec![
                choice(ControlsSide::Left, tr_mark("Left")),
                choice(ControlsSide::Right, tr_mark("Right")),
            ])
            .desktop_only(),
        row("appearance.text_scale", "appearance", "", tr_mark("Text size"))
            .range(0.8, 1.5, 0.05)
            .desktop_only(),
        row(
            "preferences.accessibility.force_dark",
            "appearance",
            websites,
            tr_mark("Dark mode for websites"),
        ),
        row(
            "preferences.accessibility.force_dark_skip_dark_pages",
            "appearance",
            websites,
            tr_mark("Skip pages that are already dark"),
        ),
        row(
            "preferences.accessibility.increase_contrast",
            "appearance",
            accessibility,
            tr_mark("Increase contrast"),
        ),
        row("preferences.accessibility.reduce_motion", "appearance", accessibility, tr_mark("Reduce motion")),
        row(
            "preferences.accessibility.enabled",
            "appearance",
            accessibility,
            tr_mark("Screen reader support"),
        )
        .choices(vec![
            choice(AssistiveTech::Auto, tr_mark("Automatic")),
            choice(AssistiveTech::On, tr_mark("On")),
            choice(AssistiveTech::Off, tr_mark("Off")),
        ])
        .desktop_only(),
        row("preferences.accessibility.page_content", "appearance", accessibility, tr_mark("Read web pages"))
            .desktop_only(),
        row(
            "preferences.accessibility.announce_downloads",
            "appearance",
            accessibility,
            tr_mark("Announce downloads"),
        ),
        row("preferences.fonts.standard", "appearance", fonts, tr_mark("Standard font")),
        row("preferences.fonts.serif", "appearance", fonts, tr_mark("Serif font")),
        row("preferences.fonts.sans_serif", "appearance", fonts, tr_mark("Sans-serif font")),
        row("preferences.fonts.fixed", "appearance", fonts, tr_mark("Fixed-width font")),
        row("preferences.fonts.size", "appearance", fonts, tr_mark("Text size")).range(9.0, 72.0, 1.0),
        row("preferences.fonts.fixed_size", "appearance", fonts, tr_mark("Fixed-width text size"))
            .range(9.0, 72.0, 1.0),
        row("preferences.fonts.minimum_size", "appearance", fonts, tr_mark("Minimum text size"))
            .range(0.0, 40.0, 1.0),
        // Tabs
        row("layout.tab_bar", "tabs", "", tr_mark("Tab layout")).choices(vec![
            choice(TabBarStyle::Separate, tr_mark("Separate")),
            choice(TabBarStyle::Compact, tr_mark("Compact")),
        ]),
        row("layout.phone_bar_style", "tabs", "", tr_mark("iPhone toolbar")).choices(vec![
            choice(PhoneBarStyle::Compact, tr_mark("Compact")),
            choice(PhoneBarStyle::Large, tr_mark("Large")),
        ]),
        row("tabs.open_links_in_background", "tabs", "", tr_mark("Open links in the background")),
        row("tabs.close_after_days", "tabs", "", tr_mark("Close tabs")).choices(vec![
            choice(0u32, tr_mark("Manually")),
            choice(1u32, tr_mark("After One Day")),
            choice(7u32, tr_mark("After One Week")),
            choice(30u32, tr_mark("After One Month")),
        ]),
        row("tabs.freeze_after_minutes", "tabs", "", tr_mark("Pause tabs after")).range(0.0, 120.0, 1.0),
        row("tabs.discard_after_minutes", "tabs", "", tr_mark("Unload tabs after")).range(0.0, 480.0, 5.0),
        row("tabs.limit_memory", "tabs", "", tr_mark("Limit memory")),
        // Start page
        row("home.show_search", "start-page", show, tr_mark("Search field")),
        row("home.show_top_sites", "start-page", show, tr_mark("Favourites")),
        row("home.show_bookmarks", "start-page", show, tr_mark("Show bookmarks")),
        row("home.bookmark_count", "start-page", show, tr_mark("Number of bookmarks")).range(1.0, 10.0, 1.0),
        row("home.show_stats", "start-page", show, tr_mark("Shields statistics")),
        row("home.show_clock", "start-page", show, tr_mark("Clock")),
        row("home.clock_format", "start-page", show, tr_mark("Clock format")).choices(vec![
            choice(ClockFormat::Auto, tr_mark("Automatic")),
            choice(ClockFormat::H12, tr_mark("12-Hour")),
            choice(ClockFormat::H24, tr_mark("24-Hour")),
        ]),
        row("home.show_notes", "start-page", show, tr_mark("Notes")),
        row("home.show_weather", "start-page", show, tr_mark("Weather")),
        row("home.weather_position", "start-page", show, tr_mark("Weather position")).choices(vec![
            choice(WeatherPosition::TopRight, tr_mark("Top Right")),
            choice(WeatherPosition::TopLeft, tr_mark("Top Left")),
            choice(WeatherPosition::BottomLeft, tr_mark("Bottom Left")),
            choice(WeatherPosition::BottomRight, tr_mark("Bottom Right")),
        ]),
        row("home.weather_units", "start-page", show, tr_mark("Temperature unit")).choices(vec![
            choice(WeatherUnits::Celsius, tr_mark("Celsius")),
            choice(WeatherUnits::Fahrenheit, tr_mark("Fahrenheit")),
        ]),
        row("home.show_greeting", "start-page", show, tr_mark("Greeting")),
        row("home.greeting_variety", "start-page", show, tr_mark("Varied greetings")),
        row("home.background_rotation", "start-page", background, tr_mark("Rotate backgrounds")).choices(
            vec![
                choice(BackgroundRotation::Off, tr_mark("Off")),
                choice(BackgroundRotation::Landscapes, tr_mark("Axion Landscapes")),
                choice(BackgroundRotation::Tab, tr_mark("Every New Tab")),
                choice(BackgroundRotation::Hour, tr_mark("Every Hour")),
                choice(BackgroundRotation::Day, tr_mark("Every Day")),
            ],
        ),
        row("home.background_dim", "start-page", background, tr_mark("Dim")).range(0.0, 1.0, 0.05),
        row("home.background_blur", "start-page", background, tr_mark("Blur")).range(0.0, 40.0, 1.0),
        // Privacy & Shields
        row("shields.default_level", "privacy", "", tr_mark("Shields")).choices(vec![
            choice(ShieldLevel::Off, tr_mark("Off")),
            choice(ShieldLevel::Standard, tr_mark("Standard")),
            choice(ShieldLevel::Aggressive, tr_mark("Aggressive")),
        ]),
        row("shields.block_popups", "privacy", tracking, tr_mark("Block pop-ups")),
        row("shields.strip_tracking_parameters", "privacy", tracking, tr_mark("Remove tracking from links")),
        row("shields.block_third_party_cookies", "privacy", tracking, tr_mark("Block third-party cookies")),
        row("security.send_gpc", "privacy", tracking, tr_mark("Ask sites not to sell or share my data")),
        row("security.https_mode", "privacy", tracking, tr_mark("HTTPS")).choices(vec![
            choice(HttpsMode::Off, tr_mark("Off")),
            choice(HttpsMode::First, tr_mark("Upgrade")),
            choice(HttpsMode::Only, tr_mark("Upgrade and Warn")),
        ]),
        row("safe_browsing.enabled", "privacy", safe, tr_mark("Warn about dangerous sites")),
        row("safe_browsing.check_subframes", "privacy", safe, tr_mark("Also check frames and downloads")),
        row("safe_browsing.heuristics", "privacy", safe, tr_mark("Warn about deceptive addresses")),
        row(
            "data.clear_cookies_on_quit",
            "privacy",
            cookies,
            tr_mark("Remove cookies and website data when Axion quits"),
        ),
        row("privacy.lock_private_tabs", "privacy", private, tr_mark("Lock private tabs")),
        row(
            "privacy.lock_private_with_device",
            "privacy",
            private,
            tr_mark("Lock Private Tabs with Face ID"),
        ),
        row(
            "privacy.lock_private_after_minutes",
            "privacy",
            private,
            tr_mark("Lock again after (minutes in the background)"),
        )
        .range(0.0, 60.0, 1.0),
        row("extensions.enabled", "privacy", extensions, tr_mark("Allow extensions")).desktop_only(),
        row("extensions.web_store", "privacy", extensions, tr_mark("Install from the Chrome Web Store"))
            .desktop_only(),
        // Passwords
        row("passwords.offer_to_save", "passwords", "", tr_mark("Offer to save passwords")),
        row("passwords.autofill", "passwords", "", tr_mark("Fill in passwords")),
        // Only the Apple apps lock the passwords on their own (Touch ID / Face ID unlock); the
        // desktop's Settings list their own rows and leave this key out.
        row("passwords.lock_after_minutes", "passwords", "", tr_mark("Lock passwords")).choices(vec![
            choice(0.0f32, tr_mark("When Leaving the App")),
            choice(1.0f32, tr_mark("After 1 Minute")),
            choice(5.0f32, tr_mark("After 5 Minutes")),
            choice(15.0f32, tr_mark("After 15 Minutes")),
            choice(60.0f32, tr_mark("After 1 Hour")),
        ]),
        row("autofill.addresses", "passwords", autofill, tr_mark("Suggest saved addresses")),
        row("autofill.cards", "passwords", autofill, tr_mark("Suggest saved cards")),
        row(
            "autofill.card_requires_unlock_each_time",
            "passwords",
            autofill,
            tr_mark("Ask for the password before filling a card"),
        ),
        row("autofill.allow_insecure", "passwords", autofill, tr_mark("Fill on pages that are not secure")),
        row("autofill.highlight_filled", "passwords", autofill, tr_mark("Highlight filled fields")),
        row("autofill.offer_to_save", "passwords", autofill, tr_mark("Offer to save addresses and cards")),
        row("passkeys.enabled", "passwords", passkeys, tr_mark("Use passkeys")),
        row(
            "passkeys.require_unlock",
            "passwords",
            passkeys,
            tr_mark("Ask for the account password every time"),
        ),
        row("passkeys.offer_in_fields", "passwords", passkeys, tr_mark("Offer passkeys in sign-in fields")),
        row("passkeys.save_in_private", "passwords", passkeys, tr_mark("Save passkeys from private windows")),
        // Websites
        row("permissions.camera", "websites", asks, tr_mark("Camera")).choices(ask()),
        row("permissions.microphone", "websites", asks, tr_mark("Microphone")).choices(ask()),
        row("permissions.screen_sharing", "websites", asks, tr_mark("Screen sharing")).choices(ask()),
        row("permissions.notifications", "websites", asks, tr_mark("Notifications")).choices(ask()),
        row("permissions.location", "websites", asks, tr_mark("Location")).choices(ask()),
        row("permissions.clipboard", "websites", asks, tr_mark("Clipboard")).choices(ask()),
        row("permissions.other", "websites", asks, tr_mark("Other permissions")).choices(ask()),
        row("preferences.site.javascript", "websites", content, tr_mark("JavaScript")).choices(allow()),
        row("preferences.site.images", "websites", content, tr_mark("Images")).choices(allow()),
        row("preferences.site.popups", "websites", content, tr_mark("Pop-ups and redirects"))
            .choices(allow()),
        row("preferences.site.autoplay", "websites", content, tr_mark("Autoplay")).choices(allow()),
        row("preferences.site.insecure_content", "websites", content, tr_mark("Insecure content"))
            .choices(allow()),
        row("preferences.site.cookies", "websites", content, tr_mark("Cookies")).choices(allow()),
        // Media
        row("media.skip_seconds", "media", "", tr_mark("Skip interval")).choices(vec![
            choice(10.0f32, tr_mark("10 Seconds")),
            choice(15.0f32, tr_mark("15 Seconds")),
            choice(30.0f32, tr_mark("30 Seconds")),
        ]),
        row("media.default_playback_speed", "media", "", tr_mark("Default speed")).choices(vec![
            choice(0.75f32, tr_mark("0.75×")),
            choice(1.0f32, tr_mark("Normal")),
            choice(1.25f32, tr_mark("1.25×")),
            choice(1.5f32, tr_mark("1.5×")),
            choice(2.0f32, tr_mark("2×")),
        ]),
        row("playlist.resume_playback", "media", "", tr_mark("Resume where you left off")),
        row("playlist.autoadvance", "media", "", tr_mark("Play next video automatically")),
        row("playlist.remember_volume", "media", "", tr_mark("Remember volume")),
        row("media.auto_pip_on_tab_switch", "media", "", tr_mark("Picture in Picture on tab switch")),
        row("media.caption_language", "media", "", tr_mark("Caption language")),
        row("media.hardware_decoding", "media", "", tr_mark("Hardware video decoding")).desktop_only(),
        row("tabs.keep_media_awake", "media", "", tr_mark("Keep playing in background tabs")),
        row("media.now_playing_card", "media", "", tr_mark("Show Now Playing in the sidebar")),
        row("media.now_playing_video", "media", "", tr_mark("Show videos in Now Playing")),
        row("playlist.sort", "media", playlist, tr_mark("Sort By")).choices(vec![
            choice(PlaylistSort::Newest, tr_mark("Newest First")),
            choice(PlaylistSort::Oldest, tr_mark("Oldest First")),
            choice(PlaylistSort::Manual, tr_mark("Custom Order")),
        ]),
        row("playlist.continue_on_top", "media", playlist, tr_mark("Continue watching on top")),
        row("playlist.auto_download", "media", playlist, tr_mark("Download playlist items")),
        row("playlist.keep_downloads_days", "media", playlist, tr_mark("Remove downloads")).choices(vec![
            choice(0u32, tr_mark("Never")),
            choice(7u32, tr_mark("After One Week")),
            choice(30u32, tr_mark("After One Month")),
        ]),
        row("playlist.remove_watched_downloads", "media", playlist, tr_mark("Remove watched downloads")),
        row("media.download_max_height", "media", playlist, tr_mark("Download quality")).choices(vec![
            choice(0u32, tr_mark("Best Available")),
            choice(1080u32, tr_mark("Up to 1080p")),
            choice(720u32, tr_mark("Up to 720p")),
            choice(480u32, tr_mark("Up to 480p")),
        ]),
        row(
            "media.download_failure_notification",
            "media",
            playlist,
            tr_mark("Notify when a download fails"),
        ),
        row("media.widevine_auto_register", "media", codecs, tr_mark("Use Widevine from other browsers"))
            .desktop_only(),
        row("media.widevine_path", "media", codecs, tr_mark("Widevine folder")).desktop_only(),
        // Search
        row("preferences.search_engines.keywords", "search", "", tr_mark("Search with keywords")),
        // Axion's engines are fixed choices; the user's own come from their list at run time.
        row("general.search_url", "search", "", tr_mark("Search engine"))
            .choices(crate::BUILTIN_SEARCH_ENGINES.iter().map(|(name, url)| choice(*url, name)).collect())
            .choices_from("preferences.search_engines.custom", "name", "url"),
        row("address.suggest_history", "search", suggestions, tr_mark("Suggest from history")),
        row("address.suggest_bookmarks", "search", suggestions, tr_mark("Suggest from bookmarks")),
        row("address.inline_autocomplete", "search", suggestions, tr_mark("Complete addresses while typing")),
        row(
            "address.search_suggestions",
            "search",
            suggestions,
            tr_mark("Suggest searches from the search engine"),
        ),
        row("address.suggest_tabs", "search", suggestions, tr_mark("Suggest open tabs")),
        row("address.suggest_downloads", "search", suggestions, tr_mark("Suggest downloads")),
        row("address.recent_searches", "search", suggestions, tr_mark("Remember recent searches")),
        row("address.voice_input", "search", suggestions, tr_mark("Microphone button for voice search")),
        row("address.suggest_per_section", "search", suggestions, tr_mark("Suggestions per section"))
            .range(1.0, 10.0, 1.0),
        row("preferences.search_engines.custom", "search", engines, tr_mark("Search Engines"))
            .editor(Editor::SearchEngines),
        // Keyboard and trackpad
        row("input.swipe_navigation", "keyboard", trackpad, tr_mark("Swipe to go back and forward")),
        row("input.swipe_fingers", "keyboard", trackpad, tr_mark("Swipe with"))
            .choices(vec![choice(2u32, tr_mark("Two Fingers")), choice(3u32, tr_mark("Three Fingers"))])
            .desktop_only(),
        row("input.swipe_threshold", "keyboard", trackpad, tr_mark("Swipe distance"))
            .range(0.1, 0.8, 0.05)
            .desktop_only(),
        row("input.swipe_velocity", "keyboard", trackpad, tr_mark("Swipe speed"))
            .range(300.0, 3000.0, 100.0)
            .desktop_only(),
        row("input.pinch_zoom", "keyboard", trackpad, tr_mark("Pinch to zoom")),
        row("input.pinch_sensitivity", "keyboard", trackpad, tr_mark("Pinch speed"))
            .range(0.5, 2.0, 0.1)
            .desktop_only(),
        row("input.ctrl_scroll_zoom", "keyboard", trackpad, tr_mark("Zoom with Ctrl and the scroll wheel")),
        row("input.ctrl_wheel_page_first", "keyboard", trackpad, tr_mark("Let pages use Ctrl+scroll first")),
        // Account
        row("sync.bookmarks", "account", sync, tr_mark("Bookmarks")),
        row("sync.history", "account", sync, tr_mark("History")),
        row("sync.settings", "account", sync, tr_mark("Settings")),
        // About. The desktop updates itself from GitHub releases; the Apple apps update through
        // the App Store or TestFlight, so the update rows do not apply to them.
        row("updates.auto_check_on_start", "about", "", tr_mark("Check for updates automatically"))
            .desktop_only(),
        row("updates.channel", "about", "", tr_mark("Update channel"))
            .choices(vec![
                choice(UpdateChannel::Stable, tr_mark("Releases")),
                choice(UpdateChannel::Prerelease, tr_mark("Releases and Pre-releases")),
            ])
            .desktop_only(),
        row("updates.require_signature", "about", "", tr_mark("Require signed updates")).desktop_only(),
        row("updates.require_checksum", "about", "", tr_mark("Require checksums for updates")).desktop_only(),
        // Advanced
        row("hardware.gpu", "advanced", "", tr_mark("Graphics card"))
            .choices(vec![
                choice(GpuChoice::Auto, tr_mark("Automatic")),
                choice(GpuChoice::Low, tr_mark("Integrated")),
                choice(GpuChoice::High, tr_mark("Dedicated")),
            ])
            .desktop_only(),
        row("hardware.enabled", "advanced", "", tr_mark("Use hardware acceleration")).desktop_only(),
        row("devtools.enabled", "advanced", "", tr_mark("Developer tools")),
        config_only("devtools.responsive_mode_default_preset", tr_mark("Responsive Design Mode device"))
            .desktop_only(),
        config_only("devtools.responsive_mode_remember", tr_mark("Remember the last responsive device"))
            .desktop_only(),
        config_only("devtools.responsive_mode_show_frame", tr_mark("Show the device frame")).desktop_only(),
        row("preferences.performance.energy_saver", "advanced", "", tr_mark("Energy Saver")).choices(vec![
            choice(EnergySaver::Off, tr_mark("Off")),
            choice(EnergySaver::OnBattery, tr_mark("On Battery")),
            choice(EnergySaver::Always, tr_mark("Always")),
        ]),
        row("preferences.secure_dns.mode", "advanced", net_privacy, tr_mark("Secure DNS")).choices(vec![
            choice(DnsMode::Automatic, tr_mark("Automatic")),
            choice(DnsMode::Off, tr_mark("Off")),
            choice(DnsMode::Custom, tr_mark("A Provider")),
        ]),
        row("network.kill_switch", "advanced", net_privacy, tr_mark("Kill switch")),
        row("network.leak_protection", "advanced", net_privacy, tr_mark("Leak protection")),
        row("network.connect_at_start", "advanced", net_privacy, tr_mark("Connect when Axion starts")),
        row("network.show_chip", "advanced", advanced, tr_mark("Show the route in the address field")),
        row(
            "network.session_route_persist",
            "advanced",
            advanced,
            tr_mark("Keep a tab's chosen route after a restart"),
        ),
        row("network.strict_dns", "advanced", advanced, tr_mark("Resolve names only through the connection")),
        row("network.disable_quic_when_routed", "advanced", advanced, tr_mark("Turn off QUIC while routed")),
        row("network.check_ip_url", "advanced", advanced, tr_mark("Address that shows your IP")),
        // The desktop's "keys only in config.toml".
        config_only("layout.page_corner_radius", tr_mark("Page corner radius")).desktop_only(),
        config_only("appearance.icon_weight_light", tr_mark("Icon weight in light mode")).desktop_only(),
        config_only("appearance.icon_weight_dark", tr_mark("Icon weight in dark mode")).desktop_only(),
        config_only("appearance.tint_mode", tr_mark("Page colour mode")).desktop_only(),
        config_only("address.voice_silence_seconds", tr_mark("Voice search stops after silence of")),
        config_only("address.voice_start_timeout_seconds", tr_mark("Voice search waits for speech for")),
        config_only("voice.model", tr_mark("Speech model")).desktop_only(),
        config_only("voice.language", tr_mark("Speech language")).desktop_only(),
        config_only("voice.threads", tr_mark("Speech recognition threads")).desktop_only(),
        config_only("voice.partial_interval_ms", tr_mark("Voice text refresh interval")).desktop_only(),
        config_only("voice.max_seconds", tr_mark("Longest voice input")).desktop_only(),
        config_only("voice.vad_margin_db", tr_mark("Speech loudness above noise")).desktop_only(),
        config_only("voice.vad_min_level_db", tr_mark("Quietest speech")).desktop_only(),
        config_only("voice.vad_min_speech_ms", tr_mark("Shortest speech")).desktop_only(),
        config_only("voice.download_timeout_seconds", tr_mark("Speech model download timeout"))
            .desktop_only(),
        config_only("address.recent_searches_max", tr_mark("Recent searches remembered")),
        config_only("address.search_suggestions_max", tr_mark("Search engine suggestions listed")),
        config_only(
            "address.search_suggestions_debounce_ms",
            tr_mark("Search suggestions wait after typing (ms)"),
        ),
        config_only("tabs.keep_width_while_closing", tr_mark("Keep tab widths while closing")),
        config_only("tabs.middle_click_closes_tab", tr_mark("Middle click closes tabs")),
        config_only("tabs.new_tab_joins_group", tr_mark("New tabs join the group")),
        config_only("tabs.group_chips_in_bar", tr_mark("Group names in the tab bar")),
        config_only(
            "layout.phone_bar_minimize_distance",
            tr_mark("iPhone toolbar shrinks after scrolling down"),
        ),
        config_only(
            "layout.phone_bar_restore_distance",
            tr_mark("iPhone toolbar expands after scrolling up"),
        ),
        config_only("layout.phone_bar_top_zone", tr_mark("iPhone toolbar stays expanded near the top")),
        config_only("layout.phone_surface_fade", tr_mark("iPhone toolbar background fade time")),
        config_only(
            "layout.phone_surface_sample_ms",
            tr_mark("iPhone toolbar background colour sampling interval"),
        ),
        config_only("layout.hide_single_tab_bar", tr_mark("Hide the tab bar with a single tab")),
        config_only("tabs.show_audio_indicator", tr_mark("Speaker on audible tabs")),
        config_only("tabs.remember_site_mute", tr_mark("Remember muted sites")),
        config_only("home.show_reading_list", tr_mark("Reading List")),
        config_only("home.live_wallpapers", tr_mark("Live wallpapers")),
        config_only("home.neutral_ground", tr_mark("Chrome colour as background")),
        config_only("media.fullscreen_title", tr_mark("Title in fullscreen")),
        config_only("media.detect_previews", tr_mark("Ignore video previews")),
        config_only("media.hide_controls_after_seconds", tr_mark("Hide the player's controls after")),
        config_only("playlist.load_timeout_seconds", tr_mark("Give up on a video that does not load after")),
        config_only(
            "media.download_failure_group_seconds",
            tr_mark("Group download failure notifications within"),
        ),
        config_only("hardware.gpu_rasterization", tr_mark("GPU rasterization")).desktop_only(),
        config_only("hardware.page_frames", tr_mark("Page frames")).desktop_only(),
        config_only("updates.repository", tr_mark("Update repository")).desktop_only(),
        config_only("translation.translate_changes", tr_mark("Translate text that appears later")),
        config_only("reader.button", tr_mark("Reader in the page menu")),
        config_only("reader.remember_per_site", tr_mark("Remember the Reader look per site")),
        config_only("playlist.quick_action", tr_mark("Playlist button in the address field")),
        config_only("playlist.delete_files_on_remove", tr_mark("Delete files of removed playlist items")),
        config_only(
            "passwords.clear_clipboard_seconds",
            tr_mark("Clear the clipboard after copying a password"),
        ),
        config_only("general.desktop_integration", tr_mark("Add Axion to the application menu"))
            .desktop_only(),
        config_only("general.single_instance", tr_mark("Open links in the running window")).desktop_only(),
        config_only(
            "window.raise_on_external_link",
            tr_mark("Bring the window to the front for links from other apps"),
        )
        .desktop_only(),
        config_only("window.raise_via_kwin", tr_mark("Ask KWin to bring the window to the front"))
            .desktop_only(),
        config_only("shields.hide_ad_elements", tr_mark("Hide ad placeholders")),
        config_only("shields.block_redirects", tr_mark("Block redirects to blocked sites")),
        config_only("shields.debounce_redirects", tr_mark("Skip tracking redirects in links")),
        config_only("shields.sign_in_hosts", tr_mark("Sign-in services that keep their cookies")),
        config_only("shields.update_interval_hours", tr_mark("Refresh filter lists every (hours)")),
        config_only("privacy.prompt_unlock_on_open", tr_mark("Ask for the password when private tabs open")),
        config_only("extensions.auto_update", tr_mark("Update extensions in the background")).desktop_only(),
    ];
    for label in &mut rows {
        if NOT_ON_APPLE.iter().any(|(key, _)| *key == label.key) {
            label.desktop_only = true;
        }
        if MOBILE_ONLY.contains(&label.key) {
            label.mobile_only = true;
        }
        if NOT_ON_MOBILE.contains(&label.key) {
            label.not_on_mobile = true;
        }
    }
    rows
}

/// Keys with a row that the Apple apps do not apply, and why. They are marked `desktop_only` in
/// the schema, so the Apple Settings do not show a switch that does nothing. A key leaves this
/// list when the Apple apps start to apply it (`apple/docs-parity.md` has the whole table).
pub const NOT_ON_APPLE: &[(&str, &str)] = &[
    // General
    ("general.homepage", "no Home button; a new tab opens the start page"),
    ("links.external_in_new_window", "the system decides how links from other apps open"),
    ("preferences.languages.spellcheck", "WKWebView has no public spell checking switch"),
    // Appearance
    ("preferences.accessibility.force_dark_skip_dark_pages", "WebKit cannot tell dark pages"),
    ("preferences.accessibility.increase_contrast", "follows the system's Increase Contrast"),
    ("preferences.accessibility.reduce_motion", "follows the system's Reduce Motion"),
    ("preferences.accessibility.announce_downloads", "the system announces notifications"),
    ("preferences.fonts.standard", "WKWebView cannot change a page's font families"),
    ("preferences.fonts.serif", "WKWebView cannot change a page's font families"),
    ("preferences.fonts.sans_serif", "WKWebView cannot change a page's font families"),
    ("preferences.fonts.fixed", "WKWebView cannot change a page's font families"),
    ("preferences.fonts.fixed_size", "WKWebView has no fixed-width size"),
    // Tabs
    ("layout.tab_bar", "the Apple tab bar has one layout"),
    ("tabs.close_after_days", "tabs keep no last-used date yet"),
    ("tabs.freeze_after_minutes", "WebKit suspends and frees background pages itself"),
    ("tabs.discard_after_minutes", "WebKit suspends and frees background pages itself"),
    ("tabs.limit_memory", "WebKit suspends and frees background pages itself"),
    ("tabs.keep_media_awake", "the system decides what plays in the background"),
    ("tabs.keep_width_while_closing", "desktop tab strip"),
    ("tabs.middle_click_closes_tab", "desktop tab strip"),
    ("tabs.new_tab_joins_group", "desktop tab strip"),
    ("tabs.group_chips_in_bar", "desktop tab strip"),
    ("tabs.remember_site_mute", "WebKit has no per-site mute memory"),
    ("layout.hide_single_tab_bar", "the Apple tab bar has one layout"),
    // Start page: the Apple start page shows favourites, bookmarks, reading list and Shields
    ("home.show_search", "the address field is the search field"),
    ("home.show_clock", "no clock on the Apple start page"),
    ("home.clock_format", "no clock on the Apple start page"),
    ("home.show_notes", "no notes on the Apple start page"),
    ("home.show_weather", "no weather on the Apple start page"),
    ("home.weather_position", "no weather on the Apple start page"),
    ("home.weather_units", "no weather on the Apple start page"),
    ("home.show_greeting", "no greeting on the Apple start page"),
    ("home.greeting_variety", "no greeting on the Apple start page"),
    ("home.background_rotation", "one fixed background on the Apple start page"),
    ("home.live_wallpapers", "no animated wallpapers on the Apple start page"),
    ("home.neutral_ground", "no chrome colour on the Apple start page"),
    // Privacy
    ("safe_browsing.check_subframes", "WebKit's own Safe Browsing check has no such option"),
    ("safe_browsing.heuristics", "WebKit's own Safe Browsing check has no such option"),
    ("privacy.lock_private_tabs", "private tabs are not locked on Apple"),
    ("privacy.prompt_unlock_on_open", "private tabs are not locked on Apple"),
    // Passwords: logins are filled into pages on Apple; addresses, cards and passkeys are not
    ("autofill.addresses", "addresses and cards are not filled into pages on Apple yet"),
    ("autofill.cards", "addresses and cards are not filled into pages on Apple yet"),
    ("autofill.allow_insecure", "addresses and cards are not filled into pages on Apple yet"),
    ("autofill.highlight_filled", "addresses and cards are not filled into pages on Apple yet"),
    ("autofill.offer_to_save", "addresses and cards are not filled into pages on Apple yet"),
    ("passkeys.enabled", "passkeys are the system's (WebKit)"),
    ("passkeys.require_unlock", "passkeys are the system's (WebKit)"),
    ("passkeys.offer_in_fields", "passkeys are the system's (WebKit)"),
    ("passkeys.save_in_private", "passkeys are the system's (WebKit)"),
    // Websites
    ("permissions.screen_sharing", "WKWebView has no screen sharing"),
    ("permissions.notifications", "WKWebView shows no web notifications"),
    ("permissions.clipboard", "WebKit asks for the clipboard itself"),
    ("permissions.other", "no other permission prompts in WKWebView"),
    ("preferences.site.insecure_content", "WebKit always blocks insecure active content"),
    // Media: Axion's own player is a desktop feature (the Playlist plays in the system's player)
    ("media.skip_seconds", "WebKit's player is the system's"),
    ("media.default_playback_speed", "WebKit's player is the system's"),
    ("playlist.remember_volume", "the system player keeps its own volume"),
    ("media.auto_pip_on_tab_switch", "the system decides Picture in Picture"),
    ("media.caption_language", "WebKit's player is the system's"),
    ("media.now_playing_card", "no Now Playing card on Apple"),
    ("media.now_playing_video", "no Now Playing card on Apple"),
    ("playlist.auto_download", "no Playlist downloads on Apple yet"),
    ("playlist.keep_downloads_days", "no Playlist downloads on Apple yet"),
    ("playlist.remove_watched_downloads", "no Playlist downloads on Apple yet"),
    ("media.download_max_height", "no video downloader on Apple yet"),
    ("media.download_failure_notification", "no video downloader on Apple yet"),
    ("media.fullscreen_title", "Axion's own fullscreen player is a desktop feature"),
    ("media.detect_previews", "Axion's own player is a desktop feature"),
    ("media.hide_controls_after_seconds", "Axion's own player is a desktop feature"),
    ("media.download_failure_group_seconds", "no video downloader on Apple yet"),
    ("playlist.quick_action", "no Playlist button on Apple"),
    ("playlist.delete_files_on_remove", "no Playlist downloads on Apple yet"),
    // Search
    ("address.suggest_downloads", "the Apple suggestion list has no downloads section"),
    // Keyboard and trackpad
    ("input.ctrl_scroll_zoom", "no Ctrl+scroll zoom in WKWebView"),
    ("input.ctrl_wheel_page_first", "no Ctrl+scroll zoom in WKWebView"),
    // Advanced
    ("preferences.performance.energy_saver", "the system manages energy"),
    ("preferences.secure_dns.mode", "the system's DNS settings apply"),
    ("network.kill_switch", "no routing layer on Apple"),
    ("network.leak_protection", "no routing layer on Apple"),
    ("network.connect_at_start", "no routing layer on Apple"),
    ("network.show_chip", "no routing layer on Apple"),
    ("network.session_route_persist", "no routing layer on Apple"),
    ("network.strict_dns", "no routing layer on Apple"),
    ("network.disable_quic_when_routed", "no routing layer on Apple"),
    ("network.check_ip_url", "no routing layer on Apple"),
    ("reader.remember_per_site", "the Reader look is not remembered per site on Apple yet"),
];

/// Keys that only the iPhone and iPad apps use.
pub const MOBILE_ONLY: &[&str] = &[
    "layout.phone_bar_style",
    "layout.phone_bar_minimize_distance",
    "layout.phone_bar_restore_distance",
    "layout.phone_bar_top_zone",
    "layout.phone_surface_fade",
    "layout.phone_surface_sample_ms",
    "downloads.live_activity",
    "appearance.icon_follows_dark_mode",
];

/// Keys the iPhone and iPad apps do not use (the Mac app does).
pub const NOT_ON_MOBILE: &[&str] = &[
    // Folder sync is the Mac's (the iPhone and iPad have no folder to share with other devices yet).
    "sync.bookmarks",
    "sync.history",
    "sync.settings",
    // iOS saves into the Downloads folder the user granted once (Settings > Download Location);
    // only the Mac asks per file or picks a folder by path.
    "downloads.ask_where_to_save",
    "downloads.directory",
];

/// Keys without a row of their own that the Apple apps apply (the "All keys" list of their
/// Advanced pane shows these and no other raw key).
pub const APPLE_RAW_KEYS: &[&str] = &[
    "address.suggest_mixed_max",
    "downloads.list_limit",
    "home.background",
    "home.fetch_missing_site_icons",
    "home.max_backgrounds",
    "home.top_sites_count",
    "home.top_sites_window_days",
    "passwords.generator_length",
    "passwords.generator_symbols",
    "preferences.search_engines.max_custom",
    "security.https_fallback_minutes",
    "security.https_fallback_s",
    "shields.lists",
    "shields.page_counter_update_ms",
    "shields.page_list_max",
    "shields.resources_url",
    "sidebar.quick_access",
    "sidebar.reading_list_mark_read_on_open",
    "zoom.default_percent",
    "zoom.remember_per_site",
];

/// Whether the Apple apps apply a key that has no row.
pub fn apple_raw_key(key: &str) -> bool {
    APPLE_RAW_KEYS.contains(&key)
}

/// Every key that has a row, in the order the panes list them.
pub fn key_labels() -> &'static [KeyLabel] {
    static LABELS: OnceLock<Vec<KeyLabel>> = OnceLock::new();
    LABELS.get_or_init(build)
}

/// The row of `key`, if it has one.
pub fn key_label(key: &str) -> Option<&'static KeyLabel> {
    key_labels().iter().find(|l| l.key == key)
}

/// The category of a key without a row: none for the token sections, else `advanced`.
pub fn fallback_category(section: &str) -> &'static str {
    if HIDDEN_SECTIONS.contains(&section) { "" } else { "advanced" }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ValueKind, schema_entries};

    #[test]
    fn every_row_names_a_key_and_a_category() {
        let entries = schema_entries();
        let mut seen = std::collections::HashSet::new();
        for label in key_labels() {
            assert!(seen.insert(label.key), "{} has two rows", label.key);
            assert!(entries.iter().any(|e| e.key == label.key), "{} is no settings key", label.key);
            assert!(CATEGORIES.iter().any(|c| c.id == label.category), "{}: unknown category", label.key);
        }
    }

    #[test]
    fn choices_are_values_the_key_accepts() {
        let entries = schema_entries();
        for label in key_labels().iter().filter(|l| !l.choices.is_empty()) {
            let entry = entries.iter().find(|e| e.key == label.key).expect("key");
            for choice in &label.choices {
                let config = crate::Config::default();
                assert!(
                    crate::with_value(&config, label.key, choice.value.clone()).is_ok(),
                    "{}: {} is refused",
                    label.key,
                    choice.value
                );
            }
            let default_listed = label.choices.iter().any(|c| match (&c.value, &entry.default) {
                (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
                (a, b) => a == b,
            });
            assert!(default_listed, "{}: the default {} is not a choice", label.key, entry.default);
        }
    }

    #[test]
    fn the_search_engine_picker_lists_the_builtin_engines_and_the_users_own() {
        let label = key_label("general.search_url").expect("row");
        assert_eq!(label.choices.len(), crate::BUILTIN_SEARCH_ENGINES.len());
        assert_eq!(label.choices[0].label, "Google");
        let from = label.choices_from.expect("the user's engines");
        assert_eq!(from.key, "preferences.search_engines.custom");
        // The fields it reads are the ones an engine has.
        let engine = serde_json::to_value(crate::SearchEngine::default()).expect("engine");
        assert!(engine.get(from.label).is_some() && engine.get(from.value).is_some());
        let editor = key_label(from.key).expect("the list's row");
        assert_eq!(editor.editor, Some(Editor::SearchEngines));
        assert_eq!(editor.category, "search");
        let entry = schema_entries().into_iter().find(|e| e.key == "preferences.search_engines.custom");
        assert!(matches!(entry.map(|e| e.kind), Some(ValueKind::List)));
    }

    #[test]
    fn text_line_lists_take_a_list_of_text() {
        let entries = schema_entries();
        for key in STRING_LISTS {
            let entry = entries.iter().find(|e| e.key == *key).unwrap_or_else(|| panic!("{key} is no key"));
            assert_eq!(entry.kind, ValueKind::List, "{key}");
            assert_eq!(entry.editor, Some(Editor::Strings), "{key}");
            let config = crate::Config::default();
            let set = crate::with_value(&config, key, serde_json::json!(["a.example", "b"]));
            assert!(set.is_ok(), "{key} takes no list of text");
            let refused = crate::with_value(&config, key, serde_json::json!([1, 2]));
            assert!(refused.is_err(), "{key} takes numbers");
        }
    }

    #[test]
    fn ranges_belong_to_numbers() {
        let entries = schema_entries();
        for label in key_labels().iter().filter(|l| l.range.is_some()) {
            let entry = entries.iter().find(|e| e.key == label.key).expect("key");
            assert!(matches!(entry.kind, ValueKind::Int | ValueKind::Float), "{}", label.key);
        }
    }

    #[test]
    fn the_apple_lists_name_real_keys() {
        let entries = schema_entries();
        for (key, why) in NOT_ON_APPLE {
            assert!(key_label(key).is_some(), "{key} has no row, so it needs no entry in NOT_ON_APPLE");
            assert!(!why.is_empty(), "{key}: say why");
            assert!(key_label(key).is_some_and(|l| l.desktop_only), "{key} is not marked");
        }
        for key in MOBILE_ONLY {
            assert!(entries.iter().any(|e| e.key == *key), "{key} is no settings key");
            assert!(!NOT_ON_APPLE.iter().any(|(k, _)| k == key), "{key} is hidden everywhere");
        }
        for key in APPLE_RAW_KEYS {
            assert!(entries.iter().any(|e| e.key == *key), "{key} is no settings key");
        }
    }

    #[test]
    fn every_visible_section_has_a_title() {
        for entry in schema_entries() {
            if fallback_category(&entry.section).is_empty() {
                continue;
            }
            assert!(section_title(&entry.section).is_some(), "section {} has no title", entry.section);
        }
    }
}

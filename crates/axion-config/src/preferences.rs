//! Browser preferences: the defaults for what sites may do, languages and spelling, web
//! fonts, what opens at start, the search engine list, performance and energy saving, secure
//! DNS and accessibility (`[preferences.*]`). Settings pages: Site Settings, Languages &
//! Fonts, Startup & Search, Performance & Accessibility.
//!
//! Per-site choices (a site that may not run JavaScript, a muted site) are not here: they
//! live in the profile (`axion-store`, per-site settings), like Shields levels and zoom.

use serde::{Deserialize, Serialize};

/// What a site may do: let it, or not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentChoice {
    #[default]
    Allow,
    Block,
}

impl ContentChoice {
    pub fn allows(self) -> bool {
        self == ContentChoice::Allow
    }
}

/// Defaults for what sites may do. A site can have its own choice (Settings › Site Settings ›
/// the site). Shields keeps deciding ads, trackers, third-party cookies and popups that a
/// page opens without a click: none of these defaults weakens it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SiteDefaults {
    /// Run the JavaScript of pages. Blocked: pages show no scripted content.
    pub javascript: ContentChoice,
    /// Show images.
    pub images: ContentChoice,
    /// Popups and new tabs a page opens by itself. `block` (the default) leaves the decision to
    /// Shields (a popup you open with a click still opens); `allow` lets every page open them.
    pub popups: ContentChoice,
    /// Start playing audio and video without a click. Applies as far as Chromium honours it.
    pub autoplay: ContentChoice,
    /// Load insecure (http) content in secure (https) pages. `block` is the safe default.
    pub insecure_content: ContentChoice,
    /// Let sites store cookies. Shields' third-party cookie rule applies on top.
    pub cookies: ContentChoice,
}

impl Default for SiteDefaults {
    fn default() -> Self {
        Self {
            javascript: ContentChoice::Allow,
            images: ContentChoice::Allow,
            popups: ContentChoice::Block,
            autoplay: ContentChoice::Allow,
            insecure_content: ContentChoice::Block,
            cookies: ContentChoice::Allow,
        }
    }
}

/// Languages the web is asked for, and the spell checker.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Languages {
    /// Preferred languages in order (`en-US`, `de`): sent as `Accept-Language` and used by
    /// sites to pick a language. Empty: Chromium's choice (the interface language).
    pub accept: Vec<String>,
    /// Check spelling in text fields.
    pub spellcheck: bool,
    /// Dictionaries to check with (`en-US`). Empty: the preferred languages, else `en-US`.
    pub spellcheck_languages: Vec<String>,
    /// Words the user added ("Add to dictionary" in the context menu).
    pub custom_words: Vec<String>,
    /// At most this many languages are kept in each list.
    pub max_languages: u32,
    /// At most this many custom words are kept.
    pub max_custom_words: u32,
}

impl Default for Languages {
    fn default() -> Self {
        Self {
            accept: Vec::new(),
            spellcheck: true,
            spellcheck_languages: Vec::new(),
            custom_words: Vec::new(),
            max_languages: 12,
            max_custom_words: 500,
        }
    }
}

/// May Axion fetch spell checking dictionaries (`.bdic`) from the internet?
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DictionaryDownload {
    /// Only when the user clicks Download in Settings (nothing is ever fetched silently).
    #[default]
    Ask,
    /// Never: dictionaries are only copied from a Chromium or Chrome installed here.
    Never,
}

/// How the spell checker gets its dictionaries. The on/off switch, the languages and the
/// custom words are `preferences.languages`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Spellcheck {
    /// Whether the Download buttons of Settings may fetch a dictionary.
    pub download_dictionaries: DictionaryDownload,
    /// Where dictionaries are downloaded from (the file name is appended). Chromium's own
    /// dictionary host; never contacted unless the user clicks Download.
    pub dictionary_url: String,
    /// At most this many suggestions in the context menu.
    pub max_suggestions: u32,
    /// Dictionaries larger than this (KB) are refused when downloading.
    pub max_dictionary_kb: u32,
    /// Seconds to wait for a dictionary download.
    pub download_timeout_secs: u32,
    /// Folders with `Dictionaries` of an installed Chromium or Chrome, relative to the home
    /// folder, that a dictionary can be copied from.
    pub local_sources: Vec<String>,
}

impl Default for Spellcheck {
    fn default() -> Self {
        Self {
            download_dictionaries: DictionaryDownload::Ask,
            dictionary_url: "https://redirector.gvt1.com/edgedl/chrome/dict/".into(),
            max_suggestions: 5,
            max_dictionary_kb: 8192,
            download_timeout_secs: 60,
            local_sources: [
                ".config/chromium/Dictionaries",
                ".config/google-chrome/Dictionaries",
                ".config/BraveSoftware/Brave-Browser/Dictionaries",
                ".config/microsoft-edge/Dictionaries",
                ".config/vivaldi/Dictionaries",
            ]
            .map(String::from)
            .into(),
        }
    }
}

/// Fonts of web pages. Empty family: the page's or Chromium's own default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Fonts {
    pub standard: String,
    pub serif: String,
    pub sans_serif: String,
    pub fixed: String,
    /// Default text size (px), 9-72.
    pub size: u32,
    /// Size of fixed-width text (px), 9-72.
    pub fixed_size: u32,
    /// No text smaller than this (px); 0: no minimum.
    pub minimum_size: u32,
    /// Fallback encoding for pages that don't name one (`ISO-8859-1`, `windows-1252`...).
    /// Empty: Chromium's default.
    pub encoding: String,
}

impl Default for Fonts {
    fn default() -> Self {
        Self {
            standard: String::new(),
            serif: String::new(),
            sans_serif: String::new(),
            fixed: String::new(),
            size: 16,
            fixed_size: 13,
            minimum_size: 0,
            encoding: String::new(),
        }
    }
}

/// What opens when Axion starts, beyond `[tabs] restore_session` (reopen last session's tabs,
/// else the start page).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Startup {
    /// Open `pages` at start instead of the last session or the start page.
    pub open_pages: bool,
    /// The pages `open_pages` opens, in order (one tab each).
    pub pages: Vec<String>,
    /// At most this many pages.
    pub max_pages: u32,
}

impl Default for Startup {
    fn default() -> Self {
        Self { open_pages: false, pages: Vec::new(), max_pages: 12 }
    }
}

/// A search engine of the user's own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SearchEngine {
    pub name: String,
    /// Typed before a query in the address field: `@wiki rust` searches this engine. Starts
    /// with `@` or is a plain word.
    pub keyword: String,
    /// The search address; `{}` (or `%s`) is replaced by the query.
    pub url: String,
}

/// The search engine list (Axion's built-in engines are always there).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SearchEngines {
    pub custom: Vec<SearchEngine>,
    /// A keyword before a query searches that engine (`@google cats`).
    pub keywords: bool,
    /// At most this many custom engines.
    pub max_custom: u32,
}

impl Default for SearchEngines {
    fn default() -> Self {
        Self { custom: Vec::new(), keywords: true, max_custom: 20 }
    }
}

/// When Energy Saver is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnergySaver {
    #[default]
    Off,
    /// While the computer runs on battery.
    OnBattery,
    Always,
}

/// Memory and energy saving beyond the tab rules of `[tabs]`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Performance {
    /// Sites whose tabs are never frozen or discarded (a site and its subdomains).
    pub memory_saver_exceptions: Vec<String>,
    /// Energy Saver caps the page frame rate (and lets the window idle sooner).
    pub energy_saver: EnergySaver,
    /// Page frame rate while Energy Saver is on.
    pub energy_saver_fps: u32,
    /// How often the battery is looked at (seconds).
    pub battery_check_seconds: u32,
    /// At most this many exceptions.
    pub max_exceptions: u32,
}

impl Default for Performance {
    fn default() -> Self {
        Self {
            memory_saver_exceptions: Vec::new(),
            energy_saver: EnergySaver::Off,
            energy_saver_fps: 30,
            battery_check_seconds: 30,
            max_exceptions: 50,
        }
    }
}

impl Performance {
    /// Whether the tab at `url` is exempt from freezing and discarding.
    pub fn memory_saver_exempt(&self, url: &str) -> bool {
        if self.memory_saver_exceptions.is_empty() {
            return false;
        }
        let Some(host) = url.split_once("://").and_then(|(_, rest)| rest.split(['/', '?', '#']).next())
        else {
            return false;
        };
        let host = host.rsplit('@').next().unwrap_or(host);
        let host = host
            .rsplit_once(':')
            .filter(|(_, p)| p.chars().all(|c| c.is_ascii_digit()))
            .map_or(host, |(h, _)| h);
        let host = host.to_ascii_lowercase();
        self.memory_saver_exceptions.iter().any(|site| {
            let site = site.trim().to_ascii_lowercase();
            !site.is_empty() && (host == site || host.ends_with(&format!(".{site}")))
        })
    }
}

/// How host names are looked up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DnsMode {
    /// Chromium's default: encrypted DNS when the system's resolver offers it.
    #[default]
    Automatic,
    Off,
    /// Always the resolver at `template`; names are not looked up without it.
    Custom,
}

/// Secure DNS (DNS over HTTPS). Off while a connection routes the traffic (it would resolve
/// names outside the route).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SecureDns {
    pub mode: DnsMode,
    /// The resolver's address (an `https://` URI template) for `custom`.
    pub template: String,
}

impl Default for SecureDns {
    fn default() -> Self {
        Self { mode: DnsMode::Automatic, template: String::new() }
    }
}

/// Resolvers the Settings page offers (name, URI template).
pub const DNS_PROVIDERS: [(&str, &str); 4] = [
    ("Cloudflare", "https://chrome.cloudflare-dns.com/dns-query"),
    ("Google", "https://dns.google/dns-query"),
    ("Quad9", "https://dns.quad9.net/dns-query"),
    ("Mullvad", "https://dns.mullvad.net/dns-query"),
];

impl Accessibility {
    /// Whether force dark mode darkens `host`: on, and the site is not one of the exceptions.
    pub fn darkens(&self, host: &str) -> bool {
        self.force_dark && !self.force_dark_off_for(host)
    }

    /// Whether `host` (or a parent domain of it) is on the exception list.
    pub fn force_dark_off_for(&self, host: &str) -> bool {
        let host = host.trim_start_matches("www.").to_ascii_lowercase();
        self.force_dark_sites_off.iter().any(|site| {
            let site = site.trim().trim_start_matches("www.").to_ascii_lowercase();
            !site.is_empty() && (host == site || host.ends_with(&format!(".{site}")))
        })
    }
}

/// When Axion's own interface (toolbar, tabs, sidebar, sheets, Settings) is exposed to screen
/// readers and other assistive technologies (AT-SPI on Linux, UI Automation on Windows).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssistiveTech {
    /// Only while an assistive technology listens: the interface's tree is built when one asks
    /// for it, so there is no cost otherwise.
    #[default]
    Auto,
    /// Always kept up to date (testing with accessibility inspectors).
    On,
    /// Never exposed (no accessibility bus connection at all).
    Off,
}

/// Accessibility of web content and of the interface.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Accessibility {
    /// Screen reader support for Axion's interface. Applies to windows opened afterwards.
    pub enabled: AssistiveTech,
    /// Screen readers announce finished and failed downloads.
    pub announce_downloads: bool,
    /// Screen readers read and operate web pages: Chromium's accessibility tree of the visible
    /// tab joins the window's tree. Only computed while a screen reader listens.
    pub page_content: bool,
    /// The most nodes of a page handed to screen readers (the rest of a huge page is left
    /// out, in document order).
    pub page_max_nodes: u32,
    /// How often (ms) the page's scroll position is read while a screen reader listens and
    /// the page changes (Chromium does not report scrolling): keeps the page's node positions
    /// right.
    pub page_scroll_poll_ms: u32,
    /// The least time (ms) between two updates of a page's tree for screen readers (a page
    /// that changes all the time is converted that often).
    pub page_update_ms: u32,
    /// Darken pages that have no dark theme of their own (Chromium's force dark mode) while
    /// the scheme is dark. Applies at once, to open pages too.
    pub force_dark: bool,
    /// Sites that are never darkened (`example.com` covers its subdomains).
    pub force_dark_sites_off: Vec<String>,
    /// Leave pages alone that already paint a dark background of their own (Discord, GitHub
    /// dark, ...): the filter would invert their masks, SVG images and colours a second time.
    pub force_dark_skip_dark_pages: bool,
    /// Caret browsing (a text cursor on pages, F7). Applies after a restart.
    pub caret_browsing: bool,
    /// Axion's own interface: opaque, frosted surfaces instead of glass.
    pub reduce_transparency: bool,
    /// Contrasting borders and mostly black or white chrome (implies Reduce Transparency).
    pub increase_contrast: bool,
    /// Calm, critically damped animations; morphs become cross-fades.
    pub reduce_motion: bool,
    /// Borders around controls and panels.
    pub show_borders: bool,
}

impl Default for Accessibility {
    fn default() -> Self {
        Self {
            enabled: AssistiveTech::Auto,
            announce_downloads: true,
            page_content: true,
            page_max_nodes: 50_000,
            page_scroll_poll_ms: 300,
            page_update_ms: 100,
            force_dark: false,
            force_dark_sites_off: Vec::new(),
            force_dark_skip_dark_pages: true,
            caret_browsing: false,
            reduce_transparency: false,
            increase_contrast: false,
            reduce_motion: false,
            show_borders: false,
        }
    }
}

/// `[preferences]`: see the module docs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    pub site: SiteDefaults,
    pub languages: Languages,
    pub fonts: Fonts,
    pub startup: Startup,
    pub search_engines: SearchEngines,
    pub performance: Performance,
    pub secure_dns: SecureDns,
    pub accessibility: Accessibility,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_keep_chromiums_behaviour() {
        let p = Preferences::default();
        assert!(p.site.javascript.allows() && p.site.images.allows() && p.site.cookies.allows());
        assert!(!p.site.popups.allows() && !p.site.insecure_content.allows());
        assert_eq!(p.secure_dns.mode, DnsMode::Automatic);
        assert_eq!(p.performance.energy_saver, EnergySaver::Off);
        assert!(!p.accessibility.force_dark && !p.startup.open_pages);
        assert!(p.accessibility.force_dark_sites_off.is_empty());
        assert!(p.accessibility.force_dark_skip_dark_pages);
        // The interface's accessibility tree costs nothing until a screen reader asks for it.
        assert_eq!(p.accessibility.enabled, AssistiveTech::Auto);
        assert!(p.accessibility.announce_downloads);
        // Pages are read too, within a node cap.
        assert!(p.accessibility.page_content);
        assert!(p.accessibility.page_max_nodes >= 10_000);
        assert!(p.accessibility.page_scroll_poll_ms > 0);
    }

    #[test]
    fn assistive_tech_reads_from_toml() {
        let a: Accessibility =
            toml::from_str("enabled = \"off\"\nannounce_downloads = false").expect("parses");
        assert_eq!(a.enabled, AssistiveTech::Off);
        assert!(!a.announce_downloads);
        let a: Accessibility = toml::from_str("enabled = \"on\"").expect("parses");
        assert_eq!(a.enabled, AssistiveTech::On);
    }

    #[test]
    fn force_dark_exceptions_cover_subdomains() {
        let mut a = Accessibility { force_dark: true, ..Accessibility::default() };
        assert!(a.darkens("example.com"));
        a.force_dark_sites_off = vec!["Example.com".into(), String::new()];
        assert!(!a.darkens("example.com") && !a.darkens("www.example.com") && !a.darkens("a.example.com"));
        assert!(a.darkens("notexample.com") && a.darkens("example.org"));
        a.force_dark = false;
        assert!(!a.darkens("example.org"));
    }

    #[test]
    fn partial_toml_falls_back_to_defaults() {
        let p: Preferences = toml::from_str("[site]\njavascript = \"block\"\n[fonts]\nsize = 18\n").unwrap();
        assert_eq!(p.site.javascript, ContentChoice::Block);
        assert!(p.site.images.allows());
        assert_eq!((p.fonts.size, p.fonts.fixed_size), (18, 13));
        let text = toml::to_string(&Preferences::default()).unwrap();
        assert_eq!(toml::from_str::<Preferences>(&text).unwrap(), Preferences::default());
    }

    #[test]
    fn memory_saver_exceptions_cover_subdomains_only() {
        let p = Performance {
            memory_saver_exceptions: vec!["Example.com".into(), "".into()],
            ..Default::default()
        };
        assert!(p.memory_saver_exempt("https://example.com/a"));
        assert!(p.memory_saver_exempt("https://mail.example.com:8443/x?y"));
        assert!(!p.memory_saver_exempt("https://notexample.com/"));
        assert!(!p.memory_saver_exempt("axion://home/"));
        assert!(!Performance::default().memory_saver_exempt("https://example.com/"));
    }

    #[test]
    fn dictionaries_are_never_fetched_unasked() {
        let s = Spellcheck::default();
        assert_eq!(s.download_dictionaries, DictionaryDownload::Ask);
        assert!(s.dictionary_url.starts_with("https://"));
        assert_eq!(s.max_suggestions, 5);
        let never: Spellcheck = toml::from_str("download_dictionaries = \"never\"").unwrap();
        assert_eq!(never.download_dictionaries, DictionaryDownload::Never);
        assert!(toml::from_str::<Spellcheck>("download_dictionaries = \"always\"").is_err());
        assert_eq!(toml::from_str::<Spellcheck>("").unwrap(), s);
    }
}

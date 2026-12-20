//! The settings schema. Defaults come from the design system ("Foundations" board).

use serde::{Deserialize, Serialize};

use crate::{Color, Controls, Glass, Motion, ThemeTokens};

/// All of Axion's settings. Every section and key is optional in `config.toml`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub general: General,
    pub home: Home,
    pub appearance: Appearance,
    pub colors: Colors,
    pub theme: ThemeTokens,
    pub glass: Glass,
    pub motion: Motion,
    pub controls: Controls,
    pub radii: Radii,
    pub layout: Layout,
    /// The toolbar's buttons and their order.
    pub toolbar: crate::Toolbar,
    pub privacy: Privacy,
    pub permissions: Permissions,
    pub shields: Shields,
    pub network: Network,
    pub tabs: Tabs,
    pub links: Links,
    pub media: Media,
    pub hardware: Hardware,
    pub playlist: Playlist,
    pub reader: Reader,
    pub translation: Translation,
    pub downloads: Downloads,
    pub data: Data,
    pub logging: Logging,
    pub passwords: Passwords,
    pub autofill: Autofill,
    pub passkeys: crate::Passkeys,
    pub accounts: Accounts,
    pub import: Import,
    pub sync: SyncSettings,
    pub find: Find,
    pub zoom: Zoom,
    pub input: Input,
    pub command_palette: CommandPalette,
    pub search_everything: SearchEverything,
    pub address: Address,
    pub voice: Voice,
    pub print: Print,
    pub pdf: Pdf,
    pub screenshot: Screenshot,
    pub devtools: DevTools,
    pub clipboard: Clipboard,
    pub link_preview: LinkPreview,
    pub sidebar: Sidebar,
    pub history: History,
    pub lists: Lists,
    pub window: WindowBehavior,
    pub ui: Ui,
    pub updates: Updates,
    pub extensions: Extensions,
    pub security: crate::Security,
    pub safe_browsing: crate::SafeBrowsing,
    pub preferences: crate::Preferences,
    pub spellcheck: crate::Spellcheck,
    pub internal: crate::Internal,
    /// The user's keyboard shortcuts: action name → chord (`new_tab = "Ctrl+T"`, `""` for
    /// none). Actions not listed keep their default (see `keymap.rs`); Settings › Keyboard
    /// writes them.
    pub keymap: std::collections::BTreeMap<String, String>,
}

/// Importing bookmarks and history from other browsers (Settings › Data & Downloads).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Import {
    /// At most this many history entries are imported per browser profile, the most recently
    /// visited first.
    pub max_history_items: u32,
    /// At most this many bookmarks are imported per profile or file.
    pub max_bookmarks: u32,
    /// Browser databases larger than this are not imported (MB; they are copied first, so
    /// this much temporary space is needed).
    pub max_database_mb: u32,
    /// Bookmark files (HTML, JSON) larger than this are refused (MB).
    pub max_file_mb: u32,
    /// Import the sites' icons too (from the other browser's icon database, or from the
    /// `ICON` attributes of an exported bookmarks file), so imported bookmarks and history
    /// show them at once. The default of the "Import site icons" choice in Settings.
    pub favicons: bool,
    /// An icon image larger than this is skipped (bytes).
    pub max_favicon_bytes: u32,
    /// At most this many icons (one per site) are imported per browser profile or file.
    pub max_favicons: u32,
    /// A file import writes this many entries per database transaction and reports progress
    /// after each batch.
    pub batch_size: u32,
    /// A history file (Settings > General > Import History) is read up to this many entries.
    pub max_file_history_items: u32,
}

impl Default for Import {
    fn default() -> Self {
        Self {
            max_history_items: 20_000,
            max_bookmarks: 50_000,
            max_database_mb: 512,
            max_file_mb: 64,
            favicons: true,
            max_favicon_bytes: 256 * 1024,
            max_favicons: 10_000,
            batch_size: 5_000,
            max_file_history_items: 5_000_000,
        }
    }
}

/// Optional encrypted sync through a folder you choose (Settings > Account > Sync): no server,
/// no account. Off by default. The passphrase is never stored.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SyncSettings {
    pub enabled: bool,
    /// The folder every device writes its encrypted file into (Syncthing, Nextcloud, a USB
    /// stick, ...). Empty: none chosen.
    pub folder: String,
    /// Sync bookmarks (and the reading list).
    pub bookmarks: bool,
    /// Sync browsing history (off by default: it is a lot of private data).
    pub history: bool,
    /// Sync settings, search engines, per-site settings and the toolbar layout.
    pub settings: bool,
    /// Sync saved passwords as the vault's already-encrypted entries. Passwords of this
    /// device's vault are bound to its device key, so this is only useful between vaults that
    /// share one; off by default.
    pub include_passwords: bool,
    /// Sync at most this often (seconds; also the least time between two writes of this
    /// device's file). "Sync Now" ignores it.
    pub interval_seconds: u32,
    /// At most this many history entries are synced (the most recently visited).
    pub max_history_items: u32,
    /// Files in the folder larger than this are ignored (MB).
    pub max_file_mb: u32,
    /// A deletion is remembered this many days so that devices that were away learn of it.
    pub tombstone_days: u32,
    /// Argon2id memory for this device's file (MiB), and passes. Other devices' files carry
    /// their own values.
    pub kdf_memory_mb: u32,
    pub kdf_iterations: u32,
}

impl Default for SyncSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            folder: String::new(),
            bookmarks: true,
            history: false,
            settings: true,
            include_passwords: false,
            interval_seconds: 30,
            max_history_items: 20_000,
            max_file_mb: 64,
            tombstone_days: 90,
            kdf_memory_mb: 64,
            kdf_iterations: 3,
        }
    }
}

/// Account profile pictures.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Accounts {
    /// A chosen picture is cropped to a square and scaled to this many pixels per side
    /// (stored as PNG in the account's directory).
    pub avatar_size_px: u32,
    /// Larger picture files are refused (MB).
    pub avatar_max_mb: u32,
}

impl Default for Accounts {
    fn default() -> Self {
        Self { avatar_size_px: 256, avatar_max_mb: 20 }
    }
}

/// Axion's own start page, served at this address.
pub const START_PAGE_URL: &str = "axion://home/";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct General {
    /// Page opened in new windows and tabs (`axion://home/`: Axion's start page).
    pub homepage: String,
    /// Search URL; `{}` is replaced by the URL-encoded query.
    pub search_url: String,
    /// Language of Axion's own interface (applied when Axion starts).
    pub language: UiLanguage,
    /// The first-run introduction has been finished or skipped (false on a fresh install: it
    /// shows once; Settings › General › Show Welcome Tour runs it again). Accounts that
    /// existed before the tour was added count as done.
    pub onboarding_done: bool,
    /// Linux: add Axion to the application menu at start (a per-user `axion.desktop` and the
    /// icon set in `$XDG_DATA_HOME`), which is what gives the window its icon on Wayland.
    /// Off: Axion leaves the desktop entry alone (and removes nothing).
    pub desktop_integration: bool,
    /// A second `axion` launch (a link opened from another app, `axion URL`) hands its URLs to
    /// the running window of the same account and exits, instead of starting a second browser
    /// on the same profile. Off: every launch tries to start its own browser.
    pub single_instance: bool,
    /// A link handed over by another launch while this window is fullscreen opens in a new
    /// window instead of ending the fullscreen with a new tab.
    pub fullscreen_link_new_window: bool,
    /// A second `axion` launch (`axion URL`, a link from another app) always opens a new window
    /// instead of a tab in the running one. Off: a new tab (a new window only in fullscreen,
    /// see `fullscreen_link_new_window`).
    pub launch_new_window: bool,
    /// A launch without any URL (the task bar's or launcher's plain Axion entry) while Axion is
    /// already running opens a new window: a minimised window cannot be raised on Wayland.
    pub launch_empty_new_window: bool,
    /// History and Downloads open as sheets over the window (like Settings and
    /// Passwords). Off: they are lists in the sidebar.
    pub list_sheets: bool,
    /// Right clicks on the chrome (sidebar rows, toolbar buttons, tiles, players, settings rows,
    /// extensions, the network chip) open a context menu. Off: only tabs, bookmarks and the page
    /// keep theirs.
    pub context_menus: bool,
}

/// Which language the interface is shown in. The values are the language tags of
/// `axion-i18n`'s registry (`en`, `de`, `es`, `fr`, `tr`, `ja`, `pt-BR`, `it`, `ru`, `zh-Hans`,
/// `ko`, `nl`, `pl`), or `system`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UiLanguage {
    /// The system's (`LC_ALL`/`LC_MESSAGES`/`LANGUAGE`/`LANG`), English when unsupported.
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "en")]
    English,
    #[serde(rename = "de")]
    German,
    #[serde(rename = "es")]
    Spanish,
    #[serde(rename = "fr")]
    French,
    #[serde(rename = "tr")]
    Turkish,
    #[serde(rename = "ja")]
    Japanese,
    #[serde(rename = "pt-BR")]
    PortugueseBrazil,
    #[serde(rename = "it")]
    Italian,
    #[serde(rename = "ru")]
    Russian,
    #[serde(rename = "zh-Hans")]
    ChineseSimplified,
    #[serde(rename = "ko")]
    Korean,
    #[serde(rename = "nl")]
    Dutch,
    #[serde(rename = "pl")]
    Polish,
}

impl UiLanguage {
    /// Every choice, "system" first (the order the pickers list them in).
    pub const ALL: [UiLanguage; 14] = [
        UiLanguage::System,
        UiLanguage::English,
        UiLanguage::German,
        UiLanguage::Spanish,
        UiLanguage::French,
        UiLanguage::Turkish,
        UiLanguage::Japanese,
        UiLanguage::PortugueseBrazil,
        UiLanguage::Italian,
        UiLanguage::Russian,
        UiLanguage::ChineseSimplified,
        UiLanguage::Korean,
        UiLanguage::Dutch,
        UiLanguage::Polish,
    ];
}

/// The homepage Axion used before it had its own start page; configs that still carry it (or
/// none at all) get the start page.
const OLD_DEFAULT_HOMEPAGE: &str = "https://duckduckgo.com/";

impl General {
    /// The homepage in effect: the user's own URL, or Axion Home when none is set.
    pub fn effective_homepage(&self) -> &str {
        let home = self.homepage.trim();
        if home.is_empty() { START_PAGE_URL } else { home }
    }

    /// Text for the settings field: empty while the default applies, so its placeholder shows.
    pub fn homepage_field_text(&self) -> &str {
        if self.effective_homepage() == START_PAGE_URL { "" } else { self.homepage.trim() }
    }

    /// Stores what the user typed; blank returns to the default (Axion Home).
    pub fn set_homepage(&mut self, typed: &str) {
        let typed = typed.trim();
        self.homepage = if typed.is_empty() { START_PAGE_URL.into() } else { typed.into() };
    }

    /// An empty homepage or the old default becomes Axion's start page.
    pub fn upgrade_homepage(&mut self) {
        if self.homepage.trim().is_empty() || self.homepage == OLD_DEFAULT_HOMEPAGE {
            self.homepage = START_PAGE_URL.into();
        }
    }
}

impl Default for General {
    fn default() -> Self {
        Self {
            homepage: START_PAGE_URL.into(),
            search_url: "https://www.google.com/search?q={}".into(),
            language: UiLanguage::System,
            onboarding_done: false,
            desktop_integration: true,
            single_instance: true,
            fullscreen_link_new_window: true,
            launch_new_window: false,
            launch_empty_new_window: true,
            list_sheets: true,
            context_menus: true,
        }
    }
}

#[cfg(test)]
mod language_tests {
    use super::*;

    #[test]
    fn every_language_round_trips_through_toml() {
        for language in UiLanguage::ALL {
            let general = General { language, ..General::default() };
            let text = toml::to_string(&general).unwrap();
            let back: General = toml::from_str(&text).unwrap();
            assert_eq!(back.language, language, "{text}");
        }
        let general: General = toml::from_str("language = \"pt-BR\"").unwrap();
        assert_eq!(general.language, UiLanguage::PortugueseBrazil);
        let general: General = toml::from_str("language = \"zh-Hans\"").unwrap();
        assert_eq!(general.language, UiLanguage::ChineseSimplified);
        // Existing files keep working.
        let general: General = toml::from_str("language = \"system\"").unwrap();
        assert_eq!(general.language, UiLanguage::System);
    }

    #[test]
    fn all_lists_each_variant_once() {
        let mut seen = std::collections::HashSet::new();
        for language in UiLanguage::ALL {
            assert!(seen.insert(toml::to_string(&General { language, ..General::default() }).unwrap()));
        }
        assert_eq!(UiLanguage::ALL[0], UiLanguage::System);
    }
}

#[cfg(test)]
mod homepage_tests {
    use super::*;

    #[test]
    fn effective_homepage_resolution() {
        let mut g = General::default();
        assert_eq!(g.effective_homepage(), START_PAGE_URL);
        assert_eq!(g.homepage_field_text(), "");
        g.set_homepage("  https://start.example/ ");
        assert_eq!(g.effective_homepage(), "https://start.example/");
        assert_eq!(g.homepage_field_text(), "https://start.example/");
        g.set_homepage("   ");
        assert_eq!(g, General::default());
        g.homepage = String::new();
        assert_eq!(g.effective_homepage(), START_PAGE_URL);
    }
}

#[cfg(test)]
mod devtools_tests {
    use super::*;

    #[test]
    fn developer_tools_default_on_and_switchable() {
        assert!(Config::default().devtools.enabled);
        let config: Config = toml::from_str("[devtools]\nenabled = false\n").unwrap();
        assert!(!config.devtools.enabled);
    }

    #[test]
    fn responsive_mode_keys_have_defaults_and_load() {
        let d = Config::default().devtools;
        assert_eq!(d.responsive_mode_default_preset, "iphone-15");
        assert!(d.responsive_mode_show_frame && d.responsive_mode_remember);
        let text =
            "[devtools]\nresponsive_mode_default_preset = \"pixel-8\"\nresponsive_mode_show_frame = false\n";
        let config: Config = toml::from_str(text).unwrap();
        assert_eq!(config.devtools.responsive_mode_default_preset, "pixel-8");
        assert!(!config.devtools.responsive_mode_show_frame);
        assert!(config.devtools.enabled);
    }
}

#[cfg(test)]
mod network_tests {
    use super::*;
    use axion_net_types::{Connection, ConnectionKind, ProxyConfig, SiteRule, Target};

    #[test]
    fn network_defaults_are_safe_and_idle() {
        let n = Config::default().network;
        assert!(
            n.connections.is_empty() && n.default_connection.is_direct() && n.private_connection.is_none()
        );
        assert!(n.kill_switch && n.leak_protection);
        assert!(n.check_ip_url.is_empty(), "no third-party call without the user choosing one");
    }

    #[test]
    fn network_roundtrips_through_toml_without_secrets() {
        let mut c = Config::default();
        c.network.connections.push(Connection {
            id: "c-1".into(),
            name: "Office".into(),
            kind: ConnectionKind::Proxy(ProxyConfig {
                host: "p.example".into(),
                port: 1080,
                username: "me".into(),
                ..Default::default()
            }),
        });
        c.network.default_connection = Target::Connection("c-1".into());
        c.network.private_connection = Some(Target::Direct);
        c.network.site_rules.push(SiteRule { host: "example.com".into(), connection: Target::Direct });
        let text = toml::to_string(&c).unwrap();
        let network_part = text
            .split("[[network.connections]]")
            .nth(1)
            .unwrap_or_default()
            .split("\n[tabs]")
            .next()
            .unwrap_or_default();
        assert!(!network_part.to_lowercase().contains("password"), "{network_part}");
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(back.network, c.network);
        assert_eq!(back.network.routing().private, Some(Target::Direct));
        let old: Config = toml::from_str("[shields]\ndefault_level = \"off\"\n").unwrap();
        assert_eq!(old.network, Network::default(), "files without [network] load");
    }
}

/// 12- or 24-hour clock on the start page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClockFormat {
    /// From the locale (`LC_TIME` / `LANG`).
    #[default]
    Auto,
    #[serde(rename = "12h")]
    H12,
    #[serde(rename = "24h")]
    H24,
}

/// The start page (`axion://home/`): which widgets it shows. Toggled from the gear on the page
/// itself or in Settings › General.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Home {
    pub show_clock: bool,
    pub clock_format: ClockFormat,
    /// "Good morning, <account name>" under the clock.
    pub show_greeting: bool,
    /// The greeting varies beyond the time of day: weekdays and weekends, the first visit of
    /// the day, very early and very late hours, New Year and Christmas. Off: only "Good
    /// morning / afternoon / evening / night". It stays the same within an hour.
    pub greeting_variety: bool,
    pub show_search: bool,
    /// Most visited sites (and pinned ones) as tiles.
    pub show_top_sites: bool,
    /// How many tiles at most: pinned sites first, then the most visited domains.
    pub top_sites_count: u32,
    /// Only visits within this many days count towards the ranking.
    pub top_sites_window_days: u32,
    /// Tiles per row and rows per page; more tiles than fit page with dots.
    pub top_sites_columns: u32,
    pub top_sites_rows: u32,
    /// Removed (`top_sites_count` limits the tiles now); still accepted in old files.
    #[serde(skip_serializing)]
    top_sites_pages: Option<u32>,
    /// The most visited bookmarks as tiles under the top sites.
    pub show_bookmarks: bool,
    /// The Reading List's unread pages as a row on the start page (the Apple apps' start page;
    /// the desktop's start page has no such widget yet).
    pub show_reading_list: bool,
    /// How many bookmark tiles at most (1-10): the most visited bookmarks, filled up with the
    /// most recently added ones.
    pub bookmark_count: u32,
    /// Trackers & ads blocked, bandwidth and time saved.
    pub show_stats: bool,
    /// The selected background: `landscapes` (the default) shows one of Axion's built-in
    /// landscapes, a different one for every new start page; a file name is a picture in the
    /// account's backgrounds directory (`<profile>/home/backgrounds/`, where added images are
    /// copied) or one of the built-in landscapes by its name. Empty counts as `landscapes`
    /// (older files stored "no picture" as empty; the picker no longer offers it).
    pub background: String,
    /// Without a background image the start page takes the chrome's neutral ground colour
    /// (`colors.*.ground`, the tone around the page card and behind the bars), in light and
    /// dark. Off: plain white or black with the theme. Private tabs stay dark either way.
    pub neutral_ground: bool,
    /// At most this many backgrounds are kept (adding more is refused).
    pub max_backgrounds: u32,
    /// Larger files are refused as backgrounds (MB). Live wallpapers (videos) are big.
    pub max_background_mb: u32,
    /// Animated GIF/WebP/APNG and video backgrounds play (muted, looped). Off, or while the tab is
    /// hidden, they show their first frame. Private tabs never show a background.
    pub live_wallpapers: bool,
    /// Darkens the background image for legibility (0–1).
    pub background_dim: f32,
    /// On top of `background_dim`, bright pictures are darkened further so the clock, search
    /// field and tiles stay legible: by how far the picture's average brightness is over
    /// `background_target_luma` (0-1), at most `background_adaptive_max` (0-1) more. Off: only
    /// `background_dim` applies.
    pub background_adaptive_dim: bool,
    pub background_target_luma: f32,
    pub background_adaptive_max: f32,
    /// Private windows keep the background, darkened this much more (0-1) so the private
    /// card stays the page's identity.
    pub private_background_dim: f32,
    /// Blurs the background image (CSS px).
    pub background_blur: f32,
    /// A start page tile's icon fills this share (0.2-1) of the tile and is centred in it,
    /// whatever size the site's own icon has (the Apple apps scale it to fit).
    pub tile_icon_ratio: f32,
    /// An open start page refreshes its Shields numbers at most this often.
    pub stats_refresh_seconds: f32,
    /// The start page reads its top sites from the history at most this often (a site icon
    /// arriving or the Shields numbers changing reuse the last reading; editing the sites reads
    /// them at once).
    pub top_sites_refresh_seconds: f32,
    /// Draws the start page natively (tiles and search field over the
    /// wallpaper) instead of the HTML page at `axion://home/`, which stays the fallback (and is
    /// shown for `axion://home/?html=1`). The tab keeps its web view navigated to the HTML page,
    /// hidden while the native page is shown.
    pub native: bool,
    /// A horizontal touchpad swipe over the top sites flips a page after this much travel (px).
    pub top_sites_swipe_px: f32,
    /// After a flip the next swipe is ignored for this long (ms), so one swipe flips one page.
    pub top_sites_swipe_lock_ms: u32,
    /// When a tab leaves the native start page for a site, the native page stays up for at most
    /// this long (ms) until the site's first frame arrives (no flash of the hidden HTML page).
    pub native_handoff_ms: u32,
    /// Top sites whose icon is in no cache are fetched in the background (the site's own
    /// `/favicon.ico`, Apple touch icon or page links), only over a direct route: a site
    /// routed through a connection fills in when it is visited. Off: tiles show a letter until
    /// the site was visited.
    pub fetch_missing_site_icons: bool,
    /// A site whose icon could not be fetched is not tried again for this many hours (also
    /// after a restart).
    pub site_icon_retry_hours: u32,
    /// At most this many missing tile icons are fetched each time the start page shows.
    pub site_icon_fetch_limit: u32,
    /// The native start page keeps at most this many MB of decoded frames of an animated
    /// wallpaper (GIF, WebP, APNG); a longer animation is cut there.
    pub animated_wallpaper_max_mb: u32,
    /// Frames of an animated wallpaper are scaled down to this longest side (px).
    pub animated_wallpaper_max_edge: u32,
    /// Cycle through the added backgrounds instead of showing the selected one: `tab` a new
    /// one for every new start page tab, `hour` / `day` by the clock (the same one in every
    /// window). `landscapes`: a random one of Axion's built-in landscapes for every new start
    /// page (never the same twice in a row). `off`: the selected background stays.
    pub background_rotation: BackgroundRotation,
    /// A new background fades in over the old one this long (ms); with Reduce Motion it
    /// changes at once.
    pub background_fade_ms: u32,
    /// A quick note on the start page (a glass card).
    pub show_notes: bool,
    /// The note is saved this long after the last keystroke (ms).
    pub notes_autosave_ms: u32,
    /// The note has at most this many lines.
    pub notes_max_lines: u32,
    /// Weather on the start page (needs the network; off by default). The city is looked up by
    /// name at open-meteo.com when the widget is on; there are no location services.
    pub show_weather: bool,
    /// The place to show the weather of, as the geocoder named it when it was chosen from the
    /// suggestions ("Krefeld, North Rhine-Westphalia, Germany"). A name typed into an old
    /// config file (no coordinates) is looked up when the widget loads.
    pub weather_city: String,
    /// The chosen place's coordinates (degrees) and time zone; with them nothing is looked up.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weather_latitude: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weather_longitude: Option<f64>,
    pub weather_timezone: String,
    /// Where the weather pill sits on the page.
    pub weather_position: WeatherPosition,
    /// Under this window width (CSS px) the pill shows only its icon and temperature.
    pub weather_compact_width: f32,
    /// City suggestions: a search starts this long after the last keystroke (ms), needs at
    /// least this many characters, lists at most this many places, and the last answers are
    /// kept in memory (that many searches).
    pub weather_suggest_debounce_ms: u32,
    pub weather_suggest_min_chars: u32,
    pub weather_suggest_count: u32,
    pub weather_suggest_cache: u32,
    pub weather_units: WeatherUnits,
    /// A forecast is kept this many minutes before it is fetched again.
    pub weather_cache_minutes: u32,
    /// How many days the mini forecast shows after today (1 to 7).
    pub weather_forecast_days: u32,
    /// Open-Meteo's geocoding and forecast endpoints (free, no key).
    pub weather_geocoding_url: String,
    pub weather_forecast_url: String,
    /// A weather request that takes longer than this many seconds fails.
    pub weather_timeout_seconds: u32,
    /// A failed weather request is tried again after this many seconds.
    pub weather_retry_seconds: u32,
    /// The widgets sit in a column at the right of the page from this window width (CSS px);
    /// narrower, they stack below the bookmarks.
    pub widgets_wide_width: f32,
    /// Older setting (one background image, shown or not), replaced by `background`; accepted
    /// so old files load, and read once to migrate the old image.
    #[serde(skip_serializing)]
    show_background_image: Option<bool>,
}

/// When the start page changes its background by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackgroundRotation {
    #[default]
    Off,
    /// A random built-in landscape for every new start page.
    Landscapes,
    /// A different background for every new tab.
    Tab,
    Hour,
    Day,
}

/// The corner of the start page the weather pill sits in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WeatherPosition {
    #[default]
    TopRight,
    TopLeft,
    BottomLeft,
    BottomRight,
}

/// Units of the weather widget.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WeatherUnits {
    #[default]
    Celsius,
    Fahrenheit,
}

impl Home {
    /// Whether an old config showed its single background image (see `background`).
    pub fn legacy_background_shown(&self) -> bool {
        self.show_background_image.unwrap_or(false)
    }
}

impl Default for Home {
    fn default() -> Self {
        Self {
            show_clock: true,
            clock_format: ClockFormat::Auto,
            show_greeting: true,
            greeting_variety: true,
            show_search: true,
            show_top_sites: true,
            top_sites_count: 5,
            top_sites_window_days: 90,
            top_sites_columns: 6,
            top_sites_rows: 2,
            top_sites_pages: None,
            show_bookmarks: true,
            show_reading_list: false,
            bookmark_count: 5,
            show_stats: true,
            background: "landscapes".to_owned(),
            neutral_ground: true,
            max_backgrounds: 24,
            max_background_mb: 200,
            live_wallpapers: true,
            background_dim: 0.2,
            background_adaptive_dim: true,
            background_target_luma: 0.42,
            background_adaptive_max: 0.4,
            private_background_dim: 0.3,
            background_blur: 0.0,
            tile_icon_ratio: 0.75,
            stats_refresh_seconds: 2.0,
            top_sites_refresh_seconds: 30.0,
            native: true,
            top_sites_swipe_px: 80.0,
            top_sites_swipe_lock_ms: 400,
            native_handoff_ms: 800,
            fetch_missing_site_icons: true,
            site_icon_retry_hours: 72,
            site_icon_fetch_limit: 24,
            animated_wallpaper_max_mb: 128,
            animated_wallpaper_max_edge: 1280,
            background_rotation: BackgroundRotation::Off,
            background_fade_ms: 600,
            show_notes: false,
            notes_autosave_ms: 500,
            notes_max_lines: 12,
            show_weather: false,
            weather_city: String::new(),
            weather_latitude: None,
            weather_longitude: None,
            weather_timezone: String::new(),
            weather_position: WeatherPosition::TopRight,
            weather_compact_width: 760.0,
            weather_suggest_debounce_ms: 250,
            weather_suggest_min_chars: 2,
            weather_suggest_count: 8,
            weather_suggest_cache: 32,
            weather_units: WeatherUnits::Celsius,
            weather_cache_minutes: 30,
            weather_forecast_days: 5,
            weather_geocoding_url: "https://geocoding-api.open-meteo.com/v1/search".to_owned(),
            weather_forecast_url: "https://api.open-meteo.com/v1/forecast".to_owned(),
            weather_timeout_seconds: 10,
            weather_retry_seconds: 60,
            widgets_wide_width: 1100.0,
            show_background_image: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Light,
    Dark,
    /// Follow the desktop's light/dark preference.
    #[default]
    Auto,
}

/// What happens to a site icon that would vanish on the chrome (a black glyph on dark chrome,
/// a white one on light chrome).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FaviconContrast {
    /// Icons are shown as the site made them.
    Off,
    /// A small neutral tile in the opposite tone goes behind the icon.
    Backing,
    /// Single-colour glyphs are inverted (white on dark chrome, like Safari and Arc); coloured
    /// icons that vanish get the tile.
    #[default]
    Invert,
}

/// Which tile of the Axion app icon the window shows (`appearance.app_icon`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppIconStyle {
    /// Follows Axion's own appearance: light tile in the light chrome, dark tile in the dark chrome.
    #[default]
    Auto,
    /// Always the light tile.
    Light,
    /// Always the dark tile.
    Dark,
}

/// How the window tint is picked from the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TintMode {
    /// The page's colour is never used: the chrome sits on neutral system greys (light: off-white
    /// `#F2F2F7`, dark: `#1C1C1E`), whatever the website looks like. See `Colors`.
    Neutral,
    /// The default: a soft hint of what lies at the page's top, muted into the chrome's grey
    /// (about 30 %, `tint_strength`) on the toolbar and tab bar only, as a frosted,
    /// blurred copy of the page's top that follows it while it scrolls (like a translucent
    /// sticky header); start pages leave the chrome neutral. Glass never takes it.
    #[default]
    Top,
    /// The page's darkest (dark pages) or lightest (light pages) prominent colour.
    Extreme,
    /// The colour most of the page shows, evened out into a calm light or dark tone.
    Dominant,
}

/// Weight of the chrome's icons (the regular or the bold drawing).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChromeIconWeight {
    #[default]
    Regular,
    Bold,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Appearance {
    pub theme: ThemeMode,
    /// Accent colour for selection, focus rings and primary buttons.
    pub accent: Color,
    /// The destructive red: closing tabs (the tab close button on hover, "Close Tab", "Close
    /// Other Tabs", ...). Colours the destructive button.
    pub destructive: Color,
    /// UI font family; falls back to the system sans-serif when missing.
    pub font_family: String,
    /// Scales every UI text size.
    pub text_scale: f32,
    /// Switch the chrome between light and dark to match the page's brightness (opt-in; off:
    /// the chrome follows `theme` only, so it never depends on the website).
    pub adapt_to_page: bool,
    /// iPhone and iPad app: switch the app icon to its dark version in Dark Mode and back in
    /// Light Mode (alternate app icon, set while the app is open; iOS shows a short notice at
    /// every change). Off: the primary icon is restored once.
    pub icon_follows_dark_mode: bool,
    /// What to do with site icons that are hard to see on the chrome (see `FaviconContrast`).
    pub favicon_contrast: FaviconContrast,
    /// Icon weight in the light chrome (`regular` or `bold`). Dark-on-light icons look lighter
    /// than light-on-dark ones, so the two schemes are set apart.
    pub icon_weight_light: ChromeIconWeight,
    /// Icon weight in the dark chrome.
    pub icon_weight_dark: ChromeIconWeight,
    /// Older settings (stroke multipliers of the line icons), replaced by `icon_weight_*`;
    /// accepted so old files load, read once by [`Appearance::migrate_legacy`], never written.
    #[serde(skip_serializing)]
    icon_stroke_light: Option<f32>,
    #[serde(skip_serializing)]
    icon_stroke_dark: Option<f32>,
    /// Give the chrome a colour of the page (like Safari's "colour in tab bar"; `tint_mode`
    /// must not be `neutral` for it to show: turning this on in Settings switches `neutral` to
    /// `top`).
    pub tint_from_page: bool,
    /// `top` mode: how much of the blurred page shows through the chrome's grey (0-1).
    pub tint_strength: f32,
    /// `top` mode: dark but coloured parts of the page's top (red shapes on a black page) are
    /// lifted this far (0-1) toward `tint_lift_floor` before they are mixed in, so they show as
    /// a faint glow; 0 mixes the measured colours as they are. Greys and black are never lifted.
    pub tint_chroma_lift: f32,
    /// `top` mode: the brightness (0-1) a fully saturated dark colour is lifted toward.
    pub tint_lift_floor: f32,
    /// `top` mode: how much of the tint the band's bottom edge keeps (0-1) relative to its top
    /// (1), so the tint fades out downward like content under a frosted bar.
    pub band_bottom_weight: f32,
    /// `top` mode: how much of the tint shows through glass (0-1; the rest of the glass sits on
    /// the chrome's plain grey). 1 tints glass as much as the bar around it.
    pub tint_glass_share: f32,
    /// `top` mode: how long the chrome takes to glide to a new colour (ms): a new page or tab,
    /// and (smoothed) what scrolls under the bar.
    pub tint_fade_ms: f32,
    /// `top` mode: the band at the page's top that is blurred into the bars' colour (pt).
    pub tint_top_strip: f32,
    /// `top` mode: the band is measured in this many cells from left to right (then smoothed
    /// into a gradient), so the bars' left reflects the page's left and their right its right.
    pub tint_band_cells: u32,
    /// `top` mode: the band is measured in this many rows from the page's top down.
    pub band_rows: u32,
    /// `top` mode: how often the measured grid is blurred (a [1 2 1] pass in both directions);
    /// more is softer, 0 shows the cells.
    pub band_blur_radius: u32,
    /// `top` mode: the bars' grey stays untinted under glass (so glass never takes on the
    /// page's colour from what lies under it) and this far around it (pt, fading out; 0: just
    /// under it, the default: a wider clearance reads as a halo around the buttons).
    pub tint_glass_clearance: f32,
    /// The page's colour is measured this long after it finished loading (ms), so late
    /// styles and images are in.
    pub page_color_delay_ms: f32,
    /// How the tint is picked: `neutral` (default: never from the page), `extreme` (darkest/lightest prominent colour of the page's top
    /// region, on the side of the page's overall brightness) or `dominant` (calmed main colour).
    pub tint_mode: TintMode,
    /// `extreme` mode: the top part of the page (0-1 of its height) the colour is taken from.
    pub tint_top_region: f32,
    /// `extreme` mode: a colour is prominent when it covers at least this share (0-1) of that region.
    pub tint_min_coverage: f32,
    /// `extreme` mode: use the page's `theme-color` when it has one, instead of the measured colour.
    pub tint_prefer_theme_color: bool,
    /// Which tile of the app icon the window (and the About page / welcome tour) shows: `auto`
    /// follows Axion's appearance, `light` or `dark` pins it. The window icon only changes
    /// where the platform allows it (X11, Windows, macOS); on Wayland the compositor reads the
    /// icon from the installed `.desktop` file, so Axion rewrites its installed per-user icon
    /// files to the matching tile when the chrome flips (see `app_icon_debounce_ms`).
    pub app_icon: AppIconStyle,
    /// Wayland dock icon: the shortest time (ms) between two rewrites of the installed icon
    /// files, and the wait after the first frame before the first one. A flip inside it is
    /// coalesced into one write of the newest tile.
    pub app_icon_debounce_ms: u32,
}

impl Appearance {
    /// Turns the old stroke multipliers (`icon_stroke_light` / `_dark`, 1.0 = regular) into
    /// weights, once: 1.3 and up becomes bold, less regular. The old defaults (1.2 light, 1.0
    /// dark) keep the new defaults. Nothing happens when the file has the new keys itself.
    pub fn migrate_legacy(&mut self, has_weight_keys: bool) {
        let (light, dark) = (self.icon_stroke_light.take(), self.icon_stroke_dark.take());
        if has_weight_keys {
            return;
        }
        let weight = |v: f32| if v >= 1.3 { ChromeIconWeight::Bold } else { ChromeIconWeight::Regular };
        if let Some(v) = light.filter(|v| v.is_finite() && (v - 1.2).abs() > 0.005) {
            self.icon_weight_light = weight(v);
        }
        if let Some(v) = dark.filter(|v| v.is_finite() && (v - 1.0).abs() > 0.005) {
            self.icon_weight_dark = weight(v);
        }
    }
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Auto,
            accent: Color::rgb(0x0088FF),
            destructive: Color::rgb(0xD0362B),
            font_family: "Inter".into(),
            text_scale: 1.0,
            adapt_to_page: false,
            icon_follows_dark_mode: true,
            favicon_contrast: FaviconContrast::Invert,
            icon_weight_light: ChromeIconWeight::Regular,
            icon_weight_dark: ChromeIconWeight::Bold,
            icon_stroke_light: None,
            icon_stroke_dark: None,
            tint_from_page: true,
            tint_strength: 0.30,
            tint_fade_ms: 250.0,
            tint_chroma_lift: 0.6,
            tint_lift_floor: 0.5,
            band_bottom_weight: 0.5,
            tint_glass_share: 0.8,
            tint_top_strip: 128.0,
            tint_band_cells: 32,
            band_rows: 8,
            band_blur_radius: 2,
            tint_glass_clearance: 0.0,
            page_color_delay_ms: 350.0,
            tint_mode: TintMode::Top,
            tint_top_region: 0.25,
            tint_min_coverage: 0.03,
            tint_prefer_theme_color: false,
            app_icon: AppIconStyle::Auto,
            app_icon_debounce_ms: 3000,
        }
    }
}

/// Neutral system greys for the chrome. Neither pure white nor pure black is used as a
/// background, and nothing leans warm.
/// Light: the ground (window behind the page, bars, popovers) and raised surfaces
/// (fields, cards), a hair lighter.
pub const LIGHT_GROUND: u32 = 0xF2F2F7;
pub const LIGHT_SURFACE: u32 = 0xFAFAFC;
/// Dark: ground, raised surfaces and separators.
pub const DARK_GROUND: u32 = 0x1C1C1E;
pub const DARK_SURFACE: u32 = 0x2C2C2E;
pub const DARK_TERTIARY: u32 = 0x3A3A3C;

/// Neutral colours for one colour scheme.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Palette {
    /// Behind everything (empty window, start page).
    pub ground: Color,
    /// Opaque surfaces, e.g. the address field inside the tab bar.
    pub surface: Color,
    /// Primary text and icons.
    pub label: Color,
    /// Secondary text.
    pub secondary: Color,
    /// Separators.
    pub hairline: Color,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Colors {
    pub light: Palette,
    pub dark: Palette,
    /// Shields icon when protection is active (unset: the accent colour).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shield: Option<Color>,
}

impl Default for Colors {
    fn default() -> Self {
        Self {
            light: Palette {
                ground: Color::rgb(LIGHT_GROUND),
                surface: Color::rgb(LIGHT_SURFACE),
                label: Color::rgb(0x1D1D1F),
                secondary: Color::rgb(0x57575C),
                hairline: Color::rgb(0xD9D9DE),
            },
            dark: Palette {
                ground: Color::rgb(DARK_GROUND),
                surface: Color::rgb(DARK_SURFACE),
                label: Color::rgb(0xF5F5F7),
                secondary: Color::rgb(0xBCBCC1),
                hairline: Color::rgb(DARK_TERTIARY),
            },
            shield: None,
        }
    }
}

/// Corner radii in logical pixels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Radii {
    /// Settings, tab overview.
    pub sheet: f32,
    /// Sidebar, Picture in Picture window.
    pub panel: f32,
    /// Popovers, tab thumbnails.
    pub card: f32,
    /// Fields, segmented controls.
    pub control: f32,
    /// Badges, favicons.
    pub small: f32,
}

impl Default for Radii {
    fn default() -> Self {
        Self { sheet: 28.0, panel: 24.0, card: 20.0, control: 14.0, small: 8.0 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SidebarMode {
    /// Docked in wide windows, overlay otherwise.
    #[default]
    Auto,
    Docked,
    Overlay,
}

/// Window chrome geometry in logical pixels. The toolbar, tab bar and sidebar sizes are about
/// 15 % over the macOS measurements (52 / 36 / 232 there; user decision 2026-12-11); the
/// window buttons keep Apple's size.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Layout {
    /// Gap between window edges, the bar and the sidebar.
    pub margin: f32,
    pub bar_height: f32,
    pub sidebar_width: f32,
    pub sidebar: SidebarMode,
    pub sidebar_visible: bool,
    /// While the window is being resized: seconds the shown page may take to deliver its
    /// frame of the size it was last given before it is given the window's newest size anyway
    /// (sizes in between are skipped; each costs Chromium a layout and a frame). 0 resizes
    /// the page with every step of the window.
    pub window_resize_wait: f32,
    /// Seconds after the window last changed size before the tabs in the background follow
    /// it (they are not shown meanwhile; resizing them at every step made a resize lag).
    pub background_resize_delay: f32,
    /// Always float the sidebar over the page as a rounded card (it never pushes the
    /// page), whatever the window size.
    pub float_sidebar: bool,
    /// Corner radius of the sidebar card (docked or floating).
    pub sidebar_corner_radius: f32,
    /// From this window width up, the sidebar docks (with `sidebar = "auto"`).
    pub wide_from: f32,
    /// Below this window width the compact tab bar shows only the selected tab (the address).
    pub narrow_below: f32,
    /// Compact tab bar: the selected tab's width at rest (it holds the address); the other
    /// tabs share the rest of the row equally. The separate tab bar's tabs always share the
    /// whole strip equally, like Safari's.
    pub tab_width: f32,
    /// Compact tab bar: the widest the tabs that are not selected get; 0 = they fill the row.
    pub compact_tab_max_width: f32,
    /// Compact tab bar: while the address is being edited, the open segment grows to this width
    /// (at most the capsule's room); the others shrink equally to make space.
    pub compact_address_width: f32,
    /// Separate tab bar: the address field's widest size. It is always centred on the window and
    /// shrinks symmetrically when the button groups leave less room.
    pub address_max_width: f32,
    /// The address field's narrowest size: toolbar buttons move into the "»" overflow menu
    /// before it gets narrower (extensions, then Share, then New Tab).
    pub address_min_width: f32,
    /// Below this width a tab drops its title and shows only its favicon (unless
    /// `always_show_tab_titles`).
    pub tab_min_width: f32,
    /// Tabs shrink no further than this (logical px); beyond it the tab row scrolls sideways.
    pub tab_icon_width: f32,
    /// Tabs keep their titles however many there are: below `tab_min_width` the row scrolls
    /// instead of showing icons only (Safari's "Always show website titles in tabs").
    pub always_show_tab_titles: bool,
    /// Width of a pinned tab (favicon only); 0 = a square as high as the tab row.
    pub pinned_tab_width: f32,
    /// Corner radius of the web page area.
    pub page_corner_radius: f32,
    /// Gap between the page and the window's edges (and a floating sidebar's side).
    pub page_margin: f32,
    /// Corner radius of the window itself (logical px) with `window.decorations = "custom"`;
    /// square while maximized or fullscreen, and where the compositor cannot show a transparent
    /// window. 0 keeps the corners square.
    pub window_corner_radius: f32,
    /// Diameter of Axion's own window buttons (close, minimize, zoom), logical px.
    pub traffic_light_size: f32,
    /// A window button's glyph (x, -, zoom) as a share of its diameter.
    pub traffic_light_glyph: f32,
    /// Width of the slightly darker ring around each window button, logical px (0: none).
    pub traffic_light_ring: f32,
    /// Gap between two of the window buttons.
    pub traffic_light_gap: f32,
    /// Gap between the window buttons and the toolbar group next to them.
    pub traffic_light_margin: f32,
    /// Centre of the first window button, from the window's left and top edges.
    pub traffic_light_center_x: f32,
    pub traffic_light_center_y: f32,
    /// Toolbar content starts this far from the window's edge when the buttons are there.
    pub traffic_light_content_start: f32,
    /// Height of a toolbar button group (capsule).
    pub capsule_height: f32,
    /// Distance of the capsules from the window's top edge.
    pub capsule_top: f32,
    /// Gap between two capsules.
    pub capsule_gap: f32,
    /// Width of one icon cell inside a capsule.
    pub toolbar_cell_width: f32,
    /// Tabs in their own row under the address bar, or in one compact row with it.
    pub tab_bar: TabBarStyle,
    /// The iPhone's bottom bar: one compact capsule, or Safari's large bar (the address on its
    /// own capsule with a row of buttons below it). Only the Apple apps use it.
    pub phone_bar_style: PhoneBarStyle,
    /// iPhone: how far (pt) a page scrolls down before the bottom bar shrinks to a small
    /// capsule with the site's name. Only the Apple apps use it.
    pub phone_bar_minimize_distance: f32,
    /// iPhone: how far (pt) a page scrolls back up before the minimized bar expands again.
    pub phone_bar_restore_distance: f32,
    /// iPhone: within this many points of a page's top the bottom bar is always expanded.
    pub phone_bar_top_zone: f32,
    /// iPhone: seconds the surface behind the bottom bar takes to cross-fade to a new page
    /// colour. Only the Apple apps use it.
    pub phone_surface_fade: f32,
    /// iPhone: how often (ms, at most) the page's bottom edge colour is sampled while the page
    /// scrolls. Only the Apple apps use it.
    pub phone_surface_sample_ms: u32,
    /// Separate tab bar: the row of tabs is hidden while exactly one tab is open and there are
    /// no tab groups or pinned tabs (like Safari); it comes back with the second tab.
    pub hide_single_tab_bar: bool,
    /// The widest the tab group capsule's name gets (pt); longer names are cut. The capsule
    /// (the shown tab group's glyph, name and a chevron; it opens the tab groups popover) exists
    /// only while the window has tab groups, and its name is the first thing to go when the
    /// toolbar is narrow.
    pub tab_group_name_max_width: f32,
    /// F11 fullscreen: resting the pointer at the window's top edge brings the toolbar and tab
    /// row back over the page (it keeps its size) until the pointer leaves
    /// them. Off: they only come back when fullscreen ends.
    pub fullscreen_reveal_chrome: bool,
    /// Seconds the pointer must rest at the top edge before the bars come back.
    pub fullscreen_reveal_delay: f32,
    /// How close to the top edge (logical px) the pointer counts as at it.
    pub fullscreen_reveal_edge: f32,
    /// Responsive Design Mode: height of its toolbar above the page area.
    pub responsive_bar_height: f32,
    /// Responsive Design Mode: the least room between the device (with its frame) and the
    /// edges of the page area; a device that does not fit is scaled down (Fit).
    pub responsive_margin: f32,
    /// Responsive Design Mode: width of the device frame's bezel around the screen.
    pub responsive_bezel: f32,
    /// Responsive Design Mode: the device frame's outer corner radius for phones (tablets get
    /// `responsive_tablet_radius`); the screen's corners follow inside the bezel.
    pub responsive_phone_radius: f32,
    pub responsive_tablet_radius: f32,
    /// Responsive Design Mode: gap between the device and the size label under it.
    pub responsive_label_gap: f32,
    /// Removed (the bars no longer hide while scrolling); still accepted in old files.
    #[serde(skip_serializing)]
    hide_bar_on_scroll: Option<bool>,
}

/// Safari's two tab bar layouts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TabBarStyle {
    /// Address bar row, and the tabs in a row below it (the default).
    #[default]
    Separate,
    /// One row: the tabs, the current one holding the address.
    Compact,
}

/// The iPhone's bottom bar (Safari on iOS 26 has both).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PhoneBarStyle {
    /// One capsule with the address and the toolbar icons (the default).
    #[default]
    Compact,
    /// The address in a capsule on top and a full row of buttons below it.
    Large,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            margin: 8.0,
            bar_height: 60.0,
            sidebar_width: 272.0,
            sidebar: SidebarMode::Auto,
            sidebar_visible: true,
            window_resize_wait: 0.1,
            background_resize_delay: 0.3,
            float_sidebar: false,
            sidebar_corner_radius: 26.0,
            wide_from: 1280.0,
            narrow_below: 800.0,
            tab_width: 300.0,
            compact_tab_max_width: 0.0,
            compact_address_width: 552.0,
            address_max_width: 736.0,
            address_min_width: 230.0,
            tab_min_width: 83.0,
            tab_icon_width: 42.0,
            always_show_tab_titles: false,
            pinned_tab_width: 0.0,
            page_corner_radius: 0.0,
            page_margin: 0.0,
            window_corner_radius: 20.0,
            traffic_light_size: 14.0,
            traffic_light_glyph: 0.5,
            traffic_light_ring: 1.0,
            traffic_light_gap: 9.0,
            traffic_light_margin: 14.0,
            traffic_light_center_x: 25.0,
            traffic_light_center_y: 30.0,
            traffic_light_content_start: 78.0,
            capsule_height: 42.0,
            capsule_top: 9.0,
            capsule_gap: 9.0,
            toolbar_cell_width: 42.0,
            tab_bar: TabBarStyle::Separate,
            phone_bar_style: PhoneBarStyle::Compact,
            phone_bar_minimize_distance: 24.0,
            phone_bar_restore_distance: 16.0,
            phone_bar_top_zone: 44.0,
            phone_surface_fade: 0.25,
            phone_surface_sample_ms: 300,
            hide_single_tab_bar: true,
            tab_group_name_max_width: 120.0,
            fullscreen_reveal_chrome: true,
            fullscreen_reveal_delay: 0.35,
            fullscreen_reveal_edge: 3.0,
            responsive_bar_height: 52.0,
            responsive_margin: 24.0,
            responsive_bezel: 12.0,
            responsive_phone_radius: 52.0,
            responsive_tablet_radius: 30.0,
            responsive_label_gap: 8.0,
            hide_bar_on_scroll: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Privacy {
    /// Lock private tabs behind the account password (set in Settings › Privacy). Entering
    /// the password once unlocks them until Axion quits or the account menu's Lock is used.
    pub lock_private_tabs: bool,
    /// Open the password card (focused) by itself when locked private browsing comes up.
    pub prompt_unlock_on_open: bool,
    /// Apple apps: lock the private tabs behind Face ID, Touch ID or the device passcode (the
    /// account password on the Mac). Private tabs and their overview cards are covered until the
    /// user unlocks. The desktop browser uses `lock_private_tabs` instead. Default: off.
    pub lock_private_with_device: bool,
    /// Apple apps: minutes in the background after which the private tabs lock again (0: as
    /// soon as the app leaves the foreground). Only with `lock_private_with_device`.
    pub lock_private_after_minutes: u32,
    /// Older setting (locking again after time in the background), no longer used: an unlock
    /// lasts for the session. Accepted so old files load.
    #[serde(skip_serializing)]
    lock_after_seconds: Option<f32>,
}

impl Default for Privacy {
    fn default() -> Self {
        Self {
            lock_private_tabs: true,
            prompt_unlock_on_open: true,
            lock_private_with_device: false,
            lock_private_after_minutes: 0,
            lock_after_seconds: None,
        }
    }
}

/// Chrome extensions (Manifest V3, installed from the Chrome Web Store, an unpacked folder or a
/// `.crx` file).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Extensions {
    /// Run Chromium's extension system and show the extensions button in the toolbar. Off: no
    /// extension loads and the button is hidden. Applies after a restart. Default: on.
    pub enabled: bool,
    /// "Add to Chrome" on the Chrome Web Store installs extensions (after a confirmation in
    /// Axion's own dialog). Off: the store opens as a normal website and cannot install.
    /// Needs `enabled`. Default: on.
    pub web_store: bool,
    /// Check Web Store extensions for newer versions in the background (no other site is
    /// contacted; an update runs after the next restart). Default: on.
    pub auto_update: bool,
    /// Turn on Chromium's "Allow User Scripts" switch for extensions that ask for the
    /// `userScripts` permission (Tampermonkey, Violentmonkey: they need it to run scripts).
    /// Default: on.
    pub allow_user_scripts: bool,
    /// Remove the `webRequest` and `declarativeNetRequest` permissions from installed
    /// extensions. Today they make Chromium stall every navigation to a website in Axion's
    /// off-screen browser, so extensions that hold them (and most blockers do) would break
    /// browsing. Userscript managers, content scripts and the other APIs are not affected.
    /// Turn off to test once the engine handles them. Default: on.
    pub block_request_apis: bool,
    /// Hours between two update checks. At least 1. Default: 24.
    pub update_interval_hours: u32,
    /// Seconds a Web Store request (a download or an update check) may take. Default: 60.
    pub timeout_seconds: u32,
    /// The extension popup's smallest size, per side (logical px, like Chrome's 25). Default: 25.
    pub popup_min_size: u32,
    /// The extension popup's largest width (logical px, like Chrome's 800). Default: 800.
    pub popup_max_width: u32,
    /// The extension popup's largest height (logical px, like Chrome's 600). Default: 600.
    pub popup_max_height: u32,
    /// Milliseconds between two measurements of the popup's content (it grows and shrinks with
    /// it). Default: 150.
    pub popup_measure_ms: u32,
    /// Removed: extension icons in the address field. Old config files that set it still load;
    /// the value is ignored and not written back.
    #[serde(skip_serializing)]
    pub show_in_address_bar: Option<String>,
    /// Milliseconds a popup may take to report its size before it opens in a tab instead.
    /// Default: 3000.
    pub popup_load_timeout_ms: u32,
}

impl Default for Extensions {
    fn default() -> Self {
        Self {
            enabled: true,
            web_store: true,
            auto_update: true,
            allow_user_scripts: true,
            block_request_apis: true,
            update_interval_hours: 24,
            timeout_seconds: 60,
            show_in_address_bar: None,
            popup_min_size: 25,
            popup_max_width: 800,
            popup_max_height: 600,
            popup_measure_ms: 150,
            popup_load_timeout_ms: 3000,
        }
    }
}

/// What happens when a site asks for a permission nobody has decided for it yet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PermissionDefault {
    /// Show the prompt.
    #[default]
    Ask,
    /// Refuse without asking.
    Block,
}

impl PermissionDefault {
    pub fn blocks(self) -> bool {
        self == PermissionDefault::Block
    }
}

/// Site permissions: what sites may ask for, and what Axion does when they do. Decisions for
/// single sites are remembered in the profile (Settings › Privacy › Site Permissions), not here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Permissions {
    pub microphone: PermissionDefault,
    pub camera: PermissionDefault,
    /// Sharing a screen or window (calls, Discord streams). Allowing is never remembered:
    /// every share asks.
    pub screen_sharing: PermissionDefault,
    pub notifications: PermissionDefault,
    pub location: PermissionDefault,
    /// Reading the clipboard (writing to it needs no permission).
    pub clipboard: PermissionDefault,
    /// Everything else sites can ask for: MIDI devices, the local network, window placement,
    /// installed fonts, idle detection, pointer and keyboard lock, sensors, several downloads.
    pub other: PermissionDefault,
    /// "Stop" in the capture popover ends the page's tracks; if the page still records this
    /// long after, the page is reloaded (milliseconds).
    pub stop_reload_after_ms: u32,
    /// Who chooses what a page shares when it calls `getDisplayMedia()`.
    pub screen_picker: ScreenPicker,
    /// Most screens and windows the picker lists (screens first).
    pub screen_picker_max_sources: u32,
    /// Width of the picker's thumbnails (logical pixels); their height follows at 16:9.
    pub screen_picker_thumbnail_width: u32,
}

/// Who chooses what a shared screen or window is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreenPicker {
    /// Axion's own picker on X11; the desktop's (screen cast portal) on Wayland.
    #[default]
    Auto,
    /// Axion's own picker wherever it can list sources (X11 and XWayland).
    Own,
    /// Chromium and the desktop decide (the portal's dialog, else the whole screen).
    System,
}

impl Default for Permissions {
    fn default() -> Self {
        Self {
            microphone: PermissionDefault::Ask,
            camera: PermissionDefault::Ask,
            screen_sharing: PermissionDefault::Ask,
            notifications: PermissionDefault::Ask,
            location: PermissionDefault::Ask,
            clipboard: PermissionDefault::Ask,
            other: PermissionDefault::Ask,
            stop_reload_after_ms: 1500,
            screen_picker: ScreenPicker::Auto,
            screen_picker_max_sources: 12,
            screen_picker_thumbnail_width: 160,
        }
    }
}

/// When finished downloads leave the Downloads list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoveDownloads {
    /// Only with "Clear List" or a row's remove button.
    #[default]
    Manually,
    AfterOneDay,
    /// When Axion quits.
    OnQuit,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Downloads {
    /// Folder new downloads go to; empty means the desktop's Downloads folder.
    pub directory: String,
    /// Ask where to save each file instead of saving it straight to `directory`.
    pub ask_where_to_save: bool,
    /// Without a file dialog (no desktop portal, no native dialog) a download that should ask
    /// is saved under its suggested name in the download folder instead of being cancelled; the
    /// downloads list opens so the user sees where it went.
    pub save_without_dialog: bool,
    /// Open "safe" files (images, PDFs, text, audio, video) once they finished downloading.
    pub open_safe_files: bool,
    pub remove_list_items: RemoveDownloads,
    /// How many finished downloads the list keeps at most.
    pub list_limit: u32,
    /// A download's row shows the favicon of the site it came from (the file type's icon when
    /// the site has none).
    pub show_site_icons: bool,
    /// A finished download's row can be dragged into other apps as the file itself (a copy).
    pub drag_out: bool,
    /// A running download whose bytes all arrived but that reports no end for this many seconds
    /// is finished from the file on disk (or ended as not saved). 0 turns the watchdog off.
    pub finish_watchdog_seconds: u32,
    /// A notification when a download finishes or fails (the Apple apps; the system asks for
    /// permission when the first download starts).
    pub notify_when_finished: bool,
    /// Download progress as a Live Activity on the Lock Screen and in the Dynamic Island (iPhone
    /// app only; the activity updates while the app runs).
    pub live_activity: bool,
}

impl Default for Downloads {
    fn default() -> Self {
        Self {
            directory: String::new(),
            ask_where_to_save: true,
            save_without_dialog: true,
            open_safe_files: false,
            remove_list_items: RemoveDownloads::Manually,
            list_limit: 500,
            show_site_icons: true,
            drag_out: true,
            finish_watchdog_seconds: 5,
            notify_when_finished: true,
            live_activity: true,
        }
    }
}

/// How much of Chromium's own log goes into `chromium.log` (CEF's `log_severity`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChromiumLogLevel {
    /// Everything (very large; for troubleshooting only).
    Verbose,
    Info,
    #[default]
    Warning,
    Error,
    Fatal,
    /// No `chromium.log` at all.
    Disabled,
}

/// The log files (`axion.log` and `chromium.log`; where they are: `docs/troubleshooting.md`).
/// Nothing in them is ever sent anywhere. The file's place and `AXION_LOG` / `AXION_LOG_DIR`
/// are read before the settings, so only what comes after that is governed by this table.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Logging {
    /// Write `axion.log`. Off: only the lines logged before the settings were read are in it.
    pub file: bool,
    /// Which messages go into the log (a `tracing` filter such as `info` or
    /// `info,axion_app=debug`). `AXION_LOG` or `RUST_LOG` in the environment win over it.
    pub level: String,
    /// `axion.log` starts a new file once it is this large (megabytes).
    pub max_file_mb: u32,
    /// How many older log files stay next to `axion.log`.
    pub keep_files: u32,
    /// How much of Chromium's log (GPU process, sandbox, network) goes into `chromium.log`.
    /// Read at start.
    pub chromium_level: ChromiumLogLevel,
    /// Windows: write a small minidump into the log folder when the browser process crashes
    /// natively. Nothing is uploaded.
    pub minidumps: bool,
    /// How many of the last log lines "Copy Diagnostics" adds to what it copies.
    pub diagnostics_lines: u32,
}

impl Default for Logging {
    fn default() -> Self {
        Self {
            file: true,
            level: "info,wgpu_core=warn,wgpu_hal=warn".to_owned(),
            max_file_mb: 5,
            keep_files: 5,
            chromium_level: ChromiumLogLevel::Warning,
            minidumps: true,
            diagnostics_lines: 200,
        }
    }
}

/// How far back "Clear Browsing Data" goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClearRange {
    LastHour,
    /// The last 24 hours (1 day).
    LastDay,
    Today,
    LastWeek,
    #[default]
    AllTime,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Data {
    /// Delete all cookies and site data when Axion quits.
    pub clear_cookies_on_quit: bool,
    /// What "Clear Browsing Data" selects (remembered between uses).
    pub clear_history: bool,
    pub clear_cookies: bool,
    pub clear_cache: bool,
    pub clear_downloads: bool,
    pub clear_range: ClearRange,
    /// How long (milliseconds) the window waits for the history database when another part of
    /// Axion (an import) holds it, before the entry is skipped. The window freezes meanwhile.
    pub db_busy_timeout_ms: u32,
    /// How often reading the saved session at the start is retried when the database is busy
    /// or fails (the session is never written while it could not be read).
    pub session_read_retries: u32,
    /// The pause (milliseconds) before the first of those retries; each next one doubles it.
    pub session_read_retry_ms: u32,
    /// The longest pause (milliseconds) between the background attempts to read the session
    /// after the start failed to (they go on until one works).
    pub session_retry_max_ms: u32,
    /// How many `session-recovery-*.json` dumps of unsaved tabs stay in the profile.
    pub session_recovery_keep: u32,
    /// When the browser process panics, write a crash report (`crashes/crash-<time>.txt` in the
    /// profile: what panicked, where, the backtrace and the version). Nothing is ever uploaded;
    /// the next start offers to show the report. Off: no report is written.
    pub crash_reports: bool,
    /// How many crash reports stay in the profile (the oldest are removed).
    pub crash_reports_keep: u32,
}

impl Default for Data {
    fn default() -> Self {
        Self {
            clear_cookies_on_quit: false,
            clear_history: true,
            clear_cookies: true,
            clear_cache: true,
            clear_downloads: true,
            clear_range: ClearRange::AllTime,
            db_busy_timeout_ms: 500,
            session_read_retries: 4,
            session_read_retry_ms: 150,
            session_retry_max_ms: 30_000,
            session_recovery_keep: 3,
            crash_reports: true,
            crash_reports_keep: 5,
        }
    }
}

/// Filling saved addresses and payment cards into web forms (Settings › Passwords › AutoFill).
/// The data lives in the vault; nothing is filled before the user picks a suggestion.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Autofill {
    /// Suggest saved addresses under address fields.
    pub addresses: bool,
    /// Suggest saved payment cards under card fields.
    pub cards: bool,
    /// Ask for the account password before a card number (and security code) goes into a page,
    /// every time. Off: an unlocked vault is enough.
    pub card_requires_unlock_each_time: bool,
    /// Fill on pages that are not HTTPS (localhost always counts as secure).
    pub allow_insecure: bool,
    /// Tint the fields that were filled for a moment.
    pub highlight_filled: bool,
    /// How long the filled fields stay tinted (milliseconds).
    pub highlight_ms: u32,
    /// Offer to save addresses and cards after a form was submitted.
    pub offer_to_save: bool,
    /// Sites (hosts) where AutoFill is off: no suggestions, no save offers.
    pub sites_off: Vec<String>,
    /// Most suggestions under a field.
    pub max_suggestions: u32,
    /// A page script waits this long after the page changed before it looks at its fields
    /// again (milliseconds).
    pub scan_debounce_ms: u32,
    /// A submitted form waits this long for the page to navigate (or the form to go away)
    /// before "Save address?" / "Save card?" is shown; after that the submit is forgotten.
    pub save_offer_seconds: f32,
}

impl Default for Autofill {
    fn default() -> Self {
        Self {
            addresses: true,
            cards: true,
            card_requires_unlock_each_time: true,
            allow_insecure: false,
            highlight_filled: true,
            highlight_ms: 1500,
            offer_to_save: true,
            sites_off: Vec::new(),
            max_suggestions: 5,
            scan_debounce_ms: 300,
            save_offer_seconds: 30.0,
        }
    }
}

/// The password manager (Settings › Passwords). The master password itself is never stored.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Passwords {
    /// Offer to save a password after signing in to a site.
    pub offer_to_save: bool,
    /// Offer to fill saved logins into sign-in forms.
    pub autofill: bool,
    /// Older setting (locking after inactivity), no longer used: the account stays unlocked
    /// for the session. Accepted so old files load.
    #[serde(skip_serializing)]
    auto_lock_minutes: Option<f32>,
    /// The Apple apps (macOS, iOS, iPadOS), where the passwords unlock with Touch ID, Face ID or
    /// the device passcode: lock them again after this many minutes without use (0: only when
    /// the app leaves the foreground, which always locks them). The desktop unlocks the
    /// passwords with the account and does not use this key.
    pub lock_after_minutes: f32,
    /// Empty the clipboard this long after copying a password or card number (0: never).
    pub clear_clipboard_seconds: f32,
    /// Length of generated passwords.
    pub generator_length: u32,
    /// Generated passwords include symbols.
    pub generator_symbols: bool,
    /// Groups of registrable domains that share one sign-in: a login saved for one is offered
    /// on the others (google.com and youtube.com). Subdomains of a member belong to it.
    /// Domains of one registrable domain (accounts.google.com, google.com) always match.
    pub related_domains: Vec<Vec<String>>,
    /// How long the user name typed on the first step of a two-step sign-in is remembered, to
    /// pair it with the password asked on the next page (0: don't pair).
    pub two_step_memory_seconds: f32,
    /// How long a declined "Save password?" / "Change Password?" is remembered for that exact
    /// credential (same site, user name and password; in memory only). A different password
    /// always prompts again.
    pub decline_memory_seconds: f32,
    /// A login filled from the vault counts as "just used" for this long: when the page shows
    /// no user name, the filled login's one is assumed.
    pub fill_recent_seconds: f32,
    /// After a submit the page gets this long to show whether the login worked: if the sign-in
    /// form is still (or again) there, or a request was rejected, the login failed and nothing
    /// is offered; "Save password?" / "Change Password?" only follows a login that worked.
    pub login_check_seconds: f32,
    /// A page script waits this long after the submit's requests finished, then reports
    /// whether the sign-in form is still visible (milliseconds).
    pub submit_settle_ms: u32,
    /// Fetch the icons of saved logins' sites that aren't cached yet, for the Passwords list.
    pub fetch_missing_icons: bool,
    /// At most this many icons are fetched each time the list opens.
    pub icon_fetch_limit: u32,
    /// Passwords › Security: a password shorter than this is weak.
    pub weak_length: u32,
    /// A password shorter than this is weak unless it mixes at least three kinds of characters
    /// (lower case, upper case, digits, symbols).
    pub strong_length: u32,
}

impl Default for Passwords {
    fn default() -> Self {
        let group = |domains: &[&str]| domains.iter().map(|d| (*d).to_owned()).collect::<Vec<_>>();
        Self {
            offer_to_save: true,
            autofill: true,
            auto_lock_minutes: None,
            lock_after_minutes: 5.0,
            clear_clipboard_seconds: 60.0,
            generator_length: 20,
            generator_symbols: true,
            related_domains: vec![
                group(&["google.com", "youtube.com", "gmail.com"]),
                group(&[
                    "microsoft.com",
                    "live.com",
                    "microsoftonline.com",
                    "office.com",
                    "outlook.com",
                    "xbox.com",
                    "bing.com",
                    "skype.com",
                ]),
                group(&["apple.com", "icloud.com"]),
                group(&["facebook.com", "instagram.com", "messenger.com", "meta.com"]),
                group(&["amazon.com", "amazon.de", "amazon.co.uk", "amazon.fr", "amazon.it", "amazon.es"]),
                group(&["adobe.com", "adobelogin.com"]),
                group(&["twitter.com", "x.com"]),
                group(&["yahoo.com", "aol.com"]),
            ],
            two_step_memory_seconds: 300.0,
            decline_memory_seconds: 1800.0,
            fill_recent_seconds: 120.0,
            login_check_seconds: 4.0,
            submit_settle_ms: 800,
            fetch_missing_icons: true,
            icon_fetch_limit: 40,
            weak_length: 8,
            strong_length: 12,
        }
    }
}

/// Paper sizes of the print dialog.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaperSize {
    #[default]
    A4,
    A3,
    A5,
    Letter,
    Legal,
}

/// Page margins of the print dialog (their widths are `print.margin_*_inches`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrintMargins {
    None,
    Narrow,
    #[default]
    Default,
    Wide,
}

/// What happens when a tab navigates to a PDF.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PdfViewer {
    /// Chromium's built-in viewer shows the PDF in the tab (search, thumbnails, forms,
    /// annotations).
    #[default]
    Inline,
    /// PDFs are saved as downloads, never shown.
    Download,
}

/// Viewing PDFs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Pdf {
    pub viewer: PdfViewer,
}

/// Print and Save as PDF.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Print {
    /// Folder the PDF goes to when not asking where; empty: the download folder.
    pub directory: String,
    /// The dialog's last choices (they are kept for next time).
    pub paper: PaperSize,
    pub landscape: bool,
    pub margins: PrintMargins,
    /// Print background colours and images.
    pub backgrounds: bool,
    /// Title, date, address and page numbers in the page margins.
    pub header_footer: bool,
    /// Scale of the content in percent.
    pub scale_percent: u32,
    /// Margin widths of the three presets (inches).
    pub margin_narrow_inches: f32,
    pub margin_default_inches: f32,
    pub margin_wide_inches: f32,
    /// Open the PDF in Axion once it is saved.
    pub open_after_saving: bool,
}

impl Default for Print {
    fn default() -> Self {
        Self {
            directory: String::new(),
            paper: PaperSize::A4,
            landscape: false,
            margins: PrintMargins::Default,
            backgrounds: false,
            header_footer: false,
            scale_percent: 100,
            margin_narrow_inches: 0.2,
            margin_default_inches: 0.4,
            margin_wide_inches: 1.0,
            open_after_saving: false,
        }
    }
}

/// File formats of screenshots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShotFormat {
    #[default]
    Png,
    Jpeg,
}

/// What happens to a screenshot once it is taken.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShotAfter {
    /// Show it with the choice to copy or save.
    #[default]
    Ask,
    Copy,
    Save,
}

/// The screenshot tool.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Screenshot {
    /// Folder for saved screenshots when not asking where; empty: the download folder.
    pub directory: String,
    pub format: ShotFormat,
    /// JPEG quality, 1–100.
    pub jpeg_quality: u8,
    pub after_capture: ShotAfter,
    /// A full page screenshot stops at this many CSS pixels of height.
    pub full_page_max_height: u32,
    /// How long a full page screenshot waits after each scroll step for the page to draw (ms).
    pub scroll_settle_ms: u32,
    /// How dark the page gets around the selection (0–1).
    pub dim_opacity: f32,
    /// The smallest selection that counts (logical px); smaller drags are ignored.
    pub min_selection: f32,
}

impl Default for Screenshot {
    fn default() -> Self {
        Self {
            directory: String::new(),
            format: ShotFormat::Png,
            jpeg_quality: 90,
            after_capture: ShotAfter::Ask,
            full_page_max_height: 16_000,
            scroll_settle_ms: 250,
            dim_opacity: 0.45,
            min_selection: 8.0,
        }
    }
}

/// Find on Page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Find {
    /// Match upper and lower case exactly (the find bar's "Aa" toggle).
    pub match_case: bool,
}

/// Page zoom (Ctrl +/-/0), remembered per site.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Zoom {
    /// Zoom of sites that have none of their own (percent).
    pub default_percent: f64,
    /// One zoom step, in Chromium zoom levels (each level is x1.2; 0.5 steps through 100, 110, 120, 131 ...).
    pub step: f64,
    /// Smallest and largest zoom (percent).
    pub min_percent: f64,
    pub max_percent: f64,
    /// Remember a site's zoom (in the profile's site settings) and apply it to every page of
    /// that site. Off: zoom belongs to the tab and resets when another site loads.
    pub remember_per_site: bool,
    /// Show the zoom (with a reset on click) in the address field while a page is not at its
    /// default zoom.
    pub show_indicator: bool,
}

impl Default for Zoom {
    fn default() -> Self {
        Self {
            default_percent: 100.0,
            step: 0.5,
            min_percent: 25.0,
            max_percent: 500.0,
            remember_per_site: true,
            show_indicator: true,
        }
    }
}

/// What a touchpad gesture does (`[input.gestures]`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GestureAction {
    /// Nothing: the gesture goes to the page (or is ignored).
    None,
    /// History back, with the page sliding along with the fingers.
    #[default]
    Back,
    /// History forward, with the page sliding along.
    Forward,
    /// Page zoom (pinch only).
    Zoom,
    TabOverview,
    PreviousTab,
    NextTab,
}

/// What each gesture does. Swipes need the fingers (`input.swipe_fingers`) on a touchpad;
/// `swipe_up` and `swipe_down` only exist for three or more fingers on Wayland (two fingers
/// moving up or down are page scrolling).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Gestures {
    /// Fingers moving right (the page follows them: back in Safari's direction).
    pub swipe_right: GestureAction,
    /// Fingers moving left.
    pub swipe_left: GestureAction,
    pub swipe_up: GestureAction,
    pub swipe_down: GestureAction,
    /// Two fingers spreading or pinching: `zoom` or `none`.
    pub pinch: GestureAction,
}

impl Default for Gestures {
    fn default() -> Self {
        Self {
            swipe_right: GestureAction::Back,
            swipe_left: GestureAction::Forward,
            swipe_up: GestureAction::None,
            swipe_down: GestureAction::None,
            pinch: GestureAction::Zoom,
        }
    }
}

/// Touchpad gestures: swiping through history, pinching to zoom.
///
/// Two-finger swipes arrive as horizontal scrolling (any platform); pinches and three-finger
/// swipes come from the Wayland pointer-gestures protocol (Wayland only, and only what the
/// compositor leaves to applications; X11 has neither).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Input {
    /// Input methods (CJK, dead keys and compose sequences, emoji pickers, on-screen keyboards)
    /// work in the text fields of pages: Axion hands the composition to Chromium and tells the
    /// desktop where the caret is. Off: only finished key presses reach the page (the previous
    /// behaviour; a way out if an input method misbehaves).
    pub page_ime: bool,
    /// Swiping sideways moves through history, with the page sliding along.
    pub swipe_navigation: bool,
    /// How many fingers swipe through history: 2 (a horizontal scroll that the page does not
    /// use) or 3 (the compositor's swipe gesture, Wayland only).
    pub swipe_fingers: u32,
    /// A swipe goes through when the page was dragged this far (share of the page's width)
    /// ...
    pub swipe_threshold: f32,
    /// ... or was let go faster than this (px/s).
    pub swipe_velocity: f32,
    /// Pixels the page slides per pixel the fingers move.
    pub swipe_gain: f32,
    /// Pixels of sideways travel (and twice as much as the vertical) before a swipe starts.
    pub swipe_min_travel: f32,
    /// How far the page stretches where there is no history in that direction (0: not at all).
    pub swipe_resistance: f32,
    /// A swipe without phases (X11, mice) ends after this long without events (ms).
    pub swipe_idle_ms: u32,
    /// How long a swipe waits for the page to say it does not scroll sideways itself; then it
    /// starts anyway (pages without Axion's script).
    pub swipe_verdict_timeout_ms: u32,
    /// After a swipe went through, the old page stays away until the new one is there, at most
    /// this long (ms) ...
    pub swipe_reveal_timeout_ms: u32,
    /// ... and then this much longer (ms).
    pub swipe_reveal_delay_ms: u32,
    /// Diameter of the arrow that shows what the swipe will do (pt).
    pub swipe_indicator_size: f32,
    /// Pinching zooms the page.
    pub pinch_zoom: bool,
    /// How many zoom steps (see `zoom.step`) a doubling of the finger distance is worth.
    pub pinch_sensitivity: f32,
    /// Ctrl and the scroll wheel zoom the page.
    pub ctrl_scroll_zoom: bool,
    /// Ctrl and the wheel (and a pinch) reach the page first, as in Chromium: Axion zooms the
    /// page only when the page did not use the event (charts and maps zoom themselves).
    pub ctrl_wheel_page_first: bool,
    /// How long Axion waits for the page's answer to such a wheel event before it zooms the
    /// page anyway (pages without Axion's script never answer) (ms).
    pub ctrl_wheel_verdict_timeout_ms: u32,
    /// Gesture to action table.
    pub gestures: Gestures,
}

impl Default for Input {
    fn default() -> Self {
        Self {
            page_ime: true,
            swipe_navigation: true,
            swipe_fingers: 2,
            swipe_threshold: 0.30,
            swipe_velocity: 900.0,
            swipe_gain: 1.0,
            swipe_min_travel: 14.0,
            swipe_resistance: 0.35,
            swipe_idle_ms: 140,
            swipe_verdict_timeout_ms: 120,
            swipe_reveal_timeout_ms: 1200,
            swipe_reveal_delay_ms: 90,
            swipe_indicator_size: 44.0,
            pinch_zoom: true,
            pinch_sensitivity: 1.0,
            ctrl_scroll_zoom: true,
            ctrl_wheel_page_first: true,
            ctrl_wheel_verdict_timeout_ms: 30,
            gestures: Gestures::default(),
        }
    }
}

/// The command palette (Ctrl+K).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CommandPalette {
    /// Rows listed at once (the list scrolls by the selection).
    pub max_rows: u32,
    /// Show each command's shortcut.
    pub show_shortcuts: bool,
    /// The palette is this wide (logical px; it shrinks with the window).
    pub width: f32,
}

impl Default for CommandPalette {
    fn default() -> Self {
        Self { max_rows: 8, show_shortcuts: true, width: 560.0 }
    }
}

/// The Search Everything panel (Ctrl+K).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SearchEverything {
    /// Rows listed at once (the list scrolls by the selection).
    pub max_rows: u32,
    /// The panel is this wide (logical px; it shrinks with the window).
    pub width: f32,
    /// Rows each section shows at most in the panel (it scrolls, so more than the address
    /// field's `address.suggest_per_section`).
    pub per_section: u32,
    /// Most rows in all.
    pub max_results: u32,
    /// List the commands (keymap actions) too.
    pub commands: bool,
}

impl Default for SearchEverything {
    fn default() -> Self {
        Self { max_rows: 8, width: 640.0, per_section: 5, max_results: 40, commands: true }
    }
}

/// The suggestions under the address field while typing (Settings › Search).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Address {
    /// Each section ("Bookmarks", "History" …) shows at most this many rows.
    pub suggest_per_section: u32,
    /// The whole list has at most this many rows.
    pub suggest_max: u32,
    /// A visit counts half as much after this many days (the "frecency" ranking).
    pub suggest_half_life_days: f32,
    /// Suggest pages from the history.
    pub suggest_history: bool,
    /// Suggest bookmarks.
    pub suggest_bookmarks: bool,
    /// Complete the typed host inline from the history and bookmarks (`mango` becomes
    /// `mango|client.com`, the added part selected; Enter opens it). Never once the text has a space.
    pub inline_autocomplete: bool,
    /// Suggest the open tabs ("Switch to Tab").
    pub suggest_tabs: bool,
    /// Suggest finished downloads (by file name).
    pub suggest_downloads: bool,
    /// Suggest the reading list's pages.
    pub suggest_reading_list: bool,
    /// Suggest the playlist's videos.
    pub suggest_playlist: bool,
    /// Suggest Settings rows ("Settings" section, for a query that names one).
    pub suggest_settings: bool,
    /// A private window suggests history, downloads, the reading list and the playlist too.
    /// Off, it shows bookmarks and its own open tabs only.
    pub private_suggest_history: bool,
    /// Remember what was searched for and list it ("Recent Searches") when the field is tapped
    /// (the Apple apps). Off: nothing is saved and the list is hidden.
    pub recent_searches: bool,
    /// The most searches remembered (the oldest go first).
    pub recent_searches_max: u32,
    /// A microphone button in the address field and the start page's search field to speak a
    /// search (the Apple apps, with the system's speech recognition).
    pub voice_input: bool,
    /// Ask the current search engine for suggestions while typing and list them under the Top
    /// Hit (the Apple apps; the typed text goes to the engine, never in a private tab).
    pub search_suggestions: bool,
    /// The most search engine suggestions listed.
    pub search_suggestions_max: u32,
    /// Rows of the one combined section of bookmarks, history and open tabs while typing
    /// (the Apple apps; the desktop keeps `suggest_per_section`).
    pub suggest_mixed_max: u32,
    /// A suggestion request starts this long after the last keystroke (ms).
    pub search_suggestions_debounce_ms: u32,
    /// Voice search ends after this many seconds of silence once words were heard.
    pub voice_silence_seconds: f32,
    /// Voice search gives up after this many seconds if nothing was said.
    pub voice_start_timeout_seconds: f32,
}

impl Default for Address {
    fn default() -> Self {
        Self {
            suggest_per_section: 3,
            suggest_max: 10,
            suggest_half_life_days: 14.0,
            suggest_history: true,
            suggest_bookmarks: true,
            inline_autocomplete: true,
            suggest_tabs: true,
            suggest_downloads: true,
            suggest_reading_list: true,
            suggest_playlist: true,
            suggest_settings: true,
            private_suggest_history: false,
            recent_searches: true,
            recent_searches_max: 25,
            voice_input: true,
            search_suggestions: true,
            search_suggestions_max: 5,
            suggest_mixed_max: 5,
            search_suggestions_debounce_ms: 150,
            voice_silence_seconds: 1.5,
            voice_start_timeout_seconds: 6.0,
        }
    }
}

/// Which Whisper model recognises speech (`axion-voice`). Both are multilingual.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoiceModel {
    /// About 78 MB; fast, less accurate.
    Tiny,
    /// About 148 MB; the default.
    #[default]
    Base,
}

/// Voice input (the microphone button): offline speech recognition with whisper.cpp on a model
/// downloaded once, with the user's consent. Nothing is sent anywhere while listening. The
/// button itself and the silence and start timeouts are `address.voice_*`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Voice {
    /// The speech model (downloaded on first use).
    pub model: VoiceModel,
    /// `auto` (the model detects it), `follow_ui` (the interface language), or an ISO 639-1
    /// code such as `de` or `en`.
    pub language: String,
    /// Threads the recogniser uses (it runs at low priority, so the page stays smooth).
    pub threads: u32,
    /// How often the text so far is refreshed while speaking (milliseconds).
    pub partial_interval_ms: u32,
    /// Listening ends after this many seconds in any case (Whisper handles up to 30).
    pub max_seconds: f32,
    /// How far above the background noise a sound must be to count as speech (dB).
    pub vad_margin_db: f32,
    /// Sounds quieter than this never count as speech (dBFS, whatever the noise floor).
    pub vad_min_level_db: f32,
    /// Speech must last this long to count as a start (milliseconds), so a click is ignored.
    pub vad_min_speech_ms: u32,
    /// A model download without progress for this long is given up (seconds).
    pub download_timeout_seconds: u32,
}

impl Default for Voice {
    fn default() -> Self {
        Self {
            model: VoiceModel::Base,
            language: "follow_ui".to_owned(),
            threads: 2,
            partial_interval_ms: 1000,
            max_seconds: 28.0,
            vad_margin_db: 9.0,
            vad_min_level_db: -50.0,
            vad_min_speech_ms: 120,
            download_timeout_seconds: 30,
        }
    }
}

/// Chromium's developer tools (unchanged: Axion does not build its own). They open in a
/// window of their own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DevTools {
    /// Allows the developer tools (F12, Inspect, View Source, Responsive Design Mode). Off,
    /// none of it is reachable.
    pub enabled: bool,
    /// Responsive Design Mode: the device a tab shows when the mode is turned on (an id of
    /// the device table, e.g. `iphone-15`, `pixel-8`, `ipad-mini`, `desktop-1920`).
    pub responsive_mode_default_preset: String,
    /// Responsive Design Mode: the device that was chosen last becomes the default for the
    /// next tab (`responsive_mode_default_preset`).
    pub responsive_mode_remember: bool,
    /// Responsive Design Mode: draws a device frame (bezel) around phones and tablets.
    pub responsive_mode_show_frame: bool,
    /// Responsive Design Mode: the device frame's colour.
    pub responsive_mode_frame_color: Color,
}

impl Default for DevTools {
    fn default() -> Self {
        Self {
            enabled: true,
            responsive_mode_default_preset: "iphone-15".into(),
            responsive_mode_remember: true,
            responsive_mode_show_frame: true,
            responsive_mode_frame_color: Color::rgb(0x0B0B0C),
        }
    }
}

/// Remembering the window and the panels between runs, and how quitting behaves. The remembered
/// values themselves (position, size, which panels are open) live in the profile's
/// `window.toml`, not here: they change all the time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WindowBehavior {
    /// Reopen the window where and how big it was (maximized, fullscreen and monitor included).
    pub restore_geometry: bool,
    /// Reopen the sidebar and its sections as they were.
    pub restore_panels: bool,
    /// Reopen Picture in Picture as big as the user last made it (the same area, at the new
    /// video's shape).
    pub restore_pip_size: bool,
    /// The window's state is written this many milliseconds after it last changed.
    pub save_delay_ms: u32,
    /// A remembered position is used only while at least this much of the window (logical px
    /// each way) is still on a connected monitor; else the window opens on the default monitor.
    pub min_visible_px: u32,
    /// Quitting waits this long (milliseconds, counted from the close request) for Chromium to
    /// shut down; then the process ends at once (everything of ours is saved before that, and
    /// the cookies are already on their way to disk). 0 never forces the exit. With "clear
    /// cookies on quit" the wait is at least 3 s, so the clearing finishes.
    pub shutdown_timeout_ms: u32,
    /// How long (milliseconds) quitting waits for the pages to close before it stops
    /// waiting for them.
    pub close_pages_timeout_ms: u32,
    /// Who draws the window's frame: Axion itself (`custom`: no title bar, the window buttons
    /// sit at the toolbar's left end, the window gets rounded corners) or the desktop
    /// (`system`: the usual title bar and frame; the escape hatch for compositors where `custom`
    /// misbehaves).
    pub decorations: WindowDecorations,
    /// With `decorations = "custom"`: the side of the main window's toolbar (or of the docked
    /// sidebar's header) the window buttons sit on. Panels (Settings, Passwords) keep their
    /// close button at the top left.
    pub controls_side: ControlsSide,
    /// With `decorations = "custom"`: width (logical px) of the strip along the window's edges
    /// that resizes it when dragged (the corners count double).
    pub resize_border_px: f32,
    /// The smallest a browser window gets (logical px; the window manager refuses to shrink it
    /// further, and the saved geometry is raised to it). Small enough for a narrow side-by-side
    /// window, large enough that the toolbar, the sidebar card and the panels still lay out.
    pub min_width: f32,
    pub min_height: f32,
    /// With `decorations = "custom"`: the flat colours of the window buttons .
    pub light_close: Color,
    pub light_minimize: Color,
    pub light_zoom: Color,
    /// The buttons of a window that is not in front (until the pointer is over them).
    pub light_unfocused: Color,
    /// The glyphs (x, -, zoom) on the buttons while the pointer is over them.
    pub light_close_glyph: Color,
    pub light_minimize_glyph: Color,
    pub light_zoom_glyph: Color,
    /// An extra shade multiplied into the three glyph colours (white: none); its alpha is kept.
    pub light_glyph: Color,
    /// Reopening the last session reopens every window of it,
    /// each with its tabs, tab groups and place. Off: the other windows' tabs and groups come
    /// back in the first window.
    pub restore_windows: bool,
    /// A link opened from another app (`xdg-open`, a chat app, the file manager) brings the
    /// window it opens in to the front. On Wayland that needs the launcher's activation token
    /// (`XDG_ACTIVATION_TOKEN`, forwarded by the second `axion` process); without one the
    /// window asks for attention (KWin marks its taskbar entry), see `raise_via_kwin`.
    pub raise_on_external_link: bool,
    /// On KDE Plasma (Wayland): when such a link came without an activation token, or KWin did
    /// not give the window the focus with it within `raise_check_ms`, ask KWin directly (a
    /// one-shot KWin script) to bring the window to the front. Off: only ask for attention.
    pub raise_via_kwin: bool,
    /// How long (milliseconds) a window raised with a launcher's activation token waits for the
    /// focus before it falls back to `raise_via_kwin`.
    pub raise_check_ms: u32,
}

/// Who draws the window's frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowDecorations {
    /// Axion draws the window buttons and the corners (client-side decorations).
    #[default]
    Custom,
    /// The desktop's own title bar and frame.
    System,
}

/// The side of the toolbar the window buttons sit on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ControlsSide {
    #[default]
    Left,
    Right,
}

impl Default for WindowBehavior {
    fn default() -> Self {
        Self {
            restore_geometry: true,
            restore_panels: true,
            restore_pip_size: true,
            save_delay_ms: 800,
            min_visible_px: 120,
            shutdown_timeout_ms: 330,
            close_pages_timeout_ms: 200,
            decorations: WindowDecorations::Custom,
            controls_side: ControlsSide::Left,
            resize_border_px: 6.0,
            min_width: 640.0,
            min_height: 480.0,
            light_close: Color::rgb(0xFF5F57),
            light_minimize: Color::rgb(0xFEBC2E),
            light_zoom: Color::rgb(0x28C840),
            light_unfocused: Color::rgb(0xA7A7A7),
            light_close_glyph: Color::rgb(0x80302C),
            light_minimize_glyph: Color::rgb(0x7F5E17),
            light_zoom_glyph: Color::rgb(0x146420),
            light_glyph: Color::rgb(0xFFFFFF),
            restore_windows: true,
            raise_on_external_link: true,
            raise_via_kwin: true,
            raise_check_ms: 500,
        }
    }
}

/// The sidebar's panels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sidebar {
    /// The History panel opens with every day but today folded away (a search shows matches
    /// unfolded either way).
    pub history_collapse_older: bool,
    /// How many history entries the sidebar's History panel lists (the History sheet reads
    /// more, see `history.sheet_max_entries`). Every row is a set of widgets, so a long list
    /// makes the panel slow to open.
    pub history_rows: u32,
    /// The Reading List panel lists the pages already read too (under the unread ones); off:
    /// only the unread.
    pub reading_list_show_read: bool,
    /// Opening a page from the Reading List marks it read.
    pub reading_list_mark_read_on_open: bool,
    /// How many pages the Reading List panel lists at most (the newest first).
    pub reading_list_rows: u32,
    /// The Apple apps' sidebar: the Quick Access rows it shows, in order (`bookmarks`,
    /// `reading_list`, `history`, `playlist`, `downloads`, `passwords`, `settings`). The
    /// sidebar's edit mode reorders and hides them; the desktop's sidebar ignores the key.
    pub quick_access: Vec<String>,
}

impl Default for Sidebar {
    fn default() -> Self {
        Self {
            history_collapse_older: true,
            history_rows: 300,
            reading_list_show_read: true,
            reading_list_mark_read_on_open: true,
            reading_list_rows: 500,
            quick_access: [
                "bookmarks",
                "reading_list",
                "history",
                "playlist",
                "downloads",
                "passwords",
                "settings",
            ]
            .map(String::from)
            .to_vec(),
        }
    }
}

/// The History sheet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct History {
    /// The History sheet opens with every day but today folded away (a search shows its matches
    /// unfolded either way; days the user opened or folded keep their state while the sheet
    /// stays open).
    pub collapse_older_days: bool,
    /// The sheet lists at most this many entries (the most recently visited first); they are
    /// read from the database on a background thread.
    pub sheet_max_entries: u32,
    /// How long typing in the search field rests before the database is asked (milliseconds).
    pub search_debounce_ms: u32,
}

impl Default for History {
    fn default() -> Self {
        Self { collapse_older_days: true, sheet_max_entries: 100_000, search_debounce_ms: 150 }
    }
}

/// The big list sheets (History, Downloads).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Lists {
    /// Rows built above and below the visible ones, so scrolling shows rows at once. Only the
    /// visible rows and this margin exist as widgets, however long the list is.
    pub overscan_rows: u32,
    /// A checkbox replaces a row's icon while the pointer is on it (off: checkboxes only show
    /// in selection mode).
    pub hover_checkboxes: bool,
    /// Deleting more entries than this at once (selected one by one or with Select All) asks
    /// first ("Delete 1,200 entries?"). 0 asks every time.
    pub confirm_delete_over: u32,
}

impl Default for Lists {
    fn default() -> Self {
        Self { overscan_rows: 6, hover_checkboxes: true, confirm_delete_over: 50 }
    }
}

/// General interface behaviour.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ui {
    /// A page element's tooltip (its `title`) shows at most this many characters (cut with an
    /// ellipsis).
    pub page_tooltip_max_chars: u32,
    /// Gap between the pointer and a page element's tooltip (logical pixels).
    pub page_tooltip_offset: f32,
    /// The page context menu's "Search … for “text”" row shows at most this many characters of
    /// the selection (cut with an ellipsis).
    pub page_context_menu_label_chars: u32,
    /// The most characters of a selection the context menu searches for.
    pub page_context_menu_query_chars: u32,
    /// The context menu's "Share…" row for selected text (opens a new e-mail with the text and
    /// the page's address).
    pub page_context_menu_share: bool,
    /// "Copy Image" scales images larger than this down (pixels on the long side).
    pub copy_image_max_px: u32,
    /// A frame that would look exactly like the one on screen is not composited and presented
    /// again: while nothing moves the GPU rests (the window still checks for changes once per
    /// display refresh). Off: every frame is drawn.
    pub skip_unchanged_frames: bool,
    /// After this many frames in a row were skipped as unchanged, the window checks for changes
    /// less often (`idle_check_interval_ms`): an idle window wakes a few times a second instead
    /// of at every display refresh. Input, page frames and page events still show at once.
    pub idle_frames_before_slowing: u32,
    /// How often an idle window checks for changes once it slowed down (milliseconds; 0: at
    /// every display refresh). This is also the most a timer-driven change of the interface
    /// (a tooltip appearing, a notice leaving) can come late.
    pub idle_check_interval_ms: u32,
    /// After this many more frames in a row were skipped at the slowed-down rate, an idle
    /// window checks even less often (`idle_deep_check_interval_ms`).
    pub idle_frames_before_deep: u32,
    /// How often a window that has been idle for a good while checks for changes (milliseconds;
    /// 0: keep checking every `idle_check_interval_ms`). Everything that changes what the window
    /// shows wakes it by itself (input, page frames, timers); this is the safety net, so it can
    /// be slow. Default: 250 on Windows, off elsewhere.
    pub idle_deep_check_interval_ms: u32,
    /// With several windows open in one process, a window whose display server does not pace
    /// it (X11: no frame callbacks) draws its next frame no sooner than this share of its
    /// monitor's refresh after its last one, so waiting for its display (a full swapchain)
    /// never holds up the other windows (0: off).
    pub multi_window_pace: f32,
    /// Most site icons kept in memory (and on the graphics card); the least recently shown of
    /// the ones cached on disk leave memory beyond it and are read again when needed (0: no
    /// limit).
    pub max_site_icons_in_memory: u32,
    /// A dropdown list (the language pickers in Settings) shows this many rows at once and
    /// scrolls beyond them.
    pub dropdown_visible_rows: u32,
    /// A web page's `<select>` list is at least this wide (logical px) ...
    pub select_min_width: f32,
    /// ... and at most this wide (it is as wide as its longest option needs, in between).
    pub select_max_width: f32,
    /// Typing in an open `<select>` list jumps to the option that starts with what was typed;
    /// the typed text is forgotten after this many milliseconds.
    pub select_type_ahead_ms: u32,
    /// Most options of one `<select>` shown (the list is cut off beyond; at most 1000).
    pub select_max_options: u32,
}

impl Default for Ui {
    fn default() -> Self {
        Self {
            page_tooltip_max_chars: 300,
            page_tooltip_offset: 22.0,
            page_context_menu_label_chars: 14,
            page_context_menu_query_chars: 400,
            page_context_menu_share: true,
            copy_image_max_px: 8192,
            skip_unchanged_frames: true,
            idle_frames_before_slowing: 30,
            idle_check_interval_ms: 50,
            idle_frames_before_deep: 40,
            idle_deep_check_interval_ms: if cfg!(windows) { 250 } else { 0 },
            multi_window_pace: 0.9,
            max_site_icons_in_memory: 512,
            dropdown_visible_rows: 9,
            select_min_width: 120.0,
            select_max_width: 520.0,
            select_type_ahead_ms: 1000,
            select_max_options: 800,
        }
    }
}

/// The repository Axion's releases are published in, as `owner/name` (GitHub, or any forge
/// with a GitHub-compatible releases API via `updates.api_url`). **Fill this in once the
/// project's repository exists**; while it and `updates.manifest_url` are both empty, the
/// updater does nothing at all (no network access, no notices).
pub const DEFAULT_REPOSITORY: &str = "xyzhenrik/Axion";

/// Which releases the updater offers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateChannel {
    /// Only final releases.
    #[default]
    Stable,
    /// Also pre-releases (alpha, beta, rc).
    Prerelease,
}

/// Looking for newer Axion versions (Settings › About). Inert while no source is set.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Updates {
    /// Master switch for update checks (a no-op while no source is set).
    pub enabled: bool,
    /// `owner/name` of the releases' repository (a full `https://github.com/owner/name`
    /// address works too). Empty (the default, nothing stored): [`DEFAULT_REPOSITORY`]
    /// applies; a value here overrides it. Read it through [`Updates::effective_repository`].
    pub repository: String,
    /// A forge without a GitHub-style API: the address of a JSON manifest
    /// (`{"version": "1.2.3", "notes": "…", "url": "release page", "assets": [{"name": "…",
    /// "url": "…", "sha256": "…"}]}`). Wins over `repository` when both are set.
    pub manifest_url: String,
    /// The GitHub-compatible API of the repository's host.
    pub api_url: String,
    pub channel: UpdateChannel,
    /// Automatic checks happen at most this often (hours).
    pub check_interval_hours: u32,
    /// Check shortly after Axion starts, when the interval has passed.
    pub auto_check_on_start: bool,
    /// The automatic check runs this long after Axion started (seconds), out of the way of
    /// loading the first page.
    pub startup_delay_seconds: u32,
    /// "Remind Me Later" silences the automatic notice for this long (hours).
    pub remind_later_hours: u32,
    /// Give up on a check after this many seconds.
    pub timeout_seconds: u32,
    /// Larger downloads (the AppImage) are refused (MB).
    pub max_download_mb: u32,
    /// A downloaded tarball may unpack to at most this much (MB); more is refused as a bomb.
    pub max_extracted_mb: u32,
    /// Refuse update sources, release documents and downloads that are not `https://` (a
    /// loopback address such as `127.0.0.1` is exempt, for local test servers). Off only for a
    /// trusted internal mirror over plain http.
    pub require_https: bool,
    /// Refuse an update unless its checksum file (`SHA256SUMS`, or the manifest) carries a valid
    /// ed25519 signature (`SHA256SUMS.sig`, `<manifest>.sig`) from the key pinned in the binary.
    /// Off only for development builds and private mirrors that sign nothing.
    pub require_signature: bool,
    /// Refuse an update that publishes no SHA-256 for the file it downloads. Off only for
    /// development builds and private mirrors that publish none.
    pub require_checksum: bool,
    /// While an update runs, its progress lines and bar refresh this often (ms).
    pub progress_interval_ms: u32,
    /// When the last check ran (Unix seconds; 0: never). Written by Axion.
    pub last_checked: u64,
    /// A version the user chose to skip: no automatic notice for it. Written by Axion.
    pub skipped_version: String,
    /// No automatic notice before this time (Unix seconds). Written by Axion.
    pub remind_until: u64,
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            enabled: true,
            repository: String::new(),
            manifest_url: String::new(),
            api_url: "https://api.github.com".into(),
            channel: UpdateChannel::Stable,
            check_interval_hours: 24,
            auto_check_on_start: true,
            startup_delay_seconds: 8,
            remind_later_hours: 24,
            timeout_seconds: 10,
            max_download_mb: 1024,
            max_extracted_mb: 4096,
            require_https: true,
            require_signature: true,
            require_checksum: true,
            progress_interval_ms: 250,
            last_checked: 0,
            skipped_version: String::new(),
            remind_until: 0,
        }
    }
}

impl Updates {
    /// The repository in effect: the user's own, or [`DEFAULT_REPOSITORY`] when none is typed.
    pub fn effective_repository(&self) -> &str {
        self.effective_repository_or(DEFAULT_REPOSITORY)
    }

    /// [`Self::effective_repository`] with another default (tests, and a build whose default
    /// is empty).
    pub fn effective_repository_or<'a>(&'a self, default: &'a str) -> &'a str {
        let typed = self.repository.trim();
        if typed.is_empty() { default.trim() } else { typed }
    }

    /// Text for the settings field: empty while the default applies, so its placeholder shows.
    pub fn repository_field_text(&self) -> &str {
        let typed = self.repository.trim();
        if typed == DEFAULT_REPOSITORY.trim() { "" } else { typed }
    }

    /// Stores what the user typed. Blank, or the default itself, returns to the default and
    /// stores nothing.
    pub fn set_repository(&mut self, typed: &str) {
        let typed = typed.trim();
        self.repository = if typed == DEFAULT_REPOSITORY.trim() { String::new() } else { typed.into() };
    }

    /// Whether a repository (typed or default) or manifest address is configured.
    pub fn has_source(&self) -> bool {
        self.has_source_or(DEFAULT_REPOSITORY)
    }

    /// [`Self::has_source`] with another default repository.
    pub fn has_source_or(&self, default: &str) -> bool {
        !self.effective_repository_or(default).is_empty() || !self.manifest_url.trim().is_empty()
    }
}

/// The bubble that shows where a link under the pointer leads.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LinkPreview {
    /// Show the bubble.
    pub enabled: bool,
    /// How long the pointer rests on a link before the bubble appears (ms).
    pub show_delay_ms: u32,
    /// How long the bubble stays up before it grows to show the whole address on two lines (ms).
    pub expand_after_ms: u32,
    /// The widest the short bubble gets, as a share of the page's width (0.1 to 1).
    pub max_width_fraction: f32,
    /// How long the bubble lingers after the pointer left the link (ms; avoids flicker between
    /// neighbouring links).
    pub hide_delay_ms: u32,
    /// Keep the bubble clear of the pointer: it moves to the other bottom corner when the
    /// pointer comes closer than this (px).
    pub pointer_clearance: f32,
    /// Show nothing for `javascript:` links (like Chrome).
    pub hide_javascript_urls: bool,
}

impl Default for LinkPreview {
    fn default() -> Self {
        Self {
            enabled: true,
            show_delay_ms: 120,
            expand_after_ms: 1200,
            max_width_fraction: 0.6,
            hide_delay_ms: 80,
            pointer_clearance: 36.0,
            hide_javascript_urls: true,
        }
    }
}

/// Pasting into pages.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Clipboard {
    /// Larger images and files on the clipboard are left out of a paste (MB). Only used where
    /// Axion hands the clipboard to pages itself (Wayland).
    pub max_paste_mb: u32,
    /// Whether text a page copies (`navigator.clipboard.writeText()`, `document.execCommand("copy")`,
    /// "Copy" buttons) and what the user copies in a page (Ctrl+C, Ctrl+X, context-menu Copy) is
    /// handed to the desktop clipboard by Axion.
    pub page_copy: PageCopy,
    /// Text a page copies is cut off at this size (KB).
    pub max_page_copy_kb: u32,
    /// How long a page's clipboard read (`navigator.clipboard.readText()`) waits for Axion to
    /// read the desktop clipboard before it gets what Chromium saw (milliseconds).
    pub page_read_wait_ms: u32,
    /// The same when the user is asked for the permission first (milliseconds).
    pub page_read_ask_ms: u32,
}

/// Who puts what a page copies on the desktop clipboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PageCopy {
    /// Axion where Chromium cannot reach the clipboard itself (Wayland), else Chromium.
    #[default]
    Auto,
    /// Always Axion (also on X11; for testing).
    Always,
    /// Only Chromium.
    Never,
}

impl Default for Clipboard {
    fn default() -> Self {
        Self {
            max_paste_mb: 64,
            page_copy: PageCopy::Auto,
            max_page_copy_kb: 4096,
            page_read_wait_ms: 3000,
            page_read_ask_ms: 60_000,
        }
    }
}

/// How Chromium hands finished page frames to Axion.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PageFrames {
    /// Share them as GPU textures where that is known to work (NVIDIA's driver on Wayland),
    /// copy them through memory elsewhere.
    #[default]
    Auto,
    /// Always share GPU memory. On AMD's RADV driver this can crash the GPU driver.
    Gpu,
    /// Always copy frames through system memory.
    Software,
}

/// Which graphics card Axion draws with (and Chromium is pinned to).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GpuChoice {
    /// The discrete card if there is one (`AXION_GPU` can override).
    #[default]
    Auto,
    /// The integrated card (power saving).
    Low,
    /// The most powerful card (performance).
    High,
}

/// Hardware acceleration. Everything here is read when Axion starts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Hardware {
    /// Master switch. Off: Chromium renders pages, video and canvas in software and pages are
    /// painted through system memory. Axion's own interface still needs the GPU (wgpu).
    pub enabled: bool,
    /// How page frames reach Axion (`AXION_OSR=software|gpu` overrides it).
    pub page_frames: PageFrames,
    /// Which graphics card to use (`AXION_GPU=low` overrides it).
    pub gpu: GpuChoice,
    /// GPU rasterization (also what makes WebGL and canvas smooth) and zero-copy uploads.
    pub gpu_rasterization: bool,
    /// Software page frames (the path used on AMD and under XWayland) upload only the parts
    /// Chromium repainted, not the whole page every frame. Off: always the whole frame.
    pub partial_page_uploads: bool,
    /// How often (milliseconds) Axion checks that Chromium's GPU process still runs. When it
    /// was replaced after a crash, every page is painted again so no tab stays blank or
    /// frozen (0: do not watch).
    pub gpu_watch_interval_ms: u32,
    /// Windows: run Chromium's renderer, GPU and utility processes in Chromium's sandbox
    /// (restricted tokens, job objects, AppContainers). It needs the installed or packaged
    /// Axion (CEF's bootstrap `axion.exe` with `axion.dll`); a development build's plain
    /// `axion.exe` always runs without it. Off: no sandbox (`--no-sandbox`), only for
    /// troubleshooting. Linux always sandboxes; this key is ignored there.
    pub windows_sandbox: bool,
}

impl Default for Hardware {
    fn default() -> Self {
        Self {
            enabled: true,
            page_frames: PageFrames::Auto,
            gpu: GpuChoice::Auto,
            gpu_rasterization: true,
            partial_page_uploads: true,
            gpu_watch_interval_ms: 2000,
            windows_sandbox: true,
        }
    }
}

/// How hard Shields blocks on a site.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShieldLevel {
    Off,
    /// Third-party ads and trackers, ad popups and ad redirects.
    #[default]
    Standard,
    /// Also first-party ads, every cross-site redirect without a click, and `utm_` parameters.
    Aggressive,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Shields {
    /// Level for sites without their own setting (set per site in the Shields popover).
    pub default_level: ShieldLevel,
    /// Hide ad placeholders left on the page (cosmetic filters).
    pub hide_ad_elements: bool,
    /// Block tabs and windows a page opens without a click or key press.
    pub block_popups: bool,
    /// Block redirects the page makes without a click to sites on the block lists.
    pub block_redirects: bool,
    /// Remove click-tracking parameters (fbclid, gclid, …) from links.
    pub strip_tracking_parameters: bool,
    /// Skip known tracking redirectors in links (`l.facebook.com/l.php?u=...`): go straight to
    /// the address they point at.
    pub debounce_redirects: bool,
    pub block_third_party_cookies: bool,
    /// Sites a page may always send and store cookies to, even as a third party: the sign-in
    /// providers behind "Sign in with Google/Apple/Microsoft" buttons, whose embedded frames and
    /// token requests only work with their own session cookies. Each entry covers the host and
    /// its subdomains. Empty: no exception.
    pub sign_in_hosts: Vec<String>,
    /// Filter lists in Adblock Plus / uBlock Origin syntax.
    pub lists: Vec<String>,
    /// Refresh the lists after this many hours.
    pub update_interval_hours: f32,
    /// Extra redirect resources and scriptlets (adblock-rust's JSON format) the list update
    /// downloads on top of the embedded uBlock Origin set; Brave's by default. Empty: embedded
    /// set only.
    pub resources_url: String,
    /// How many blocked hosts a page keeps for the Shields popover's "Trackers on This Webpage"
    /// list (the count itself is not capped).
    pub page_list_max: u32,
    /// How many hosts the popover's list shows before it scrolls.
    pub popover_list_rows: u32,
    /// The Apple apps: a page's blocked counter updates the chrome, and is added to the lifetime
    /// numbers (one database write), at most this often (milliseconds; a busy page blocks dozens
    /// of requests a second). 0: on every blocked request.
    pub page_counter_update_ms: u32,
    /// The Apple apps: the "Pop-up blocked" notice goes away by itself after this many seconds
    /// (0: it stays until it is answered or closed).
    pub popup_notice_seconds: u32,
}

impl Default for Shields {
    fn default() -> Self {
        Self {
            default_level: ShieldLevel::Standard,
            hide_ad_elements: true,
            block_popups: true,
            block_redirects: true,
            strip_tracking_parameters: true,
            debounce_redirects: true,
            block_third_party_cookies: true,
            sign_in_hosts: [
                "accounts.google.com",
                "appleid.apple.com",
                "idmsa.apple.com",
                "login.microsoftonline.com",
                "login.live.com",
                "www.facebook.com",
            ]
            .map(String::from)
            .to_vec(),
            lists: vec![
                "https://easylist.to/easylist/easylist.txt".into(),
                "https://easylist.to/easylist/easyprivacy.txt".into(),
                "https://ublockorigin.github.io/uAssets/filters/filters.txt".into(),
                "https://ublockorigin.github.io/uAssets/filters/privacy.txt".into(),
                "https://pgl.yoyo.org/adservers/serverlist.php?hostformat=adblockplus&showintro=0&mimetype=plaintext"
                    .into(),
            ],
            update_interval_hours: 96.0,
            resources_url: "https://raw.githubusercontent.com/brave/adblock-resources/master/dist/resources.json"
                .into(),
            page_list_max: 64,
            popover_list_rows: 7,
            page_counter_update_ms: 250,
            popup_notice_seconds: 8,
        }
    }
}

/// Privacy network: upstream proxies, WireGuard and Tor, and the rules that route tabs and
/// sites through them (Settings › Network & VPN). Secrets (proxy passwords, WireGuard keys)
/// are **not** in this file: they live in the password vault, by connection id.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Network {
    /// The connections the user set up.
    pub connections: Vec<axion_net_types::Connection>,
    /// Connection for this account's tabs (`direct` or a connection id).
    pub default_connection: axion_net_types::Target,
    /// Connection for private tabs (`direct` or an id). Unset: same as the account's.
    pub private_connection: Option<axion_net_types::Target>,
    /// Per-site routes: they beat both defaults. `[[network.site_rules]]` with `host` (covers
    /// subdomains) and `connection`.
    pub site_rules: Vec<axion_net_types::SiteRule>,
    /// When a connection is not up, block its traffic (with an explanation page) instead of
    /// sending it directly. Turning this off is the only way a request can ever leave
    /// directly although a route says otherwise.
    pub kill_switch: bool,
    /// While any route uses a connection: WebRTC may not use non-proxied UDP, DNS
    /// prefetching and preconnecting are off, secure DNS is off, Chromium's background
    /// services (component updates, sync, Safe Browsing pings, field trials) do not run.
    pub leak_protection: bool,
    /// Also switch QUIC (HTTP/3 over UDP) off when a route is set at start. Applies after a
    /// restart.
    pub disable_quic_when_routed: bool,
    /// The loopback front lets in Axion's own processes (Chromium) without a login, found by
    /// the process tree behind the connection (Linux). Off: only the per-session login works,
    /// which Chromium does not answer reliably.
    pub front_trust_own_processes: bool,
    /// When every request goes through a connection, Chromium may not resolve any name on
    /// this computer (`--host-resolver-rules`), except the proxy hosts. Applies after a
    /// restart; breaks nothing that goes through a connection.
    pub strict_dns: bool,
    /// The address "Check my IP" fetches through the route (it must return the caller's IP
    /// as text). Empty: the button is not shown. Axion never calls it by itself.
    pub check_ip_url: String,
    /// Seconds a page may take to start answering before Axion stops waiting and shows "The
    /// server isn't responding" (a navigation that has not committed yet: the server never
    /// answered; pages that started loading are not cut off). 0: wait as long as Chromium
    /// does (minutes).
    pub navigation_timeout_seconds: u32,
    /// Seconds to wait for a proxy or tunnel to answer when connecting.
    pub connect_timeout_secs: f32,
    /// Seconds between checks that a proxy still answers (the kill switch reacts within two).
    pub health_check_secs: f32,
    /// Most connections a local relay serves at once.
    pub max_relay_connections: u32,
    /// Seconds a WireGuard handshake may stay unanswered before the connection counts as
    /// failed (wrong key, server down or UDP blocked all look the same).
    pub wireguard_handshake_timeout_secs: f32,
    /// Run the heavy work of a starting connection (Tor's directory download and
    /// verification) at low CPU priority, so the browser stays smooth while it bootstraps.
    pub background_priority: bool,
    /// Worker threads of the Tor client (1-8). More bootstrap faster and use more CPU.
    pub tor_worker_threads: u32,
    /// Start the connections of the default routes when Axion starts. Off: they start when
    /// the first tab that needs them opens.
    pub connect_at_start: bool,
    /// Show the connection button in the address field while a route is active.
    pub show_chip: bool,
    /// Keep the session route ("Use X for this session", from the address field's chip) across
    /// restarts. Off: it is a pure session setting and Axion starts with the normal routes.
    pub session_route_persist: bool,
    /// The session route: while set, every tab (private ones too) goes through this
    /// connection, whatever the defaults and site rules say; switching it off restores them.
    /// Only written to the file while `session_route_persist` is on, and ignored when loaded
    /// with it off.
    pub session_route: Option<axion_net_types::Target>,
}

impl Default for Network {
    fn default() -> Self {
        Self {
            connections: Vec::new(),
            default_connection: axion_net_types::Target::Direct,
            private_connection: None,
            site_rules: Vec::new(),
            kill_switch: true,
            leak_protection: true,
            disable_quic_when_routed: true,
            front_trust_own_processes: true,
            strict_dns: false,
            check_ip_url: String::new(),
            navigation_timeout_seconds: 30,
            connect_timeout_secs: 10.0,
            health_check_secs: 10.0,
            max_relay_connections: 512,
            wireguard_handshake_timeout_secs: 20.0,
            background_priority: true,
            tor_worker_threads: 2,
            connect_at_start: true,
            show_chip: true,
            session_route_persist: false,
            session_route: None,
        }
    }
}

impl Network {
    /// The routing the settings describe, without the session route (what Settings and the
    /// per-site choices edit).
    pub fn routing(&self) -> axion_net_types::RoutingConfig {
        axion_net_types::RoutingConfig {
            connections: self.connections.clone(),
            default: self.default_connection.clone(),
            private: self.private_connection.clone(),
            site_rules: self.site_rules.clone(),
            kill_switch: self.kill_switch,
        }
    }

    /// The session route if it is usable: a connection that still exists.
    pub fn session_target(&self) -> Option<axion_net_types::Target> {
        match &self.session_route {
            Some(axion_net_types::Target::Connection(id)) if self.connection(id).is_some() => {
                self.session_route.clone()
            }
            _ => None,
        }
    }

    /// The routing in force: the settings' routing, or with a session route every tab (private
    /// ones too) through that connection and no per-site rules.
    pub fn effective_routing(&self) -> axion_net_types::RoutingConfig {
        match self.session_target() {
            Some(target) => self.routing().with_session_route(&target),
            None => self.routing(),
        }
    }

    /// Drops what must not outlive the session: the session route, unless it is kept.
    pub fn without_session_state(&self) -> Self {
        let mut network = self.clone();
        if !network.session_route_persist {
            network.session_route = None;
        }
        network
    }

    pub fn connection(&self, id: &str) -> Option<&axion_net_types::Connection> {
        self.connections.iter().find(|c| c.id == id)
    }

    /// Names a connection for a route (`Direct` for none).
    pub fn target_name(&self, target: &axion_net_types::Target) -> String {
        match target {
            axion_net_types::Target::Direct => "Direct".to_owned(),
            axion_net_types::Target::Connection(id) => {
                self.connection(id).map_or_else(|| "Unknown connection".to_owned(), |c| c.name.clone())
            }
        }
    }
}

/// Links that arrive from other apps (`xdg-open`, `axion URL`, the default-browser handler).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Links {
    /// When a link comes from another app while Axion is open: in a new window, or as a new tab
    /// of the existing one. (Axion has one window per account: where it cannot open one, the
    /// link opens as a tab and the window is raised.)
    pub external_in_new_window: ExternalInNewWindow,
}

/// When a link from another app gets a window of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExternalInNewWindow {
    /// Only while the existing window is fullscreen, so the link shows next to what is playing.
    #[default]
    FullscreenOnly,
    /// Always.
    Always,
    /// Never: always a new tab of the existing window.
    Never,
}

/// What happens when a page navigates to an address another application owns
/// (`claude://login/callback`, `vscode://…`, `slack://…`: the end of a desktop app's sign-in).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExternalProtocols {
    /// Hand it to the desktop for the schemes in `tabs.external_protocol_allow`, drop others.
    #[default]
    Allowlist,
    /// Hand every scheme to the desktop (except the ones Chromium handles itself).
    Allow,
    /// Never leave the browser.
    Block,
}

/// Memory Saver's cards (Settings › Tabs): presets of the tab rules.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemorySaver {
    /// Tabs are never frozen or unloaded.
    Off,
    /// The default tab rules.
    #[default]
    Balanced,
    /// Background tabs freeze and unload soon (`tabs.memory_saver_maximum`).
    Maximum,
    /// The tab rules as set one by one.
    Custom,
}

/// Tab lifecycle and memory.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tabs {
    /// Which `scheme://` addresses a page may open in another application (the desktop apps
    /// whose sign-in ends in a `claude://` or `vscode://` redirect).
    pub external_protocols: ExternalProtocols,
    /// The schemes handed to the desktop under `external_protocols = "allowlist"`.
    pub external_protocol_allow: Vec<String>,
    /// A page that opens a window (`window.open()`, as sign-in with Google, Apple, GitHub does)
    /// gets a real popup: a new tab that keeps `window.opener`, so the sign-in can report back
    /// and close itself. Off: every new window is an unrelated tab (such sign-ins never
    /// finish). Applies after a restart.
    pub popups_keep_opener: bool,
    /// Freeze tabs (pause their scripts and timers) after this long in the background (0: never).
    pub freeze_after_minutes: f32,
    /// Unload tabs (keep only URL and a snapshot) after this long in the background (0: never).
    pub discard_after_minutes: f32,
    /// Unload background tabs while the browser uses more memory than the budget.
    pub limit_memory: bool,
    /// Memory budget for the whole browser in MB; 0 means 40 % of the computer's memory.
    pub memory_budget_mb: u32,
    /// Over the memory budget, a tab is unloaded only after it has been in the background
    /// this many seconds (the tab just left is never unloaded right away).
    pub min_hidden_seconds_before_discard: f32,
    /// The Memory Saver card chosen in Settings › Tabs. `off`, `balanced` and `maximum` write
    /// their values into `freeze_after_minutes`, `discard_after_minutes` and `limit_memory`
    /// (`balanced`: their defaults); `custom` leaves them as set.
    pub memory_saver: MemorySaver,
    /// The `maximum` card: freeze after, unload after (minutes in the background).
    pub memory_saver_maximum: [f32; 2],
    /// Tabs playing audio are never frozen or unloaded.
    pub keep_media_awake: bool,
    /// When a page's renderer process crashes or is killed, show Axion's own "This page
    /// crashed" page with a Reload button. Off: the page is reloaded once at once (and left
    /// as it is when it crashes again within seconds).
    pub crash_page: bool,
    /// An unloaded tab keeps its back/forward list: shown again, Back and Forward still go
    /// to the pages it had (it loads only the page it showed; the others load as they are
    /// reached). Also kept for the tabs of a restored session.
    pub restore_history: bool,
    /// How many entries of a tab's back/forward list are kept (the ones farthest from the
    /// page shown go first).
    pub restore_history_max: u32,
    /// An unloaded tab comes back scrolled to where it was.
    pub restore_scroll: bool,
    /// An unloaded tab comes back with what was typed into its forms. Kept in memory only
    /// (never written to disk, gone when Axion quits); password fields, card numbers and
    /// one-time codes are never kept.
    pub restore_form_state: bool,
    /// Reopen the last session's tabs at start (they load when first shown).
    pub restore_session: bool,
    /// Tabs opened from links start in the background.
    pub open_links_in_background: bool,
    /// A middle click on a tab (in the tab bar, the sidebar or the tab overview) closes it.
    pub middle_click_closes_tab: bool,
    /// A right click on the address field of the separate tab bar opens the current tab's menu
    /// (the one a right click on its tab opens).
    pub address_context_menu: bool,
    /// A tab opened from a tab of a tab group (a link, New Tab to the Right) joins that group.
    pub new_tab_joins_group: bool,
    /// Tab groups show as a coloured chip with their name in the compact tab bar and the
    /// separate tab row (off: only a colour marker on their tabs).
    pub group_chips_in_bar: bool,
    /// Tabs that play sound show a speaker (click to mute) in the tab bar and the sidebar.
    pub show_audio_indicator: bool,
    /// "Mute Site" is remembered: new tabs of a muted site start muted.
    pub remember_site_mute: bool,
    /// How many closed tabs Reopen Closed Tab remembers.
    pub closed_tabs_remembered: u32,
    /// Close tabs not looked at for this many days (0: never).
    pub close_after_days: u32,
    /// How often memory use is measured and the tab rules are applied.
    pub check_interval_seconds: f32,
    /// A press on a tab turns into dragging it (to reorder, or to move it between normal and
    /// private tabs) once the pointer moved this far (logical px); shorter moves are clicks.
    pub drag_threshold: f32,
    /// Closing tabs with the pointer in the tab bar: the remaining tabs keep their widths until
    /// the pointer leaves the bar, so the next close button stays under the pointer.
    #[serde(alias = "keep_widths_while_closing")]
    pub keep_width_while_closing: bool,
    /// "Open Tab in New Window" opens the window this far (logical px) right and
    /// down from this one (where the desktop lets a window be placed).
    pub new_window_offset: f32,
    /// How opaque the drag image of a downloaded file is (0 invisible .. 1 solid).
    pub drag_out_image_opacity: f32,
    /// Pages draw at most this many frames per second; 0 follows the display's refresh rate.
    pub max_frame_rate: u32,
    /// Following the display (`max_frame_rate = 0`), pages draw at most this many frames per
    /// second (0: as many as the display shows). Each page frame costs Chromium a frame of its
    /// own GPU work and Axion a copy: a busy chat-app-like page (DOM updates, WebGL, canvas,
    /// video) kept Chromium's processes at 0.75 CPU cores at 60, 1.3 at 120 and 1.55 at 240
    /// frames per second, for little visible gain.
    pub max_frame_rate_cap: u32,
    /// GPU-shared page frames are copied this many milliseconds after Chromium hands them over
    /// (0: at once). Chromium reports a frame once its drawing is *submitted*, and the driver
    /// gives no fence to wait for, so a copy made at once can still hold the buffer's previous
    /// content (typed letters vanish for a frame, or until the next one comes). Longer is safer
    /// on a busy GPU, shorter adds less delay to every frame.
    pub gpu_frame_settle_ms: f32,
}

/// Schemes no page may hand to the desktop, whatever the setting: they run code or reach local
/// files, or Chromium handles them itself.
const NEVER_EXTERNAL: &[&str] = &[
    "http",
    "https",
    "ftp",
    "file",
    "data",
    "blob",
    "javascript",
    "vbscript",
    "about",
    "chrome",
    "axion",
    "view-source",
    "filesystem",
    "ws",
    "wss",
    "ms-msdt",
    "search-ms",
    "search",
    "ms-appinstaller",
    "ms-officecmd",
    "shell",
    "ssh",
    "telnet",
    "smb",
];

impl Tabs {
    /// Whether a page may hand `url` to the desktop application that owns its scheme.
    pub fn allows_external(&self, url: &str) -> bool {
        let Some((scheme, rest)) = url.trim().split_once(':') else { return false };
        let scheme = scheme.to_ascii_lowercase();
        let valid = !scheme.is_empty()
            && scheme.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
        if !valid || rest.is_empty() || NEVER_EXTERNAL.contains(&scheme.as_str()) {
            return false;
        }
        match self.external_protocols {
            ExternalProtocols::Block => false,
            ExternalProtocols::Allow => true,
            ExternalProtocols::Allowlist => {
                self.external_protocol_allow.iter().any(|s| s.eq_ignore_ascii_case(&scheme))
            }
        }
    }
}

impl Default for Tabs {
    fn default() -> Self {
        Self {
            external_protocols: ExternalProtocols::default(),
            external_protocol_allow: [
                "claude",
                "claude-desktop",
                "vscode",
                "vscode-insiders",
                "cursor",
                "windsurf",
                "zed",
                "slack",
                "discord",
                "zoommtg",
                "zoomus",
                "msteams",
                "spotify",
                "steam",
                "notion",
                "linear",
                "figma",
                "obsidian",
                "raycast",
                "mailto",
                "tel",
                "sms",
                "callto",
                "webcal",
                "magnet",
                "tg",
                "element",
                "github-windows",
                "x-github-client",
                "jetbrains",
                "idea",
                "postman",
                "bitwarden",
                "onepassword",
                "otpauth",
                "ms-excel",
                "ms-word",
                "ms-powerpoint",
                "ms-teams",
            ]
            .map(String::from)
            .to_vec(),
            popups_keep_opener: true,
            freeze_after_minutes: 10.0,
            discard_after_minutes: 20.0,
            limit_memory: true,
            memory_budget_mb: 0,
            min_hidden_seconds_before_discard: 60.0,
            memory_saver: MemorySaver::Balanced,
            memory_saver_maximum: [1.0, 3.0],
            keep_media_awake: true,
            crash_page: true,
            restore_history: true,
            restore_history_max: 50,
            restore_scroll: true,
            restore_form_state: false,
            restore_session: true,
            open_links_in_background: true,
            middle_click_closes_tab: true,
            address_context_menu: true,
            new_tab_joins_group: true,
            group_chips_in_bar: true,
            show_audio_indicator: true,
            remember_site_mute: true,
            closed_tabs_remembered: 25,
            close_after_days: 0,
            check_interval_seconds: 5.0,
            drag_threshold: 6.0,
            keep_width_while_closing: false,
            new_window_offset: 30.0,
            drag_out_image_opacity: 0.9,
            max_frame_rate: 0,
            max_frame_rate_cap: 120,
            gpu_frame_settle_ms: 6.0,
        }
    }
}

/// The media player.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Media {
    /// Axion's player takes over when a video goes fullscreen (on every site except the
    /// trusted ones below). Inline, pages always keep their own controls.
    #[serde(alias = "own_fullscreen_controls")]
    pub fullscreen_player: bool,
    /// Sites whose own player is kept, also in fullscreen. Just the site's name, like
    /// "youtube.com" - its subdomains (www., m., …) count too. Edit in Settings › Media.
    pub trusted_player_sites: Vec<String>,
    /// Sites whose `<video>`/`<audio>` elements are not media to play or list: calls and chats
    /// (Discord voice/video, …) where the elements carry live call streams. The bridge does not
    /// see them, so no player, no Now Playing entry, no Playlist entry. The site's name, like
    /// "discord.com"; subdomains count too. Streams the page gets from the camera, microphone
    /// or a peer connection (`srcObject`) are skipped on every site.
    pub ignored_media_sites: Vec<String>,
    /// Older settings (Axion's controls inline), no longer used; accepted so old files load.
    #[serde(skip_serializing)]
    own_controls: Option<bool>,
    #[serde(skip_serializing)]
    replace_site_players: Option<bool>,
    /// Hide the controls of a playing video after this long without pointer movement.
    pub hide_controls_after_seconds: f32,
    /// Axion's fullscreen player shows what plays at the top: "Title - Channel - Site" (from the
    /// page's media session, else the page title), in a pill between the buttons.
    pub fullscreen_title: bool,
    /// Hover previews and autoplaying tiles (YouTube's grids, Twitch's directory) are told
    /// apart from real playback: they never are the Now Playing card, the desktop's media
    /// controls or what keeps a tab from freezing.
    pub detect_previews: bool,
    /// A controls-less video that loops or autoplays and is narrower than this part (0–1) of
    /// the page's width counts as a preview (0 turns the size rule off).
    pub preview_max_width: f32,
    /// How far the skip buttons and arrow keys jump.
    pub skip_seconds: f32,
    /// Volume step of the arrow keys (0–1).
    pub volume_step: f32,
    /// The speed button cycles through these.
    pub playback_speeds: Vec<f32>,
    /// The volume (0-1) a silent video (volume 0) gets back when it is unmuted: unmuting at
    /// volume 0 would otherwise stay silent.
    pub unmute_volume: f32,
    /// The most entries the player's menus (captions, quality, audio) list at once; the active
    /// entry is always kept.
    pub menu_max_entries: usize,
    /// A speaker in the address field of a tab that plays sound opens a volume slider for that
    /// tab. Off: the speaker mutes and unmutes the tab right away.
    pub tab_volume_slider: bool,
    /// The speaker in the address field also shows on tabs whose media is silent (paused, muted
    /// or just not started) when the page's player offers quality, captions, audio tracks or a
    /// speed, and the popover lists those; the `media_menu` key opens it without the address bar
    /// (page fullscreen). Off: the speaker only shows while the tab plays sound or is muted.
    pub tab_media_menu: bool,
    /// Distance (logical px) from the window's top edge of the spot the `media_menu` overlay
    /// opens below while the address bar is hidden.
    pub menu_overlay_top: f32,
    /// Decode video on the GPU (VA-API). Needs `hardware.enabled`; shown in Settings › Media and
    /// Settings › Hardware (applies after a restart).
    pub hardware_decoding: bool,
    /// Protected video (Widevine): look for a Widevine module that Chrome, Chromium, Brave,
    /// Edge, Vivaldi, Opera or a `chromium-widevine` package already put on this computer and
    /// register it for Axion at the start. Axion never downloads the module itself.
    pub widevine_auto_register: bool,
    /// A folder with a Widevine module (it holds `manifest.json` and
    /// `_platform_specific/linux_x64/libwidevinecdm.so`, or version folders with those). Used
    /// instead of the search above. Empty: search.
    pub widevine_path: String,
    /// Show what plays in the desktop's media controls and take the media keys (MPRIS).
    pub desktop_integration: bool,
    /// With several windows: the desktop's media controls show what plays in the window in
    /// front (if anything does there) and the media keys act on it. Off: always the media
    /// that started playing last, in whichever window.
    pub desktop_controls_follow_focus: bool,
    /// The Picture in Picture window can only be resized with the video's aspect, so the whole
    /// video is always visible (no black bars, nothing cropped). Off: free resizing.
    #[serde(alias = "pip_keep_aspect")]
    pub pip_lock_aspect: bool,
    /// Older settings (the PiP window used to snap back to the aspect after a delay), no longer
    /// used: the window now follows the pointer continuously. Accepted so old files load.
    #[serde(skip_serializing)]
    pip_aspect_settle_seconds: Option<f32>,
    #[serde(skip_serializing)]
    pip_aspect_live_seconds: Option<f32>,
    /// A PiP resize the window manager started on its own (no edge of ours grabbed, e.g.
    /// Alt + right drag) counts as over when no new size arrived for this long (seconds).
    pub pip_resize_idle_seconds: f32,
    /// Width (logical px) of a fresh PiP window (the video fits a square of this side) when no
    /// size is remembered.
    pub pip_default_width: f32,
    /// A site's own `video.requestPictureInPicture()` (its PiP button) opens Axion's Picture in
    /// Picture window. Off: the page's request fails as in a browser without PiP.
    pub page_pip: bool,
    /// A site's own Document Picture-in-Picture window (TikTok's mini player, web-app players)
    /// is shown as a floating Axion window above all others. Off: the page does not offer it
    /// (`documentPictureInPicture` is hidden from it), so its player stays where it is.
    pub document_pip: bool,
    /// Size (logical px) of that window when the page asks for none.
    pub document_pip_width: f32,
    pub document_pip_height: f32,
    /// The grab pill at the top centre of that window (logical px): its drawn size, the
    /// (invisible) area around it that moves the window, its opacity (0-1), and how long it
    /// shows after the window opens (seconds; it shows while the pointer is over the window).
    pub document_pip_grip_width: f32,
    pub document_pip_grip_height: f32,
    pub document_pip_grip_hit_width: f32,
    pub document_pip_grip_hit_height: f32,
    pub document_pip_grip_opacity: f32,
    pub document_pip_grip_intro_seconds: f32,
    /// The controls over a Picture in Picture window (ours or a page's) are plain icons without
    /// glass, light or dark by the picture behind them. Glyph size as a share of the control's
    /// side (0.2-1).
    pub pip_icon_scale: f32,
    /// Luminance (0-1) of the content behind a control above which its ink turns dark, and the
    /// band around it that must be crossed before the ink flips back (no flicker).
    pub pip_ink_threshold: f32,
    pub pip_ink_hysteresis: f32,
    /// How often the content behind the controls is measured (milliseconds), and how long the
    /// ink takes to change colour (seconds).
    pub pip_ink_probe_ms: f32,
    pub pip_ink_fade_seconds: f32,
    /// Opacity (0-1) of the faint shadow behind a control over mid-grey content, where neither
    /// light nor dark ink contrasts well.
    pub pip_ink_shadow_opacity: f32,
    /// Widest the PiP window can be made (logical px).
    pub pip_max_width: f32,
    /// The PiP window never grows beyond this share of its monitor (0.1-1), either way.
    pub pip_max_screen_fraction: f32,
    /// Size of the PiP window's controls (buttons, icons and the progress bar), as a multiple
    /// of the base size. Shrinks by itself in a small window so everything still fits.
    pub pip_control_scale: f32,
    /// Width (logical px) of the PiP window's edge band that resizes it. Controls stay clear
    /// of it, so the progress bar can be grabbed right at the bottom.
    pub pip_resize_border: f32,
    /// The smallest size (logical px) of any PiP control, however small the window is.
    pub pip_min_target: f32,
    /// Narrowest the PiP window can be made (logical px).
    pub pip_min_width: f32,
    /// Thickness (logical px) of the progress bar's track in the fullscreen player, the
    /// Playlist player and Picture in Picture.
    pub progress_thickness: f32,
    /// Height (logical px) of the area that grabs the progress bar: the track alone would be
    /// too thin to hit comfortably. At least 24.
    pub progress_hit_height: f32,
    /// Opacity (0-1) of a black veil over the whole picture of Picture in Picture while its
    /// controls show. 0 (the default): none. The controls keep their labels legible through
    /// their own backgrounds instead, so the picture stays clean.
    pub controls_scrim: f32,
    /// Side of the cover picture shown for sound without a picture (fullscreen player,
    /// Picture in Picture), as a share (0.1-1) of the shorter side of the picture area.
    pub cover_size: f32,
    /// Side (logical px) of the artwork tile of the sidebar's Now Playing card.
    pub now_playing_artwork_size: f32,
    /// Gap (logical px) between the Now Playing card and the account button below it (and the
    /// account menu, which pushes the card up as it opens).
    pub now_playing_gap: f32,
    /// A window lower than this (logical px) shows the Now Playing card as a one-line bar
    /// (artwork, title, play/pause) so the sidebar's list keeps its room; 0 never does.
    pub now_playing_compact_below: f32,
    /// Fetch the artwork the page offers (media session artwork, poster, preview image) for the
    /// Now Playing card; otherwise (and for private tabs) it shows the site's icon.
    pub now_playing_artwork: bool,
    /// Show a turning ring on the players while a video loads or buffers.
    pub loading_indicator: bool,
    /// A player that left the page's document (a site swapping its `<audio>` element) while
    /// paused keeps the Now Playing card for this long (seconds); a `new Audio()` never put in
    /// the document keeps it as long as it has a source.
    pub now_playing_keep_seconds: f32,
    /// Seconds for one turn of that ring.
    pub loading_spin_seconds: f32,
    /// Axion's fullscreen player and Picture in Picture draw the video's captions themselves
    /// (a bottom-centred box over the picture). Off: no captions are drawn.
    pub captions: bool,
    /// Font size (logical px) of the captions in the fullscreen player.
    pub caption_font_size: f32,
    /// Font size of the captions in Picture in Picture, as a share of the window's width.
    pub caption_pip_size_ratio: f32,
    /// The smallest caption font size (logical px) in Picture in Picture.
    pub caption_pip_min_size: f32,
    /// Opacity (0-1) of the dark box behind the caption text.
    pub caption_background_opacity: f32,
    /// The widest a caption gets, as a share (0.2-1) of the picture's width.
    pub caption_max_width: f32,
    /// Distance (logical px) of the captions from the bottom edge of the picture; with the
    /// controls showing, they sit this far above the progress bar instead.
    pub caption_bottom_margin: f32,
    /// How many lines one caption line may wrap onto.
    pub caption_max_lines: u32,
    /// The speed (0.25-4) Playlist videos and Axion's fullscreen player start at.
    pub default_playback_speed: f32,
    /// Captions switch on by themselves in Axion's player when a track's name matches this
    /// (a language: "Deutsch", "English", "de"); empty: they stay as the page has them.
    pub caption_language: String,
    /// A playing video goes into Picture in Picture when another tab is shown.
    pub auto_pip_on_tab_switch: bool,
    /// The sidebar shows the Now Playing card while something plays.
    pub now_playing_card: bool,
    /// The Now Playing card also shows for videos (a YouTube video, Twitch, a news clip). Off
    /// (the default): it is for music only, meaning sound without a picture (`<audio>`, a
    /// stream with no video frame, a hidden video element) and the sites in `music_sites`; the
    /// desktop media keys and Axion's own fullscreen, Picture in Picture and mini player controls
    /// for videos are not affected.
    pub now_playing_video: bool,
    /// How often the Now Playing card's clock and timeline move on between the page's reports
    /// (milliseconds).
    pub now_playing_tick_ms: f32,
    /// Sites that play music: whatever they play counts as music for the Now Playing card even
    /// when it sits in a `<video>` element with a picture (YouTube Music's song view). The site's
    /// name, like "music.youtube.com"; subdomains count too.
    pub music_sites: Vec<String>,
    /// The tallest picture (pixels of height) the Playlist downloads from a stream (HLS, DASH):
    /// the best quality that fits. 0: the best there is.
    pub download_max_height: u32,
    /// Segments of a stream the Playlist downloads at the same time.
    pub download_parallel: u32,
    /// How often a failed request of a download is tried again.
    pub download_retries: u32,
    /// Seconds to wait before the first retry (it grows with each one).
    pub download_retry_seconds: f32,
    /// Join the tracks of a downloaded stream with `ffmpeg` when it is installed (an `.mp4`
    /// with sound). Off, or without ffmpeg: a `.ts` for MPEG-TS, and DASH saves the video only.
    pub download_use_ffmpeg: bool,
    /// The `ffmpeg` program to use; empty: the first one on `PATH`.
    pub ffmpeg_path: String,
    /// One desktop notification (freedesktop `Notifications`) when a media download fails, with
    /// the file and the reason. Cancelled downloads never notify; several failures at once are
    /// one notification. The app has no other notifications of its own.
    pub download_failure_notification: bool,
    /// Failures that arrive within this long of the first one are one notification (seconds).
    pub download_failure_group_seconds: f32,
}

impl Media {
    /// Adds a trusted site (a host like "example.com"; "https://www.example.com/x" works too).
    /// Returns false if it is empty or already listed.
    pub fn add_trusted_site(&mut self, input: &str) -> bool {
        let site = trusted_site_name(input);
        if site.is_empty() || self.trusted_player_sites.contains(&site) {
            return false;
        }
        self.trusted_player_sites.push(site);
        true
    }
}

/// "https://www.Example.com/watch?v=1" → "example.com".
fn trusted_site_name(input: &str) -> String {
    let s = input.trim().to_ascii_lowercase();
    let s = s.split_once("://").map_or(s.as_str(), |(_, rest)| rest);
    let host = s.split(['/', '?', '#', ':']).next().unwrap_or_default();
    host.strip_prefix("www.").unwrap_or(host).to_owned()
}

impl Default for Media {
    fn default() -> Self {
        Self {
            fullscreen_player: true,
            trusted_player_sites: [
                "youtube.com",
                "youtube-nocookie.com",
                "twitch.tv",
                "vimeo.com",
                "dailymotion.com",
                "netflix.com",
                "disneyplus.com",
                "primevideo.com",
                "crunchyroll.com",
                "spotify.com",
                "soundcloud.com",
            ]
            .map(String::from)
            .to_vec(),
            ignored_media_sites: ["discord.com", "discordapp.com", "discord.gg", "discord.media"]
                .map(String::from)
                .to_vec(),
            own_controls: None,
            replace_site_players: None,
            hide_controls_after_seconds: 2.5,
            fullscreen_title: true,
            detect_previews: true,
            preview_max_width: 0.4,
            skip_seconds: 10.0,
            volume_step: 0.1,
            playback_speeds: vec![1.0, 1.25, 1.5, 2.0, 0.5, 0.75],
            unmute_volume: 0.5,
            menu_max_entries: 12,
            tab_volume_slider: true,
            tab_media_menu: true,
            menu_overlay_top: 12.0,
            hardware_decoding: true,
            widevine_auto_register: true,
            widevine_path: String::new(),
            desktop_integration: true,
            desktop_controls_follow_focus: true,
            pip_lock_aspect: true,
            pip_aspect_settle_seconds: None,
            pip_aspect_live_seconds: None,
            pip_resize_idle_seconds: 0.5,
            pip_default_width: 480.0,
            page_pip: true,
            document_pip: true,
            document_pip_width: 420.0,
            document_pip_height: 300.0,
            document_pip_grip_width: 36.0,
            document_pip_grip_height: 5.0,
            document_pip_grip_hit_width: 120.0,
            document_pip_grip_hit_height: 24.0,
            document_pip_grip_opacity: 0.6,
            document_pip_grip_intro_seconds: 1.0,
            pip_icon_scale: 0.6,
            pip_ink_threshold: 0.55,
            pip_ink_hysteresis: 0.08,
            pip_ink_probe_ms: 200.0,
            pip_ink_fade_seconds: 0.18,
            pip_ink_shadow_opacity: 0.35,
            pip_max_width: 1280.0,
            pip_max_screen_fraction: 0.9,
            pip_control_scale: 1.3,
            pip_resize_border: 6.0,
            pip_min_target: 36.0,
            pip_min_width: 272.0,
            progress_thickness: 8.0,
            progress_hit_height: 28.0,
            controls_scrim: 0.0,
            cover_size: 0.55,
            now_playing_artwork_size: 52.0,
            now_playing_gap: 10.0,
            now_playing_compact_below: 560.0,
            now_playing_artwork: true,
            loading_indicator: true,
            now_playing_keep_seconds: 30.0,
            loading_spin_seconds: 0.9,
            captions: true,
            caption_font_size: 26.0,
            caption_pip_size_ratio: 0.05,
            caption_pip_min_size: 11.0,
            caption_background_opacity: 0.75,
            caption_max_width: 0.8,
            caption_bottom_margin: 36.0,
            caption_max_lines: 3,
            default_playback_speed: 1.0,
            caption_language: String::new(),
            auto_pip_on_tab_switch: false,
            now_playing_card: true,
            now_playing_video: false,
            now_playing_tick_ms: 100.0,
            music_sites: [
                "music.youtube.com",
                "open.spotify.com",
                "soundcloud.com",
                "bandcamp.com",
                "deezer.com",
                "music.apple.com",
                "tidal.com",
                "music.amazon.com",
                "pandora.com",
                "qobuz.com",
                "last.fm",
                "radio.net",
                "tunein.com",
            ]
            .map(String::from)
            .to_vec(),
            download_max_height: 0,
            download_parallel: 4,
            download_retries: 3,
            download_retry_seconds: 1.0,
            download_use_ffmpeg: true,
            ffmpeg_path: String::new(),
            download_failure_notification: true,
            download_failure_group_seconds: 1.5,
        }
    }
}

/// Axion Playlist: videos saved for later, optionally downloaded for offline use.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Playlist {
    /// Show the Add to Playlist button in the address field on pages with a video.
    pub quick_action: bool,
    /// Download a video for offline use as soon as it is added (when it is a plain file).
    pub auto_download: bool,
    /// Folder for downloaded videos; empty means `<profile>/playlist` (the account's own data).
    /// Changing it only affects new downloads.
    pub directory: String,
    /// Removing an item also deletes the file it downloaded.
    pub delete_files_on_remove: bool,
    /// The most items the Playlist keeps; adding more is refused with a message.
    pub max_items: u32,
    /// Titles are cut to this many characters.
    pub max_title_chars: u32,
    /// Thumbnails are scaled down to at most this many pixels on the long side.
    pub thumbnail_max_px: u32,
    /// How long Axion waits for a thumbnail from the page before giving up (seconds).
    pub thumbnail_wait_seconds: f32,
    /// An item counts as watched once this much of it (0–1) has played.
    pub watched_fraction: f32,
    /// The playback position is saved at most this often while playing (seconds).
    pub position_save_seconds: f32,
    /// Positions before this (seconds) are not worth resuming from.
    pub min_resume_seconds: f32,
    /// Resuming starts this many seconds before where playback stopped.
    pub resume_rewind_seconds: f32,
    /// Thumbnails decoded onto the GPU per frame while the page fills in.
    pub thumbnails_per_frame: u32,
    /// Name of the list new videos go to (shown as the Playlist page's title). The old
    /// default "Play Later" counts as "Playlist".
    pub list_name: String,
    /// The sleep timer's choices (minutes); "Off" and "End of video" are always offered.
    pub sleep_timer_minutes: Vec<u32>,
    /// A video that was on its page for this long (seconds) gets its picture taken for the
    /// thumbnail when none comes with the page.
    pub thumbnail_frame_after_seconds: f32,
    /// Obsolete: the Playlist plays only the video source, never the page (kept so old
    /// config files still load).
    pub forward_clicks: bool,
    /// An item saved without its video source gets it found by loading its page hidden; this
    /// is how long that may take before the player says it couldn't (seconds).
    pub resolve_timeout_seconds: f32,
    /// How long a download waits for the profile's cookies from the engine before it starts
    /// without them (seconds).
    pub cookie_wait_seconds: f32,
    /// A video that is still not playable (no frames, no data) after this long gives up and the
    /// player shows the load failure with *Retry* instead of turning the spinner forever
    /// (seconds; 0 waits for ever).
    pub load_timeout_seconds: f32,
    /// A page whose videos look unplayable outside it (assembled by the page, DASH) is given
    /// up on after this long (seconds), since the network may still show a source.
    pub resolve_settle_seconds: f32,
    /// While finding a source, the page's player is clicked this often (seconds): site
    /// players load their video only after a click.
    pub resolve_click_seconds: f32,
    /// How many media responses (manifests, video files) a page's network traffic is
    /// remembered by, for capturing the source behind `blob:` players.
    pub sniff_limit: u32,
    /// Opening the Playlist page starts the topmost video (unless one is playing already).
    pub autoplay_on_open: bool,
    /// "Continue watching": the most recently played unfinished video stays on top of the
    /// list, whatever the sort says.
    pub continue_on_top: bool,
    /// When a video ends, the next one in the list starts.
    pub autoadvance: bool,
    /// How the list is ordered (below the continue-watching item).
    pub sort: PlaylistSort,
    /// The volume (0–1) every Playlist video plays at: the fullscreen player, the Playlist
    /// page's player and Picture in Picture share it, and every volume control there sets it.
    pub volume: f32,
    /// Playlist videos are muted (the volume above is kept for when they are not).
    pub muted: bool,
    /// A video starts where it was left off (see `min_resume_seconds`); off: from the start.
    pub resume_playback: bool,
    /// The Playlist keeps its volume and mute state between videos; off: every video starts
    /// at full volume, unmuted.
    pub remember_volume: bool,
    /// Downloaded files older than this many days are removed (the items stay); 0: kept.
    pub keep_downloads_days: u32,
    /// A downloaded file is removed once its video was watched (the item stays).
    pub remove_watched_downloads: bool,
}

/// The font family of Reader view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReaderFont {
    /// A book face.
    #[default]
    Serif,
    /// The system's UI face.
    Sans,
    /// A fixed-width face.
    Mono,
    /// The system's UI face alone, without the sans fallbacks.
    System,
}

/// The colours of Reader view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReaderTheme {
    /// Light or dark with Axion's own theme.
    #[default]
    Auto,
    /// White paper ("White" in the menu; the key kept its name).
    Light,
    Sepia,
    /// Mid grey with light text.
    Gray,
    Dark,
    /// True black (OLED).
    Black,
}

/// Reader view: the article of a page on a clean sheet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Reader {
    /// Offer Reader View in the page menu (on pages that have an article). The key kept its
    /// name from when this was a button in the address field.
    pub button: bool,
    pub font: ReaderFont,
    /// Text size in CSS pixels.
    pub font_size: f32,
    /// Line height as a multiple of the text size.
    pub line_height: f32,
    /// Width of the text column in CSS pixels.
    pub width: f32,
    pub theme: ReaderTheme,
    /// The Aa menu's choices are remembered for each site (otherwise they are the choices for
    /// every site, saved here).
    pub remember_per_site: bool,
    /// A page counts as readable when its main text has at least this many characters.
    pub min_chars: u32,
    /// How long after a page loaded it is checked for an article (milliseconds); pages that
    /// build their text with scripts need a moment.
    pub detect_delay_ms: u32,
    /// The Aa menu's text size range and step (CSS pixels).
    pub min_font_size: f32,
    pub max_font_size: f32,
    pub font_step: f32,
    /// The Aa menu's column width range and step (CSS pixels).
    pub min_width: f32,
    pub max_width: f32,
    pub width_step: f32,
    /// The Aa menu's three column widths: narrow, medium, wide (CSS pixels).
    pub width_presets: [f32; 3],
    /// The Aa menu's line spacing range and step (multiples of the text size).
    pub min_line_height: f32,
    pub max_line_height: f32,
    pub line_height_step: f32,
    /// Show the estimated reading time ("4 min read") in the article's header.
    pub show_reading_time: bool,
    /// Show the thin reading progress line at the top of the article.
    pub show_progress: bool,
    /// Reading speed for the estimate (words per minute; CJK text counts characters at
    /// `reading_cjk_chars_per_minute`).
    pub reading_words_per_minute: u32,
    pub reading_cjk_chars_per_minute: u32,
}

impl Reader {
    /// Clamps the look's numbers into the ranges the Aa menu offers (a hand-edited file may
    /// hold anything).
    pub fn clamp(&mut self) {
        let finite = |v: f32, d: f32| if v.is_finite() { v } else { d };
        self.min_font_size = finite(self.min_font_size, 14.0).clamp(8.0, 64.0);
        self.max_font_size = finite(self.max_font_size, 28.0).clamp(self.min_font_size, 96.0);
        self.font_size = finite(self.font_size, 20.0).clamp(self.min_font_size, self.max_font_size);
        self.min_line_height = finite(self.min_line_height, 1.3).clamp(1.0, 3.0);
        self.max_line_height = finite(self.max_line_height, 2.0).clamp(self.min_line_height, 4.0);
        self.line_height = finite(self.line_height, 1.6).clamp(self.min_line_height, self.max_line_height);
        self.min_width = finite(self.min_width, 480.0).clamp(240.0, 2000.0);
        self.max_width = finite(self.max_width, 1000.0).clamp(self.min_width, 4000.0);
        self.width = finite(self.width, 680.0).clamp(self.min_width, self.max_width);
        for w in &mut self.width_presets {
            *w = finite(*w, 680.0).clamp(self.min_width, self.max_width);
        }
        self.font_step = finite(self.font_step, 2.0).max(0.5);
        self.line_height_step = finite(self.line_height_step, 0.1).max(0.01);
        self.width_step = finite(self.width_step, 80.0).max(1.0);
        self.reading_words_per_minute = self.reading_words_per_minute.clamp(60, 1000);
        self.reading_cjk_chars_per_minute = self.reading_cjk_chars_per_minute.clamp(60, 2000);
    }
}

impl Default for Reader {
    fn default() -> Self {
        Self {
            button: true,
            font: ReaderFont::Serif,
            font_size: 20.0,
            line_height: 1.6,
            width: 680.0,
            theme: ReaderTheme::Auto,
            remember_per_site: true,
            min_chars: 600,
            detect_delay_ms: 700,
            min_font_size: 14.0,
            max_font_size: 28.0,
            font_step: 2.0,
            min_width: 480.0,
            max_width: 1000.0,
            width_step: 80.0,
            width_presets: [560.0, 680.0, 840.0],
            min_line_height: 1.3,
            max_line_height: 2.0,
            line_height_step: 0.1,
            show_reading_time: true,
            show_progress: true,
            reading_words_per_minute: 230,
            reading_cjk_chars_per_minute: 480,
        }
    }
}

/// Where translations are computed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranslationBackend {
    /// On this computer, with Mozilla's Bergamot models (downloaded once, with your consent).
    #[default]
    Local,
    /// A LibreTranslate-compatible server you run or trust (`translation.endpoint_url`):
    /// page text is sent there.
    Endpoint,
}

/// How much of a page is translated up front.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranslationScope {
    /// What is on screen plus `viewport_margin` screens around it; the rest as it is scrolled
    /// into view.
    #[default]
    Visible,
    /// The whole page: the visible part first, then the rest in the background.
    Page,
}

/// Page translation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Translation {
    /// Offer to translate pages written in another language than `target_language`.
    pub offer: bool,
    /// ISO 639-1 code pages are translated into; empty: the interface language.
    pub target_language: String,
    pub backend: TranslationBackend,
    /// LibreTranslate-compatible server (`https://host/translate`), used when `backend` is
    /// `endpoint`. Empty: none. Page text is sent to it.
    pub endpoint_url: String,
    /// The server's API key (empty: none).
    pub endpoint_api_key: String,
    /// Sites (and their subdomains) that are never offered for translation.
    pub never_sites: Vec<String>,
    /// Languages (ISO 639-1) that are never offered for translation, besides the target.
    pub known_languages: Vec<String>,
    /// Languages (ISO 639-1) whose pages are translated by themselves, as soon as the page's
    /// language is known and the language data is on the device (Apple apps).
    pub always_languages: Vec<String>,
    /// The "page translated" bar fades out after this many seconds (0: it stays; Apple apps).
    pub bar_hide_seconds: u32,
    /// Where the model list comes from (Mozilla Remote Settings).
    pub models_records_url: String,
    /// Where model files are downloaded from.
    pub models_attachments_url: String,
    /// Translated in one go: at most this many characters and text pieces.
    pub batch_chars: u32,
    pub batch_pieces: u32,
    /// Text that appears on a translated page later (feeds, comments) is translated too.
    pub translate_changes: bool,
    /// A page without a declared language is guessed from at least this many characters.
    pub detect_min_chars: u32,
    /// How long an endpoint may take for one request (seconds).
    pub endpoint_timeout_seconds: u32,
    /// The hidden page that runs the local engine is closed after this many seconds without
    /// work, which frees the memory of the models.
    pub engine_idle_seconds: u32,
    /// How much of the page is translated up front (`visible`: the viewport and its margin,
    /// the rest while scrolling; `page`: everything, visible part first).
    pub scope: TranslationScope,
    /// With `scope = "visible"`: how many screens above and below the viewport are translated
    /// ahead of scrolling.
    pub viewport_margin: f32,
    /// The first request carries at most this many text pieces, so the first translation
    /// shows up quickly.
    pub first_pieces: u32,
    /// Requests the page keeps waiting for the engine at once; more would only delay what
    /// scrolls into view.
    pub inflight_batches: u32,
    /// Engine workers translating in parallel (0: half the processor cores, 1 to 4).
    pub engine_workers: u32,
    /// Starts the engine and loads the model as soon as a translation is offered or the
    /// Translate button is used, so the first translation doesn't wait for them.
    pub prewarm: bool,
}

impl Default for Translation {
    fn default() -> Self {
        Self {
            offer: true,
            target_language: String::new(),
            backend: TranslationBackend::Local,
            endpoint_url: String::new(),
            endpoint_api_key: String::new(),
            never_sites: Vec::new(),
            known_languages: Vec::new(),
            always_languages: Vec::new(),
            bar_hide_seconds: 4,
            models_records_url: "https://firefox.settings.services.mozilla.com/v1/buckets/main/collections"
                .to_owned(),
            models_attachments_url: "https://firefox-settings-attachments.cdn.mozilla.net/".to_owned(),
            batch_chars: 4000,
            batch_pieces: 60,
            translate_changes: true,
            detect_min_chars: 120,
            endpoint_timeout_seconds: 30,
            engine_idle_seconds: 120,
            scope: TranslationScope::Visible,
            viewport_margin: 1.0,
            first_pieces: 12,
            inflight_batches: 2,
            engine_workers: 0,
            prewarm: true,
        }
    }
}

/// How the Playlist page orders its videos. More modes can be added later.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaylistSort {
    /// Latest added first.
    #[default]
    Newest,
    /// Oldest added first.
    Oldest,
    /// The order the user arranged with move up / down in Edit mode.
    Manual,
}

impl Default for Playlist {
    fn default() -> Self {
        Self {
            quick_action: true,
            auto_download: false,
            directory: String::new(),
            delete_files_on_remove: true,
            max_items: 1000,
            max_title_chars: 200,
            thumbnail_max_px: 480,
            thumbnail_wait_seconds: 8.0,
            watched_fraction: 0.9,
            position_save_seconds: 5.0,
            min_resume_seconds: 5.0,
            resume_rewind_seconds: 2.0,
            thumbnails_per_frame: 3,
            list_name: "Playlist".to_owned(),
            sleep_timer_minutes: vec![15, 30, 45, 60],
            thumbnail_frame_after_seconds: 1.0,
            forward_clicks: true,
            resolve_timeout_seconds: 25.0,
            cookie_wait_seconds: 3.0,
            load_timeout_seconds: 45.0,
            resolve_settle_seconds: 6.0,
            resolve_click_seconds: 2.0,
            sniff_limit: 40,
            autoplay_on_open: true,
            continue_on_top: true,
            autoadvance: true,
            sort: PlaylistSort::Newest,
            volume: 1.0,
            muted: false,
            resume_playback: true,
            remember_volume: true,
            keep_downloads_days: 0,
            remove_watched_downloads: false,
        }
    }
}

impl Config {
    /// The full default configuration as TOML, for documentation and the settings UI.
    pub fn default_toml() -> String {
        toml::to_string_pretty(&Self::default()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::{Reader, ReaderFont, ReaderTheme};

    #[test]
    fn reader_defaults_sit_inside_their_ranges() {
        let mut r = Reader::default();
        let before = r.clone();
        r.clamp();
        assert_eq!(r, before);
        // Eight text sizes from the smallest to the largest.
        let steps = ((r.max_font_size - r.min_font_size) / r.font_step).round() as u32 + 1;
        assert_eq!(steps, 8);
        assert_eq!(r.width_presets[1], r.width);
    }

    #[test]
    fn reader_clamping_repairs_hand_edited_values() {
        let mut r: Reader = toml::from_str(
            "font_size = 500.0\nline_height = 0.2\nwidth = 5.0\nwidth_presets = [1.0, 99999.0, 700.0]\nreading_words_per_minute = 0\nmin_font_size = 30.0\nmax_font_size = 10.0\n",
        )
        .unwrap();
        r.clamp();
        assert!(r.min_font_size <= r.font_size && r.font_size <= r.max_font_size);
        assert_eq!(r.line_height, r.min_line_height);
        assert_eq!(r.width, r.min_width);
        assert_eq!(r.width_presets, [r.min_width, r.max_width, 700.0]);
        assert_eq!(r.reading_words_per_minute, 60);
        let mut r = Reader { font_size: f32::NAN, ..Reader::default() };
        r.clamp();
        assert_eq!(r.font_size, 20.0);
    }

    #[test]
    fn new_reader_choices_read_from_toml() {
        let r: Reader = toml::from_str("font = \"system\"\ntheme = \"black\"\n").unwrap();
        assert_eq!((r.font, r.theme), (ReaderFont::System, ReaderTheme::Black));
        let r: Reader = toml::from_str("theme = \"gray\"\n").unwrap();
        assert_eq!(r.theme, ReaderTheme::Gray);
    }

    #[test]
    fn external_links_setting_reads_from_toml() {
        let c: super::Config = toml::from_str("[links]\nexternal_in_new_window = \"always\"\n").unwrap();
        assert_eq!(c.links.external_in_new_window, super::ExternalInNewWindow::Always);
        let c: super::Config = toml::from_str("[links]\nexternal_in_new_window = \"never\"\n").unwrap();
        assert_eq!(c.links.external_in_new_window, super::ExternalInNewWindow::Never);
        let c: super::Config = toml::from_str("").unwrap();
        assert_eq!(c.links.external_in_new_window, super::ExternalInNewWindow::FullscreenOnly);
    }

    #[test]
    fn old_keep_widths_key_still_loads() {
        let c: super::Config = toml::from_str("[tabs]\nkeep_widths_while_closing = true\n").unwrap();
        assert!(c.tabs.keep_width_while_closing);
    }

    #[test]
    fn the_chrome_is_neutral_by_default() {
        let c = Config::default();
        let a = &c.appearance;
        // A muted colour of the page's top edge, nothing more (neutral on grey pages).
        assert_eq!(a.tint_mode, TintMode::Top);
        assert!(a.tint_from_page && !a.adapt_to_page);
        assert!(a.tint_strength >= 0.25 && a.tint_strength <= 0.35);
        assert!((96.0..=160.0).contains(&a.tint_top_strip));
        assert!(
            a.tint_chroma_lift > 0.0
                && a.tint_lift_floor > 0.0
                && a.band_bottom_weight > 0.0
                && a.tint_glass_share > 0.0
        );
        assert!((16..=48).contains(&a.tint_band_cells) && a.band_rows >= 4 && a.band_blur_radius >= 1);
        assert_eq!(a.app_icon, AppIconStyle::Auto);
        assert_eq!(a.theme, ThemeMode::Auto);
        // Apple's system greys, never pure white or black.
        assert_eq!(c.colors.light.ground, Color::rgb(0xF2F2F7));
        assert_eq!(c.colors.dark.ground, Color::rgb(0x1C1C1E));
        assert_eq!(c.colors.dark.surface, Color::rgb(0x2C2C2E));
        assert!(
            c.colors.light.surface != Color::rgb(0xFFFFFF) && c.colors.light.surface != Color::rgb(0x000000)
        );
    }

    /// The chrome greys are neutral: they never lean warm.
    #[test]
    fn default_chrome_greys_are_neutral() {
        let c = Config::default();
        for grey in [
            c.colors.light.ground,
            c.colors.light.surface,
            c.colors.dark.ground,
            c.colors.dark.surface,
            c.colors.dark.hairline,
        ] {
            let [r, g, b, _] = grey.to_f32();
            assert!(r.max(g).max(b) - r.min(g).min(b) <= 6.0 / 255.0, "{grey:?} is not neutral");
            assert!(r <= b + 0.5 / 255.0, "{grey:?} leans warm");
        }
    }

    use super::*;

    #[test]
    fn the_window_is_drawn_by_axion_by_default() {
        let c = Config::default();
        assert_eq!(c.window.decorations, WindowDecorations::Custom);
        assert_eq!(c.window.controls_side, ControlsSide::Left);
        assert!(c.window.resize_border_px >= 1.0);
        assert!(c.layout.window_corner_radius > 0.0);
        assert!(c.layout.traffic_light_size > 0.0 && c.layout.traffic_light_gap > 0.0);
        let c: Config =
            toml::from_str("[window]\ndecorations = \"system\"\ncontrols_side = \"right\"").unwrap();
        assert_eq!(c.window.decorations, WindowDecorations::System);
        assert_eq!(c.window.controls_side, ControlsSide::Right);
    }

    #[test]
    fn empty_file_is_default() {
        let c: Config = toml::from_str("").unwrap();
        assert_eq!(c, Config::default());
    }

    #[test]
    fn removed_extension_icon_key_still_loads_and_is_not_written() {
        let c: Config = toml::from_str("[extensions]\nshow_in_address_bar = \"pinned\"\n").unwrap();
        assert!(c.extensions.enabled);
        assert!(!toml::to_string(&c).unwrap().contains("show_in_address_bar"));
    }

    #[test]
    fn removed_layout_keys_still_load() {
        let c: Config = toml::from_str("[layout]\nhide_bar_on_scroll = true").unwrap();
        assert_eq!(c.layout.tab_bar, TabBarStyle::Separate);
        assert!(!toml::to_string(&c).unwrap().contains("hide_bar_on_scroll"));
    }

    #[test]
    fn bookmark_tiles_default_to_five_and_load_from_a_file() {
        let d = Home::default();
        assert_eq!((d.show_bookmarks, d.bookmark_count), (true, 5));
        let c: Config = toml::from_str("[home]\nshow_bookmarks = false\nbookmark_count = 8").unwrap();
        assert_eq!((c.home.show_bookmarks, c.home.bookmark_count), (false, 8));
    }

    #[test]
    fn top_sites_defaults_and_old_pages_key() {
        let d = Config::default().home;
        assert_eq!((d.top_sites_count, d.top_sites_window_days), (5, 90));
        let c: Config = toml::from_str("[home]\ntop_sites_pages = 3").unwrap();
        assert_eq!(c.home.top_sites_count, 5);
        assert!(!toml::to_string(&c).unwrap().contains("top_sites_pages"));
    }

    #[test]
    fn a_chosen_weather_place_round_trips() {
        let d = Config::default().home;
        assert_eq!((d.weather_latitude, d.weather_longitude), (None, None));
        assert_eq!(d.weather_position, WeatherPosition::TopRight);
        assert_eq!((d.weather_suggest_debounce_ms, d.weather_suggest_min_chars), (250, 2));
        // Unset coordinates are not written (TOML has no null).
        assert!(!toml::to_string(&Config::default()).unwrap().contains("weather_latitude"));
        for position in ["top-right", "top-left", "bottom-left", "bottom-right"] {
            let text = format!(
                "[home]\nshow_weather = true\nweather_city = \"Krefeld, Germany\"\nweather_latitude = 51.33\nweather_longitude = 6.56\nweather_timezone = \"Europe/Berlin\"\nweather_position = \"{position}\""
            );
            let c: Config = toml::from_str(&text).unwrap();
            let back: Config = toml::from_str(&toml::to_string(&c).unwrap()).unwrap();
            assert_eq!(back.home.weather_position, c.home.weather_position);
            assert_eq!(back.home.weather_city, "Krefeld, Germany");
            assert_eq!(back.home.weather_latitude, Some(51.33));
            assert_eq!(back.home.weather_longitude, Some(6.56));
            assert_eq!(back.home.weather_timezone, "Europe/Berlin");
        }
    }

    #[test]
    fn landscapes_are_the_default() {
        let h = Config::default().home;
        assert_eq!(h.background, "landscapes");
        assert_eq!(h.background_rotation, BackgroundRotation::Off);
        assert!(h.background_adaptive_dim && h.private_background_dim > 0.0);
        // The settings round trip: every mode and the scrim keys survive saving and loading.
        for mode in ["off", "landscapes", "tab", "hour", "day"] {
            let text = format!(
                "[home]\nbackground_rotation = \"{mode}\"\nbackground = \"bg-1.png\"\nprivate_background_dim = 0.5"
            );
            let c: Config = toml::from_str(&text).unwrap();
            let back: Config = toml::from_str(&toml::to_string(&c).unwrap()).unwrap();
            assert_eq!(back.home.background_rotation, c.home.background_rotation);
            assert_eq!(back.home.background, "bg-1.png");
            assert_eq!(back.home.private_background_dim, 0.5);
        }
    }

    #[test]
    fn old_background_toggle_still_loads() {
        let c: Config = toml::from_str("[home]\nshow_background_image = true").unwrap();
        assert!(c.home.legacy_background_shown());
        // No picture of one's own: the built-in landscapes (see `landscapes_are_the_default`).
        assert_eq!(c.home.background, "landscapes");
        assert!(!toml::to_string(&c).unwrap().contains("show_background_image"));
        assert!(!Config::default().home.legacy_background_shown());
    }

    #[test]
    fn media_settings_old_and_new() {
        // Files from before the fullscreen-only player still load.
        let c: Config = toml::from_str(
            "[media]\nown_controls = false\nreplace_site_players = true\nown_fullscreen_controls = false",
        )
        .unwrap();
        assert!(!c.media.fullscreen_player);
        let mut media = Media::default();
        assert!(media.add_trusted_site("https://www.Example.com/watch?v=1"));
        assert!(media.trusted_player_sites.contains(&"example.com".to_owned()));
        assert!(!media.add_trusted_site("example.com"));
        assert!(!media.add_trusted_site("  "));
        assert!(!toml::to_string(&media).unwrap().contains("own_controls"));
    }

    #[test]
    fn widevine_keys_default_to_the_local_search() {
        let m = Media::default();
        assert!(m.widevine_auto_register);
        assert!(m.widevine_path.is_empty());
        let c: Config =
            toml::from_str("[media]\nwidevine_auto_register = false\nwidevine_path = \"/x/WidevineCdm\"")
                .unwrap();
        assert!(!c.media.widevine_auto_register);
        assert_eq!(c.media.widevine_path, "/x/WidevineCdm");
    }

    #[test]
    fn pip_old_snap_keys_still_load() {
        let c: Config =
            toml::from_str("[media]\npip_aspect_settle_seconds = 0.3\npip_aspect_live_seconds = 0.06")
                .unwrap();
        assert_eq!(c.media.pip_max_width, Media::default().pip_max_width);
        assert!(!toml::to_string(&c.media).unwrap().contains("pip_aspect_"));
        assert!(Config::default().window.restore_pip_size);
    }

    #[test]
    fn playlist_defaults_and_keys() {
        let p = Playlist::default();
        assert!(p.quick_action && !p.auto_download && p.delete_files_on_remove);
        assert_eq!(p.list_name, "Playlist");
        let c: Config = toml::from_str("[playlist]\nauto_download = true").unwrap();
        assert!(c.playlist.auto_download);
        assert_eq!(c.playlist.max_items, p.max_items);
    }

    #[test]
    fn playlist_sort_and_continue_keys_round_trip() {
        let p = Playlist::default();
        assert!(p.autoplay_on_open && p.continue_on_top && p.autoadvance);
        assert_eq!(p.sort, PlaylistSort::Newest);
        let mut c = Config::default();
        c.playlist.sort = PlaylistSort::Oldest;
        let text = toml::to_string(&c).unwrap();
        assert!(text.contains("sort = \"oldest\""));
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(back.playlist.sort, PlaylistSort::Oldest);
        let c: Config = toml::from_str("[playlist]\nsort = \"manual\"\ncontinue_on_top = false").unwrap();
        assert_eq!(c.playlist.sort, PlaylistSort::Manual);
        assert!(!c.playlist.continue_on_top);
    }

    #[test]
    fn partial_file_keeps_other_defaults() {
        let c: Config = toml::from_str(
            r##"
            [appearance]
            accent = "#E2457A"
            "##,
        )
        .unwrap();
        assert_eq!(c.appearance.accent, Color::rgb(0xE2457A));
        assert_eq!(c.appearance.font_family, "Inter");
    }

    #[test]
    fn unknown_keys_are_rejected() {
        assert!(toml::from_str::<Config>("[appearance]\naccnt = \"#000000\"").is_err());
    }

    #[test]
    fn default_round_trips() {
        let text = Config::default_toml();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(back, Config::default());
    }
}

#[cfg(test)]
mod external_protocol_tests {
    use super::*;

    #[test]
    fn app_sign_in_callbacks_are_handed_to_the_desktop_by_default() {
        let tabs = Tabs::default();
        assert!(tabs.allows_external("claude://login/callback?code=x"));
        assert!(tabs.allows_external("VSCode://vscode.github-authentication/did-authenticate"));
        assert!(!tabs.allows_external("unknownapp://x"));
    }

    #[test]
    fn dangerous_and_browser_schemes_never_leave() {
        let tabs = Tabs { external_protocols: ExternalProtocols::Allow, ..Tabs::default() };
        assert!(tabs.allows_external("unknownapp://x"));
        for url in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "https://a.b",
            "ms-msdt:/id x",
            "no scheme",
            "1x://a",
            "claude:",
        ] {
            assert!(!tabs.allows_external(url), "{url}");
        }
        let tabs = Tabs { external_protocols: ExternalProtocols::Block, ..Tabs::default() };
        assert!(!tabs.allows_external("claude://x"));
    }
}

#[cfg(test)]
mod private_prompt_tests {
    use super::*;

    #[test]
    fn the_unlock_card_opens_by_itself_by_default() {
        assert!(Privacy::default().prompt_unlock_on_open);
    }
}

#[cfg(test)]
mod pdf_tests {
    use super::*;

    #[test]
    fn pdfs_open_in_the_tab_by_default() {
        assert_eq!(Config::default().pdf.viewer, PdfViewer::Inline);
        let pdf: Pdf = toml::from_str("").unwrap();
        assert_eq!(pdf.viewer, PdfViewer::Inline);
    }

    #[test]
    fn the_viewer_choice_round_trips_and_rejects_unknown_values() {
        for viewer in [PdfViewer::Inline, PdfViewer::Download] {
            let text = toml::to_string(&Pdf { viewer }).unwrap();
            assert_eq!(toml::from_str::<Pdf>(&text).unwrap().viewer, viewer, "{text}");
        }
        assert_eq!(toml::from_str::<Pdf>("viewer = \"download\"").unwrap().viewer, PdfViewer::Download);
        assert!(toml::from_str::<Pdf>("viewer = \"pdfjs\"").is_err());
        assert!(toml::from_str::<Pdf>("zoom = 3").is_err());
    }
}

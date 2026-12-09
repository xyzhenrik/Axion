//! The settings schema. Defaults come from the design system ("Foundations" board).

use serde::{Deserialize, Serialize};

use crate::Color;

/// All of Axion's settings. Every section and key is optional in `config.toml`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub general: General,
    pub home: Home,
    pub appearance: Appearance,
    pub glass: Glass,
    pub colors: Colors,
    pub radii: Radii,
    pub motion: Motion,
    pub layout: Layout,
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
    pub passwords: Passwords,
    pub accounts: Accounts,
    pub import: Import,
    pub find: Find,
    pub zoom: Zoom,
    pub command_palette: CommandPalette,
    pub print: Print,
    pub screenshot: Screenshot,
    pub devtools: DevTools,
    pub clipboard: Clipboard,
    pub toast: Toast,
    pub link_preview: LinkPreview,
    pub sidebar: Sidebar,
    pub history: History,
    pub lists: Lists,
    pub window: WindowBehavior,
    pub ui: Ui,
    pub updates: Updates,
    pub extensions: Extensions,
    pub security: crate::Security,
    pub preferences: crate::Preferences,
    pub internal: crate::Internal,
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
    /// Linux: at start, offer to make Axion the default browser when it is not (a toast with
    /// "Make default" and "Don't ask again"). "Don't ask again" turns this off.
    pub default_browser_hint: bool,
    /// When a setting that needs a restart changed and "Later" was chosen in the restart
    /// notice, a small "Restart" pill stays in the window until Axion restarts (a click
    /// reopens the notice). Off: the notice appears once and the settings page keeps its row.
    pub restart_hint_pill: bool,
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
    /// History and Downloads open as glass sheets over the window (like Settings and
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
            search_url: "https://duckduckgo.com/?q={}".into(),
            language: UiLanguage::System,
            onboarding_done: false,
            desktop_integration: true,
            default_browser_hint: true,
            restart_hint_pill: true,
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
}

#[cfg(test)]
mod network_tests {
    use super::*;
    use axion_net::{Connection, ConnectionKind, ProxyConfig, SiteRule, Target};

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
    /// Trackers & ads blocked, bandwidth and time saved.
    pub show_stats: bool,
    /// The selected background image: a file name in the account's backgrounds directory
    /// (`<profile>/home/backgrounds/`, where added images are copied). Empty: none, the
    /// background is the chrome's own neutral ground (see `glass_ground`).
    pub background: String,
    /// Without a background image the start page takes the chrome's neutral ground colour
    /// (`colors.*.ground`, the tone around the page card and behind the bars), in light and
    /// dark. Off: plain white or black with the theme. Private tabs stay dark either way.
    pub glass_ground: bool,
    /// At most this many backgrounds are kept (adding more is refused).
    pub max_backgrounds: u32,
    /// Larger files are refused as backgrounds (MB). Live wallpapers (videos) are big.
    pub max_background_mb: u32,
    /// Animated GIF/WebP/APNG and video backgrounds play (muted, looped). Off (or with Reduce
    /// Motion on and `live_wallpapers_ignore_reduce_motion` off, or while the tab is hidden) they show their first frame. Private tabs
    /// never show a background.
    pub live_wallpapers: bool,
    /// Live wallpapers keep playing when Reduce Motion (`glass.reduce_motion`) is on. Off, they
    /// follow Reduce Motion and show their first frame.
    pub live_wallpapers_ignore_reduce_motion: bool,
    /// Darkens the background image for legibility (0–1).
    pub background_dim: f32,
    /// Blurs the background image (CSS px).
    pub background_blur: f32,
    /// An open start page refreshes its Shields numbers at most this often.
    pub stats_refresh_seconds: f32,
    /// The start page reads its top sites from the history at most this often (a site icon
    /// arriving or the Shields numbers changing reuse the last reading; editing the sites reads
    /// them at once).
    pub top_sites_refresh_seconds: f32,
    /// Draws the start page natively (Liquid Glass tiles and search field that refract the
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
    /// Older setting (one background image, shown or not), replaced by `background`; accepted
    /// so old files load, and read once to migrate the old image.
    #[serde(skip_serializing)]
    show_background_image: Option<bool>,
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
            show_search: true,
            show_top_sites: true,
            top_sites_count: 5,
            top_sites_window_days: 90,
            top_sites_columns: 6,
            top_sites_rows: 2,
            top_sites_pages: None,
            show_stats: true,
            background: String::new(),
            glass_ground: true,
            max_backgrounds: 24,
            max_background_mb: 200,
            live_wallpapers: true,
            live_wallpapers_ignore_reduce_motion: true,
            background_dim: 0.2,
            background_blur: 0.0,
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
    /// The page's colour is never used: the glass sits on Apple's system greys (light: off-white
    /// `#F2F2F7`, dark: `#1C1C1E`), whatever the website looks like. The default; see `Colors`.
    #[default]
    Neutral,
    /// The page's darkest (dark pages) or lightest (light pages) prominent colour.
    Extreme,
    /// The colour most of the page shows, evened out into a calm light or dark tone.
    Dominant,
}

/// Weight of the chrome's icons (Phosphor's regular and bold outlines).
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
    /// Accent colour for selection, focus rings and primary buttons. Glass tints towards it.
    pub accent: Color,
    /// How strongly glass tints towards the accent (0–1).
    pub accent_tint: f32,
    /// The destructive red: closing tabs (the tab close button on hover, "Close Tab", "Close
    /// Other Tabs", ...). Used as a glass tint, never as a fill behind a glass button.
    pub destructive: Color,
    /// UI font family; falls back to the system sans-serif when missing.
    pub font_family: String,
    /// Scales every UI text size.
    pub text_scale: f32,
    /// Switch the chrome between light and dark to match the page's brightness (opt-in; off:
    /// the chrome follows `theme` only, so it never depends on the website).
    pub adapt_to_page: bool,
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
    /// Give the window around the page a colour of the page (like Safari's "colour in tab
    /// bar"), measured once per page (opt-in; `tint_mode` must not be `neutral` for it to
    /// show: turning this on in Settings switches `neutral` to `extreme`).
    pub tint_from_page: bool,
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
    /// icon from the installed `.desktop` file (the light tile) and it cannot differ per window.
    pub app_icon: AppIconStyle,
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
            accent: Color::rgb(0x2E6BFF),
            accent_tint: 0.06,
            destructive: Color::rgb(0xD0362B),
            font_family: "Inter".into(),
            text_scale: 1.0,
            adapt_to_page: false,
            favicon_contrast: FaviconContrast::Invert,
            icon_weight_light: ChromeIconWeight::Regular,
            icon_weight_dark: ChromeIconWeight::Bold,
            icon_stroke_light: None,
            icon_stroke_dark: None,
            tint_from_page: false,
            page_color_delay_ms: 350.0,
            tint_mode: TintMode::Neutral,
            tint_top_region: 0.25,
            tint_min_coverage: 0.03,
            tint_prefer_theme_color: false,
            app_icon: AppIconStyle::Auto,
        }
    }
}

/// The optical knobs of regular glass, named after Figma's GLASS panel in Apple's iOS 26/27 kit
/// (the defaults are the kit's `Glass.regular` values, see `axion-liquid`). Lengths are in
/// logical pixels. Light and dark glass share them: the kit's two faces (the light and the dark
/// tone mapping) are built into the material.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GlassMaterial {
    /// Bevel displacement strength (0–1; Figma Refraction / 100).
    pub refraction: f32,
    /// Bevel width: how far the curved edge reaches inward.
    pub depth: f32,
    /// Chromatic split inside the bevel (0–1; Figma Dispersion / 100).
    pub dispersion: f32,
    /// Backdrop blur radius (Figma Frost).
    pub frost: f32,
    /// How widely the specular light spreads around the rim (0–1; Figma Splay).
    pub splay: f32,
    /// Specular rim strength (0–1; Figma Light %).
    pub specular: f32,
    /// Bright inner rims at the lit and the opposite edge (the kit's `#282828` dodge = 0.157).
    pub rim: f32,
    /// Broad soft shade under the lit edge.
    pub rim_shade: f32,
    /// Darkened outer hairline, the iOS 27 edge (0–1).
    pub edge: f32,
    /// Drop shadow: vertical offset.
    pub shadow_offset_y: f32,
    /// Drop shadow: Figma blur radius.
    pub shadow_blur: f32,
    /// Drop shadow: opacity of black.
    pub shadow_opacity: f32,
    /// How much of the backdrop's colour small glass keeps (0 grey .. 1 all of it) …
    pub saturation: f32,
    /// … and thick glass (panels, menus, sheets): a dark panel over an orange page would
    /// otherwise turn brown. 0 is a neutral grey frost.
    pub thick_saturation: f32,
    /// How far the dark face lifts the backdrop (the kit's `#101010` dodge is 0.063 on clear
    /// glass, 0.03 on regular): a little more makes dark bars read as glass on a dark ground.
    pub dark_lift: f32,
}

impl Default for GlassMaterial {
    fn default() -> Self {
        Self {
            refraction: 0.7,
            depth: 30.0,
            dispersion: 0.2,
            frost: 10.0,
            splay: 0.2,
            specular: 0.3,
            rim: 0.157,
            rim_shade: 0.05,
            edge: 0.2,
            shadow_offset_y: 8.0,
            shadow_blur: 15.0,
            shadow_opacity: 0.06,
            saturation: 1.0,
            thick_saturation: 0.0,
            dark_lift: 0.07,
        }
    }
}

/// How the chrome is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GlassStyle {
    /// Liquid Glass: refraction, blur, merging drops and the glass physics.
    #[default]
    Liquid,
    /// Flat: solid cards with a border and a soft shadow. No refraction, blur, merging, drips,
    /// stretch or bounce, and the compositor skips the glass passes entirely (the performance
    /// mode for weak GPUs). Everything else works exactly the same.
    Flat,
}

/// What a glass sheet (History, Settings, Passwords…) does while a popup (a context menu, a
/// dropdown, a confirm dialog) stands over it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SheetUnderPopup {
    /// The sheet is dimmed a little and stays glass.
    Dim,
    /// The sheet turns into a calm solid card (frosted, opaque, no refraction) so the popup is
    /// the only live glass on screen, and back into glass when the popup closes.
    #[default]
    Solid,
    /// The sheet stays as it is (glass under glass).
    Keep,
}

/// The damping ratio flat mode raises every spring to: critically damped, so nothing bounces.
pub const FLAT_DAMPING: f32 = 1.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Glass {
    /// Liquid Glass or the flat, glass-free look (see [`GlassStyle`]). Live-switchable.
    pub style: GlassStyle,
    /// The kit's optical knobs of regular glass (see [`GlassMaterial`]).
    pub material: GlassMaterial,
    /// iOS 27's Liquid Glass slider (0–1): 0 ultra clear, 0.5 the kit's own values, 1 fully
    /// tinted (near-black dark glass, white light glass). Old files called it `tint_amount`.
    pub transparency: f32,
    /// Corner smoothing of every glass outline (Figma's, 0–1): 0 circular arcs, 0.6 Apple's
    /// continuous corners.
    pub corner_smoothing: f32,
    /// Small glass (buttons, tab bars) flips light or dark with the content behind it, as in
    /// Apple's own interfaces; its labels and icons follow the face it shows (the compositor
    /// measures what lies behind). Off it follows the colour scheme like large glass.
    pub adapt_to_content: bool,
    /// How far (luminance, 0-1) the content behind a glass must pass the point where its face
    /// flips before it flips back, so content hovering around it (video) does not flicker.
    pub face_hysteresis: f32,
    /// Vibrancy: labels and icons in the scheme's own ink blend with the glass under them (light
    /// ink is added to it, dark ink multiplied), keeping its colour and lightness, as on Apple's
    /// glass. Off they are painted over it.
    pub vibrancy: bool,
    /// Increase Contrast: stronger edges (a contrasting border) on every glass.
    pub increase_contrast: bool,
    /// Direction the specular light comes from, in degrees (0 = from the top, clockwise).
    pub light_angle: f32,
    /// Fillet in logical pixels of an explicit merge group of buttons or tabs (a dragged tab
    /// and its bar, a cluster that morphs): how far apart its members still connect. Only
    /// shapes declared one merge group connect; glass never merges by distance.
    pub group_fillet: f32,
    /// Fillet in logical pixels of a held knob's lens and its track.
    pub lens_fillet: f32,
    /// How far (logical px) pulled glass follows a held pointer at most (the rubber band's
    /// limit); a held button follows the finger, big bars barely move.
    pub drag_follow_px: f32,
    /// Maximum squash along the direction of motion (0.08 = 8%).
    pub squash: f32,
    /// Largest stretch of glass pulled by a held pointer (0.05 = 5%): the asymptote of the
    /// drag curve, reached only far from the glass's rest position.
    pub drag_stretch_max: f32,
    /// Smallest range `d` (logical px) of the drag curve's rubber band: the band's range is the
    /// element's size, but at least this, so small buttons need a long pull to approach the
    /// maximum (the curve stays nearly linear much longer).
    pub drag_range_min: f32,
    /// Advanced: the rubber-band constant `c` of `f(x, d) = (1 - 1/(x·c/d + 1))·d`; Apple's
    /// UIScrollView uses 0.55 (smaller: stiffer, the pull saturates later).
    pub rubber_band_c: f32,
    /// Smooth-union radius in logical pixels of the merge group of a popover or menu and the
    /// bar or button it flows out of (with the broad bridge that joins them): how wide the
    /// concave fillets at the junction's ends are.
    #[serde(alias = "popover_bridge_fillet")]
    pub bridge_fillet: f32,
    /// Clear space in logical pixels between a menu that stands apart from its button (above a
    /// row of controls, as the Playlist's speed and sleep menus) and that button. Such a menu
    /// is its own card: no bridge, and its glass never flows into the button's.
    pub menu_anchor_gap: f32,
    /// What a glass sheet does while a popup stands over it (see [`SheetUnderPopup`]). Flat
    /// mode is solid already and ignores it.
    pub sheet_under_popup: SheetUnderPopup,
    /// How long (ms) a sheet takes to turn solid (or dim) under a popup and back. The change
    /// is a critically damped spring of about this duration; Reduce Motion makes it instant.
    pub sheet_cover_ms: f32,
    /// Opacity (0-1) of the black veil over a sheet under a popup when `sheet_under_popup` is
    /// `dim`.
    pub sheet_dim_opacity: f32,
    /// Opacity (0–1) of the soft plate under a menu's rows: menus carry text, so their glass is
    /// made denser than thick glass in the middle while the edges still refract.
    pub menu_plate_opacity: f32,
    /// Share (0-1) of the glass drop shadow that a glass *button* casts. 0 (the default): none,
    /// so a button is pure refractive glass with nothing dark around it; panels, sheets and
    /// popovers keep their shadow.
    pub button_shadow: f32,
    /// Reduce Transparency: tint opacity (0-1) of a held knob's lens (switch, slider, the pill of
    /// a segmented control). Panels turn opaque, but a lens lies over the label or track it
    /// highlights, so it stays a see-through highlight (no blur, no refraction) that never hides
    /// what is under it.
    pub reduced_lens_opacity: f32,
    /// Strength (0–1) of the stained-glass tint of tinted (primary, destructive) glass buttons:
    /// 1 is the kit's `Glass.regular.tint()`, which still lets 15 % of the backdrop through.
    pub tinted_opacity: f32,
    /// Opacity (0-1) of the black dim behind context menus and sheets (no blur; pull-down menus
    /// do not dim). Measured on iPadOS 26: 0.231.
    pub popup_dim: f32,
    /// Replace glass with opaque surfaces.
    pub reduce_transparency: bool,
    /// Replace springs and squash with short fades.
    pub reduce_motion: bool,
}

impl Glass {
    /// Flat mode: no glass is drawn, merged or animated.
    pub fn is_flat(&self) -> bool {
        self.style == GlassStyle::Flat
    }

    /// Fillet of an explicit button/tab merge group (0 in flat mode: nothing merges).
    pub fn group_fillet(&self) -> f32 {
        if self.is_flat() { 0.0 } else { self.group_fillet.max(0.0) }
    }

    /// Fillet of a knob lens and its track (0 in flat mode).
    pub fn lens_fillet(&self) -> f32 {
        if self.is_flat() { 0.0 } else { self.lens_fillet.max(0.0) }
    }

    /// Maximum squash of moving glass (0 under Reduce Motion and in flat mode).
    pub fn squash(&self) -> f32 {
        if self.reduce_motion || self.is_flat() { 0.0 } else { self.squash.max(0.0) }
    }

    /// Largest stretch of pulled glass and of its content (0 in flat mode; Reduce Motion keeps it:
    /// the glass still stretches under the pointer, only springs and drift are reduced).
    pub fn drag_stretch_max(&self) -> f32 {
        if self.is_flat() { 0.0 } else { self.drag_stretch_max.max(0.0) }
    }

    /// Smallest range of the drag curve in logical px (at least 1).
    pub fn drag_range_min(&self) -> f32 {
        self.drag_range_min.max(1.0)
    }

    /// The rubber-band constant (clamped to a usable range; default exactly 0.55).
    pub fn rubber_band_c(&self) -> f32 {
        self.rubber_band_c.clamp(0.05, 2.0)
    }

    /// Smooth-union radius of a popover's merge group (0 in flat mode: no bridges).
    pub fn bridge_fillet(&self) -> f32 {
        if self.is_flat() { 0.0 } else { self.bridge_fillet.max(0.0) }
    }

    /// A spring's damping ratio as used: flat mode never bounces, so it is at least critical.
    pub fn damping(&self, ratio: f32) -> f32 {
        if self.is_flat() { ratio.max(FLAT_DAMPING) } else { ratio }
    }
}

impl Default for Glass {
    fn default() -> Self {
        Self {
            style: GlassStyle::Liquid,
            material: GlassMaterial::default(),
            transparency: 0.5,
            corner_smoothing: 0.6,
            adapt_to_content: true,
            face_hysteresis: 0.05,
            vibrancy: true,
            increase_contrast: false,
            light_angle: 0.0,
            group_fillet: 14.0,
            lens_fillet: 10.0,
            drag_follow_px: 30.0,
            squash: 0.08,
            // Along-motion stretch up to x1.6 of the rest size at constant area (the held
            // swell is x1.38 already): 1.6 / 1.38 - 1 = 0.17 at the asymptote.
            drag_stretch_max: 0.22,
            drag_range_min: 24.0,
            rubber_band_c: 0.55,
            bridge_fillet: 30.0,
            menu_anchor_gap: 10.0,
            sheet_under_popup: SheetUnderPopup::Keep,
            sheet_cover_ms: 150.0,
            sheet_dim_opacity: 0.25,
            menu_plate_opacity: 0.6,
            button_shadow: 0.0,
            reduced_lens_opacity: 0.22,
            tinted_opacity: 1.0,
            popup_dim: 0.231,
            reduce_transparency: false,
            reduce_motion: false,
        }
    }
}

/// Apple's system greys, the neutral chrome of `appearance.tint_mode = "neutral"`. Apple
/// uses neither pure white nor pure black as a background, and neither do we.
/// Light: `systemGroupedBackground` for the ground (window behind the page card, bars,
/// popovers, flat-mode and Reduce-Transparency surfaces), a hair lighter for raised surfaces
/// (fields, cards) and for the glass tint.
pub const LIGHT_GROUND: u32 = 0xF2F2F7;
pub const LIGHT_SURFACE: u32 = 0xFAFAFC;
pub const LIGHT_GLASS_TINT: u32 = 0xF9F9FB;
/// Dark: `systemBackground`-dark grey for the ground, `secondarySystemBackground` for raised
/// surfaces and the glass tint, `tertiarySystemBackground` for separators.
pub const DARK_GROUND: u32 = 0x1C1C1E;
pub const DARK_SURFACE: u32 = 0x2C2C2E;
pub const DARK_GLASS_TINT: u32 = 0x2C2C2E;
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
                label: Color::rgb(0x111318),
                secondary: Color::rgb(0x4A5060),
                hairline: Color::rgb(0xD9DCE3),
            },
            dark: Palette {
                ground: Color::rgb(DARK_GROUND),
                surface: Color::rgb(DARK_SURFACE),
                label: Color::rgb(0xF5F6F8),
                secondary: Color::rgb(0xB9BDC8),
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

/// A spring, as in SwiftUI: `response` is the period in seconds, `damping` the damping ratio.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpringSpec {
    pub response: f32,
    pub damping: f32,
}

/// A spring in the kit's terms (`axion_liquid::Spring`): the perceptual settle time and the
/// bounce (0 none, positive overshoots, negative over-damped).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BounceSpec {
    /// Perceptual duration in seconds.
    pub duration: f32,
    /// Bounce in -1..1.
    pub bounce: f32,
}

/// What kind of motion a [`CurveSpec`] describes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CurveKind {
    /// `Spring(duration:bounce:)`.
    #[default]
    Spring,
    /// `.interactiveSpring`: a spring that follows a gesture (never blended into another).
    Interactive,
    /// A spring that leaves at `launch` x its landing speed (surfaces opening and closing).
    Launched,
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
}

/// One named animation curve: what `Animation` UI code gets when it asks for the token.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CurveSpec {
    pub kind: CurveKind,
    /// Springs: the perceptual settle time; easing curves: their length (seconds).
    pub duration: f32,
    /// Springs: bounce, 0 none, positive overshoots, negative over-damped.
    pub bounce: f32,
    /// Launched springs: the share of the full launch speed.
    pub launch: f32,
}

impl Default for CurveSpec {
    fn default() -> Self {
        Self { kind: CurveKind::Spring, duration: 0.5, bounce: 0.0, launch: 1.0 }
    }
}

impl CurveSpec {
    const fn spring(duration: f32, bounce: f32) -> Self {
        Self { kind: CurveKind::Spring, duration, bounce, launch: 1.0 }
    }
}

/// The named animation curves (`motion.curves.*`), SwiftUI's presets by default. UI code never
/// builds a spring inline: it asks for one of these (or a token derived from another `motion`
/// key) and the motion policy (flat mode, Reduce Motion, `motion.speed`) shapes it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Curves {
    /// `.smooth`: `Spring(duration: 0.5, bounce: 0)`.
    pub smooth: CurveSpec,
    /// `.snappy`: `Spring(duration: 0.5, bounce: 0.15)`.
    pub snappy: CurveSpec,
    /// `.bouncy`: `Spring(duration: 0.5, bounce: 0.3)`.
    pub bouncy: CurveSpec,
    /// `.interactiveSpring` (response 0.15, damping fraction 0.86).
    pub interactive: CurveSpec,
    /// A sheet, menu or popover opening out of its origin (the kit's `EMERGE`).
    pub sheet_present: CurveSpec,
    /// ... and closing back into it (`RECEDE`).
    pub sheet_dismiss: CurveSpec,
    /// What a press or a knob uses under Reduce Motion: a short critically damped spring (the
    /// swell stays, the bounce goes).
    pub reduced_feedback: CurveSpec,
}

impl Default for Curves {
    fn default() -> Self {
        Self {
            smooth: CurveSpec::spring(0.5, 0.0),
            snappy: CurveSpec::spring(0.5, 0.15),
            bouncy: CurveSpec::spring(0.5, 0.3),
            interactive: CurveSpec {
                kind: CurveKind::Interactive,
                duration: 0.15,
                bounce: 0.14,
                launch: 1.0,
            },
            sheet_present: CurveSpec { kind: CurveKind::Launched, duration: 0.45, bounce: 0.0, launch: 1.0 },
            sheet_dismiss: CurveSpec { kind: CurveKind::Launched, duration: 0.3, bounce: 0.0, launch: 1.0 },
            reduced_feedback: CurveSpec::spring(0.15, 0.0),
        }
    }
}

/// A launched spring (`axion_liquid::Animated::launch_to`): a surface that leaves at full speed
/// and lands softly, as iOS 27 opens and closes menus, popovers and sheets.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaunchSpec {
    /// Perceptual settle time in seconds.
    pub duration: f32,
    /// Bounce: 0 lands without overshoot (what iOS 27 shows), positive overshoots once.
    pub bounce: f32,
    /// Share of the full launch speed (1 = leaves at the speed of the exponential landing).
    pub launch: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Motion {
    /// Apple `.snappy` (`Spring(duration: 0.5, bounce: 0.15)`): tabs, toggles, buttons.
    pub snappy: SpringSpec,
    /// Apple `.smooth` (duration 0.5, bounce 0): sidebar, sheets, settings.
    pub smooth: SpringSpec,
    /// Apple `.bouncy` (duration 0.5, bounce 0.3): glass springing back after being pulled.
    pub bouncy: SpringSpec,
    /// Apple `interactiveSpring` (response 0.15, dampingFraction 0.86): following the pointer
    /// while dragging.
    pub interactive: SpringSpec,
    /// The press swell of glass (the damping of a pressed button's spring).
    pub liquid: SpringSpec,
    /// A menu, popover or sheet opening out of its button (`Spring::EMERGE` in the kit: leaves at
    /// full speed, no overshoot, 95 % there after 0.21 s, settled by 0.45 s).
    pub emerge: LaunchSpec,
    /// … and closing back into it (`Spring::RECEDE`): the same launched curve, quicker.
    pub recede: LaunchSpec,
    /// Reduce Motion and flat mode: the period of the short fade a surface appears and leaves
    /// with (seconds, critically damped).
    pub reduce_response: f32,
    /// Reduce Motion and flat mode: a surface fades in at this share of its size and grows to
    /// full size (also the smallest its text is ever drawn at while it appears).
    pub fade_scale_from: f32,
    /// Content on a flowing surface shows once the surface has grown to this share of its
    /// size (see `content_reveal_to`), so text is never drawn much smaller than it is.
    pub content_reveal_from: f32,
    /// … and fully from this share on.
    pub content_reveal_to: f32,
    /// Deprecated and ignored (kept so old config files still load): see `liquid_close`.
    pub drain: SpringSpec,
    /// Deprecated and ignored: see `liquid_neck_lead`.
    pub drain_neck: SpringSpec,
    /// Deprecated and ignored.
    pub drain_absorb: SpringSpec,
    /// Deprecated and ignored.
    pub drain_drop: f32,
    /// Overview zoom, scroll hand-off.
    pub fling: SpringSpec,
    /// A closing tab shrinking and fading away (tab bar, sidebar, overview). The tabs beside it
    /// slide into the gap on `snappy`.
    pub tab_close: SpringSpec,
    /// A switch's knob travelling (and the knob swelling into a glass lens), also segmented
    /// controls. Quick: settles in about 0.2 s with a small bounce.
    pub switch: SpringSpec,
    /// Multiplies every spring response (0.5 = twice as fast).
    pub speed: f32,
    /// A click (press and release without moving, a touchpad tap) holds the press swell of a
    /// glass button at least this long (seconds) before it springs back, so a tap that is over
    /// within one frame still animates. 0 turns the minimum off.
    pub tap_hold: f32,
    /// A popover, menu or sheet that opens advances at most this long (milliseconds) per frame
    /// for its first `open_guard_frames` frames. Building the new surface (text, glass) takes
    /// time that would otherwise count as animation time: the first step then leaps ahead and
    /// the glass seems to appear at its final place before it grows out of its button. 0 turns
    /// the guard off.
    pub open_step_max_ms: f32,
    /// How many frames after opening `open_step_max_ms` applies.
    pub open_guard_frames: u32,
    /// Hover, press, hold and lens timings and sizes measured on iPadOS 26 (see [`Feel`]).
    pub feel: Feel,
    /// Named animation curves (`.smooth`, `.snappy`, ...) that UI code asks for by name.
    pub curves: Curves,
}

/// How glass reacts to the pointer: sizes and timings measured from recordings of the real
/// thing (docs/glass-reference-1.md, -2.md). Every time is when the move is essentially done
/// (a critically damped spring: no overshoot); Reduce Motion shortens them, flat mode ignores
/// the swell.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Feel {
    /// A pressed round button (up to 44 px) grows to this many times its size (x1.35-1.40).
    pub press_round_scale: f32,
    /// A pressed or held long pill (the address field, a tab) grows to this many times its
    /// size (measured x1.07 wide, x1.10 tall).
    pub press_pill_scale: f32,
    /// A pill grows at most this many logical px at each edge.
    pub press_pill_grow_px: f32,
    /// A pressed round button grows to size on this spring (`PRESS_DOWN` in the kit).
    pub press_down: BounceSpec,
    /// … and springs back after the release (`PRESS_RELEASE`: a little bounce).
    pub press_release: BounceSpec,
    /// A held pill creeps to its full size over this long (ms): slow, no discrete step.
    pub hold_pill_ms: f32,
    /// Pointer hover on a round button: grows to this many times its size and brightens (a
    /// clicking-only iPad has no hover, so this is a share of the press).
    pub hover_scale: f32,
    /// … and a long pill grows to this many times its size.
    pub hover_pill_scale: f32,
    /// Hover glow as a share (0-1) of the press glow.
    pub hover_glow: f32,
    /// A dragged glass stretches along the drag and settles back on this spring (`JELLY`).
    pub jelly: BounceSpec,
    /// The dim behind a context menu fades in and out in this long (ms), ease-out.
    pub dim_ms: f32,
    /// The lens a held button forms (its fill and glow) arrives on a critically damped spring of
    /// this response (seconds): nearly at once, as the fill is white as soon as it is touched.
    pub lens_fill_response: f32,
}

impl Default for Feel {
    fn default() -> Self {
        Self {
            press_round_scale: 1.38,
            press_pill_scale: 1.08,
            press_pill_grow_px: 13.0,
            press_down: BounceSpec { duration: 0.25, bounce: 0.0 },
            press_release: BounceSpec { duration: 0.5, bounce: 0.35 },
            hold_pill_ms: 800.0,
            hover_scale: 1.12,
            hover_pill_scale: 1.03,
            hover_glow: 0.45,
            jelly: BounceSpec { duration: 0.3, bounce: 0.1 },
            dim_ms: 190.0,
            lens_fill_response: 0.03,
        }
    }
}

impl Feel {
    /// The response (period, s) of a critically damped spring that has essentially arrived
    /// (98 %) after `ms` milliseconds.
    pub fn response_for(ms: f32) -> f32 {
        (ms.max(1.0) / 1000.0) / SETTLE_PER_RESPONSE
    }
}

/// A critically damped spring is within 2 % of its target after ~0.92 of its response.
const SETTLE_PER_RESPONSE: f32 = 0.923;

impl Default for Motion {
    fn default() -> Self {
        Self {
            snappy: SpringSpec { response: 0.50, damping: 0.85 },
            smooth: SpringSpec { response: 0.50, damping: 1.00 },
            bouncy: SpringSpec { response: 0.50, damping: 0.70 },
            interactive: SpringSpec { response: 0.15, damping: 0.86 },
            liquid: SpringSpec { response: 0.50, damping: 0.62 },
            // The kit's launched springs (`Spring::EMERGE` / `Spring::RECEDE`).
            emerge: LaunchSpec { duration: 0.45, bounce: 0.0, launch: 1.0 },
            recede: LaunchSpec { duration: 0.3, bounce: 0.0, launch: 1.0 },
            reduce_response: 0.16,
            fade_scale_from: 0.96,
            content_reveal_from: 0.8,
            content_reveal_to: 0.96,
            drain: SpringSpec { response: 0.42, damping: 0.55 },
            drain_neck: SpringSpec { response: 0.34, damping: 1.00 },
            drain_absorb: SpringSpec { response: 0.20, damping: 1.00 },
            drain_drop: 18.0,
            fling: SpringSpec { response: 0.60, damping: 0.85 },
            tab_close: SpringSpec { response: 0.34, damping: 0.95 },
            switch: SpringSpec { response: 0.18, damping: 0.80 },
            speed: 1.0,
            tap_hold: 0.09,
            open_step_max_ms: 20.0,
            open_guard_frames: 4,
            feel: Feel::default(),
            curves: Curves::default(),
        }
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

/// How the page follows a docked sidebar that slides in or out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SidebarSlideResize {
    /// The page is re-laid out continuously while the panel moves (a new size every few
    /// pixels); Chromium's frames lag a frame or two behind the rectangle.
    #[default]
    Live,
    /// The page is resized once, as the slide starts, and stands still under or beside the
    /// panel until the slide settles.
    Final,
}

/// Window chrome geometry in logical pixels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Layout {
    /// Gap between window edges, the bar and the sidebar.
    pub margin: f32,
    pub bar_height: f32,
    pub sidebar_width: f32,
    pub sidebar: SidebarMode,
    pub sidebar_visible: bool,
    /// Whether the page resizes with a docked sidebar while it slides, or once it has settled.
    pub sidebar_slide_resize: SidebarSlideResize,
    /// With `sidebar_slide_resize = "live"`: the page is resized again once the panel moved
    /// this many logical pixels (each size costs Chromium a layout and a frame).
    pub sidebar_slide_resize_step: f32,
    /// With `sidebar_slide_resize = "live"`: seconds the page is resized ahead of the panel,
    /// so Chromium's frame of a size arrives as the panel gets there (the first estimate of
    /// Chromium's delay, then measured).
    pub sidebar_slide_lead: f32,
    /// While the window is being resized: seconds the shown page may take to deliver its
    /// frame of the size it was last given before it is given the window's newest size anyway
    /// (sizes in between are skipped; each costs Chromium a layout and a frame). 0 resizes
    /// the page with every step of the window.
    pub window_resize_wait: f32,
    /// Seconds after the window last changed size before the tabs in the background follow
    /// it (they are not shown meanwhile; resizing them at every step made a resize lag).
    pub background_resize_delay: f32,
    /// Always float the sidebar over the page as a rounded glass card (it never pushes the
    /// page), whatever the window size.
    pub float_sidebar: bool,
    /// Corner radius of the sidebar card (docked or floating).
    pub sidebar_corner_radius: f32,
    /// From this window width up, the sidebar docks (with `sidebar = "auto"`).
    pub wide_from: f32,
    /// Below this window width, tabs collapse into a single compact capsule.
    pub narrow_below: f32,
    /// Preferred width of a tab in the separate tab bar; all tabs share it, and they shrink
    /// equally when they don't fit.
    pub tab_width: f32,
    /// Compact tab bar: the widest a tab segment gets (all segments, the open one with the
    /// address included, are equally wide); 0 = they fill the capsule.
    pub compact_tab_max_width: f32,
    /// Compact tab bar: while the address is being edited, the open segment grows to this width
    /// (at most the capsule's room); the others shrink equally to make space.
    pub compact_address_width: f32,
    /// Separate tab bar: the address field's widest size. It is always centred on the window and
    /// shrinks symmetrically when the button groups leave less room.
    pub address_max_width: f32,
    /// Below this width a tab drops its title (and close button) and shows only its favicon.
    pub tab_min_width: f32,
    /// Tabs shrink no further than this (icon only, logical px); beyond it they overflow.
    pub tab_icon_width: f32,
    /// Width of a pinned tab (favicon only); 0 = a square as high as the tab row.
    pub pinned_tab_width: f32,
    /// When the bookmarks bar under the toolbar is shown.
    pub bookmarks_bar: BookmarksBar,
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
    /// Tabs in their own row under the address bar, or in one compact row with it.
    pub tab_bar: TabBarStyle,
    /// Separate tab bar: the row of tabs slides away while exactly one tab is open and there are
    /// no tab groups or pinned tabs (like Safari); it comes back with the second tab.
    pub hide_single_tab_bar: bool,
    /// A home button (opens `general.homepage`) next to back and forward.
    pub home_button: bool,
    /// Toolbar buttons hidden from their right-click menu ("Hide Button"): any of `share`,
    /// `new_tab`, `extensions`, `downloads`. "Show Hidden Buttons" empties the list.
    pub hidden_toolbar_buttons: Vec<String>,
    /// F11 fullscreen: resting the pointer at the window's top edge brings the toolbar, tab
    /// row and bookmarks bar back over the page (it keeps its size) until the pointer leaves
    /// them. Off: they only come back when fullscreen ends.
    pub fullscreen_reveal_chrome: bool,
    /// Seconds the pointer must rest at the top edge before the bars come back.
    pub fullscreen_reveal_delay: f32,
    /// How close to the top edge (logical px) the pointer counts as at it.
    pub fullscreen_reveal_edge: f32,
    /// Removed (the bars no longer hide while scrolling); still accepted in old files.
    #[serde(skip_serializing)]
    hide_bar_on_scroll: Option<bool>,
}

/// When the bookmarks bar is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BookmarksBar {
    #[default]
    Always,
    /// Only on the home page (new tabs).
    Home,
    Never,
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

impl Default for Layout {
    fn default() -> Self {
        Self {
            margin: 16.0,
            bar_height: 46.0,
            sidebar_width: 316.0,
            sidebar: SidebarMode::Auto,
            sidebar_visible: true,
            sidebar_slide_resize: SidebarSlideResize::Live,
            sidebar_slide_resize_step: 2.0,
            sidebar_slide_lead: 0.05,
            window_resize_wait: 0.1,
            background_resize_delay: 0.3,
            float_sidebar: false,
            sidebar_corner_radius: 26.0,
            wide_from: 1280.0,
            narrow_below: 800.0,
            tab_width: 260.0,
            compact_tab_max_width: 0.0,
            compact_address_width: 480.0,
            address_max_width: 680.0,
            tab_min_width: 72.0,
            tab_icon_width: 36.0,
            pinned_tab_width: 0.0,
            bookmarks_bar: BookmarksBar::Always,
            page_corner_radius: 10.0,
            page_margin: 8.0,
            window_corner_radius: 14.0,
            traffic_light_size: 16.0,
            traffic_light_glyph: 0.5,
            traffic_light_ring: 0.0,
            traffic_light_gap: 8.0,
            traffic_light_margin: 14.0,
            tab_bar: TabBarStyle::Separate,
            hide_single_tab_bar: true,
            home_button: true,
            hidden_toolbar_buttons: Vec::new(),
            fullscreen_reveal_chrome: true,
            fullscreen_reveal_delay: 0.35,
            fullscreen_reveal_edge: 3.0,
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
    /// Older setting (locking again after time in the background), no longer used: an unlock
    /// lasts for the session. Accepted so old files load.
    #[serde(skip_serializing)]
    lock_after_seconds: Option<f32>,
}

impl Default for Privacy {
    fn default() -> Self {
        Self { lock_private_tabs: true, prompt_unlock_on_open: true, lock_after_seconds: None }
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
    /// Open "safe" files (images, PDFs, text, audio, video) once they finished downloading.
    pub open_safe_files: bool,
    pub remove_list_items: RemoveDownloads,
    /// How many finished downloads the list keeps at most.
    pub list_limit: u32,
    /// A download's row shows the favicon of the site it came from (the file type's icon when
    /// the site has none).
    pub show_site_icons: bool,
}

impl Default for Downloads {
    fn default() -> Self {
        Self {
            directory: String::new(),
            ask_where_to_save: true,
            open_safe_files: false,
            remove_list_items: RemoveDownloads::Manually,
            list_limit: 500,
            show_site_icons: true,
        }
    }
}

/// How far back "Clear Browsing Data" goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClearRange {
    LastHour,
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
}

impl Default for Passwords {
    fn default() -> Self {
        let group = |domains: &[&str]| domains.iter().map(|d| (*d).to_owned()).collect::<Vec<_>>();
        Self {
            offer_to_save: true,
            autofill: true,
            auto_lock_minutes: None,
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

/// Chromium's developer tools (unchanged: Axion does not build its own). They open in a
/// window of their own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DevTools {
    /// Allows the developer tools (F12, Inspect, View Source). Off, none of it is reachable.
    pub enabled: bool,
}

impl Default for DevTools {
    fn default() -> Self {
        Self { enabled: true }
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
    /// Quitting waits this long (milliseconds) for Chromium to shut down; then the process
    /// ends at once (everything of ours is saved before that). 0 never forces the exit.
    pub shutdown_timeout_ms: u32,
    /// How long (milliseconds) quitting waits for the pages to close before it stops
    /// waiting for them.
    pub close_pages_timeout_ms: u32,
    /// Who draws the window's frame: Axion itself (`custom`: no title bar, the window buttons
    /// sit in the toolbar, the window gets rounded corners) or the desktop (`system`: the usual
    /// title bar and frame; the escape hatch for compositors where `custom` misbehaves).
    pub decorations: WindowDecorations,
    /// With `decorations = "custom"`: the side of the toolbar the window buttons sit on.
    pub controls_side: ControlsSide,
    /// With `decorations = "custom"`: width (logical px) of the strip along the window's edges
    /// that resizes it when dragged (the corners count double).
    pub resize_border_px: f32,
    /// With `decorations = "custom"`: the flat colours of the window buttons (never glass).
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
            shutdown_timeout_ms: 6000,
            close_pages_timeout_ms: 2500,
            decorations: WindowDecorations::Custom,
            controls_side: ControlsSide::Left,
            resize_border_px: 6.0,
            light_close: Color::rgb(0xEB362F),
            light_minimize: Color::rgb(0xF9CA47),
            light_zoom: Color::rgb(0x5BC75A),
            light_unfocused: Color::rgb(0x9A9A9F),
            light_close_glyph: Color::rgb(0x6A100D),
            light_minimize_glyph: Color::rgb(0x705915),
            light_zoom_glyph: Color::rgb(0x368035),
            light_glyph: Color::rgb(0xFFFFFF),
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
}

impl Default for Sidebar {
    fn default() -> Self {
        Self { history_collapse_older: true, history_rows: 300 }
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
    /// How long the pointer must rest on a button before its tooltip appears (milliseconds).
    pub tooltip_delay_ms: u32,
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
    /// The first-run introduction's card is at most this wide (logical px); it shrinks with
    /// the window.
    pub onboarding_max_width: f32,
    /// ...and at most this high.
    pub onboarding_max_height: f32,
    /// How strongly the window behind the introduction is veiled with the theme's ground colour (0-1); the steps sit directly on it, with no panel of their own.
    pub onboarding_dim: f32,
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
            tooltip_delay_ms: 700,
            page_tooltip_max_chars: 300,
            page_tooltip_offset: 22.0,
            page_context_menu_label_chars: 14,
            page_context_menu_query_chars: 400,
            page_context_menu_share: true,
            copy_image_max_px: 8192,
            onboarding_max_width: 880.0,
            onboarding_max_height: 640.0,
            onboarding_dim: 0.84,
            skip_unchanged_frames: true,
            idle_frames_before_slowing: 30,
            idle_check_interval_ms: 50,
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
    /// While an update runs, its progress lines and bar refresh this often (ms).
    pub progress_interval_ms: u32,
    /// Also announce a found update with a desktop notification (freedesktop Notifications),
    /// besides the in-app toast and badge. Once per version.
    pub desktop_notification: bool,
    /// Send the desktop notification even while Axion's window has the focus (then the toast
    /// is enough, so off by default).
    pub desktop_notification_when_focused: bool,
    /// When the last check ran (Unix seconds; 0: never). Written by Axion.
    pub last_checked: u64,
    /// A version the user chose to skip: no automatic notice for it. Written by Axion.
    pub skipped_version: String,
    /// The version the toast already announced (once per version). Written by Axion.
    pub notified_version: String,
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
            progress_interval_ms: 250,
            desktop_notification: true,
            desktop_notification_when_focused: false,
            last_checked: 0,
            skipped_version: String::new(),
            notified_version: String::new(),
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

/// Short glass notifications ("Link copied").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Toast {
    /// How long a toast stays before it springs away (seconds).
    pub duration_seconds: f32,
    /// How long a toast with a button ("Axion 0.2.0 is available" – Update) stays (seconds).
    pub action_duration_seconds: f32,
    /// Gap kept between a toast and a popover, menu or sheet it would otherwise overlap (px).
    pub clearance: f32,
}

impl Default for Toast {
    fn default() -> Self {
        Self { duration_seconds: 2.0, action_duration_seconds: 8.0, clearance: 12.0 }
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
}

impl Default for Hardware {
    fn default() -> Self {
        Self {
            enabled: true,
            page_frames: PageFrames::Auto,
            gpu: GpuChoice::Auto,
            gpu_rasterization: true,
            partial_page_uploads: true,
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
}

impl Default for Shields {
    fn default() -> Self {
        Self {
            default_level: ShieldLevel::Standard,
            hide_ad_elements: true,
            block_popups: true,
            block_redirects: true,
            strip_tracking_parameters: true,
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
    pub connections: Vec<axion_net::Connection>,
    /// Connection for this account's tabs (`direct` or a connection id).
    pub default_connection: axion_net::Target,
    /// Connection for private tabs (`direct` or an id). Unset: same as the account's.
    pub private_connection: Option<axion_net::Target>,
    /// Per-site routes: they beat both defaults. `[[network.site_rules]]` with `host` (covers
    /// subdomains) and `connection`.
    pub site_rules: Vec<axion_net::SiteRule>,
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
    /// Tell the user in a toast when a connection comes up or goes down.
    pub notify_changes: bool,
    /// Keep the session route ("Use X for this session", from the address field's chip) across
    /// restarts. Off: it is a pure session setting and Axion starts with the normal routes.
    pub session_route_persist: bool,
    /// The session route: while set, every tab (private ones too) goes through this
    /// connection, whatever the defaults and site rules say; switching it off restores them.
    /// Only written to the file while `session_route_persist` is on, and ignored when loaded
    /// with it off.
    pub session_route: Option<axion_net::Target>,
}

impl Default for Network {
    fn default() -> Self {
        Self {
            connections: Vec::new(),
            default_connection: axion_net::Target::Direct,
            private_connection: None,
            site_rules: Vec::new(),
            kill_switch: true,
            leak_protection: true,
            disable_quic_when_routed: true,
            front_trust_own_processes: true,
            strict_dns: false,
            check_ip_url: String::new(),
            connect_timeout_secs: 10.0,
            health_check_secs: 10.0,
            max_relay_connections: 512,
            wireguard_handshake_timeout_secs: 20.0,
            background_priority: true,
            tor_worker_threads: 2,
            connect_at_start: true,
            show_chip: true,
            notify_changes: true,
            session_route_persist: false,
            session_route: None,
        }
    }
}

impl Network {
    /// The routing the settings describe, without the session route (what Settings and the
    /// per-site choices edit).
    pub fn routing(&self) -> axion_net::RoutingConfig {
        axion_net::RoutingConfig {
            connections: self.connections.clone(),
            default: self.default_connection.clone(),
            private: self.private_connection.clone(),
            site_rules: self.site_rules.clone(),
            kill_switch: self.kill_switch,
        }
    }

    /// The session route if it is usable: a connection that still exists.
    pub fn session_target(&self) -> Option<axion_net::Target> {
        match &self.session_route {
            Some(axion_net::Target::Connection(id)) if self.connection(id).is_some() => {
                self.session_route.clone()
            }
            _ => None,
        }
    }

    /// The routing in force: the settings' routing, or with a session route every tab (private
    /// ones too) through that connection and no per-site rules.
    pub fn effective_routing(&self) -> axion_net::RoutingConfig {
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

    pub fn connection(&self, id: &str) -> Option<&axion_net::Connection> {
        self.connections.iter().find(|c| c.id == id)
    }

    /// Names a connection for a route (`Direct` for none).
    pub fn target_name(&self, target: &axion_net::Target) -> String {
        match target {
            axion_net::Target::Direct => "Direct".to_owned(),
            axion_net::Target::Connection(id) => {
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
    /// Tabs playing audio are never frozen or unloaded.
    pub keep_media_awake: bool,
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
    /// How many closed tabs the tab search (and Reopen Closed Tab) remembers.
    pub closed_tabs_remembered: u32,
    /// How many history entries the tab search lists at most.
    pub tab_search_history_results: u32,
    /// Close tabs not looked at for this many days (0: never).
    pub close_after_days: u32,
    /// How often memory use is measured and the tab rules are applied.
    pub check_interval_seconds: f32,
    /// A press on a tab turns into dragging it (to reorder, or to move it between normal and
    /// private tabs) once the pointer moved this far (logical px); shorter moves are clicks.
    pub drag_threshold: f32,
    /// A tab that is closed shrinks and fades away while the tabs beside it slide into its place
    /// (tab bar, sidebar and tab overview). Off: tabs vanish at once. Reduce Motion and flat
    /// mode keep only a short fade.
    pub close_animation: bool,
    /// Closing tabs with the pointer in the tab bar: the remaining tabs keep their widths until
    /// the pointer leaves the bar, so the next close button stays under the pointer.
    #[serde(alias = "keep_widths_while_closing")]
    pub keep_width_while_closing: bool,
    /// Dragging a tab out of the window into another app drops its link there (a text field gets
    /// the address). Off (default): other apps get nothing to paste, so letting go outside Axion
    /// is free for `drag_out_new_window`.
    pub drag_out_links: bool,
    /// A tab dragged out of the window and dropped where nothing takes it (the desktop, an app
    /// without a matching drop target) opens in a new Axion window.
    pub drag_out_new_window: bool,
    /// A tab dragged out of the window travels with its state (address, title, back/forward
    /// history, scroll position, zoom, pinned, muted): dropped on another Axion window of the
    /// account it is adopted there, dropped elsewhere it opens in a new window with that state.
    /// The source tab goes only after the receiver acknowledged. Off: only the address travels.
    /// Not for private tabs. Works where the display server delivers drops (X11/XWayland).
    pub drag_handoff: bool,
    /// The hand-off carries the back/forward list (replayed in the receiving tab: the pages load
    /// once more, in the background, until the tab stands on the current one).
    pub drag_handoff_history: bool,
    /// At most this many history entries travel (the ones around the current page).
    pub drag_handoff_history_max: u32,
    /// A drop on another app waits this long (ms) for an Axion window to acknowledge; no answer
    /// means nobody adopted the tab and it stays where it is.
    pub drag_handoff_ack_ms: u32,
    /// The hand-off carries the cookies of the sites the tab visited (logins survive the move
    /// to a window with its own Chromium profile).
    pub drag_handoff_cookies: bool,
    /// At most this many cookies travel with a tab.
    pub drag_handoff_cookies_max: u32,
    /// Private tabs may be dragged out into a new private window (or onto another private
    /// window). The record, with the tab's cookies, is a file in the profile (owner only) that
    /// is removed as soon as the move is answered.
    pub drag_handoff_private: bool,
    /// A new window started for a dropped tab has this long (ms) to adopt it.
    pub drag_handoff_new_window_ack_ms: u32,
    /// A dragged tab counts as leaving the window once the pointer is this far outside it
    /// (logical px).
    pub drag_out_distance: f32,
    /// A tab dragged out of the window carries a small card of the page (a preview with the
    /// site icon and title) beside the pointer, as drag image.
    pub drag_out_image: bool,
    /// Width of that card (logical px).
    pub drag_out_image_width: f32,
    /// How opaque the card is (0 invisible .. 1 solid).
    pub drag_out_image_opacity: f32,
    /// Pages draw at most this many frames per second; 0 follows the display's refresh rate.
    pub max_frame_rate: u32,
    /// Following the display (`max_frame_rate = 0`), pages draw at most this many frames per
    /// second (0: as many as the display shows). Each page frame costs Chromium a frame of its
    /// own GPU work and Axion a copy: a busy chat-app-like page (DOM updates, WebGL, canvas,
    /// video) kept Chromium's processes at 0.75 CPU cores at 60, 1.3 at 120 and 1.55 at 240
    /// frames per second, for motion that hardly looks smoother.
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
            discard_after_minutes: 120.0,
            limit_memory: true,
            memory_budget_mb: 0,
            keep_media_awake: true,
            restore_session: true,
            open_links_in_background: true,
            middle_click_closes_tab: true,
            address_context_menu: true,
            new_tab_joins_group: true,
            group_chips_in_bar: true,
            show_audio_indicator: true,
            remember_site_mute: true,
            closed_tabs_remembered: 25,
            tab_search_history_results: 8,
            close_after_days: 0,
            check_interval_seconds: 5.0,
            drag_threshold: 6.0,
            close_animation: true,
            keep_width_while_closing: false,
            drag_out_links: false,
            drag_out_new_window: true,
            drag_handoff: true,
            drag_handoff_history: true,
            drag_handoff_history_max: 25,
            drag_handoff_ack_ms: 3000,
            drag_handoff_cookies: true,
            drag_handoff_cookies_max: 2000,
            drag_handoff_private: true,
            drag_handoff_new_window_ack_ms: 30_000,
            drag_out_distance: 12.0,
            drag_out_image: true,
            drag_out_image_width: 200.0,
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
    /// "youtube.com" — its subdomains (www., m., …) count too. Edit in Settings › Media.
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
    /// page's media session, else the page title), in a glass pill between the buttons.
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
    /// drips out of while the address bar is hidden.
    pub menu_overlay_top: f32,
    /// Decode video on the GPU (VA-API). Needs `hardware.enabled`; shown in Settings › Media and
    /// Settings › Hardware (applies after a restart).
    pub hardware_decoding: bool,
    /// Show what plays in the desktop's media controls and take the media keys (MPRIS).
    pub desktop_integration: bool,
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
    /// is shown as a floating Axion window above all others. Off: it opens as a tab.
    pub document_pip: bool,
    /// Size (logical px) of that window when the page asks for none.
    pub document_pip_width: f32,
    pub document_pip_height: f32,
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
    /// Playlist player and Picture in Picture (at rest; it grows while it is dragged).
    pub progress_thickness: f32,
    /// Height (logical px) of the area that grabs the progress bar: the track alone would be
    /// too thin to hit comfortably. At least 24.
    pub progress_hit_height: f32,
    /// Opacity (0-1) of a black veil over the whole picture of Picture in Picture while its
    /// controls show. 0 (the default): none. The controls keep their labels legible through
    /// their own glass tint instead, so the picture stays clean.
    pub controls_scrim: f32,
    /// Side of the cover picture shown for sound without a picture (fullscreen player,
    /// Picture in Picture), as a share (0.1-1) of the shorter side of the picture area.
    pub cover_size: f32,
    /// Side (logical px) of the artwork tile of the sidebar's Now Playing card.
    pub now_playing_artwork_size: f32,
    /// Gap (logical px) between the Now Playing card and the account button below it (and the
    /// account menu, which pushes the card up as it opens).
    pub now_playing_gap: f32,
    /// Fetch the artwork the page offers (media session artwork, poster, preview image) for the
    /// Now Playing card; otherwise (and for private tabs) it shows the site's icon.
    pub now_playing_artwork: bool,
    /// Scroll a title that is too long for the Now Playing card (otherwise it is cut off).
    pub now_playing_marquee: bool,
    /// Scroll speed of that title (logical px per second).
    pub now_playing_marquee_speed: f32,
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
            desktop_integration: true,
            pip_lock_aspect: true,
            pip_aspect_settle_seconds: None,
            pip_aspect_live_seconds: None,
            pip_resize_idle_seconds: 0.5,
            pip_default_width: 480.0,
            page_pip: true,
            document_pip: true,
            document_pip_width: 420.0,
            document_pip_height: 300.0,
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
            now_playing_artwork: true,
            now_playing_marquee: true,
            now_playing_marquee_speed: 28.0,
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
}

/// The colours of Reader view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReaderTheme {
    /// Light or dark with Axion's own theme.
    #[default]
    Auto,
    Light,
    Sepia,
    Dark,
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
            max_font_size: 36.0,
            font_step: 2.0,
            min_width: 480.0,
            max_width: 1000.0,
            width_step: 80.0,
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
    /// The offer opens by itself once such a page has loaded (otherwise only the Translate
    /// button appears in the address field).
    pub prompt: bool,
    /// The offer opens by itself at most once per page load (per tab and navigation), and
    /// closing it is final for that page: a repeated language report (dynamic page changes)
    /// or other popovers closing never bring it back. Off: it may open again whenever the
    /// page reports its language anew.
    pub offer_once_per_page: bool,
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
            prompt: true,
            offer_once_per_page: true,
            target_language: String::new(),
            backend: TranslationBackend::Local,
            endpoint_url: String::new(),
            endpoint_api_key: String::new(),
            never_sites: Vec::new(),
            known_languages: Vec::new(),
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
            resolve_settle_seconds: 6.0,
            resolve_click_seconds: 2.0,
            sniff_limit: 40,
            autoplay_on_open: true,
            continue_on_top: true,
            autoadvance: true,
            sort: PlaylistSort::Newest,
            volume: 1.0,
            muted: false,
        }
    }
}

/// Flat mode: the gap around the toolbar's rows (logical px), at most.
pub const FLAT_MARGIN: f32 = 8.0;

impl Config {
    /// The layout as used: in flat mode the chrome is one conventional toolbar surface with the
    /// page filling the area under (and beside) it: small margins, no page margin, square page.
    /// Liquid mode uses `layout` as configured.
    pub fn effective_layout(&self) -> Layout {
        let mut layout = self.layout.clone();
        if self.glass.is_flat() {
            layout.margin = layout.margin.min(FLAT_MARGIN);
            layout.page_margin = 0.0;
            layout.page_corner_radius = 0.0;
        }
        layout
    }

    /// The full default configuration as TOML, for documentation and the settings UI.
    pub fn default_toml() -> String {
        toml::to_string_pretty(&Self::default()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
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
        assert_eq!(a.tint_mode, TintMode::Neutral);
        assert!(!a.tint_from_page && !a.adapt_to_page);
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

    /// The glass tints (flat cards, Reduce Transparency, lens highlights) and the chrome greys
    /// are neutral: no channel strays from another by more than the 2/255 of Apple's own
    /// `#F9F9FB` / `#2C2C2E`, so nothing tints the glass warm or brown. The kit's tone mapping
    /// in `axion-liquid` is scalar greys only (tested there); the accent is never mixed in.
    #[test]
    fn default_glass_tints_are_neutral() {
        let spread = |c: Color| {
            let [r, g, b, _] = c.to_f32();
            r.max(g).max(b) - r.min(g).min(b)
        };
        let c = Config::default();
        // Glass tints: Apple's own `#F9F9FB` / `#2C2C2E`, within 2/255 of grey.
        for tint in [
            Color::rgb(LIGHT_GLASS_TINT),
            Color::rgb(DARK_GLASS_TINT),
            c.colors.light.surface,
            c.colors.dark.surface,
        ] {
            assert!(spread(tint) <= 3.0 / 255.0, "{tint:?} is not neutral");
        }
        // The system greys of the chrome lean a touch cool (`#F2F2F7`), never warm.
        for ground in [Color::rgb(LIGHT_GROUND), Color::rgb(DARK_GROUND), Color::rgb(DARK_TERTIARY)] {
            assert!(spread(ground) <= 6.0 / 255.0, "{ground:?} is not neutral");
        }
        // Warm means red above blue: never, by more than rounding.
        for tint in [Color::rgb(LIGHT_GLASS_TINT), Color::rgb(DARK_GLASS_TINT)] {
            let [r, _, b, _] = tint.to_f32();
            assert!(r <= b + 0.5 / 255.0, "{tint:?} leans warm");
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
    fn top_sites_defaults_and_old_pages_key() {
        let d = Config::default().home;
        assert_eq!((d.top_sites_count, d.top_sites_window_days), (5, 90));
        let c: Config = toml::from_str("[home]\ntop_sites_pages = 3").unwrap();
        assert_eq!(c.home.top_sites_count, 5);
        assert!(!toml::to_string(&c).unwrap().contains("top_sites_pages"));
    }

    #[test]
    fn old_background_toggle_still_loads() {
        let c: Config = toml::from_str("[home]\nshow_background_image = true").unwrap();
        assert!(c.home.legacy_background_shown());
        assert!(c.home.background.is_empty());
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
            [glass]
            squash = 0.0
            "##,
        )
        .unwrap();
        assert_eq!(c.appearance.accent, Color::rgb(0xE2457A));
        assert_eq!(c.appearance.font_family, "Inter");
        assert_eq!(c.glass.squash, 0.0);
        assert_eq!(c.glass.material, GlassMaterial::default());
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
mod glass_style_tests {
    use super::*;

    #[test]
    fn liquid_is_the_default_and_the_key_round_trips() {
        assert_eq!(Config::default().glass.style, GlassStyle::Liquid);
        assert!(!Config::default().glass.is_flat());
        let mut c = Config::default();
        c.glass.style = GlassStyle::Flat;
        let text = toml::to_string(&c).unwrap();
        assert!(text.contains("style = \"flat\""), "{text}");
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(back.glass.style, GlassStyle::Flat);
        let c: Config = toml::from_str("[glass]\nstyle = \"liquid\"").unwrap();
        assert_eq!(c.glass.style, GlassStyle::Liquid);
        assert!(toml::from_str::<Config>("[glass]\nstyle = \"jelly\"").is_err());
    }

    #[test]
    fn a_sheet_turns_solid_under_a_popup_by_default_and_the_key_round_trips() {
        let glass = Glass::default();
        assert_eq!(glass.sheet_under_popup, SheetUnderPopup::Keep);
        assert_eq!(glass.sheet_cover_ms, 150.0);
        for (text, want) in [
            ("dim", SheetUnderPopup::Dim),
            ("solid", SheetUnderPopup::Solid),
            ("keep", SheetUnderPopup::Keep),
        ] {
            let c: Config = toml::from_str(&format!("[glass]\nsheet_under_popup = \"{text}\"")).unwrap();
            assert_eq!(c.glass.sheet_under_popup, want);
            assert!(toml::to_string(&c).unwrap().contains(&format!("sheet_under_popup = \"{text}\"")));
        }
        assert!(toml::from_str::<Config>("[glass]\nsheet_under_popup = \"frosted\"").is_err());
    }

    #[test]
    fn flat_mode_switches_off_merging_squash_bridges_and_bounce() {
        let mut glass = Glass::default();
        assert_eq!(glass.group_fillet(), glass.group_fillet);
        assert_eq!(glass.squash(), glass.squash);
        assert_eq!(glass.bridge_fillet(), glass.bridge_fillet);
        assert_eq!(glass.damping(0.6), 0.6, "liquid keeps its bounce");
        glass.style = GlassStyle::Flat;
        assert_eq!(glass.group_fillet(), 0.0);
        assert_eq!(glass.squash(), 0.0);
        assert_eq!(glass.bridge_fillet(), 0.0);
        assert_eq!(glass.damping(0.6), FLAT_DAMPING);
        assert_eq!(glass.damping(1.4), 1.4, "already over-damped springs stay as they are");
    }

    #[test]
    fn flat_mode_lays_the_chrome_out_as_one_toolbar_with_a_full_bleed_page() {
        let mut c = Config::default();
        assert_eq!(c.effective_layout(), c.layout, "liquid uses the layout as configured");
        c.glass.style = GlassStyle::Flat;
        let l = c.effective_layout();
        assert!(l.margin <= FLAT_MARGIN);
        assert_eq!((l.page_margin, l.page_corner_radius), (0.0, 0.0));
        assert_eq!(l.sidebar_width, c.layout.sidebar_width, "everything else is as configured");
    }

    #[test]
    fn drag_stretch_is_off_in_flat_mode_but_kept_under_reduce_motion() {
        let mut glass = Glass::default();
        assert_eq!(glass.drag_stretch_max(), glass.drag_stretch_max);
        assert_eq!(glass.drag_stretch_max, 0.22, "up to x1.6 of the rest size with the held swell");
        assert_eq!(glass.drag_range_min(), 24.0);
        glass.reduce_motion = true;
        assert_eq!(glass.drag_stretch_max(), glass.drag_stretch_max, "dragging still stretches");
        glass.reduce_motion = false;
        glass.style = GlassStyle::Flat;
        assert_eq!(glass.drag_stretch_max(), 0.0);
        assert_eq!(Glass::default().rubber_band_c(), 0.55, "Apple's UIScrollView constant");
    }

    #[test]
    fn reduce_motion_also_stops_the_squash() {
        let glass = Glass { reduce_motion: true, ..Glass::default() };
        assert_eq!(glass.squash(), 0.0);
    }
}

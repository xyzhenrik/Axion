//! Shields for the Apple apps: the filter lists as WebKit content blocker rule lists, the
//! matcher the apps count blocked requests with, per-site levels and the lifetime counters.
//!
//! The app (Swift) downloads the filter lists with URLSession into the files
//! [`ShieldsEngine::lists_to_download`] names, asks [`ShieldsEngine::prepare`] for the rule lists
//! (compiled by `WKContentRuleListStore`, named by content hash) and attaches them per site
//! level. WebKit tells the app nothing about what a content blocker blocked, so the page reports
//! the requests that failed and [`ShieldsEngine::classify_blocked`] keeps those the lists would
//! have blocked. See `axion_shields::webkit` for what the static export can and cannot express.
//!
//! Levels and counters live where the desktop browser keeps them (the profile database: site
//! setting `shields`, meta `shields.blocked_total`), so one profile reads the same on every
//! platform.

use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use axion_config::ShieldLevel;
use axion_shields::webkit::{self, ExportSettings, Family};
use axion_shields::{Level, Navigation, ResourceKind, Settings, Shields};

use crate::{FfiError, Profile, lock};

/// How many classes (and ids) one generic-hiding query looks at.
pub const MAX_CLASS_ID_QUERY: usize = 5_000;

/// The per-site setting key and the counter's meta key (the desktop's).
const SITE_KEY: &str = "shields";
const TOTAL_KEY: &str = "shields.blocked_total";

/// Brave-style estimates (the desktop start page's): an average blocked ad or tracker request
/// would have downloaded this much ...
pub const BYTES_PER_BLOCKED_REQUEST: u64 = 50 * 1024;
/// ... and cost this much time (seconds).
pub const SECONDS_PER_BLOCKED_REQUEST: f64 = 0.05;

/// How hard Shields blocks on a site.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ShieldsLevel {
    Off,
    Standard,
    Aggressive,
}

impl From<Level> for ShieldsLevel {
    fn from(l: Level) -> Self {
        match l {
            Level::Off => Self::Off,
            Level::Standard => Self::Standard,
            Level::Aggressive => Self::Aggressive,
        }
    }
}

impl From<ShieldsLevel> for Level {
    fn from(l: ShieldsLevel) -> Self {
        match l {
            ShieldsLevel::Off => Self::Off,
            ShieldsLevel::Standard => Self::Standard,
            ShieldsLevel::Aggressive => Self::Aggressive,
        }
    }
}

fn level_name(level: Level) -> &'static str {
    match level {
        Level::Off => "off",
        Level::Standard => "standard",
        Level::Aggressive => "aggressive",
    }
}

fn parse_level(name: &str) -> Option<Level> {
    [Level::Off, Level::Standard, Level::Aggressive].into_iter().find(|l| level_name(*l) == name)
}

fn level_of(level: ShieldLevel) -> Level {
    match level {
        ShieldLevel::Off => Level::Off,
        ShieldLevel::Standard => Level::Standard,
        ShieldLevel::Aggressive => Level::Aggressive,
    }
}

/// The `shields.*` settings the app needs.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ShieldsConfigRecord {
    pub default_level: ShieldsLevel,
    pub hide_ad_elements: bool,
    pub block_popups: bool,
    pub block_redirects: bool,
    pub strip_tracking_parameters: bool,
    /// `shields.debounce_redirects`.
    pub debounce_redirects: bool,
    pub block_third_party_cookies: bool,
    pub lists: Vec<String>,
    pub update_interval_hours: f32,
    /// How many blocked hosts a page keeps for the panel's list.
    pub page_list_max: u32,
    /// `home.show_stats`.
    pub show_stats: bool,
    /// `security.https_mode`: whether top-level `http://` navigations go to `https://` first.
    pub https_mode: HttpsModeRecord,
    /// `security.https_fallback_s`: how long `https://` may take before `http://` is tried.
    pub https_fallback_s: u32,
    /// `security.https_fallback_minutes`: a site that fell back stays on `http://` this long.
    pub https_fallback_minutes: u32,
}

/// HTTPS-first (`security.https_mode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum HttpsModeRecord {
    /// `http://` addresses load as they are.
    Off,
    /// `https://` first; `http://` when the site has none.
    First,
    /// `https://` only: no fallback.
    Only,
}

impl From<axion_config::HttpsMode> for HttpsModeRecord {
    fn from(m: axion_config::HttpsMode) -> Self {
        match m {
            axion_config::HttpsMode::Off => Self::Off,
            axion_config::HttpsMode::First => Self::First,
            axion_config::HttpsMode::Only => Self::Only,
        }
    }
}

/// What the cosmetic filters say about one frame (see `axion_shields::cosmetic`).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FrameResourcesRecord {
    /// CSS selectors to hide.
    pub hide_selectors: Vec<String>,
    /// JSON-encoded procedural filters (`{"selector": [{"type", "arg"}], "action"?}`).
    pub procedural_actions: Vec<String>,
    /// Selectors generic hiding must not hide: pass them to `generic_selectors`.
    pub exceptions: Vec<String>,
    /// Scriptlets for the page's own world, in their wrapper (empty: none).
    pub injected_script: String,
    /// Generic hiding is off for this frame.
    pub generichide: bool,
}

/// A filter list the app should download: write the text to `path`.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ListDownloadRecord {
    pub url: String,
    pub path: String,
}

/// Which part of the protection a rule list is (`net`, `net-first-party`, `cosmetic`, `cookies`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum RuleFamily {
    /// Third-party ad and tracker rules (Standard and Aggressive).
    Network,
    /// First-party counterparts, on top of `Network` for Aggressive.
    NetworkFirstParty,
    /// Ad placeholders hidden (`shields.hide_ad_elements`).
    Cosmetic,
    /// Third-party cookies blocked (`shields.block_third_party_cookies`).
    Cookies,
    /// `http://` subresources of `https://` pages upgraded (always attached).
    MixedContent,
}

impl From<Family> for RuleFamily {
    fn from(f: Family) -> Self {
        match f {
            Family::Network => Self::Network,
            Family::NetworkFirstParty => Self::NetworkFirstParty,
            Family::Cosmetic => Self::Cosmetic,
            Family::Cookies => Self::Cookies,
            Family::MixedContent => Self::MixedContent,
        }
    }
}

/// One content blocker rule list: its JSON is at `path`, its name contains a hash of the content.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct RuleListRecord {
    pub identifier: String,
    pub family: RuleFamily,
    pub rule_count: u32,
    pub path: String,
}

/// A request the page saw fail. `kind` is the filter-list type: `script`, `image`, `stylesheet`,
/// `subdocument`, `font`, `media`, `object`, `xmlhttprequest`, `ping`, `websocket`, `other`.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ReportedRequest {
    pub url: String,
    pub kind: String,
}

/// A failed request that Shields is the reason for.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct BlockedRequest {
    pub url: String,
    /// Its host, lower case.
    pub host: String,
}

/// The lifetime numbers of the start page's privacy summary.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct ShieldsTotals {
    pub blocked: u64,
    /// Estimated: `blocked` times [`BYTES_PER_BLOCKED_REQUEST`].
    pub bytes_saved: u64,
    /// Estimated: `blocked` times [`SECONDS_PER_BLOCKED_REQUEST`].
    pub seconds_saved: f64,
}

/// A site with its own level.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SiteLevelRecord {
    pub host: String,
    pub level: ShieldsLevel,
}

/// Shields of one profile.
#[derive(uniffi::Object)]
pub struct ShieldsEngine {
    profile: Arc<Profile>,
    /// `<profile>/shields`, the desktop's directory (`lists/` has the same layout).
    dir: PathBuf,
    shields: RwLock<Arc<Shields>>,
}

fn settings_of(config: &axion_config::Config) -> Settings {
    let s = &config.shields;
    Settings {
        default_level: level_of(s.default_level),
        hide_ad_elements: s.hide_ad_elements,
        block_popups: s.block_popups,
        block_redirects: s.block_redirects,
        strip_tracking_parameters: s.strip_tracking_parameters,
        debounce_redirects: s.debounce_redirects,
        block_third_party_cookies: s.block_third_party_cookies,
        sign_in_hosts: s.sign_in_hosts.clone(),
        lists: s.lists.clone(),
        update_interval: Duration::from_secs_f32(s.update_interval_hours.max(1.0) * 3600.0),
        resources_url: String::new(),
    }
}

#[uniffi::export]
impl ShieldsEngine {
    /// Shields of `profile`. Cheap: nothing is read from the lists until [`Self::prepare`].
    #[uniffi::constructor]
    pub fn new(profile: Arc<Profile>) -> Arc<Self> {
        let dir = profile.profile_dir.join("shields");
        let settings = settings_of(&lock(&profile.config));
        let engine =
            Arc::new(Self { shields: RwLock::new(Shields::without_lists(&dir, settings)), profile, dir });
        engine.load_levels();
        engine
    }

    /// The `shields.*` settings (as of the last [`Self::reload_config`]).
    pub fn config(&self) -> ShieldsConfigRecord {
        let config = lock(&self.profile.config);
        let s = &config.shields;
        ShieldsConfigRecord {
            default_level: s.default_level.into_ffi(),
            hide_ad_elements: s.hide_ad_elements,
            block_popups: s.block_popups,
            block_redirects: s.block_redirects,
            strip_tracking_parameters: s.strip_tracking_parameters,
            debounce_redirects: s.debounce_redirects,
            block_third_party_cookies: s.block_third_party_cookies,
            lists: s.lists.clone(),
            update_interval_hours: s.update_interval_hours,
            page_list_max: s.page_list_max,
            show_stats: config.home.show_stats,
            https_mode: config.security.https_mode.into(),
            https_fallback_s: config.security.https_fallback_s,
            https_fallback_minutes: config.security.https_fallback_minutes,
        }
    }

    /// Reads `config.toml` again and applies the `shields.*` settings to the matcher.
    pub fn reload_config(&self) -> Result<(), FfiError> {
        self.profile.reload_config()?;
        let settings = settings_of(&lock(&self.profile.config));
        // The Arc is shared with matchers in use: `set_settings` takes `&Arc<Self>`.
        self.current().set_settings(settings);
        Ok(())
    }

    /// The files to download now: the filter lists, and the extra scriptlet and redirect
    /// resources (`shields.resources_url`), that are missing or older than
    /// `shields.update_interval_hours`, or all of them with `force`. The app writes each
    /// downloaded text to its `path` (atomically, e.g. through a temp file) and calls
    /// [`Self::prepare`].
    pub fn lists_to_download(&self, force: bool) -> Vec<ListDownloadRecord> {
        let (urls, resources_url, hours) = {
            let config = lock(&self.profile.config);
            (
                config.shields.lists.clone(),
                config.shields.resources_url.clone(),
                config.shields.update_interval_hours,
            )
        };
        let max_age = Duration::from_secs_f32(hours.max(1.0) * 3600.0);
        webkit::lists_to_download(&self.dir, &urls, max_age, force)
            .into_iter()
            .chain(webkit::resources_to_download(&self.dir, &resources_url, max_age, force))
            .map(|(url, path)| ListDownloadRecord { url, path: path.to_string_lossy().into_owned() })
            .collect()
    }

    /// The raw text of every configured list is in the cache (the lists were downloaded at
    /// least once).
    pub fn has_lists(&self) -> bool {
        let urls = lock(&self.profile.config).shields.lists.clone();
        urls.iter().any(|url| webkit::list_path(&self.dir, url).is_file())
    }

    /// Converts the cached lists (unless that was done for these texts) and builds the matcher.
    /// Slow the first time and after a list changed: call it off the main thread. Returns the rule
    /// lists to compile and attach.
    pub fn prepare(&self) -> Result<Vec<RuleListRecord>, FfiError> {
        let (settings, export) = {
            let config = lock(&self.profile.config);
            let export = ExportSettings {
                block_third_party_cookies: config.shields.block_third_party_cookies,
                sign_in_hosts: config.shields.sign_in_hosts.clone(),
                ..ExportSettings::default()
            };
            (settings_of(&config), export)
        };
        let lists = webkit::build_rule_lists(&self.dir, &settings.lists, &export)
            .map_err(|e| FfiError::InvalidInput { message: e.to_string() })?;
        let matcher = Shields::from_cached_lists(&self.dir, settings);
        let levels = self.stored_levels();
        matcher.set_site_levels(levels);
        *self.shields.write().unwrap_or_else(std::sync::PoisonError::into_inner) = matcher;
        Ok(lists
            .into_iter()
            .map(|l| RuleListRecord {
                identifier: l.identifier,
                family: l.family.into(),
                rule_count: u32::try_from(l.rule_count).unwrap_or(u32::MAX),
                path: l.path.to_string_lossy().into_owned(),
            })
            .collect())
    }

    /// The site key of an address (its host without `www.`), `None` for pages without a host.
    pub fn site_key(&self, url: String) -> Option<String> {
        axion_shields::site::host(&url)
    }

    /// The level on the page's site (its own, else `shields.default_level`).
    pub fn level(&self, page_url: String) -> ShieldsLevel {
        self.current().level(&page_url).into()
    }

    /// The site's own level, `None` when it follows the default.
    pub fn own_level(&self, page_url: String) -> Option<ShieldsLevel> {
        let host = axion_shields::site::host(&page_url)?;
        self.current().site_level(&host).map(Into::into)
    }

    /// Gives the page's site its own level (`None`: back to the default). A level equal to the
    /// default is not stored, so changing the default still reaches the site.
    pub fn set_level(&self, page_url: String, level: Option<ShieldsLevel>) -> Result<(), FfiError> {
        let Some(host) = axion_shields::site::host(&page_url) else { return Ok(()) };
        let default = level_of(lock(&self.profile.config).shields.default_level);
        let own = level.map(Level::from).filter(|l| *l != default);
        self.current().set_site_level(&host, own);
        lock(&self.profile.store).set_site_setting(&host, SITE_KEY, own.map(level_name))?;
        Ok(())
    }

    /// Every site with its own level.
    pub fn site_levels(&self) -> Vec<SiteLevelRecord> {
        let mut out: Vec<SiteLevelRecord> = self
            .stored_levels()
            .into_iter()
            .map(|(host, level)| SiteLevelRecord { host, level: level.into() })
            .collect();
        out.sort_by(|a, b| a.host.cmp(&b.host));
        out
    }

    /// `url` without click-tracking parameters, `None` when there is nothing to remove or the
    /// page's level or `shields.strip_tracking_parameters` says to leave it. `page_url` is the
    /// page whose site decides the level (the address itself for a typed or opened link).
    pub fn strip_tracking(&self, url: String, page_url: String) -> Option<String> {
        match self.current().check_request(&url, &page_url, ResourceKind::Document) {
            axion_shields::Verdict::Rewrite(to) => Some(to),
            _ => None,
        }
    }

    /// Whether a top-level navigation may happen (ad redirects without a click are refused).
    pub fn allow_navigation(
        &self,
        from: String,
        to: String,
        user_gesture: bool,
        server_redirect: bool,
        browser_initiated: bool,
    ) -> bool {
        self.current().allow_navigation(&Navigation {
            from: &from,
            to: &to,
            user_gesture,
            server_redirect,
            browser_initiated,
        })
    }

    /// Whether a page may open a new tab or window.
    pub fn allow_popup(
        &self,
        opener_url: String,
        opener_frame: Option<String>,
        url: String,
        user_gesture: bool,
    ) -> bool {
        self.current().allow_popup(&opener_url, opener_frame.as_deref(), &url, user_gesture)
    }

    /// Whether Shields would block this request on this page.
    pub fn would_block(&self, url: String, page_url: String, kind: String) -> bool {
        self.current().would_block(&url, &page_url, ResourceKind::from_name(&kind))
    }

    /// Whether Shields would block a request of the frame at `frame_url` (which decides what
    /// is third-party) of the tab showing `page_url` (whose site decides the level): what the
    /// page's request-blocking script asks before `fetch`, `XMLHttpRequest` and the like.
    pub fn would_block_in_frame(
        &self,
        url: String,
        frame_url: String,
        page_url: String,
        kind: String,
    ) -> bool {
        self.current().would_block_from(&url, &frame_url, &page_url, ResourceKind::from_name(&kind))
    }

    /// Of the requests a frame saw fail or load, those Shields is the reason for (the lists
    /// would block them at the page's level). Each address once. `frame_url` is the frame that
    /// made the requests (`None`: the page itself).
    pub fn classify_blocked(
        &self,
        page_url: String,
        frame_url: Option<String>,
        requests: Vec<ReportedRequest>,
    ) -> Vec<BlockedRequest> {
        let shields = self.current();
        let frame = frame_url.unwrap_or_default();
        let mut seen = std::collections::HashSet::new();
        requests
            .into_iter()
            .filter(|r| seen.insert(r.url.clone()))
            .filter(|r| shields.would_block_from(&r.url, &frame, &page_url, ResourceKind::from_name(&r.kind)))
            .map(|r| {
                let host = axion_shields::site::raw_host(&r.url).unwrap_or_default();
                BlockedRequest { url: r.url, host }
            })
            .collect()
    }

    /// The cosmetic resources of the frame at `frame_url` of the tab showing `page_url`: what to
    /// hide, procedural filters, scriptlets. `None` when Shields or `shields.hide_ad_elements`
    /// is off for the page.
    pub fn frame_resources(&self, frame_url: String, page_url: String) -> Option<FrameResourcesRecord> {
        let found = self.current().frame_resources(&frame_url, &page_url)?;
        Some(FrameResourcesRecord {
            hide_selectors: found.hide_selectors,
            procedural_actions: found.procedural_actions,
            exceptions: found.exceptions,
            injected_script: found.injected_script,
            generichide: found.generichide,
        })
    }

    /// The generic hide selectors for the classes and ids a page uses (lazy generic hiding),
    /// minus the frame's `exceptions`. At most [`MAX_CLASS_ID_QUERY`] of each are looked at.
    pub fn generic_selectors(
        &self,
        page_url: String,
        classes: Vec<String>,
        ids: Vec<String>,
        exceptions: Vec<String>,
    ) -> Vec<String> {
        let cap = |v: Vec<String>| v.into_iter().take(MAX_CLASS_ID_QUERY).collect::<Vec<_>>();
        self.current().generic_selectors(&page_url, &cap(classes), &cap(ids), &exceptions)
    }

    /// The address a tracking redirector (`l.facebook.com/l.php?u=...`) points at, `None` when
    /// `url` is none, the site does not change, or `shields.debounce_redirects` or the page's
    /// level says to leave it. `page_url` is the page the link is on (empty: `url` itself).
    pub fn debounce(&self, url: String, page_url: String) -> Option<String> {
        self.current().debounce(&url, &page_url)
    }

    /// The `https://` address HTTPS-first tries for an `http://` address, `None` when
    /// `security.https_mode` is off, or for local hosts, ports and other schemes.
    pub fn upgrade_https(&self, url: String) -> Option<String> {
        let mode = lock(&self.profile.config).security.https_mode;
        (mode != axion_config::HttpsMode::Off).then(|| axion_shields::site::https_upgrade(&url)).flatten()
    }

    /// The site (registrable domain, eTLD+1) of an address, `None` for addresses without a
    /// host (`about:blank`, `data:`).
    pub fn registrable_domain(&self, url: String) -> Option<String> {
        axion_shields::site::site(&url)
    }

    /// Adds `count` blocked requests to the lifetime counter and returns the new totals.
    pub fn record_blocked(&self, count: u64) -> Result<ShieldsTotals, FfiError> {
        let store = lock(&self.profile.store);
        let total = stored_total(&store)?.saturating_add(count);
        if count > 0 {
            store.set_meta(TOTAL_KEY, Some(&total.to_string()))?;
        }
        Ok(totals_of(total))
    }

    /// The lifetime numbers (the start page's privacy summary).
    pub fn totals(&self) -> Result<ShieldsTotals, FfiError> {
        Ok(totals_of(stored_total(&lock(&self.profile.store))?))
    }
}

impl ShieldsEngine {
    fn current(&self) -> Arc<Shields> {
        Arc::clone(&self.shields.read().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    fn stored_levels(&self) -> Vec<(String, Level)> {
        // A failed read gives no levels (levels are written per site, so nothing stored is lost).
        let rows = lock(&self.profile.store).site_settings(SITE_KEY).unwrap_or_default();
        rows.into_iter().filter_map(|(h, v)| Some((h, parse_level(&v)?))).collect()
    }

    fn load_levels(&self) {
        self.current().set_site_levels(self.stored_levels());
    }
}

fn stored_total(store: &axion_store::Store) -> Result<u64, FfiError> {
    Ok(store.meta(TOTAL_KEY)?.and_then(|v| v.parse().ok()).unwrap_or(0))
}

fn totals_of(blocked: u64) -> ShieldsTotals {
    ShieldsTotals {
        blocked,
        bytes_saved: blocked.saturating_mul(BYTES_PER_BLOCKED_REQUEST),
        #[allow(clippy::cast_precision_loss)] // an estimate in seconds
        seconds_saved: blocked as f64 * SECONDS_PER_BLOCKED_REQUEST,
    }
}

trait IntoFfi {
    fn into_ffi(self) -> ShieldsLevel;
}

impl IntoFfi for ShieldLevel {
    fn into_ffi(self) -> ShieldsLevel {
        level_of(self).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{profile, temp};

    /// A profile with one cached list, as the app leaves it after a download.
    fn engine_with_list(list: &str) -> (Arc<ShieldsEngine>, PathBuf) {
        let dir = temp();
        let p = profile(&dir);
        let engine = ShieldsEngine::new(p);
        let url = engine.config().lists[0].clone();
        let path = webkit::list_path(&dir.join("shields"), &url);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("lists dir");
        std::fs::write(path, list).expect("write list");
        (engine, dir)
    }

    #[test]
    fn lists_are_downloaded_into_the_desktops_cache_layout() {
        let dir = temp();
        let engine = ShieldsEngine::new(profile(&dir));
        assert!(!engine.has_lists());
        let due = engine.lists_to_download(false);
        assert_eq!(due.len(), engine.config().lists.len() + 1, "the lists and the resources");
        assert!(due[0].path.contains("shields"));
    }

    #[test]
    fn prepare_exports_rule_lists_and_counts_what_they_block() {
        let (engine, _dir) = engine_with_list("||ads.example^\n##.ad\n");
        let lists = engine.prepare().expect("prepare");
        assert!(lists.iter().any(|l| l.family == RuleFamily::Network));
        assert!(lists.iter().any(|l| l.family == RuleFamily::Cosmetic));
        assert!(lists.iter().any(|l| l.family == RuleFamily::Cookies));
        let page = "https://news.site/a".to_owned();
        let reported = vec![
            ReportedRequest { url: "https://ads.example/x.js".into(), kind: "script".into() },
            ReportedRequest { url: "https://ads.example/x.js".into(), kind: "script".into() },
            ReportedRequest { url: "https://news.site/y.js".into(), kind: "script".into() },
            ReportedRequest { url: "https://fine.example/z.png".into(), kind: "image".into() },
        ];
        let blocked = engine.classify_blocked(page.clone(), None, reported.clone());
        assert_eq!(
            blocked,
            vec![BlockedRequest { url: "https://ads.example/x.js".into(), host: "ads.example".into() }]
        );
        engine.set_level(page.clone(), Some(ShieldsLevel::Off)).expect("level");
        assert!(
            engine.classify_blocked(page, None, reported).is_empty(),
            "nothing is Shields' doing when it is off"
        );
    }

    #[test]
    fn site_levels_persist_and_equal_to_default_is_not_stored() {
        let dir = temp();
        let engine = ShieldsEngine::new(profile(&dir));
        let page = "https://www.news.site/a".to_owned();
        assert_eq!(engine.level(page.clone()), ShieldsLevel::Standard);
        engine.set_level(page.clone(), Some(ShieldsLevel::Aggressive)).expect("level");
        engine.set_level("https://off.example/".into(), Some(ShieldsLevel::Off)).expect("level");
        engine.set_level("https://same.example/".into(), Some(ShieldsLevel::Standard)).expect("level");
        assert_eq!(engine.own_level(page.clone()), Some(ShieldsLevel::Aggressive));
        assert_eq!(engine.own_level("https://same.example/".into()), None);
        assert_eq!(engine.site_levels().len(), 2);
        // A new engine over the same profile reads them back.
        let again = ShieldsEngine::new(profile(&dir));
        assert_eq!(again.level("https://news.site/b".into()), ShieldsLevel::Aggressive);
        again.set_level(page.clone(), None).expect("level");
        assert_eq!(again.own_level(page), None);
    }

    #[test]
    fn frame_requests_cosmetics_and_urls_go_through_the_engine() {
        let (engine, _dir) = engine_with_list(
            "||ads.example^\nnews.site##.ad-slot\n##.banner-ad\nnews.site##+js(set-constant, adsOn, false)\n",
        );
        engine.prepare().expect("prepare");
        let page = "https://news.site/a".to_owned();
        // The frame decides what is third-party.
        assert!(engine.would_block_in_frame(
            "https://ads.example/x.js".into(),
            page.clone(),
            page.clone(),
            "xmlhttprequest".into()
        ));
        assert!(!engine.would_block_in_frame(
            "https://ads.example/x.js".into(),
            "https://ads.example/f".into(),
            page.clone(),
            "script".into()
        ));
        let found = engine.frame_resources(page.clone(), page.clone()).expect("on");
        assert!(found.hide_selectors.contains(&".ad-slot".to_owned()));
        assert!(found.injected_script.contains("adsOn"));
        let generic = engine.generic_selectors(
            page.clone(),
            vec!["banner-ad".into(), "x".into()],
            Vec::new(),
            found.exceptions,
        );
        assert_eq!(generic, vec![".banner-ad".to_owned()]);
        engine.set_level(page.clone(), Some(ShieldsLevel::Off)).expect("level");
        assert_eq!(engine.frame_resources(page.clone(), page.clone()), None);
        assert!(engine.generic_selectors(page, vec!["banner-ad".into()], Vec::new(), Vec::new()).is_empty());
        // Debouncing, HTTPS-first and sites.
        let fb = "https://l.facebook.com/l.php?u=https%3A%2F%2Fnews.example%2Fa".to_owned();
        assert_eq!(engine.debounce(fb.clone(), String::new()).as_deref(), Some("https://news.example/a"));
        engine.set_level(fb.clone(), Some(ShieldsLevel::Off)).expect("level");
        assert_eq!(engine.debounce(fb.clone(), String::new()), None);
        assert_eq!(
            engine.debounce(fb, "https://other.org/".into()).as_deref(),
            Some("https://news.example/a")
        );
        assert_eq!(
            engine.upgrade_https("http://news.example/a".into()).as_deref(),
            Some("https://news.example/a")
        );
        assert_eq!(engine.upgrade_https("http://localhost/".into()), None);
        assert_eq!(engine.config().https_mode, HttpsModeRecord::First);
        assert_eq!(engine.registrable_domain("https://a.bbc.co.uk/".into()).as_deref(), Some("bbc.co.uk"));
        assert_eq!(engine.registrable_domain("about:blank".into()), None);
    }

    #[test]
    fn the_resources_file_is_part_of_the_downloads() {
        let dir = temp();
        let engine = ShieldsEngine::new(profile(&dir));
        let due = engine.lists_to_download(false);
        assert_eq!(due.len(), engine.config().lists.len() + 1);
        assert!(due.last().expect("one").path.ends_with("resources-extra.json"));
    }

    #[test]
    fn totals_count_and_estimate() {
        let dir = temp();
        let engine = ShieldsEngine::new(profile(&dir));
        assert_eq!(engine.totals().expect("totals").blocked, 0);
        engine.record_blocked(3).expect("record");
        let t = engine.record_blocked(4).expect("record");
        assert_eq!(t.blocked, 7);
        assert_eq!(t.bytes_saved, 7 * BYTES_PER_BLOCKED_REQUEST);
        assert!((t.seconds_saved - 0.35).abs() < 1e-9);
        assert_eq!(ShieldsEngine::new(profile(&dir)).totals().expect("totals").blocked, 7);
    }

    #[test]
    fn tracking_parameters_and_redirects_follow_the_level() {
        let dir = temp();
        let engine = ShieldsEngine::new(profile(&dir));
        let url = "https://a.com/p?q=1&fbclid=x&utm_source=n".to_owned();
        assert_eq!(
            engine.strip_tracking(url.clone(), url.clone()).as_deref(),
            Some("https://a.com/p?q=1&utm_source=n")
        );
        engine.set_level(url.clone(), Some(ShieldsLevel::Aggressive)).expect("level");
        assert_eq!(engine.strip_tracking(url.clone(), url.clone()).as_deref(), Some("https://a.com/p?q=1"));
        engine.set_level(url.clone(), Some(ShieldsLevel::Off)).expect("level");
        assert_eq!(engine.strip_tracking(url.clone(), url), None);
        // Aggressive refuses a cross-site navigation without a click.
        engine.set_level("https://b.com/".into(), Some(ShieldsLevel::Aggressive)).expect("level");
        assert!(!engine.allow_navigation(
            "https://b.com/".into(),
            "https://c.net/".into(),
            false,
            false,
            false
        ));
        assert!(engine.allow_navigation(
            "https://b.com/".into(),
            "https://c.net/".into(),
            true,
            false,
            false
        ));
    }
}

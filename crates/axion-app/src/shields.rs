//! Glue between Shields and the browser: the engine's request policy, settings from the
//! config, per-site levels in the profile, and the blocked counters.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use axion_config::{Config, ShieldLevel};
use axion_engine::{NavigationRequest, RequestPolicy, RequestVerdict, ResourceKind, ResourceRequest};
use axion_shields::{Level, Navigation, Shields, Verdict};
use axion_store::Store;

/// Key of a site's level in the store's per-site settings.
const SITE_KEY: &str = "shields";
/// Meta key of the lifetime blocked counter.
const TOTAL_KEY: &str = "shields.blocked_total";
/// The total is written after this many new blocks (and on exit).
const SAVE_EVERY: u32 = 50;

pub fn level(level: ShieldLevel) -> Level {
    match level {
        ShieldLevel::Off => Level::Off,
        ShieldLevel::Standard => Level::Standard,
        ShieldLevel::Aggressive => Level::Aggressive,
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

fn settings(config: &Config) -> axion_shields::Settings {
    let s = &config.shields;
    axion_shields::Settings {
        default_level: level(s.default_level),
        hide_ad_elements: s.hide_ad_elements,
        block_popups: s.block_popups,
        block_redirects: s.block_redirects,
        strip_tracking_parameters: s.strip_tracking_parameters,
        debounce_redirects: s.debounce_redirects,
        block_third_party_cookies: s.block_third_party_cookies,
        sign_in_hosts: s.sign_in_hosts.clone(),
        lists: s.lists.clone(),
        update_interval: Duration::from_secs_f32(s.update_interval_hours.max(1.0) * 3600.0),
        resources_url: s.resources_url.clone(),
    }
}

/// Lets Shields decide the engine's requests.
struct Policy(Arc<Shields>);

impl RequestPolicy for Policy {
    fn check_request(&self, request: &ResourceRequest<'_>) -> RequestVerdict {
        let kind = match request.kind {
            ResourceKind::Document => axion_shields::ResourceKind::Document,
            ResourceKind::Subdocument => axion_shields::ResourceKind::Subdocument,
            ResourceKind::Stylesheet => axion_shields::ResourceKind::Stylesheet,
            ResourceKind::Script => axion_shields::ResourceKind::Script,
            ResourceKind::Image => axion_shields::ResourceKind::Image,
            ResourceKind::Font => axion_shields::ResourceKind::Font,
            ResourceKind::Media => axion_shields::ResourceKind::Media,
            ResourceKind::Object => axion_shields::ResourceKind::Object,
            ResourceKind::Xhr => axion_shields::ResourceKind::Xhr,
            ResourceKind::Ping => axion_shields::ResourceKind::Ping,
            ResourceKind::Other => axion_shields::ResourceKind::Other,
        };
        match self.0.check_request(request.url, request.page_url, kind) {
            Verdict::Allow => RequestVerdict::Allow,
            Verdict::Block => RequestVerdict::Block,
            Verdict::Rewrite(url) => RequestVerdict::Redirect(url),
            Verdict::Substitute(s) => {
                RequestVerdict::Substitute(axion_engine::Substitute { mime: s.mime, body: s.body })
            }
        }
    }

    fn allow_cookies(&self, url: &str, page_url: &str) -> bool {
        self.0.allow_cookies(url, page_url)
    }

    fn allow_navigation_initiator(&self, page_url: &str, initiator: &str, url: &str) -> bool {
        self.0.allow_navigation_initiator(page_url, initiator, url)
    }

    fn allow_navigation(&self, n: &NavigationRequest<'_>) -> bool {
        self.0.allow_navigation(&Navigation {
            from: n.from,
            to: n.to,
            user_gesture: n.user_gesture,
            server_redirect: n.server_redirect,
            browser_initiated: n.browser_initiated,
        })
    }

    fn page_script(&self, url: &str, page_url: &str) -> Option<String> {
        self.0.page_script(url, page_url)
    }

    fn allow_popup(
        &self,
        opener_url: &str,
        opener_frame: Option<&str>,
        url: &str,
        user_gesture: bool,
    ) -> bool {
        self.0.allow_popup(opener_url, opener_frame, url, user_gesture)
    }
}

pub struct ShieldsState {
    shields: Arc<Shields>,
    /// The blocked-requests counter (a cell: the state is shared by the process's windows,
    /// which count through `&self`).
    count: std::cell::Cell<BlockedCount>,
}

#[derive(Clone, Copy)]
struct BlockedCount {
    total: u64,
    unsaved: u32,
    /// The stored counter could not be read at the start: `total` counts from zero and the
    /// stored value is added when a read works, so a failed read never lowers what is stored.
    total_base_unread: bool,
}

impl ShieldsState {
    /// Loads the filter cache from `<profile>/shields` and the per-site levels from the store.
    pub fn new(profile: &Path, config: &Config, store: Option<&Store>) -> Self {
        let shields = Shields::new(profile.join("shields"), settings(config));
        let mut total = 0;
        let mut total_base_unread = false;
        if let Some(store) = store {
            match store.site_settings(SITE_KEY) {
                Ok(levels) => {
                    shields
                        .set_site_levels(levels.into_iter().filter_map(|(h, v)| Some((h, parse_level(&v)?))));
                }
                // (Levels are written per site, so this loses nothing stored.)
                Err(e) => tracing::warn!("reading the sites' Shields levels failed: {e}"),
            }
            match store.meta(TOTAL_KEY) {
                Ok(v) => total = v.and_then(|v| v.parse().ok()).unwrap_or(0),
                Err(e) => {
                    tracing::warn!(
                        "reading the Shields counter failed ({e}); it is not written until it can be read"
                    );
                    total_base_unread = true;
                }
            }
        }
        Self { shields, count: std::cell::Cell::new(BlockedCount { total, unsaved: 0, total_base_unread }) }
    }

    pub fn policy(&self) -> Arc<dyn RequestPolicy> {
        Arc::new(Policy(Arc::clone(&self.shields)))
    }

    pub fn apply_config(&self, config: &Config) {
        self.shields.set_settings(settings(config));
    }

    pub fn update_lists(&self) {
        self.shields.update_now();
    }

    /// The update's state and the lists' times, as Settings shows them.
    pub fn lists_view(&self) -> crate::settings::status::FilterListsView {
        crate::settings::status::FilterListsView {
            status: self.shields.update_status(),
            updated_at: self.shields.updated_at(),
            list_times: self.shields.list_times(),
            resources: self.shields.resource_info(),
        }
    }

    /// Just the update's state (cheap: no file is read).
    pub fn update_status(&self) -> axion_shields::UpdateStatus {
        self.shields.update_status()
    }

    pub fn is_ready(&self) -> bool {
        self.shields.is_ready()
    }

    pub fn allow_popup(
        &self,
        opener_url: &str,
        opener_frame: Option<&str>,
        url: &str,
        user_gesture: bool,
    ) -> bool {
        self.shields.allow_popup(opener_url, opener_frame, url, user_gesture)
    }

    /// The level on the page's site.
    pub fn level(&self, page_url: &str) -> Level {
        self.shields.level(page_url)
    }

    /// Gives the page's site its own level (remembered in the profile).
    pub fn set_level(&self, store: Option<&Store>, page_url: &str, level: Level, config: &Config) {
        let Some(host) = axion_shields::site::host(page_url) else { return };
        // A level equal to the default isn't stored, so changing the default still reaches it.
        let own = (level != self::level(config.shields.default_level)).then_some(level);
        self.shields.set_site_level(&host, own);
        if let Some(store) = store
            && let Err(e) = store.set_site_setting(&host, SITE_KEY, own.map(level_name))
        {
            tracing::warn!("saving the Shields level failed: {e}");
        }
    }

    pub fn count_blocked(&self, store: Option<&Store>) {
        let mut count = self.count.get();
        count.total += 1;
        count.unsaved += 1;
        self.count.set(count);
        if count.unsaved >= SAVE_EVERY {
            self.save(store);
        }
    }

    pub fn total(&self) -> u64 {
        self.count.get().total
    }

    pub fn save(&self, store: Option<&Store>) {
        let mut count = self.count.get();
        if count.unsaved == 0 {
            return;
        }
        let Some(store) = store else {
            count.unsaved = 0;
            self.count.set(count);
            return;
        };
        if count.total_base_unread {
            match store.meta(TOTAL_KEY) {
                Ok(v) => {
                    count.total += v.and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
                    count.total_base_unread = false;
                }
                // Still unreadable: keep counting, write nothing.
                Err(_) => return,
            }
        }
        count.unsaved = 0;
        if let Err(e) = store.set_meta(TOTAL_KEY, Some(&count.total.to_string())) {
            tracing::warn!("saving the Shields counter failed: {e}");
            count.unsaved = 1;
        }
        self.count.set(count);
    }
}

/// The host of a blocked `url` (no port, lower case), `None` for a URL without one.
pub fn blocked_host(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = if host.starts_with('[') { host } else { host.split(':').next()? };
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

/// Notes a blocked `url` in a page's list of hosts: a known host counts up, a new one is
/// added while the list has less than `max` entries (the page's count goes on regardless).
pub fn note_blocked_host(hosts: &mut Vec<(String, u32)>, url: &str, max: usize) {
    let Some(host) = blocked_host(url) else { return };
    if let Some(entry) = hosts.iter_mut().find(|(h, _)| *h == host) {
        entry.1 = entry.1.saturating_add(1);
    } else if hosts.len() < max {
        hosts.push((host, 1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocked_hosts_are_listed_once_and_bounded() {
        assert_eq!(blocked_host("https://Ads.Example.com:8443/x?y=1").as_deref(), Some("ads.example.com"));
        assert_eq!(blocked_host("https://user:pw@t.example/").as_deref(), Some("t.example"));
        assert_eq!(blocked_host("about:blank"), None);
        let mut hosts = Vec::new();
        for url in ["https://a.test/1", "https://b.test/", "https://a.test/2", "https://c.test/"] {
            note_blocked_host(&mut hosts, url, 2);
        }
        assert_eq!(hosts, vec![("a.test".to_owned(), 2), ("b.test".to_owned(), 1)]);
    }

    #[test]
    fn level_names_round_trip() {
        for l in [Level::Off, Level::Standard, Level::Aggressive] {
            assert_eq!(parse_level(level_name(l)), Some(l));
        }
    }

    #[test]
    fn site_levels_persist() {
        let store = Store::in_memory().unwrap();
        let config = Config::default();
        let dir = std::env::temp_dir().join(format!("axion-shields-app-{}", std::process::id()));
        let mut empty = config.clone();
        empty.shields.lists.clear();
        let state = ShieldsState::new(&dir, &empty, Some(&store));
        state.set_level(Some(&store), "https://www.news.site/a", Level::Off, &config);
        assert_eq!(state.level("https://news.site/b"), Level::Off);
        let again = ShieldsState::new(&dir, &empty, Some(&store));
        assert_eq!(again.level("https://news.site/"), Level::Off);
        // Back to the default: nothing stored.
        again.set_level(Some(&store), "https://news.site/", Level::Standard, &config);
        assert!(store.site_settings(SITE_KEY).unwrap().is_empty());
    }
}

//! Axion Shields: blocks ads and trackers with Brave's adblock engine and the usual filter
//! lists, blocks popups and redirects a page makes on its own, and removes click-tracking
//! parameters from links.
//!
//! [`Shields`] is thread-safe: the web engine asks it about every request from its network
//! thread while the UI changes per-site levels. Decisions take the *page* URL (the tab's
//! top-level page), because levels are per site.

pub mod cosmetic;
pub mod debounce;
mod lists;
mod resources;
pub mod site;
pub mod tracking;
pub mod webkit;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

pub use lists::ListError;
pub use resources::ResourceInfo;

/// How hard Shields blocks on a site.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Level {
    Off,
    /// Third-party ads and trackers, ad popups and ad redirects.
    #[default]
    Standard,
    /// Also first-party ads, every cross-site redirect without a click, and `utm_` tags.
    Aggressive,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub default_level: Level,
    pub hide_ad_elements: bool,
    pub block_popups: bool,
    pub block_redirects: bool,
    pub strip_tracking_parameters: bool,
    /// Skip known tracking redirectors (`https://l.facebook.com/l.php?u=...`): go to the address
    /// they point at.
    pub debounce_redirects: bool,
    pub block_third_party_cookies: bool,
    /// Hosts (and their subdomains) that may always get cookies, even as a third party.
    pub sign_in_hosts: Vec<String>,
    pub lists: Vec<String>,
    pub update_interval: Duration,
    /// Where the list update downloads extra redirect resources and scriptlets from (empty:
    /// only the embedded uBlock Origin set).
    pub resources_url: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            default_level: Level::Standard,
            hide_ad_elements: true,
            block_popups: true,
            block_redirects: true,
            strip_tracking_parameters: true,
            debounce_redirects: true,
            block_third_party_cookies: true,
            sign_in_hosts: Vec::new(),
            lists: Vec::new(),
            update_interval: Duration::from_secs(4 * 24 * 3600),
            resources_url: String::new(),
        }
    }
}

/// What a request is for, as far as filter rules care.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceKind {
    /// The top-level page.
    Document,
    /// An iframe.
    Subdocument,
    Stylesheet,
    Script,
    Image,
    Font,
    Media,
    Object,
    Xhr,
    Ping,
    Websocket,
    Other,
}

impl ResourceKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Subdocument => "subdocument",
            Self::Stylesheet => "stylesheet",
            Self::Script => "script",
            Self::Image => "image",
            Self::Font => "font",
            Self::Media => "media",
            Self::Object => "object",
            Self::Xhr => "xmlhttprequest",
            Self::Ping => "ping",
            Self::Websocket => "websocket",
            Self::Other => "other",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Block,
    /// Load this URL instead (tracking parameters removed).
    Rewrite(String),
    /// Answer with this instead of loading the URL (a `$redirect=` rule's resource).
    Substitute(Substitute),
}

/// What a blocked request is answered with: a harmless stand-in for the ad script, image or
/// video, so the page that waits for it carries on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Substitute {
    pub mime: String,
    pub body: Arc<[u8]>,
}

/// A top-level navigation, for [`Shields::allow_navigation`].
#[derive(Clone, Copy, Debug)]
pub struct Navigation<'a> {
    /// The page being left (empty for a new tab).
    pub from: &'a str,
    pub to: &'a str,
    /// Caused by a click or key press in the page.
    pub user_gesture: bool,
    /// An HTTP redirect of a navigation already under way.
    pub server_redirect: bool,
    /// Started by the browser itself: typed, bookmark, back/forward, reload.
    pub browser_initiated: bool,
}

/// Where the filter list update is, for the settings row that starts it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdateStatus {
    /// Nothing running, nothing to report.
    #[default]
    Idle,
    /// Downloading and compiling.
    Running,
    /// Finished at this time (unix seconds); `failed` are the lists that could not be
    /// downloaded (their cached copy was used, if any).
    Done { at: u64, failed: Vec<String> },
    /// Not a single list could be loaded.
    Failed { failed: Vec<String> },
}

pub struct Shields {
    status: Mutex<UpdateStatus>,
    engines: RwLock<Arc<lists::Engines>>,
    ready: AtomicBool,
    #[cfg_attr(not(feature = "download"), allow(dead_code))]
    updating: AtomicBool,
    settings: RwLock<Settings>,
    /// Per-site levels, keyed by [`site::host`].
    sites: RwLock<HashMap<String, Level>>,
    cache: lists::ListCache,
}

impl Shields {
    /// Loads the cached filter engine from `dir` (if any) and, when the lists are missing or
    /// stale, downloads them in the background.
    pub fn new(dir: PathBuf, settings: Settings) -> Arc<Self> {
        let cache = lists::ListCache::new(dir);
        let cached = cache.load(&settings.lists);
        let shields = Arc::new(Self {
            status: Mutex::new(UpdateStatus::Idle),
            ready: AtomicBool::new(cached.is_some()),
            engines: RwLock::new(Arc::new(cached.unwrap_or_else(lists::Engines::empty))),
            updating: AtomicBool::new(false),
            settings: RwLock::new(settings),
            sites: RwLock::new(HashMap::new()),
            cache,
        });
        #[cfg(feature = "download")]
        shields.update_if_stale();
        shields
    }

    /// A Shields over engines compiled elsewhere, caching in `dir` (the Apple export, which
    /// downloads the lists itself).
    pub(crate) fn with_engines(engines: lists::Engines, settings: Settings, dir: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            status: Mutex::new(UpdateStatus::Idle),
            engines: RwLock::new(Arc::new(engines)),
            ready: AtomicBool::new(true),
            updating: AtomicBool::new(false),
            settings: RwLock::new(settings),
            sites: RwLock::new(HashMap::new()),
            cache: lists::ListCache::new(dir),
        })
    }

    /// A Shields with these filter rules and no cache, for tests.
    pub fn with_rules(rules: &str, settings: Settings) -> Arc<Self> {
        Arc::new(Self {
            status: Mutex::new(UpdateStatus::Idle),
            engines: RwLock::new(Arc::new(lists::Engines::from_rules(rules))),
            ready: AtomicBool::new(true),
            updating: AtomicBool::new(false),
            settings: RwLock::new(settings),
            sites: RwLock::new(HashMap::new()),
            cache: lists::ListCache::new(std::env::temp_dir().join("axion-shields-unused")),
        })
    }

    /// Whether filter lists are loaded (until then only popups, redirects without lists and
    /// tracking parameters are handled).
    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::Relaxed)
    }

    /// Starts a background download when the lists are missing, stale or changed.
    #[cfg(feature = "download")]
    pub fn update_if_stale(self: &Arc<Self>) {
        let (lists, interval) = {
            let s = read(&self.settings);
            (s.lists.clone(), s.update_interval)
        };
        if lists.is_empty() || !self.cache.is_stale(&lists, interval) {
            return;
        }
        self.update_now();
    }

    /// Downloads the lists again in the background, unless an update is already running.
    #[cfg(feature = "download")]
    pub fn update_now(self: &Arc<Self>) {
        if self.updating.swap(true, Ordering::AcqRel) {
            return;
        }
        *lock(&self.status) = UpdateStatus::Running;
        let shields = Arc::clone(self);
        let spawned = std::thread::Builder::new().name("shields-update".into()).spawn(move || {
            shields.run_update();
        });
        if let Err(e) = spawned {
            tracing::warn!("could not start the filter list update: {e}");
            *lock(&self.status) = UpdateStatus::Failed { failed: read(&self.settings).lists.clone() };
            self.updating.store(false, Ordering::Release);
        }
    }

    /// The update itself (on its thread): ends in `Done` or `Failed`.
    #[cfg(feature = "download")]
    fn run_update(&self) {
        let lists = read(&self.settings).lists.clone();
        let resources_url = read(&self.settings).resources_url.clone();
        let status = match self.cache.update(&lists, &resources_url) {
            Ok((engines, failed)) => {
                *write(&self.engines) = Arc::new(engines);
                self.ready.store(true, Ordering::Relaxed);
                UpdateStatus::Done { at: lists::unix_now(), failed }
            }
            Err(e) => {
                tracing::warn!("Shields could not update its filter lists: {e}");
                match e {
                    ListError::NothingLoaded { failed } => UpdateStatus::Failed { failed },
                    ListError::Write(_) => UpdateStatus::Failed { failed: Vec::new() },
                }
            }
        };
        *lock(&self.status) = status;
        self.updating.store(false, Ordering::Release);
    }

    /// Where the update is (see [`UpdateStatus`]).
    pub fn update_status(&self) -> UpdateStatus {
        lock(&self.status).clone()
    }

    /// When the lists were last compiled (unix seconds), also by an earlier run.
    pub fn updated_at(&self) -> Option<u64> {
        self.cache.updated_at()
    }

    /// When each configured list was last downloaded (unix seconds), in the lists' order.
    pub fn list_times(&self) -> Vec<Option<u64>> {
        let lists = read(&self.settings).lists.clone();
        self.cache.list_times(&lists)
    }

    pub fn settings(&self) -> Settings {
        read(&self.settings).clone()
    }

    pub fn set_settings(self: &Arc<Self>, settings: Settings) {
        #[cfg(feature = "download")]
        let lists_changed = read(&self.settings).lists != settings.lists;
        *write(&self.settings) = settings;
        #[cfg(feature = "download")]
        if lists_changed {
            self.update_if_stale();
        }
    }

    /// The level on the page's site.
    pub fn level(&self, page_url: &str) -> Level {
        let own = site::host(page_url).and_then(|h| read(&self.sites).get(&h).copied());
        own.unwrap_or_else(|| read(&self.settings).default_level)
    }

    /// The site's own level, if it has one (`host` as from [`site::host`]).
    pub fn site_level(&self, host: &str) -> Option<Level> {
        read(&self.sites).get(host).copied()
    }

    /// Sets (or with `None` clears) a site's own level.
    pub fn set_site_level(&self, host: &str, level: Option<Level>) {
        let mut sites = write(&self.sites);
        match level {
            Some(level) => sites.insert(host.to_owned(), level),
            None => sites.remove(host),
        };
    }

    /// Replaces all per-site levels (e.g. loaded from the profile).
    pub fn set_site_levels(&self, levels: impl IntoIterator<Item = (String, Level)>) {
        *write(&self.sites) = levels.into_iter().collect();
    }

    fn engines(&self) -> Arc<lists::Engines> {
        Arc::clone(&read(&self.engines))
    }

    /// Whether the lists name `url` as an ad or tracker page (for popups and redirects).
    fn is_ad_page(&self, url: &str, page_url: &str) -> bool {
        let Ok(request) = adblock::request::Request::new(url, page_url, "document", "GET") else {
            return false;
        };
        let engines = self.engines();
        engines.popups.check_network_request(&request).should_block()
            || engines.network.check_network_request(&request).should_block()
    }

    /// Decides one network request from a page (any thread).
    pub fn check_request(&self, url: &str, page_url: &str, kind: ResourceKind) -> Verdict {
        let page_url = if page_url.is_empty() { url } else { page_url };
        self.check_request_from(url, page_url, page_url, kind)
    }

    /// Like [`Shields::check_request`] for a request made by the frame at `frame_url` of the
    /// tab showing `page_url`: the frame decides what is third-party, the page's site the level.
    pub fn check_request_from(
        &self,
        url: &str,
        frame_url: &str,
        page_url: &str,
        kind: ResourceKind,
    ) -> Verdict {
        let page_url = if page_url.is_empty() { url } else { page_url };
        let frame_url = if frame_url.is_empty() { page_url } else { frame_url };
        let level = self.level(page_url);
        if level == Level::Off {
            return Verdict::Allow;
        }
        if kind == ResourceKind::Document {
            // Whether to load the page at all is decided in `allow_navigation`. What is
            // rewritten: a tracking redirector's target, then the tracking parameters.
            let (debounce, strip) = {
                let settings = read(&self.settings);
                (settings.debounce_redirects, settings.strip_tracking_parameters)
            };
            let debounced = if debounce { debounce::target(url) } else { None };
            let base = debounced.as_deref().unwrap_or(url);
            if strip && let Some(clean) = tracking::strip(base, level == Level::Aggressive) {
                return Verdict::Rewrite(clean);
            }
            return debounced.map_or(Verdict::Allow, Verdict::Rewrite);
        }
        let Ok(request) = adblock::request::Request::new(url, frame_url, kind.as_str(), "GET") else {
            return Verdict::Allow;
        };
        let result = self.engines().network.check_network_request(&request);
        // Standard leaves first-party requests alone unless a rule insists ($important):
        // blocking a site's own resources breaks it far more often than third-party ones.
        if result.should_block() && (level == Level::Aggressive || request.is_third_party || result.important)
        {
            // A `$redirect=` rule names a stand-in the page can live with.
            let substitute = result.redirect.as_deref().and_then(resources::decode_data_url);
            return match substitute {
                Some((mime, body)) => Verdict::Substitute(Substitute { mime, body: body.into() }),
                None => Verdict::Block,
            };
        }
        result.rewritten_url.map_or(Verdict::Allow, Verdict::Rewrite)
    }

    /// The address a tracking redirector at `url` points at (see [`debounce`]), `None` when
    /// `url` is none, or Shields or `debounce_redirects` is off. `page_url` is the page the
    /// link is on, whose site decides the level (empty: `url` itself).
    pub fn debounce(&self, url: &str, page_url: &str) -> Option<String> {
        let level_url = if page_url.is_empty() { url } else { page_url };
        if self.level(level_url) == Level::Off || !read(&self.settings).debounce_redirects {
            return None;
        }
        debounce::target(url)
    }

    /// Whether a top-level navigation may happen. Pages may navigate wherever the user
    /// clicks; without a click they may not go to listed ad and tracker sites (and, on
    /// Aggressive, not to any other site).
    pub fn allow_navigation(&self, nav: &Navigation<'_>) -> bool {
        if nav.browser_initiated && !nav.server_redirect {
            return true;
        }
        let page = if nav.from.is_empty() { nav.to } else { nav.from };
        let level = self.level(page);
        if level == Level::Off || !read(&self.settings).block_redirects || nav.user_gesture {
            return true;
        }
        if !nav.from.is_empty() && self.is_ad_page(nav.to, nav.from) {
            return false;
        }
        let aggressive_block = level == Level::Aggressive
            && !nav.server_redirect
            && !nav.browser_initiated
            && site::is_cross_site(nav.from, nav.to);
        !aggressive_block
    }

    /// Whether a request may send and store cookies: not when it goes to another site than
    /// the page's (third-party cookies follow you across sites).
    /// Sign-in providers (`Settings::sign_in_hosts`) are the exception: their embedded
    /// frames and token requests only work with their own session cookies.
    pub fn allow_cookies(&self, url: &str, page_url: &str) -> bool {
        if !read(&self.settings).block_third_party_cookies
            || self.level(page_url) == Level::Off
            || !site::is_cross_site(url, page_url)
        {
            return true;
        }
        let settings = read(&self.settings);
        site::raw_host(url).is_some_and(|host| site::host_in(&host, &settings.sign_in_hosts))
    }

    /// Whether a frame of origin `initiator` may navigate the tab from `page` to `url`: the
    /// page itself may, and so may a frame going to its own site (an embed's "watch on …"
    /// link) or back to the page's site; a frame of another site sending the tab to a third
    /// site is an ad redirect.
    pub fn allow_navigation_initiator(&self, page: &str, initiator: &str, url: &str) -> bool {
        // Opaque ("null") or missing initiators and new tabs have nothing to compare.
        if page.is_empty() || !initiator.contains("://") {
            return true;
        }
        if self.level(page) == Level::Off || !read(&self.settings).block_redirects {
            return true;
        }
        // Back to the page's own site is fine too (payment and sign-in frames return there).
        !site::is_cross_site(initiator, page)
            || !site::is_cross_site(url, initiator)
            || !site::is_cross_site(url, page)
    }

    /// Whether a page may open a new tab or window. It needs a click or key press, and the
    /// target must not be a listed ad site (ad popups usually come with a click). An iframe of
    /// another site (a video hoster, an ad) may only open its own site: hosters open ad tabs on
    /// the first click into their player. On Aggressive, such iframes open nothing.
    pub fn allow_popup(
        &self,
        opener_url: &str,
        opener_frame: Option<&str>,
        url: &str,
        user_gesture: bool,
    ) -> bool {
        let level = self.level(opener_url);
        if level == Level::Off || !read(&self.settings).block_popups {
            return true;
        }
        if let Some(frame) = opener_frame.filter(|f| site::is_cross_site(f, opener_url))
            && (level == Level::Aggressive || site::is_cross_site(url, frame))
        {
            return false;
        }
        user_gesture && !self.is_ad_page(url, opener_url)
    }

    /// What redirect resources and scriptlets are loaded.
    pub fn resource_info(&self) -> ResourceInfo {
        self.engines().resources.clone()
    }

    /// JavaScript that hides the placeholders of the document at `url` (cosmetic filters) and
    /// runs its scriptlets, or `None` when there is nothing to do. `url` is the address of the
    /// frame the script runs in (for a frame without an address of its own, the one it
    /// inherits); `page_url` is the tab's top-level page, whose site decides the Shields level.
    pub fn page_script(&self, url: &str, page_url: &str) -> Option<String> {
        let level_url = if page_url.is_empty() { url } else { page_url };
        if self.level(level_url) == Level::Off || !read(&self.settings).hide_ad_elements {
            return None;
        }
        let resources = self.engines().network.url_cosmetic_resources(url);
        if resources.hide_selectors.is_empty() && resources.injected_script.is_empty() {
            return None;
        }
        let mut css = String::new();
        // One rule per selector: an invalid selector then only drops its own rule.
        for selector in &resources.hide_selectors {
            css.push_str(selector);
            css.push_str("{display:none!important}\n");
        }
        let mut script = String::new();
        if !css.is_empty() {
            // The script may run before the document has a root element; then it waits for one.
            script.push_str("(function(){var css=");
            script.push_str(&js_string(&css));
            script.push_str(
                ";function add(){var r=document.head||document.documentElement;if(!r)return false;\
                 var s=document.createElement('style');s.id='axion-shields';s.textContent=css;\
                 r.appendChild(s);return true}\
                 if(!add()){var o=new MutationObserver(function(){if(add())o.disconnect()});\
                 o.observe(document,{childList:true,subtree:true})}})();\n",
            );
        }
        if !resources.injected_script.is_empty() {
            // Scriptlets share a global the uBlock Origin runtime provides; its own scope keeps
            // their helper functions from leaking into the page. Each scriptlet catches its own
            // errors, and so does the whole.
            script.push_str(&wrap_scriptlets(&resources.injected_script));
        }
        Some(script)
    }
}

/// The scriptlets of `injected_script` in the scope the uBlock Origin runtime expects: it
/// provides a global the scriptlets share, and its own function scope keeps their helper
/// functions from leaking into the page. Each scriptlet catches its own errors, and so does the
/// whole.
pub(crate) fn wrap_scriptlets(injected_script: &str) -> String {
    format!("try{{(function(){{const scriptletGlobals={{}};{injected_script}\n}})()}}catch(e){{}}\n")
}

fn read<T>(lock: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn write<T>(lock: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    lock.write().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `s` as a double-quoted JavaScript string literal, safe to embed anywhere.
fn js_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '<' => out.push_str("\\u003c"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: &str = "||ads.example^\n||tracker.net^$third-party\n/banner/*$image\n\
                         news.site##.ad-slot\n||popads.biz^$popup";

    fn shields() -> Arc<Shields> {
        Shields::with_rules(RULES, Settings::default())
    }

    #[cfg(feature = "download")]
    /// A Shields caching in a fresh directory, for these lists, without a background update.
    fn with_lists(name: &str, lists: Vec<String>) -> Arc<Shields> {
        let dir = std::env::temp_dir().join(format!("axion-shields-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let shields = Shields::with_rules(RULES, Settings { lists, ..Settings::default() });
        // Same cache, other directory.
        let Ok(mut shields) = Arc::try_unwrap(shields) else { unreachable!("just made") };
        shields.cache = lists::ListCache::new(dir);
        Arc::new(shields)
    }

    #[cfg(feature = "download")]
    /// Serves a list once over HTTP on a local port; the list's address.
    fn serve_once(body: &'static str) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0_u8; 1024];
                let _ = stream.read(&mut buf);
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        format!("http://127.0.0.1:{port}/list.txt")
    }

    #[cfg(feature = "download")]
    #[test]
    fn the_update_goes_idle_running_done() {
        let url = serve_once("||ads.example^\n");
        let shields = with_lists("done", vec![url.clone()]);
        assert_eq!(shields.update_status(), UpdateStatus::Idle);
        assert_eq!(shields.updated_at(), None);
        // What update_now does on its thread, in steps.
        assert!(!shields.updating.swap(true, Ordering::AcqRel));
        *lock(&shields.status) = UpdateStatus::Running;
        assert_eq!(shields.update_status(), UpdateStatus::Running);
        shields.run_update();
        let UpdateStatus::Done { at, failed } = shields.update_status() else { panic!("not done") };
        assert!(failed.is_empty());
        assert!(at > 0);
        assert!(shields.updated_at().is_some());
        assert!(shields.list_times()[0].is_some(), "the list has its own time");
        assert!(!shields.updating.load(Ordering::Acquire));
    }

    #[cfg(feature = "download")]
    #[test]
    fn an_unreachable_list_ends_in_failed_with_its_address() {
        // A port nothing listens on.
        let port = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
            l.local_addr().expect("addr").port()
        };
        let url = format!("http://127.0.0.1:{port}/none.txt");
        let shields = with_lists("failed", vec![url.clone()]);
        shields.run_update();
        assert_eq!(shields.update_status(), UpdateStatus::Failed { failed: vec![url] });
        // Nothing was downloaded: Settings must say "Not updated yet", never "just now".
        assert_eq!(shields.updated_at(), None);
    }

    #[cfg(feature = "download")]
    #[test]
    fn update_now_while_one_runs_starts_no_second_job() {
        let shields = with_lists("twice", vec!["http://127.0.0.1:9/x.txt".into()]);
        shields.updating.store(true, Ordering::Release);
        shields.update_now();
        // It returned early: no second job set the status.
        assert_eq!(shields.update_status(), UpdateStatus::Idle);
    }

    #[test]
    fn tracking_redirectors_are_skipped_then_cleaned() {
        let s = shields();
        let link = "https://l.facebook.com/l.php?u=https%3A%2F%2Fnews.example%2Fa%3Ffbclid%3Dx%26q%3D1";
        assert_eq!(
            s.check_request(link, "https://www.facebook.com/", ResourceKind::Document),
            Verdict::Rewrite("https://news.example/a?q=1".into())
        );
        assert_eq!(s.debounce(link, "").as_deref(), Some("https://news.example/a?fbclid=x&q=1"));
        s.set_settings(Settings { debounce_redirects: false, ..Settings::default() });
        assert_eq!(s.debounce(link, ""), None);
        assert_eq!(s.check_request(link, link, ResourceKind::Document), Verdict::Allow);
    }

    #[test]
    fn blocks_third_party_ads() {
        let s = shields();
        let page = "https://news.site/article";
        assert_eq!(s.check_request("https://ads.example/x.js", page, ResourceKind::Script), Verdict::Block);
        assert_eq!(s.check_request("https://tracker.net/p.gif", page, ResourceKind::Image), Verdict::Block);
        assert_eq!(s.check_request("https://cdn.site/app.js", page, ResourceKind::Script), Verdict::Allow);
    }

    #[test]
    fn standard_spares_first_party() {
        let s = shields();
        let banner = "https://news.site/banner/top.png";
        assert_eq!(s.check_request(banner, "https://news.site/", ResourceKind::Image), Verdict::Allow);
        s.set_site_level("news.site", Some(Level::Aggressive));
        assert_eq!(s.check_request(banner, "https://news.site/", ResourceKind::Image), Verdict::Block);
    }

    #[test]
    fn off_allows_everything() {
        let s = shields();
        s.set_site_level("news.site", Some(Level::Off));
        let page = "https://www.news.site/";
        assert_eq!(s.level(page), Level::Off);
        assert_eq!(s.check_request("https://ads.example/x.js", page, ResourceKind::Script), Verdict::Allow);
        assert!(s.allow_popup(page, None, "https://popads.biz/", false));
        assert!(s.page_script(page, page).is_none());
    }

    #[test]
    fn strips_tracking_from_pages() {
        let s = shields();
        assert_eq!(
            s.check_request("https://shop.com/item?id=4&fbclid=abc", "", ResourceKind::Document),
            Verdict::Rewrite("https://shop.com/item?id=4".into())
        );
    }

    #[test]
    fn popups_need_a_click_and_a_clean_target() {
        let s = shields();
        let page = "https://news.site/";
        assert!(!s.allow_popup(page, None, "https://other.org/", false));
        assert!(s.allow_popup(page, None, "https://other.org/", true));
        assert!(!s.allow_popup(page, None, "https://popads.biz/landing", true));
        // A hoster iframe opening an ad site on the first click into its player.
        let hoster = Some("https://hoster.example/e/abc");
        assert!(!s.allow_popup(page, hoster, "https://cheap-ads.example/x", true));
        assert!(s.allow_popup(page, hoster, "https://hoster.example/download", true));
        // The page's own iframes are the page.
        assert!(s.allow_popup(page, Some("https://news.site/embed"), "https://other.org/", true));
    }

    #[test]
    fn redirects() {
        let s = shields();
        let nav = |to, user_gesture| Navigation {
            from: "https://news.site/a",
            to,
            user_gesture,
            server_redirect: false,
            browser_initiated: false,
        };
        assert!(!s.allow_navigation(&nav("https://popads.biz/x", false)));
        assert!(s.allow_navigation(&nav("https://popads.biz/x", true)));
        assert!(s.allow_navigation(&nav("https://elsewhere.org/", false)));
        s.set_site_level("news.site", Some(Level::Aggressive));
        assert!(!s.allow_navigation(&nav("https://elsewhere.org/", false)));
        assert!(s.allow_navigation(&nav("https://m.news.site/", false)));
        let typed = Navigation { browser_initiated: true, ..nav("https://popads.biz/", false) };
        assert!(s.allow_navigation(&typed));
    }

    #[test]
    fn frame_redirects() {
        let s = shields();
        let page = "https://anime.site/watch/1";
        assert!(s.allow_navigation_initiator(page, "https://anime.site", "https://anime.site/watch/2"));
        assert!(s.allow_navigation_initiator(page, "https://hoster.example", "https://hoster.example/full"));
        assert!(s.allow_navigation_initiator(page, "https://bank.example", "https://anime.site/paid"));
        assert!(!s.allow_navigation_initiator(page, "https://hoster.example", "https://scam.example/btc"));
        assert!(s.allow_navigation_initiator("", "https://hoster.example", "https://scam.example/"));
        s.set_site_level("anime.site", Some(Level::Off));
        assert!(s.allow_navigation_initiator(page, "https://hoster.example", "https://scam.example/btc"));
    }

    #[test]
    fn third_party_cookies() {
        let s = shields();
        assert!(s.allow_cookies("https://cdn.news.site/x", "https://news.site/"));
        assert!(!s.allow_cookies("https://tracker.net/p", "https://news.site/"));
        s.set_site_level("news.site", Some(Level::Off));
        assert!(s.allow_cookies("https://tracker.net/p", "https://news.site/"));
        // Sign-in providers keep their cookies in frames of other sites.
        let settings = Settings { sign_in_hosts: vec!["accounts.google.com".into()], ..Settings::default() };
        let s = Shields::with_rules(RULES, settings);
        assert!(s.allow_cookies("https://accounts.google.com/gsi/status", "https://news.site/"));
        assert!(!s.allow_cookies("https://tracker.net/p", "https://news.site/"));
    }

    #[test]
    fn hides_ad_elements() {
        let s = shields();
        let script = s.page_script("https://news.site/a", "https://news.site/a").unwrap_or_default();
        assert!(script.contains(".ad-slot{display:none!important}"), "{script}");
        assert!(s.page_script("https://other.org/", "https://other.org/").is_none());
    }

    #[test]
    fn js_strings_are_escaped() {
        let s = js_string("a\"b\\c\n</style>");
        assert!(s.starts_with(r#""a\"b\\c\n"#) && !s.contains('<'), "{s}");
    }

    /// Rules with redirect resources and scriptlets.
    const RESOURCE_RULES: &str = "||ads.example.test/ima3.js$script,redirect=google-ima.js\n\
        ||video-ads.example.test^$media,redirect=noopmp4-1s\n\
        ||tracker2.test^\n||tracker2.test^$redirect-rule=noop.txt,xhr\n\
        ||lone.example.test^$xhr,redirect-rule=noop.txt\n\
        @@||ads.example.test/ok-ima3.js$script\n||ads.example.test/ok-ima3.js$script,redirect=google-ima.js\n\
        example.test##+js(set-constant, adsBlocked, true)\n\
        example.test##+js(abort-on-property-read, adsBlockerDetected)\n\
        quiet.example.test#@#+js()\n\
        other.test##+js(json-prune, ads, adSlots)";

    fn with_resource_rules() -> Arc<Shields> {
        Shields::with_rules(RESOURCE_RULES, Settings::default())
    }

    #[test]
    fn the_resources_are_loaded_into_the_engine() {
        let info = with_resource_rules().resource_info();
        assert!(info.scriptlets > 40 && info.redirects > 30, "{info:?}");
        assert!(info.version.contains("uBlock Origin"), "{info:?}");
    }

    #[test]
    fn a_redirect_rule_answers_with_its_resource() {
        let s = with_resource_rules();
        let page = "https://news.test/watch";
        let Verdict::Substitute(ima) =
            s.check_request("https://ads.example.test/ima3.js", page, ResourceKind::Script)
        else {
            panic!("not substituted");
        };
        assert_eq!(ima.mime, "application/javascript");
        assert!(String::from_utf8_lossy(&ima.body).contains("google"), "the IMA stand-in defines google.ima");
        let Verdict::Substitute(mp4) =
            s.check_request("https://video-ads.example.test/pre.mp4", page, ResourceKind::Media)
        else {
            panic!("not substituted");
        };
        assert_eq!(mp4.mime, "video/mp4");
        assert!(mp4.body.len() > 100);
        // First-party requests are spared on Standard, redirect or not.
        assert_eq!(
            s.check_request(
                "https://ads.example.test/ima3.js",
                "https://ads.example.test/",
                ResourceKind::Script
            ),
            Verdict::Allow
        );
        // Shields off for the page: nothing is touched.
        s.set_site_level("news.test", Some(Level::Off));
        assert_eq!(
            s.check_request("https://ads.example.test/ima3.js", page, ResourceKind::Script),
            Verdict::Allow
        );
    }

    #[test]
    fn redirect_rule_only_applies_to_requests_that_are_blocked_anyway() {
        let s = with_resource_rules();
        let page = "https://news.test/";
        let Verdict::Substitute(txt) = s.check_request("https://tracker2.test/t", page, ResourceKind::Xhr)
        else {
            panic!("not substituted");
        };
        assert_eq!(txt.mime, "text/plain");
        // No other rule blocks this one: redirect-rule alone does nothing.
        assert_eq!(s.check_request("https://lone.example.test/x", page, ResourceKind::Xhr), Verdict::Allow);
        // An unresolved request of the same host still ends as a plain block.
        assert_eq!(s.check_request("https://tracker2.test/t.js", page, ResourceKind::Script), Verdict::Block);
    }

    #[test]
    fn an_exception_beats_a_redirect() {
        let s = with_resource_rules();
        assert_eq!(
            s.check_request(
                "https://ads.example.test/ok-ima3.js",
                "https://news.test/",
                ResourceKind::Script
            ),
            Verdict::Allow
        );
    }

    #[test]
    fn scriptlets_are_injected_for_their_site() {
        let s = with_resource_rules();
        let url = "https://www.example.test/page";
        let script = s.page_script(url, url).unwrap_or_default();
        assert!(script.contains("setConstant") && script.contains("adsBlocked"), "{script}");
        assert!(
            script.contains("abort-on-property-read") || script.contains("abortOnPropertyRead"),
            "{script}"
        );
        assert!(script.contains("const scriptletGlobals"));
        assert!(!script.contains("adSlots"), "another site's scriptlet");
        // Frames get their own site's scriptlets, whatever the page is.
        let frame = s.page_script("https://other.test/embed", "https://news.test/").unwrap_or_default();
        assert!(frame.contains("adSlots") && !frame.contains("adsBlocked"), "{frame}");
        let frame = s.page_script("https://example.test/embed", "https://news.test/").unwrap_or_default();
        assert!(frame.contains("adsBlocked"), "a frame of the site runs the site's scriptlets");
    }

    #[test]
    fn scriptlet_exceptions_and_shields_off_disable_them() {
        let s = with_resource_rules();
        let quiet = "https://quiet.example.test/";
        assert!(
            s.page_script(quiet, quiet).is_none_or(|j| !j.contains("adsBlocked")),
            "#@#+js() disables all"
        );
        // Shields off for the top-level site also silences its frames.
        s.set_site_level("news.test", Some(Level::Off));
        assert!(s.page_script("https://example.test/embed", "https://news.test/").is_none());
        let off = Settings { hide_ad_elements: false, ..Settings::default() };
        let s = Shields::with_rules(RESOURCE_RULES, off);
        assert!(s.page_script("https://example.test/", "https://example.test/").is_none());
    }

    #[test]
    fn local_test_hosts_work_like_any_other() {
        let rules =
            "/ads/ima3.js$script,redirect=google-ima.js\nlocalhost##+js(set-constant, adsBlocked, true)";
        let s = Shields::with_rules(rules, Settings::default());
        let v = s.check_request(
            "http://127.0.0.1:18931/ads/ima3.js",
            "http://localhost:18931/player.html",
            ResourceKind::Script,
        );
        assert!(matches!(v, Verdict::Substitute(_)), "{v:?}");
        let page = "http://localhost:18931/player.html";
        assert!(s.page_script(page, page).is_some_and(|j| j.contains("adsBlocked")));
    }
}

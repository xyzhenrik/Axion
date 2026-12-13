//! Axion Safe Browsing: warns before pages that are known phishing, malware or unwanted-software
//! hosts, **without any URL leaving the device**.
//!
//! Lists of bad hosts and URLs are downloaded periodically (the downloads carry no information
//! about what the user browses: they fetch the whole list, like Shields' filter lists) and
//! compiled to sorted tables of 64-bit hashes (8 bytes per entry) under `<profile>/safe-browsing/`.
//! Every address is then matched on the device ([`Matcher`]): lookups are binary searches, never
//! block and are safe on Chromium's IO thread. Optional, conservative heuristics ([`heuristics`])
//! add a gentle warning for addresses made to look like another site.
//!
//! The browser asks [`SafeBrowsing::decide`] for each navigation, frame, subresource and download
//! and gets an [`Action`]; the exceptions the user made ("Visit this site anyway") are part of the
//! decision.

pub mod cache;
pub mod heuristics;
pub mod host;
pub mod matcher;
pub mod page;
pub mod parse;
mod update;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::Duration;

pub use matcher::{Hit, ListInfo, Matcher};
pub use update::{UpdateStatus, fetch, unix_now};

/// What a list says its entries are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Phishing,
    Malware,
    Unwanted,
}

impl Kind {
    pub fn to_u8(self) -> u8 {
        match self {
            Kind::Phishing => 0,
            Kind::Malware => 1,
            Kind::Unwanted => 2,
        }
    }

    pub fn from_u8(v: u8) -> Option<Self> {
        Some(match v {
            0 => Kind::Phishing,
            1 => Kind::Malware,
            2 => Kind::Unwanted,
            _ => return None,
        })
    }
}

/// One configured list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListSpec {
    pub name: String,
    pub url: String,
    pub kind: Kind,
    pub enabled: bool,
    /// Where "Report a false positive" goes (a plain link; nothing is sent).
    pub report_url: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub enabled: bool,
    /// Also keep known-bad hosts out of frames and (malware only) other requests of a page.
    pub check_subframes: bool,
    pub heuristics: bool,
    pub lists: Vec<ListSpec>,
    pub update_interval: Duration,
    /// The tables of all lists together stay within this many bytes (later lists are left out).
    pub max_memory_bytes: usize,
    /// Hosts the user chose to visit anyway (exact host names, lower case).
    pub exceptions: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            check_subframes: true,
            heuristics: true,
            lists: Vec::new(),
            update_interval: Duration::from_secs(24 * 3600),
            max_memory_bytes: 32 * 1024 * 1024,
            exceptions: Vec::new(),
        }
    }
}

/// What kind of thing a warning is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WarningKind {
    Phishing,
    Malware,
    Unwanted,
    /// The address hides its real host behind credentials that read like another host.
    Deceptive,
    /// The name is made to look like another site (mixed scripts, look-alike letters).
    Lookalike,
}

impl WarningKind {
    /// Only the heuristics' kinds: they warn gently and never block anything else.
    pub fn is_heuristic(self) -> bool {
        matches!(self, WarningKind::Deceptive | WarningKind::Lookalike)
    }

    pub fn name(self) -> &'static str {
        match self {
            WarningKind::Phishing => "phishing",
            WarningKind::Malware => "malware",
            WarningKind::Unwanted => "unwanted",
            WarningKind::Deceptive => "deceptive",
            WarningKind::Lookalike => "lookalike",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Phishing, Self::Malware, Self::Unwanted, Self::Deceptive, Self::Lookalike]
            .into_iter()
            .find(|k| k.name() == name)
    }
}

impl From<Kind> for WarningKind {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::Phishing => WarningKind::Phishing,
            Kind::Malware => WarningKind::Malware,
            Kind::Unwanted => WarningKind::Unwanted,
        }
    }
}

/// Why an address is warned about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    pub kind: WarningKind,
    pub url: String,
    /// The host the user would visit (the exception is made for this).
    pub host: String,
    /// The list entry that matched, or what a heuristic noticed (the site it imitates, the
    /// host-like user name).
    pub matched: String,
    /// The list's name (empty for heuristics).
    pub list: String,
    pub report_url: String,
    /// When the list was downloaded (unix seconds; 0 for heuristics).
    pub list_updated: u64,
}

/// Where an address is requested from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    /// The tab's own page: a navigation.
    MainFrame,
    /// An iframe.
    Subframe,
    /// Scripts, images and the like.
    Subresource,
    /// A file being saved.
    Download,
}

/// What to do about a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Allow,
    /// Show the warning page instead of the page (the user may continue).
    Interstitial(Warning),
    /// Refuse the request (a frame, a script, a download): there is nobody to ask.
    Block(Warning),
}

/// How long an exception lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Until Axion quits.
    Session,
    /// Until the private window's tabs are closed ([`SafeBrowsing::clear_private_exceptions`]).
    Private,
}

fn read<T>(lock: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(PoisonError::into_inner)
}

fn write<T>(lock: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    lock.write().unwrap_or_else(PoisonError::into_inner)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct SafeBrowsing {
    cache: cache::Cache,
    settings: RwLock<Settings>,
    matcher: RwLock<Arc<Matcher>>,
    infos: RwLock<Vec<ListInfo>>,
    status: Mutex<UpdateStatus>,
    updating: AtomicBool,
    loaded: AtomicBool,
    /// Exceptions of this run, normal and private tabs.
    session: RwLock<HashSet<String>>,
    private: RwLock<HashSet<String>>,
    /// How long the cached lists took to load, for the log and Settings.
    load_ms: RwLock<Option<u64>>,
}

impl SafeBrowsing {
    /// Loads the cached lists from `dir` on a worker thread (until they are in, nothing is
    /// matched) and downloads them in the background when they are missing or stale.
    pub fn new(dir: PathBuf, settings: Settings) -> Arc<Self> {
        let this = Self::bare(dir, settings);
        let worker = Arc::clone(&this);
        let spawned = std::thread::Builder::new().name("safebrowsing-load".into()).spawn(move || {
            worker.reload();
            worker.update_if_stale();
        });
        if let Err(e) = spawned {
            tracing::warn!("could not start loading the Safe Browsing lists: {e}");
        }
        this
    }

    /// Like [`SafeBrowsing::new`], loading the cache before returning and downloading nothing
    /// (tests, tools).
    pub fn new_offline(dir: PathBuf, settings: Settings) -> Arc<Self> {
        let this = Self::bare(dir, settings);
        this.reload();
        this
    }

    fn bare(dir: PathBuf, settings: Settings) -> Arc<Self> {
        Arc::new(Self {
            cache: cache::Cache::new(dir),
            settings: RwLock::new(settings),
            matcher: RwLock::new(Arc::new(Matcher::default())),
            infos: RwLock::new(Vec::new()),
            status: Mutex::new(UpdateStatus::Idle),
            updating: AtomicBool::new(false),
            loaded: AtomicBool::new(false),
            session: RwLock::new(HashSet::new()),
            private: RwLock::new(HashSet::new()),
            load_ms: RwLock::new(None),
        })
    }

    /// Whether the cached lists are loaded (they may be none yet).
    pub fn is_loaded(&self) -> bool {
        self.loaded.load(Ordering::Acquire)
    }

    /// Reads the cache into memory (on the calling thread).
    pub fn reload(&self) {
        let (specs, max) = {
            let s = read(&self.settings);
            (s.lists.clone(), s.max_memory_bytes)
        };
        let start = std::time::Instant::now();
        let (matcher, infos) = Matcher::load(&specs, &self.cache, max);
        let ms = start.elapsed().as_millis() as u64;
        tracing::info!(
            entries = matcher.entries(),
            kib = matcher.bytes() / 1024,
            ms,
            "Safe Browsing lists loaded"
        );
        *write(&self.matcher) = Arc::new(matcher);
        *write(&self.infos) = infos;
        *write(&self.load_ms) = Some(ms);
        self.loaded.store(true, Ordering::Release);
    }

    pub fn settings(&self) -> Settings {
        read(&self.settings).clone()
    }

    /// Applies new settings: a changed set of lists is reloaded (and downloaded when stale) in
    /// the background.
    pub fn set_settings(self: &Arc<Self>, settings: Settings) {
        let changed = {
            let old = read(&self.settings);
            old.lists != settings.lists || old.max_memory_bytes != settings.max_memory_bytes
        };
        *write(&self.settings) = settings;
        if changed {
            let worker = Arc::clone(self);
            let spawned = std::thread::Builder::new().name("safebrowsing-load".into()).spawn(move || {
                worker.reload();
                worker.update_if_stale();
            });
            if let Err(e) = spawned {
                tracing::warn!("could not reload the Safe Browsing lists: {e}");
            }
        }
    }

    /// The loaded tables (cheap to clone).
    pub fn matcher(&self) -> Arc<Matcher> {
        Arc::clone(&read(&self.matcher))
    }

    /// What Settings shows of each configured list.
    pub fn list_infos(&self) -> Vec<ListInfo> {
        read(&self.infos).clone()
    }

    /// Milliseconds the last cache load took.
    pub fn load_ms(&self) -> Option<u64> {
        *read(&self.load_ms)
    }

    /// When a list was last downloaded (`downloaded.stamp`, unix seconds).
    pub fn updated_at(&self) -> Option<u64> {
        self.cache.downloaded_at()
    }

    // ---- exceptions ------------------------------------------------------------------

    /// Whether the user chose to visit `host` anyway.
    pub fn is_excepted(&self, host: &str) -> bool {
        let host = host.to_ascii_lowercase();
        read(&self.settings).exceptions.contains(&host)
            || read(&self.session).contains(&host)
            || read(&self.private).contains(&host)
    }

    /// Lets the host through for `scope` (permanent exceptions are in the settings).
    pub fn add_exception(&self, host: &str, scope: Scope) {
        let host = host.to_ascii_lowercase();
        match scope {
            Scope::Session => write(&self.session).insert(host),
            Scope::Private => write(&self.private).insert(host),
        };
    }

    /// Forgets the exceptions made in private tabs.
    pub fn clear_private_exceptions(&self) {
        write(&self.private).clear();
    }

    /// Forgets the session's exceptions for this host (the settings' list is the app's).
    pub fn remove_session_exception(&self, host: &str) {
        let host = host.to_ascii_lowercase();
        write(&self.session).remove(&host);
        write(&self.private).remove(&host);
    }

    // ---- decisions -------------------------------------------------------------------

    /// What to do about a request for `url` made `from` a page (`page_url`, for downloads: the
    /// page the file was linked from). Safe on any thread.
    pub fn decide(&self, url: &str, page_url: &str, context: Context) -> Action {
        let (enabled, subframes, heuristics) = {
            let s = read(&self.settings);
            (s.enabled, s.check_subframes, s.heuristics)
        };
        if !enabled
            || !(url.starts_with("http://") || url.starts_with("https://") || url.starts_with("ftp://"))
        {
            return Action::Allow;
        }
        // Pages load a lot of resources: without the switch they cost nothing.
        if matches!(context, Context::Subframe | Context::Subresource) && !subframes {
            return Action::Allow;
        }
        let Some(target) = host::target(url) else { return Action::Allow };
        if self.is_excepted(&target.host) {
            return Action::Allow;
        }
        let matcher = self.matcher();
        let hit = matcher.lookup(&target);
        match context {
            Context::MainFrame => {
                if let Some(hit) = hit {
                    return Action::Interstitial(warning(url, &target.host, hit));
                }
                if heuristics && let Some(finding) = heuristics::check(url) {
                    return Action::Interstitial(heuristic_warning(url, &target.host, finding));
                }
                Action::Allow
            }
            Context::Subframe => hit.map_or(Action::Allow, |h| Action::Block(warning(url, &target.host, h))),
            // Pages load plenty of resources from many hosts: only malware is worth refusing here,
            // and only when asked for (the same switch as frames).
            Context::Subresource => match hit {
                Some(h) if h.kind == Kind::Malware => Action::Block(warning(url, &target.host, h)),
                _ => Action::Allow,
            },
            Context::Download => {
                if let Some(hit) = hit {
                    return Action::Block(warning(url, &target.host, hit));
                }
                // A file offered by a known malware page (the exception covers its host).
                let from = host::target(page_url).filter(|t| !self.is_excepted(&t.host));
                match from.and_then(|t| matcher.lookup(&t).map(|h| (t, h))) {
                    Some((t, h)) if h.kind == Kind::Malware => Action::Block(warning(url, &t.host, h)),
                    _ => Action::Allow,
                }
            }
        }
    }

    /// The warning for an address that is on a list or looks deceptive, whatever the user's
    /// exceptions (for the page-info popover: "Blocked by Safe Browsing" while an exception
    /// is in force).
    pub fn would_warn(&self, url: &str) -> Option<Warning> {
        let target = host::target(url)?;
        if let Some(hit) = self.matcher().lookup(&target) {
            return Some(warning(url, &target.host, hit));
        }
        heuristics::check(url).map(|f| heuristic_warning(url, &target.host, f))
    }
}

fn warning(url: &str, host: &str, hit: Hit) -> Warning {
    Warning {
        kind: hit.kind.into(),
        url: url.to_owned(),
        host: host.to_owned(),
        matched: hit.matched,
        list: hit.list,
        report_url: hit.report_url,
        list_updated: hit.fetched,
    }
}

fn heuristic_warning(url: &str, host: &str, finding: heuristics::Finding) -> Warning {
    use heuristics::Finding;
    let (kind, matched) = match finding {
        Finding::HostInUserInfo(user) => (WarningKind::Deceptive, user),
        Finding::MixedScripts(name) => (WarningKind::Lookalike, name),
        Finding::Lookalike(site) => (WarningKind::Lookalike, site),
    };
    Warning {
        kind,
        url: url.to_owned(),
        host: host.to_owned(),
        matched,
        list: String::new(),
        report_url: String::new(),
        list_updated: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(name: &str, url: &str, kind: Kind) -> ListSpec {
        ListSpec {
            name: name.into(),
            url: url.into(),
            kind,
            enabled: true,
            report_url: "https://tracker.example/".into(),
        }
    }

    /// A Safe Browsing with these lists (name, kind, text) cached in a fresh directory.
    fn with_lists(tag: &str, lists: &[(&str, Kind, &str)]) -> (Arc<SafeBrowsing>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("axion-sb-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let cache = cache::Cache::new(dir.clone());
        let mut settings = Settings::default();
        for (name, kind, text) in lists {
            let s = spec(name, &format!("https://lists.example/{name}"), *kind);
            let entries = parse::parse_list(text);
            cache.write(&s.url, &cache::ListData { kind: *kind, fetched: 1_800_000_000, entries }).unwrap();
            settings.lists.push(s);
        }
        (SafeBrowsing::new_offline(dir.clone(), settings), dir)
    }

    #[test]
    fn main_frame_hits_get_an_interstitial_of_the_lists_kind() {
        let (sb, dir) = with_lists(
            "kinds",
            &[
                ("phish", Kind::Phishing, "phish.example\n"),
                ("mal", Kind::Malware, "mal.example\n"),
                ("pup", Kind::Unwanted, "pup.example\n"),
            ],
        );
        for (url, kind, list) in [
            ("https://phish.example/a", WarningKind::Phishing, "phish"),
            ("http://sub.mal.example/", WarningKind::Malware, "mal"),
            ("https://pup.example/", WarningKind::Unwanted, "pup"),
        ] {
            let Action::Interstitial(w) = sb.decide(url, url, Context::MainFrame) else { panic!("{url}") };
            assert_eq!((w.kind, w.list.as_str()), (kind, list), "{url}");
            assert_eq!(w.list_updated, 1_800_000_000);
            assert_eq!(w.report_url, "https://tracker.example/");
        }
        assert_eq!(
            sb.decide("https://fine.example/", "https://fine.example/", Context::MainFrame),
            Action::Allow
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn frames_downloads_and_resources_are_blocked_not_asked_about() {
        let (sb, dir) = with_lists(
            "ctx",
            &[
                ("phish", Kind::Phishing, "phish.example\n"),
                ("mal", Kind::Malware, "mal.example\nhttp://files.example/x.exe\n"),
            ],
        );
        let page = "https://news.example/";
        assert!(matches!(sb.decide("https://phish.example/", page, Context::Subframe), Action::Block(_)));
        assert!(matches!(
            sb.decide("https://mal.example/a.js", page, Context::Subresource),
            Action::Block(_)
        ));
        // Phishing hosts are not refused as plain resources (only as pages and frames).
        assert_eq!(sb.decide("https://phish.example/a.png", page, Context::Subresource), Action::Allow);
        assert!(matches!(
            sb.decide("https://phish.example/f.zip", page, Context::Download),
            Action::Block(_)
        ));
        assert!(matches!(sb.decide("http://files.example/x.exe", page, Context::Download), Action::Block(_)));
        assert_eq!(sb.decide("http://files.example/y.exe", page, Context::Download), Action::Allow);
        // A clean file from a page on a listed malware host is blocked too (by its page).
        assert!(matches!(
            sb.decide("https://cdn.example/f.zip", "https://mal.example/get", Context::Download),
            Action::Block(w) if w.host == "mal.example"
        ));
        assert_eq!(
            sb.decide("https://cdn.example/f.zip", "https://phish.example/get", Context::Download),
            Action::Allow
        );
        // The main-frame request of the same address warns instead.
        assert!(matches!(
            sb.decide("https://mal.example/", page, Context::MainFrame),
            Action::Interstitial(_)
        ));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn the_switches_turn_checks_off() {
        let (sb, dir) = with_lists("switch", &[("mal", Kind::Malware, "mal.example\n")]);
        let mut s = sb.settings();
        s.check_subframes = false;
        *write(&sb.settings) = s.clone();
        assert_eq!(sb.decide("https://mal.example/", "", Context::Subframe), Action::Allow);
        assert_eq!(sb.decide("https://mal.example/x.js", "", Context::Subresource), Action::Allow);
        assert!(matches!(sb.decide("https://mal.example/", "", Context::MainFrame), Action::Interstitial(_)));
        s.enabled = false;
        *write(&sb.settings) = s;
        assert_eq!(sb.decide("https://mal.example/", "", Context::MainFrame), Action::Allow);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn exceptions_let_a_host_through_by_scope() {
        let (sb, dir) =
            with_lists("exc", &[("phish", Kind::Phishing, "phish.example\nother.example\nthird.example\n")]);
        let blocked = |sb: &SafeBrowsing, url| {
            matches!(sb.decide(url, url, Context::MainFrame), Action::Interstitial(_))
        };
        assert!(blocked(&sb, "https://phish.example/"));
        sb.add_exception("Phish.Example", Scope::Session);
        assert!(!blocked(&sb, "https://phish.example/"));
        assert!(sb.is_excepted("phish.example"));
        // Only that host, not its siblings or parent.
        assert!(blocked(&sb, "https://other.example/"));
        sb.add_exception("other.example", Scope::Private);
        assert!(!blocked(&sb, "https://other.example/"));
        sb.clear_private_exceptions();
        assert!(blocked(&sb, "https://other.example/"));
        assert!(!blocked(&sb, "https://phish.example/"), "session exceptions stay");
        // Permanent ones come with the settings.
        let mut s = sb.settings();
        s.exceptions.push("third.example".into());
        *write(&sb.settings) = s;
        assert!(!blocked(&sb, "https://third.example/"));
        // The popover still sees why the page would have been blocked.
        assert_eq!(sb.would_warn("https://phish.example/").map(|w| w.kind), Some(WarningKind::Phishing));
        sb.remove_session_exception("phish.example");
        assert!(blocked(&sb, "https://phish.example/"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn heuristics_warn_gently_and_can_be_excepted_or_off() {
        let (sb, dir) = with_lists("heur", &[]);
        let url = "https://paypal.com@evil.example/login";
        let Action::Interstitial(w) = sb.decide(url, url, Context::MainFrame) else { panic!("no warning") };
        assert_eq!((w.kind, w.matched.as_str(), w.list.as_str()), (WarningKind::Deceptive, "paypal.com", ""));
        assert!(w.kind.is_heuristic());
        // Never for frames or downloads.
        assert_eq!(sb.decide(url, url, Context::Subframe), Action::Allow);
        sb.add_exception("evil.example", Scope::Session);
        assert_eq!(sb.decide(url, url, Context::MainFrame), Action::Allow);
        let mut s = sb.settings();
        s.heuristics = false;
        *write(&sb.settings) = s;
        sb.remove_session_exception("evil.example");
        assert_eq!(sb.decide(url, url, Context::MainFrame), Action::Allow);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn other_schemes_are_never_looked_at() {
        let (sb, dir) = with_lists("scheme", &[("l", Kind::Malware, "a.example\n")]);
        for url in [
            "about:blank",
            "axion://warning/",
            "file:///a.example",
            "data:text/html,a.example",
            "view-source:https://a.example/",
        ] {
            assert_eq!(sb.decide(url, url, Context::MainFrame), Action::Allow, "{url}");
        }
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn warning_kinds_have_names() {
        for k in [
            WarningKind::Phishing,
            WarningKind::Malware,
            WarningKind::Unwanted,
            WarningKind::Deceptive,
            WarningKind::Lookalike,
        ] {
            assert_eq!(WarningKind::from_name(k.name()), Some(k));
        }
        assert_eq!(WarningKind::from_name("x"), None);
    }
}

//! HTTPS-first / HTTPS-only: which `http://` addresses are upgraded, when an upgrade is given up
//! on (the site has no HTTPS), and the request policy that does the upgrading. The interstitial
//! sheets themselves (certificate errors, "no HTTPS") are built in `browser/dialogs.rs` from the
//! texts here. Everything but [`UpgradePolicy`]'s trait impl is pure and tested.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axion_config::HttpsMode;
use axion_engine::{
    CertErrorKind, NavigationRequest, RequestPolicy, RequestVerdict, ResourceKind, ResourceRequest,
};
use axion_i18n::tr;

/// The host of an `http://` or `https://` URL, lower case, without port or brackets' port.
pub fn host_of(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = if authority.starts_with('[') {
        authority.split_once(']').map(|(h, _)| format!("{h}]"))?
    } else {
        authority.split(':').next()?.to_owned()
    };
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

/// Addresses that are never upgraded: this computer, private networks, bare IPs and
/// single-label names (a router, a printer: they have no certificates).
pub fn is_local_host(host: &str) -> bool {
    if host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".lan")
        || host.ends_with(".internal")
        || host.ends_with(".home.arpa")
    {
        return true;
    }
    if host.starts_with('[') {
        return true;
    }
    if host.chars().all(|c| c.is_ascii_digit() || c == '.') && host.contains('.') {
        return true;
    }
    !host.contains('.')
}

/// The `https://` address to try before `url`, if `url` is an upgradable `http://` address.
pub fn https_version(url: &str) -> Option<String> {
    let rest = url.strip_prefix("http://")?;
    let host = host_of(url)?;
    if is_local_host(&host) {
        return None;
    }
    // An explicit port 80 means "the default": the https default is 443.
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(authority_end);
    let authority = authority.strip_suffix(":80").unwrap_or(authority);
    Some(format!("https://{authority}{tail}"))
}

/// Network errors after which an upgrade is given up on: the site has no (working) HTTPS.
/// (Certificate errors are not among them: those get their own page.)
pub fn should_fall_back(code: i32) -> bool {
    // Closed, reset, refused, timed out (twice), SSL protocol / cipher mismatch, unreachable,
    // empty response.
    matches!(code, -100 | -101 | -102 | -7 | -118 | -107 | -113 | -109 | -324)
}

/// What the state of one upgraded navigation is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upgraded {
    pub http_url: String,
    pub since: Instant,
}

#[derive(Default)]
struct Inner {
    mode: HttpsMode,
    /// `https://…` address we sent a page to instead of its `http://…` -> what it was.
    upgraded: HashMap<String, Upgraded>,
    /// Hosts that have no HTTPS, until when.
    http_hosts: HashMap<String, Instant>,
    /// Hosts the user chose to open over HTTP in HTTPS-only mode.
    allowed: HashMap<String, Instant>,
    fallback_for: Duration,
}

/// The upgrade rules and their state, shared between the request policy (any thread) and the
/// browser (main thread).
#[derive(Clone, Default)]
pub struct HttpsState(Arc<Mutex<Inner>>);

impl HttpsState {
    pub fn new(mode: HttpsMode, fallback_for: Duration) -> Self {
        let state = Self::default();
        state.configure(mode, fallback_for);
        state
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn configure(&self, mode: HttpsMode, fallback_for: Duration) {
        let mut inner = self.lock();
        inner.mode = mode;
        inner.fallback_for = fallback_for;
    }

    pub fn mode(&self) -> HttpsMode {
        self.lock().mode
    }

    /// The address to load instead of `url` (a main-frame `http://` navigation), remembering the
    /// upgrade so a failure can undo it.
    pub fn upgrade(&self, url: &str, now: Instant) -> Option<String> {
        let mut inner = self.lock();
        if inner.mode == HttpsMode::Off {
            return None;
        }
        let https = https_version(url)?;
        let host = host_of(url)?;
        if inner.http_hosts.get(&host).is_some_and(|until| *until > now)
            || inner.allowed.get(&host).is_some_and(|until| *until > now)
        {
            return None;
        }
        inner.upgraded.insert(https.clone(), Upgraded { http_url: url.to_owned(), since: now });
        // Old entries of pages nobody waits for any more.
        inner.upgraded.retain(|_, u| now.duration_since(u.since) < Duration::from_secs(300));
        Some(https)
    }

    /// The main-frame load of `url` failed with `code`: what to do if `url` was an upgrade.
    pub fn failed(&self, url: &str, code: i32, now: Instant) -> Option<Fallback> {
        if !should_fall_back(code) {
            return None;
        }
        let mut inner = self.lock();
        let up = inner.upgraded.remove(url)?;
        let host = host_of(&up.http_url)?;
        let only = inner.mode == HttpsMode::Only;
        // HTTPS-only waits for the user's say (`allow_http`) before the host goes unencrypted.
        if !only {
            let until = now + inner.fallback_for;
            inner.http_hosts.insert(host.clone(), until);
        }
        Some(Fallback { http_url: up.http_url, host, only })
    }

    /// The upgrade of `https_url` that is still under way.
    #[cfg(test)]
    pub fn pending(&self, https_url: &str) -> Option<Upgraded> {
        self.lock().upgraded.get(https_url).cloned()
    }

    /// Upgraded addresses still waiting for an answer after `limit`.
    pub fn expired(&self, now: Instant, limit: Duration) -> Vec<String> {
        self.lock()
            .upgraded
            .iter()
            .filter(|(_, u)| now.duration_since(u.since) > limit)
            .map(|(url, _)| url.clone())
            .collect()
    }

    /// The page loaded: forgets its upgrade.
    pub fn loaded(&self, https_url: &str) {
        self.lock().upgraded.remove(https_url);
    }

    /// The user chose to open `host` over HTTP (HTTPS-only's warning): no upgrade for a while.
    pub fn allow_http(&self, host: &str, now: Instant) {
        let mut inner = self.lock();
        let until = now + inner.fallback_for.max(Duration::from_secs(60));
        inner.allowed.insert(host.to_owned(), until);
        inner.http_hosts.insert(host.to_owned(), until);
    }
}

/// An upgrade that failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fallback {
    pub http_url: String,
    pub host: String,
    /// HTTPS-only: the user must agree before the site is loaded over HTTP.
    pub only: bool,
}

/// Sends `http://` page loads to `https://` (see [`HttpsState`]) and leaves every other
/// decision to the policy it wraps (Shields).
pub struct UpgradePolicy {
    pub inner: Arc<dyn RequestPolicy>,
    pub state: HttpsState,
}

impl RequestPolicy for UpgradePolicy {
    fn check_request(&self, request: &ResourceRequest<'_>) -> RequestVerdict {
        if request.kind == ResourceKind::Document
            && request.url.starts_with("http://")
            && let Some(https) = self.state.upgrade(request.url, Instant::now())
        {
            return RequestVerdict::Redirect(https);
        }
        self.inner.check_request(request)
    }

    fn allow_cookies(&self, url: &str, page_url: &str) -> bool {
        self.inner.allow_cookies(url, page_url)
    }

    fn allow_navigation(&self, navigation: &NavigationRequest<'_>) -> bool {
        self.inner.allow_navigation(navigation)
    }

    fn allow_navigation_initiator(&self, page_url: &str, initiator: &str, url: &str) -> bool {
        self.inner.allow_navigation_initiator(page_url, initiator, url)
    }

    fn page_script(&self, url: &str, page_url: &str) -> Option<String> {
        self.inner.page_script(url, page_url)
    }

    fn allow_popup(
        &self,
        opener_url: &str,
        opener_frame: Option<&str>,
        url: &str,
        user_gesture: bool,
    ) -> bool {
        self.inner.allow_popup(opener_url, opener_frame, url, user_gesture)
    }
}

/// The page script that sets `navigator.globalPrivacyControl` (Global Privacy Control) while
/// `[security] send_gpc` is on.
pub fn gpc_script(on: bool) -> &'static str {
    if on {
        "try { Object.defineProperty(Navigator.prototype, 'globalPrivacyControl', { get() { return true; }, configurable: true, enumerable: true }); } catch (e) {}"
    } else {
        ""
    }
}

/// The headline and the explanation of a certificate error.
pub fn certificate_texts(kind: CertErrorKind, host: &str) -> (String, String) {
    let title = if kind.is_fatal() {
        tr("This site's certificate was revoked").to_owned()
    } else {
        tr("Your connection is not private").to_owned()
    };
    let why = match kind {
        CertErrorKind::UntrustedIssuer => axion_i18n::tr_fmt!(
            "The certificate of {host} was not issued by an authority this computer trusts. Someone may be intercepting the connection, or the site vouches for itself.",
            host = host
        ),
        CertErrorKind::WrongHost => axion_i18n::tr_fmt!(
            "The certificate sent by this server is for another site, not {host}. Someone may be impersonating it.",
            host = host
        ),
        CertErrorKind::Expired => axion_i18n::tr_fmt!(
            "The certificate of {host} has expired. The site may be misconfigured, or your computer's clock may be wrong.",
            host = host
        ),
        CertErrorKind::NotYetValid => axion_i18n::tr_fmt!(
            "The certificate of {host} is not valid yet. Check that your computer's date and time are correct.",
            host = host
        ),
        CertErrorKind::Revoked => axion_i18n::tr_fmt!(
            "The authority that issued the certificate of {host} has revoked it. Do not trust this site.",
            host = host
        ),
        CertErrorKind::Weak => axion_i18n::tr_fmt!(
            "The certificate of {host} uses weak encryption that attackers can break.",
            host = host
        ),
        CertErrorKind::Other => {
            axion_i18n::tr_fmt!("The certificate of {host} could not be verified.", host = host)
        }
    };
    (title, why)
}

/// "Jan 5, 2026" style date of a Unix time (UTC) for certificate details.
pub fn date_text(unix: i64) -> String {
    if unix == 0 {
        return String::new();
    }
    let days = unix.div_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Days since 1970-01-01 -> (year, month, day), proleptic Gregorian (Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts() {
        assert_eq!(host_of("http://Example.com/a").as_deref(), Some("example.com"));
        assert_eq!(host_of("https://user@example.com:8443/").as_deref(), Some("example.com"));
        assert_eq!(host_of("http://[::1]:8080/").as_deref(), Some("[::1]"));
        assert_eq!(host_of("ftp://example.com"), None);
    }

    #[test]
    fn local_hosts_are_not_upgraded() {
        for h in ["localhost", "foo.localhost", "router", "192.168.1.1", "127.0.0.1", "nas.local", "[::1]"] {
            assert!(is_local_host(h), "{h}");
        }
        assert!(!is_local_host("example.com"));
        assert!(!is_local_host("a.b.example.org"));
    }

    #[test]
    fn upgrades_http_only() {
        assert_eq!(https_version("http://example.com/a?b#c").as_deref(), Some("https://example.com/a?b#c"));
        assert_eq!(https_version("http://example.com:80/x").as_deref(), Some("https://example.com/x"));
        assert_eq!(https_version("http://example.com:8080/x").as_deref(), Some("https://example.com:8080/x"));
        assert_eq!(https_version("http://example.com").as_deref(), Some("https://example.com"));
        assert_eq!(https_version("https://example.com"), None);
        assert_eq!(https_version("http://localhost:3000/"), None);
        assert_eq!(https_version("http://192.168.0.2/"), None);
    }

    #[test]
    fn only_connection_errors_fall_back() {
        for code in [-102, -101, -100, -107, -118, -109, -324] {
            assert!(should_fall_back(code), "{code}");
        }
        for code in [-200, -202, -105, -3, -6, -201] {
            assert!(!should_fall_back(code), "{code}");
        }
    }

    #[test]
    fn upgrade_then_failure_falls_back_and_remembers() {
        let state = HttpsState::new(HttpsMode::First, Duration::from_secs(600));
        let t0 = Instant::now();
        let https = state.upgrade("http://example.com/x", t0).unwrap();
        assert_eq!(https, "https://example.com/x");
        assert!(state.pending(&https).is_some());
        // A certificate error is not a fallback.
        assert_eq!(state.failed(&https, -202, t0), None);
        let fb = state.failed(&https, -102, t0).unwrap();
        assert_eq!(
            fb,
            Fallback { http_url: "http://example.com/x".into(), host: "example.com".into(), only: false }
        );
        // The host stays on http for a while, then is tried again.
        assert_eq!(state.upgrade("http://example.com/y", t0 + Duration::from_secs(5)), None);
        assert!(state.upgrade("http://example.com/y", t0 + Duration::from_secs(601)).is_some());
    }

    #[test]
    fn off_never_upgrades_and_only_asks() {
        let off = HttpsState::new(HttpsMode::Off, Duration::from_secs(60));
        assert_eq!(off.upgrade("http://example.com/", Instant::now()), None);
        let only = HttpsState::new(HttpsMode::Only, Duration::from_secs(60));
        let t = Instant::now();
        let https = only.upgrade("http://example.com/", t).unwrap();
        assert!(only.failed(&https, -102, t).unwrap().only);
        only.allow_http("example.com", t);
        assert_eq!(only.upgrade("http://example.com/", t + Duration::from_secs(1)), None);
    }

    #[test]
    fn slow_upgrades_expire() {
        let state = HttpsState::new(HttpsMode::First, Duration::from_secs(60));
        let t = Instant::now();
        let https = state.upgrade("http://example.com/", t).unwrap();
        assert!(state.expired(t + Duration::from_secs(2), Duration::from_secs(6)).is_empty());
        assert_eq!(state.expired(t + Duration::from_secs(7), Duration::from_secs(6)), vec![https]);
    }

    #[test]
    fn loaded_pages_forget_their_upgrade() {
        let state = HttpsState::new(HttpsMode::First, Duration::from_secs(60));
        let https = state.upgrade("http://example.com/", Instant::now()).unwrap();
        state.loaded(&https);
        assert_eq!(state.failed(&https, -102, Instant::now()), None);
    }

    #[test]
    fn dates() {
        assert_eq!(date_text(0), "");
        assert_eq!(date_text(86_400), "1970-01-02");
        assert_eq!(date_text(1_767_225_600), "2026-01-01");
        assert_eq!(date_text(951_782_400), "2000-02-29");
    }
}

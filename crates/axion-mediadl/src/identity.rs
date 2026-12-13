//! Who a download pretends to be: the request the page's own player made, as a browser sends it.
//!
//! A hoster's hotlink protection looks at the `Referer`, the `Origin`, the `User-Agent`, the
//! cookies of its host (with the `SameSite` rules a browser applies) and sometimes at custom
//! headers a player adds. [`Identity::request_headers`] builds exactly that set for one
//! request; it is the same for the manifest and for every segment and key.
//!
//! When the request goes through the browser's own network stack (see
//! [`crate::Transport::managed`]), the stack adds the user agent, the cookies and the client
//! hints itself, and only what the page's request carried on top of that is added here.

use std::sync::Arc;

use crate::transport::Transport;

/// A cookie of the browsing profile (what the engine lists).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cookie {
    pub name: String,
    pub value: String,
    /// With a leading `.` it is a domain cookie (subdomains too), else a host cookie.
    pub domain: String,
    pub path: String,
    pub secure: bool,
    /// Chromium's `SameSite` value (0 unspecified, 1 none, 2 lax, 3 strict).
    pub same_site: i32,
}

/// The host of an address, lower case, without port and credentials.
pub fn host_of(url: &str) -> String {
    let Some((_, rest)) = url.split_once("://") else { return String::new() };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    // `[::1]:80` keeps its brackets; `host:80` loses the port.
    let host = if host.starts_with('[') {
        host.split(']').next().map_or(host, |h| &host[..=h.len()])
    } else {
        host.split(':').next().unwrap_or_default()
    };
    host.to_ascii_lowercase()
}

/// The registrable domain of a host, approximately (the last two labels, three under the
/// common two-level suffixes). An address stays itself. Enough to tell "same site" from
/// "cross site" for the `SameSite` rules without a public suffix list.
pub fn site_of(host: &str) -> String {
    if host.is_empty() || host.parse::<std::net::IpAddr>().is_ok() || host.starts_with('[') {
        return host.to_owned();
    }
    const SECOND_LEVEL: [&str; 8] = ["co", "com", "org", "net", "gov", "edu", "ac", "ne"];
    let labels: Vec<&str> = host.split('.').collect();
    let n = labels.len();
    let take = if n >= 3
        && labels[n - 2].len() <= 3
        && SECOND_LEVEL.contains(&labels[n - 2])
        && labels[n - 1].len() == 2
    {
        3
    } else {
        2
    };
    labels[n.saturating_sub(take)..].join(".")
}

/// Whether a request to `url` made by a page at `initiator` is cross-site (a browser leaves
/// out `SameSite=Lax` and `Strict` cookies then). No initiator: the request stands alone and
/// counts as same-site.
pub fn cross_site(initiator: &str, url: &str) -> bool {
    let from = host_of(initiator);
    !from.is_empty() && site_of(&from) != site_of(&host_of(url))
}

impl Cookie {
    /// Whether a request to `url` carries this cookie (domain, path and `Secure`).
    pub fn matches(&self, url: &str) -> bool {
        let Some((scheme, rest)) = url.split_once("://") else { return false };
        // `localhost` counts as a secure context for `Secure` cookies, as in a browser.
        let host = host_of(url);
        if self.secure && scheme != "https" && host != "localhost" {
            return false;
        }
        let path = match rest.find(['/', '?', '#']) {
            Some(i) => &rest[i..],
            None => "/",
        };
        let path = path.split(['?', '#']).next().unwrap_or("/");
        let domain = self.domain.to_ascii_lowercase();
        let host_ok = match domain.strip_prefix('.') {
            Some(d) => host == d || host.ends_with(&format!(".{d}")),
            None => host == domain,
        };
        let cookie_path = if self.path.is_empty() { "/" } else { self.path.as_str() };
        let path_ok = path == cookie_path
            || (path.starts_with(cookie_path)
                && (cookie_path.ends_with('/') || path[cookie_path.len()..].starts_with('/')));
        host_ok && path_ok
    }

    /// Whether a browser sends this cookie with a request to `url` that a page at `initiator`
    /// made: it matches, and a cross-site request leaves out `Lax`, `Strict` and unspecified
    /// (= `Lax`) cookies.
    pub fn sent_with(&self, url: &str, initiator: &str) -> bool {
        self.matches(url) && (self.same_site == 1 || !cross_site(initiator, url))
    }
}

/// What a request from the page carried that a host may check.
#[derive(Clone, Debug, Default)]
pub struct Identity {
    /// The page or frame that showed the video (empty: none is sent).
    pub referer: String,
    /// Other addresses to try after a 401/403 (the page's own address when the frame's did not
    /// work): the retry "with the page's headers".
    pub fallback_referers: Vec<String>,
    /// The browser's user agent (empty: a generic one). Only used when no managed transport is
    /// set (which brings the engine's own).
    pub user_agent: String,
    /// `Accept-Language` (empty: none). Same as `user_agent`.
    pub accept_language: String,
    /// The profile's cookies (only used without a managed transport, which has the store).
    pub cookies: Vec<Cookie>,
    /// Headers the page's own request for the video carried (`Origin`, `Accept`, custom ones),
    /// replayed on the manifest and every segment. Empty: nothing is known; the `Origin` is
    /// then derived from the referer.
    pub headers: Vec<(String, String)>,
    /// The browser's network stack, when there is one (see [`crate::Transport`]).
    pub transport: Option<Arc<dyn Transport>>,
}

/// Headers the downloader owns: the connection and body framing, and the ones the caller picks
/// per request.
const OWN: [&str; 14] = [
    "host",
    "cookie",
    "range",
    "content-length",
    "content-type",
    "connection",
    "accept-encoding",
    "transfer-encoding",
    "if-range",
    "if-none-match",
    "if-modified-since",
    "te",
    "upgrade",
    "keep-alive",
];

/// Added by the browser itself on every request: never replayed from a capture.
const BROWSER_MANAGED: [&str; 2] = ["user-agent", "referer"];

pub const DEFAULT_USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/156.0.0.0 Safari/537.36";

impl Identity {
    /// The referer for attempt `n`: 0 is the frame's, then the fallbacks.
    pub fn referer_at(&self, n: usize) -> &str {
        if n == 0 { &self.referer } else { self.fallback_referers.get(n - 1).map_or("", String::as_str) }
    }

    /// The headers of one request to `url`.
    ///
    /// `managed`: the transport is the browser's stack (it adds the user agent, cookies and
    /// client hints). `referer` is the page address to present. `range` is `(first, last)`.
    pub fn request_headers(
        &self,
        url: &str,
        referer: &str,
        range: Option<(u64, Option<u64>)>,
        managed: bool,
    ) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        let captured = |name: &str| {
            self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.clone())
        };
        let has_referer = referer.starts_with("http");
        if has_referer {
            out.push(("Referer".into(), referer.to_owned()));
        }
        // The Origin the page's request had; without a capture, what a player on the
        // referer's page sends. (A capture without one means the page sent none.)
        let origin = if self.headers.is_empty() {
            axion_media::origin_of(referer)
        } else {
            captured("origin").unwrap_or_default()
        };
        if !origin.is_empty() {
            out.push(("Origin".into(), origin));
        }
        for (name, value) in &self.headers {
            let lower = name.to_ascii_lowercase();
            if OWN.contains(&lower.as_str())
                || BROWSER_MANAGED.contains(&lower.as_str())
                || lower == "origin"
                || value.is_empty()
            {
                continue;
            }
            // The stack's own language header stands (the page's may be an older choice).
            if managed && lower == "accept-language" {
                continue;
            }
            out.push((name.clone(), value.clone()));
        }
        if let Some((from, to)) = range {
            let value = match to {
                Some(to) => format!("bytes={from}-{to}"),
                None => format!("bytes={from}-"),
            };
            out.push(("Range".into(), value));
        }
        if managed {
            return out;
        }
        // Without the browser's stack: what it would add.
        let ua = if self.user_agent.is_empty() { DEFAULT_USER_AGENT } else { self.user_agent.as_str() };
        out.push(("User-Agent".into(), ua.to_owned()));
        let present =
            |out: &[(String, String)], name: &str| out.iter().any(|(k, _)| k.eq_ignore_ascii_case(name));
        if !present(&out, "accept") {
            out.push(("Accept".into(), "*/*".into()));
        }
        if !self.accept_language.is_empty() && !present(&out, "accept-language") {
            out.push(("Accept-Language".into(), self.accept_language.clone()));
        }
        if has_referer && !present(&out, "sec-fetch-site") {
            let site = if host_of(referer) == host_of(url) {
                "same-origin"
            } else if site_of(&host_of(referer)) == site_of(&host_of(url)) {
                "same-site"
            } else {
                "cross-site"
            };
            out.push(("Sec-Fetch-Site".into(), site.into()));
            // A `<video>` element's request (a script-made one says `cors`/`empty` in the
            // capture and is kept as it was).
            out.push(("Sec-Fetch-Mode".into(), "no-cors".into()));
            out.push(("Sec-Fetch-Dest".into(), "video".into()));
        }
        let cookie = self
            .cookies
            .iter()
            .filter(|c| c.sent_with(url, referer))
            .map(|c| format!("{}={}", c.name, c.value))
            .collect::<Vec<_>>()
            .join("; ");
        if !cookie.is_empty() {
            out.push(("Cookie".into(), cookie));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cookie(domain: &str, path: &str, secure: bool, same_site: i32) -> Cookie {
        Cookie {
            name: "a".into(),
            value: "1".into(),
            domain: domain.into(),
            path: path.into(),
            secure,
            same_site,
        }
    }

    fn get<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    #[test]
    fn cookies_match_like_a_browsers_do() {
        let domain = cookie(".example.com", "/", false, 0);
        assert!(domain.matches("https://cdn.example.com/v/x.mp4?a=1"));
        assert!(domain.matches("http://example.com:8080/"));
        assert!(!domain.matches("https://notexample.com/"));
        let host = cookie("example.com", "/video", false, 0);
        assert!(host.matches("https://example.com/video/1.ts"));
        assert!(host.matches("https://example.com/video"));
        assert!(!host.matches("https://example.com/videos/1.ts"));
        assert!(!host.matches("https://cdn.example.com/video/1.ts"));
        let secure = cookie(".example.com", "/", true, 0);
        assert!(!secure.matches("http://example.com/"));
        assert!(secure.matches("https://example.com/"));
    }

    #[test]
    fn hosts_and_sites() {
        assert_eq!(host_of("https://User:pw@Cdn.Example.com:8443/x?y"), "cdn.example.com");
        assert_eq!(host_of("http://[::1]:80/x"), "[::1]");
        assert_eq!(site_of("cdn.example.com"), "example.com");
        assert_eq!(site_of("a.b.example.co.uk"), "example.co.uk");
        assert_eq!(site_of("127.0.0.1"), "127.0.0.1");
        assert!(cross_site("https://aniworld.to/anime/x", "https://cdn.voe.example/v.mp4"));
        assert!(!cross_site("https://www.example.com/a", "https://cdn.example.com/v.mp4"));
        assert!(!cross_site("", "https://cdn.example.com/v.mp4"));
    }

    #[test]
    fn same_site_cookies_follow_the_browsers_rule() {
        let none = cookie(".cdn.example", "/", true, 1);
        let lax = cookie(".cdn.example", "/", true, 2);
        let unspecified = cookie(".cdn.example", "/", true, 0);
        let strict = cookie(".cdn.example", "/", true, 3);
        let url = "https://v.cdn.example/a.mp4";
        // Embedded on another site: only `SameSite=None` travels.
        assert!(none.sent_with(url, "https://embedder.example/page"));
        for c in [&lax, &unspecified, &strict] {
            assert!(!c.sent_with(url, "https://embedder.example/page"));
        }
        // On its own site everything travels.
        for c in [&none, &lax, &unspecified, &strict] {
            assert!(c.sent_with(url, "https://www.cdn.example/watch"));
        }
    }

    #[test]
    fn a_capture_is_replayed_and_a_missing_one_derives_the_origin() {
        let mut id = Identity { referer: "https://embed.example/e/1".into(), ..Default::default() };
        let h = id.request_headers("https://cdn.example/v.mp4", &id.referer, None, true);
        assert_eq!(get(&h, "referer"), Some("https://embed.example/e/1"));
        assert_eq!(get(&h, "origin"), Some("https://embed.example"));
        // The page's own request: no Origin (a `<video>` element), a custom header and a range.
        id.headers = vec![
            ("Accept".into(), "video/*".into()),
            ("X-Player".into(), "v3".into()),
            ("Cookie".into(), "stolen=1".into()),
            ("Range".into(), "bytes=5-".into()),
            ("User-Agent".into(), "Other/1".into()),
        ];
        let h = id.request_headers("https://cdn.example/v.mp4", &id.referer, Some((0, None)), true);
        assert_eq!(get(&h, "origin"), None);
        assert_eq!(get(&h, "x-player"), Some("v3"));
        assert_eq!(get(&h, "accept"), Some("video/*"));
        assert_eq!(get(&h, "range"), Some("bytes=0-"));
        assert_eq!(get(&h, "cookie"), None);
        assert_eq!(get(&h, "user-agent"), None);
        // The page's request had an Origin: it is sent as it was.
        id.headers.push(("Origin".into(), "https://embed.example".into()));
        let h = id.request_headers("https://cdn.example/v.mp4", &id.referer, None, true);
        assert_eq!(get(&h, "origin"), Some("https://embed.example"));
    }

    #[test]
    fn an_unmanaged_request_adds_what_a_browser_would() {
        let id = Identity {
            referer: "https://embed.example/e/1".into(),
            user_agent: "Real/1".into(),
            accept_language: "de,en;q=0.8".into(),
            cookies: vec![
                cookie(".cdn.example", "/", false, 1),
                Cookie { name: "lax".into(), ..cookie(".cdn.example", "/", false, 2) },
                cookie(".other.example", "/", false, 1),
            ],
            ..Default::default()
        };
        let h = id.request_headers("https://v.cdn.example/a.mp4", &id.referer, None, false);
        assert_eq!(get(&h, "user-agent"), Some("Real/1"));
        assert_eq!(get(&h, "accept-language"), Some("de,en;q=0.8"));
        assert_eq!(get(&h, "sec-fetch-site"), Some("cross-site"));
        assert_eq!(get(&h, "sec-fetch-dest"), Some("video"));
        assert_eq!(get(&h, "cookie"), Some("a=1"));
        // A managed stack adds none of these.
        let h = id.request_headers("https://v.cdn.example/a.mp4", &id.referer, None, true);
        assert!(
            get(&h, "user-agent").is_none()
                && get(&h, "cookie").is_none()
                && get(&h, "sec-fetch-site").is_none()
        );
    }

    #[test]
    fn referers_are_tried_in_order() {
        let id = Identity {
            referer: "https://frame/".into(),
            fallback_referers: vec!["https://page/".into()],
            ..Default::default()
        };
        assert_eq!(
            (id.referer_at(0), id.referer_at(1), id.referer_at(2)),
            ("https://frame/", "https://page/", "")
        );
    }
}

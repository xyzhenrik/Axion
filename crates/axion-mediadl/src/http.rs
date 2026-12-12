//! The downloader's requests: what the tab's own requests carried (Referer, Origin, User-Agent,
//! the cookies of the host), redirects, ranges, and retries with a pause for what may pass.

use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::error::Failure;

/// A cookie of the browsing profile (what the engine lists).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cookie {
    pub name: String,
    pub value: String,
    /// With a leading `.` it is a domain cookie (subdomains too), else a host cookie.
    pub domain: String,
    pub path: String,
    pub secure: bool,
}

impl Cookie {
    /// Whether a request to `url` carries this cookie.
    pub fn matches(&self, url: &str) -> bool {
        let Some((scheme, rest)) = url.split_once("://") else { return false };
        if self.secure && scheme != "https" {
            return false;
        }
        let (authority, path) = match rest.find(['/', '?', '#']) {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, "/"),
        };
        let host = authority.rsplit('@').next().unwrap_or_default();
        let host = host.split(':').next().unwrap_or_default().to_ascii_lowercase();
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
}

/// Who the download pretends to be: the tab the video was found in.
#[derive(Clone, Debug, Default)]
pub struct Identity {
    /// The page or frame that showed the video (empty: none is sent).
    pub referer: String,
    /// Empty: a generic browser string.
    pub user_agent: String,
    pub cookies: Vec<Cookie>,
}

const DEFAULT_USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/156.0.0.0 Safari/537.36";

/// The head of a response whose body is still to be read.
pub struct Reply {
    pub status: u16,
    /// The address after redirects (what relative addresses in the body are relative to).
    pub url: String,
    pub content_type: String,
    /// The size of the whole resource, when the host said.
    pub total: Option<u64>,
    /// Where the body starts in the resource (not 0 for a range answer).
    pub start: u64,
    pub body: Box<dyn Read + Send>,
}

#[derive(Clone)]
pub struct Http {
    agent: ureq::Agent,
    identity: Identity,
    retries: u32,
    pause: Duration,
    cancel: Arc<AtomicBool>,
}

/// `(first byte, size of the whole resource)` of a `Content-Range: bytes 10-99/1000` value.
fn parse_content_range(value: &str) -> Option<(u64, Option<u64>)> {
    let rest = value.trim().strip_prefix("bytes")?.trim();
    let (span, total) = rest.split_once('/')?;
    let (first, _) = span.split_once('-')?;
    Some((first.trim().parse().ok()?, total.trim().parse().ok()))
}

impl Http {
    pub fn new(identity: Identity, retries: u32, pause: Duration, cancel: Arc<AtomicBool>) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .timeout_recv_body(None)
            .http_status_as_error(false)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .build()
            .into();
        Self { agent, identity, retries, pause, cancel }
    }

    pub fn cancel_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancel)
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub fn check(&self) -> Result<(), Failure> {
        if self.cancelled() { Err(Failure::Cancelled) } else { Ok(()) }
    }

    fn sleep(&self, attempt: u32) {
        let total = self.pause * attempt;
        let step = Duration::from_millis(20).min(total.max(Duration::from_millis(1)));
        let mut waited = Duration::ZERO;
        while waited < total && !self.cancelled() {
            std::thread::sleep(step);
            waited += step;
        }
    }

    /// One request to `url`, headers for that address.
    fn hop(
        &self,
        url: &str,
        range: Option<(u64, Option<u64>)>,
    ) -> Result<ureq::http::Response<ureq::Body>, Failure> {
        let mut request = self.agent.get(url);
        let ua = if self.identity.user_agent.is_empty() {
            DEFAULT_USER_AGENT
        } else {
            self.identity.user_agent.as_str()
        };
        request = request.header("User-Agent", ua);
        let referer = &self.identity.referer;
        if referer.starts_with("http") {
            request = request.header("Referer", referer.as_str());
            // What a hoster checks of a player on its own page.
            let origin = axion_media::origin_of(referer);
            if !origin.is_empty() {
                request = request.header("Origin", origin);
            }
        }
        let cookie = self
            .identity
            .cookies
            .iter()
            .filter(|c| c.matches(url))
            .map(|c| format!("{}={}", c.name, c.value))
            .collect::<Vec<_>>()
            .join("; ");
        if !cookie.is_empty() {
            request = request.header("Cookie", cookie);
        }
        if let Some((from, to)) = range {
            let value = match to {
                Some(to) => format!("bytes={from}-{to}"),
                None => format!("bytes={from}-"),
            };
            request = request.header("Range", value);
        }
        request.call().map_err(|e| Failure::Network(e.to_string()))
    }

    /// One request, no retries; redirects are followed here (so every hop gets the cookies of
    /// its own host). A 4xx/5xx status is the failure it means.
    fn once(&self, url: &str, range: Option<(u64, Option<u64>)>) -> Result<Reply, Failure> {
        let mut url = url.to_owned();
        let mut hops = 0;
        let response = loop {
            let response = self.hop(&url, range)?;
            let status = response.status().as_u16();
            let location = response.headers().get("location").and_then(|v| v.to_str().ok());
            match location {
                Some(location) if matches!(status, 301 | 302 | 303 | 307 | 308) && hops < 10 => {
                    url = crate::hls::resolve(&url, location);
                    hops += 1;
                }
                _ => break response,
            }
        };
        let status = response.status().as_u16();
        let header = |name: &str| {
            response.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned()
        };
        let content_type = header("content-type");
        let final_url = url;
        let (start, total) = match (status, parse_content_range(&header("content-range"))) {
            (206, Some((start, total))) => (start, total),
            _ => (0, header("content-length").parse().ok()),
        };
        // 416: the range starts at or after the end (a finished part file); the caller decides.
        if status == 416 {
            let total = header("content-range").rsplit('/').next().and_then(|t| t.trim().parse().ok());
            return Ok(Reply {
                status,
                url: final_url,
                content_type,
                total,
                start: 0,
                body: Box::new(std::io::empty()),
            });
        }
        if let Some(failure) = Failure::from_status(status) {
            return Err(failure);
        }
        let body = response.into_body().into_with_config().limit(u64::MAX).reader();
        Ok(Reply { status, url: final_url, content_type, total, start, body: Box::new(body) })
    }

    /// Whether a failure may pass by itself (a busy or hiccuping host), so it is tried again.
    fn transient(failure: &Failure) -> bool {
        match failure {
            Failure::Network(why) => {
                // "HTTP 4xx" other than a throttle is the host's answer, not a hiccup.
                !why.starts_with("HTTP 4") || why == "HTTP 429" || why == "HTTP 408"
            }
            _ => false,
        }
    }

    /// Opens a request (with retries until the head arrives).
    pub fn open(&self, url: &str, range: Option<(u64, Option<u64>)>) -> Result<Reply, Failure> {
        let mut attempt = 0;
        loop {
            self.check()?;
            match self.once(url, range) {
                Ok(reply) => return Ok(reply),
                Err(f) if attempt < self.retries && Self::transient(&f) => {
                    attempt += 1;
                    tracing::debug!(%url, attempt, "media request failed, trying again: {f}");
                    self.sleep(attempt);
                }
                Err(f) => return Err(f),
            }
        }
    }

    /// The whole body of `url` (or of the byte range), retrying the whole request when the
    /// body breaks off. For playlists, keys and segments.
    pub fn bytes(&self, url: &str, range: Option<(u64, Option<u64>)>) -> Result<Vec<u8>, Failure> {
        let mut attempt = 0;
        loop {
            self.check()?;
            let result = self.open(url, range).and_then(|mut reply| {
                let mut out = Vec::new();
                reply.body.read_to_end(&mut out).map_err(|e| Failure::Network(e.to_string()))?;
                Ok(out)
            });
            match result {
                Ok(bytes) => return Ok(bytes),
                Err(f) if attempt < self.retries && Self::transient(&f) => {
                    attempt += 1;
                    self.sleep(attempt);
                }
                Err(f) => return Err(f),
            }
        }
    }

    /// A text document (a playlist) and the address it was finally served from.
    pub fn text_at(&self, url: &str) -> Result<(String, String), Failure> {
        let mut attempt = 0;
        loop {
            self.check()?;
            let result = self.open(url, None).and_then(|mut reply| {
                let mut out = Vec::new();
                reply.body.read_to_end(&mut out).map_err(|e| Failure::Network(e.to_string()))?;
                Ok((String::from_utf8_lossy(&out).into_owned(), reply.url))
            });
            match result {
                Ok(done) => return Ok(done),
                Err(f) if attempt < self.retries && Self::transient(&f) => {
                    attempt += 1;
                    self.sleep(attempt);
                }
                Err(f) => return Err(f),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cookie(domain: &str, path: &str, secure: bool) -> Cookie {
        Cookie { name: "a".into(), value: "1".into(), domain: domain.into(), path: path.into(), secure }
    }

    #[test]
    fn cookies_match_like_a_browsers_do() {
        let domain = cookie(".example.com", "/", false);
        assert!(domain.matches("https://cdn.example.com/v/x.mp4?a=1"));
        assert!(domain.matches("http://example.com:8080/"));
        assert!(!domain.matches("https://notexample.com/"));
        let host = cookie("example.com", "/video", false);
        assert!(host.matches("https://example.com/video/1.ts"));
        assert!(host.matches("https://example.com/video"));
        assert!(!host.matches("https://example.com/videos/1.ts"));
        assert!(!host.matches("https://cdn.example.com/video/1.ts"));
        let secure = cookie(".example.com", "/", true);
        assert!(!secure.matches("http://example.com/"));
        assert!(secure.matches("https://example.com/"));
    }

    #[test]
    fn content_ranges() {
        assert_eq!(parse_content_range("bytes 10-99/1000"), Some((10, Some(1000))));
        assert_eq!(parse_content_range("bytes 0-9/*"), Some((0, None)));
        assert_eq!(parse_content_range("items 0-9/1"), None);
    }
}

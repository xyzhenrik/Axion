//! The downloader's requests: what the page's own requests carried (see [`Identity`]), redirects
//! followed hop by hop, ranges, a retry with the page's own address after a refusal, and
//! retries with a pause for what may pass.

use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use crate::error::Failure;
pub use crate::identity::Identity;
use crate::transport::{Transport, WireReply};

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
    transport: Arc<dyn Transport>,
    identity: Identity,
    /// Which of the identity's referers is in use (0: the frame's; moves on after a refusal).
    referer: Arc<AtomicUsize>,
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

/// The client used when the caller brings none.
#[cfg(feature = "ureq")]
fn default_transport() -> Arc<dyn Transport> {
    Arc::new(crate::transport::UreqTransport::default())
}

#[cfg(not(feature = "ureq"))]
fn default_transport() -> Arc<dyn Transport> {
    Arc::new(crate::transport::NoTransport)
}

impl Http {
    pub fn new(identity: Identity, retries: u32, pause: Duration, cancel: Arc<AtomicBool>) -> Self {
        let transport: Arc<dyn Transport> = identity.transport.clone().unwrap_or_else(default_transport);
        Self { transport, identity, referer: Arc::new(AtomicUsize::new(0)), retries, pause, cancel }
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

    /// One request to `url`, with the headers a browser would send for it.
    fn hop(&self, url: &str, range: Option<(u64, Option<u64>)>) -> Result<WireReply, Failure> {
        let referer = self.identity.referer_at(self.referer.load(Ordering::Relaxed));
        let headers = self.identity.request_headers(url, referer, range, self.transport.managed());
        self.transport.get(url, &headers, &self.cancel).map_err(Failure::Network)
    }

    /// After a refusal with referer number `used`: moves on to the next one (the page's own
    /// address when the frame's was refused). `false` when there is none left. Parallel
    /// requests that were refused with the old one find it moved on already.
    fn next_referer(&self, used: usize) -> bool {
        if used < self.identity.fallback_referers.len() {
            let _ = self.referer.compare_exchange(used, used + 1, Ordering::Relaxed, Ordering::Relaxed);
        }
        self.referer.load(Ordering::Relaxed) > used
    }

    /// One request, no retries; redirects are followed here (so every hop gets the cookies of
    /// its own host). A 4xx/5xx status is the failure it means.
    fn once(&self, url: &str, range: Option<(u64, Option<u64>)>) -> Result<Reply, Failure> {
        let mut url = url.to_owned();
        let mut hops = 0;
        let response = loop {
            let response = self.hop(&url, range)?;
            let location = response.header("location");
            match response.status {
                301 | 302 | 303 | 307 | 308 if !location.is_empty() && hops < 10 => {
                    url = crate::hls::resolve(&url, &location);
                    hops += 1;
                }
                _ => break response,
            }
        };
        let status = response.status;
        let content_type = response.header("content-type");
        let final_url = url;
        let (start, total) = match (status, parse_content_range(&response.header("content-range"))) {
            (206, Some((start, total))) => (start, total),
            _ => (0, response.header("content-length").parse().ok()),
        };
        // 416: the range starts at or after the end (a finished part file); the caller decides.
        if status == 416 {
            let total =
                response.header("content-range").rsplit('/').next().and_then(|t| t.trim().parse().ok());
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
        Ok(Reply { status, url: final_url, content_type, total, start, body: response.body })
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
            let used = self.referer.load(Ordering::Relaxed);
            match self.once(url, range) {
                Ok(reply) => return Ok(reply),
                // Refused: once more with the page's own address as the referer.
                Err(Failure::Forbidden(code)) if self.next_referer(used) => {
                    tracing::debug!(%url, code, "refused, trying again with the page's own address");
                }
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

    #[test]
    fn content_ranges() {
        assert_eq!(parse_content_range("bytes 10-99/1000"), Some((10, Some(1000))));
        assert_eq!(parse_content_range("bytes 0-9/*"), Some((0, None)));
        assert_eq!(parse_content_range("items 0-9/1"), None);
    }
}

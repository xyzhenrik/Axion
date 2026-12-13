//! Fetching an address through the engine's own network stack, from any thread.
//!
//! This is what a page's request is: the engine's TLS handshake, user agent, client hints,
//! proxy settings and the profile's cookie store. The Playlist's downloader and its media view
//! use it, so a hoster sees the same client that played the video on its page. Redirects are
//! not followed (the caller follows them, one request per hop, each with the right cookies).

use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::Duration;

/// One GET.
#[derive(Clone, Debug, Default)]
pub struct FetchRequest {
    pub url: String,
    /// Added on top of what the engine sends itself (`Referer`, `Origin`, `Range`, a page's
    /// custom headers). The user agent, cookies and client hints are the engine's own.
    pub headers: Vec<(String, String)>,
    /// Send and keep the profile's cookies (what Shields allow for the address).
    pub cookies: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    /// The engine is not running (or has no network stack to ask).
    #[error("the engine's network stack is not available")]
    Unavailable,
}

#[derive(Debug)]
pub enum FetchEvent {
    /// The status line and headers (names in lower case).
    Head {
        status: u16,
        headers: Vec<(String, String)>,
    },
    Data(Vec<u8>),
    /// The end: `Err` when the connection failed or the request was cancelled.
    Done(Result<(), String>),
}

/// A request in flight. Dropping it cancels the request.
pub struct Fetch {
    events: Receiver<FetchEvent>,
    cancel: Arc<AtomicBool>,
    on_cancel: Box<dyn Fn() + Send + Sync>,
}

impl Fetch {
    pub fn new(
        events: Receiver<FetchEvent>,
        cancel: Arc<AtomicBool>,
        on_cancel: Box<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self { events, cancel, on_cancel }
    }

    /// Stops the request.
    pub fn cancel(&self) {
        if !self.cancel.swap(true, Ordering::Relaxed) {
            (self.on_cancel)();
        }
    }

    /// Waits for the response head: `(status, headers)`. `Err` when the request failed first,
    /// was cancelled, or nothing came within `wait`.
    pub fn head(&self, wait: Duration, cancel: &AtomicBool) -> Result<(u16, Vec<(String, String)>), String> {
        let started = std::time::Instant::now();
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".into());
            }
            match self.next(Duration::from_millis(100)) {
                Some(FetchEvent::Head { status, headers }) => return Ok((status, headers)),
                Some(FetchEvent::Done(Err(why))) => return Err(why),
                Some(FetchEvent::Done(Ok(()))) => return Err("the host sent no response".into()),
                Some(FetchEvent::Data(_)) => {}
                None if started.elapsed() > wait => return Err("the host did not answer in time".into()),
                None => {}
            }
        }
    }

    /// The next event (`None`: nothing within `wait`, or the request is over).
    pub fn next(&self, wait: Duration) -> Option<FetchEvent> {
        self.events.recv_timeout(wait).ok()
    }
}

impl Drop for Fetch {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// The response of a [`Fetch`] as a blocking reader over its body.
pub struct FetchBody {
    fetch: Fetch,
    pending: Vec<u8>,
    at: usize,
    done: bool,
    /// How long to wait for the next piece before the read fails.
    idle: Duration,
    idle_since: Option<std::time::Instant>,
    cancel: Arc<AtomicBool>,
}

impl FetchBody {
    pub fn new(fetch: Fetch, idle: Duration, cancel: Arc<AtomicBool>) -> Self {
        Self { fetch, pending: Vec::new(), at: 0, done: false, idle, idle_since: None, cancel }
    }
}

impl Read for FetchBody {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        loop {
            if self.at < self.pending.len() {
                let n = out.len().min(self.pending.len() - self.at);
                out[..n].copy_from_slice(&self.pending[self.at..self.at + n]);
                self.at += n;
                return Ok(n);
            }
            if self.done {
                return Ok(0);
            }
            if self.cancel.load(Ordering::Relaxed) {
                return Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "cancelled"));
            }
            match self.fetch.next(Duration::from_millis(100)) {
                Some(FetchEvent::Data(bytes)) => {
                    self.pending = bytes;
                    self.at = 0;
                    self.idle_since = None;
                }
                Some(FetchEvent::Done(Ok(()))) => self.done = true,
                Some(FetchEvent::Done(Err(why))) => {
                    return Err(std::io::Error::new(std::io::ErrorKind::ConnectionAborted, why));
                }
                Some(FetchEvent::Head { .. }) => {}
                None => {
                    let since = *self.idle_since.get_or_insert_with(std::time::Instant::now);
                    if since.elapsed() > self.idle {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::TimedOut,
                            "the host stopped sending",
                        ));
                    }
                }
            }
        }
    }
}

/// The engine's user agent as Chromium sends it (its reduced form: the platform is fixed and
/// the version is the engine's major version). For clients outside the engine's stack that want
/// to look like it.
pub fn browser_user_agent() -> String {
    format!(
        "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{}.0.0.0 Safari/537.36",
        cef::sys::CHROME_VERSION_MAJOR
    )
}

/// Whether the engine runs and can fetch.
pub fn available() -> bool {
    crate::cef::fetch::ready()
}

/// Starts `request` on the engine's network stack.
pub fn start(request: FetchRequest) -> Result<Fetch, FetchError> {
    crate::cef::fetch::start(request)
}

#[cfg(test)]
#[path = "fetch_tests.rs"]
mod tests;

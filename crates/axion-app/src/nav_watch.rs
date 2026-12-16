//! The navigation timeout: a load that the server never answers must not hang for minutes with
//! the old page still showing.
//!
//! A [`NavWatch`] knows, per view, the navigation whose server has not answered yet and since
//! when. "Answered" is the first sign of content: Chromium's load progress passes
//! [`ANSWERED_PROGRESS`] (it jumps there when the document starts to arrive), or the load ends. A
//! server that sends headers and then nothing has committed a blank document but has not
//! answered, so it runs out like one that never connects. [`NavWatch::expired`] says which
//! navigations have waited longer than `network.navigation_timeout_seconds`; the browser then
//! stops them and shows "The server isn't responding". A page that started to arrive is never cut
//! off, however slowly it loads. The clock is passed in, so the decisions are plain functions of it
//! (see the tests).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use axion_engine::ViewId;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Waiting {
    /// The address being loaded.
    url: String,
    since: Instant,
}

#[derive(Debug, Default)]
pub struct NavWatch {
    waiting: HashMap<ViewId, Waiting>,
}

/// The load progress above which the page counts as answering (Chromium reports 0.1 at the start
/// and about 0.7 when the document begins to arrive).
pub const ANSWERED_PROGRESS: f64 = 0.2;

/// Whether an address is one a server answers (the only ones the timeout watches).
pub fn watchable(url: &str) -> bool {
    let lower = url.trim_start().to_ascii_lowercase();
    ["http://", "https://", "ftp://"].iter().any(|s| lower.starts_with(s))
}

impl NavWatch {
    /// A navigation to `url` started in `view` (or restarted: another address, a redirect, the
    /// fallback to HTTP). The same address again keeps its start time.
    pub fn start(&mut self, view: ViewId, url: &str, now: Instant) {
        if !watchable(url) {
            self.waiting.remove(&view);
            return;
        }
        match self.waiting.get(&view) {
            Some(w) if w.url == url => {}
            _ => {
                self.waiting.insert(view, Waiting { url: url.to_owned(), since: now });
            }
        }
    }

    /// Chromium's load progress of `view`: past [`ANSWERED_PROGRESS`] the server has answered.
    pub fn progress(&mut self, view: ViewId, progress: f64) {
        if progress > ANSWERED_PROGRESS {
            self.waiting.remove(&view);
        }
    }

    /// The navigation of `view` waits for another full timeout (it was held up by a question for
    /// the user, not by its server).
    pub fn restart(&mut self, view: ViewId, now: Instant) {
        if let Some(w) = self.waiting.get_mut(&view) {
            w.since = now;
        }
    }

    /// The navigation committed, failed, was stopped or the view closed: nothing to wait for.
    pub fn end(&mut self, view: ViewId) {
        self.waiting.remove(&view);
    }

    /// Whether `view` has a navigation that did not commit yet.
    pub fn is_waiting(&self, view: ViewId) -> bool {
        self.waiting.contains_key(&view)
    }

    /// The address `view` is waiting for.
    #[cfg(test)]
    pub fn url_of(&self, view: ViewId) -> Option<&str> {
        self.waiting.get(&view).map(|w| w.url.as_str())
    }

    /// The navigations that have waited at least `timeout` (never any for a zero timeout: that
    /// leaves it to Chromium).
    pub fn expired(&self, now: Instant, timeout: Duration) -> Vec<(ViewId, String)> {
        if timeout.is_zero() {
            return Vec::new();
        }
        let mut late: Vec<(ViewId, String)> = self
            .waiting
            .iter()
            .filter(|(_, w)| now.saturating_duration_since(w.since) >= timeout)
            .map(|(v, w)| (*v, w.url.clone()))
            .collect();
        late.sort_by_key(|(v, _)| v.0);
        late
    }

    /// When the next navigation runs out (for waking up an idle window), if any does.
    pub fn next_deadline(&self, timeout: Duration) -> Option<Instant> {
        if timeout.is_zero() {
            return None;
        }
        self.waiting.values().map(|w| w.since + timeout).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: Duration = Duration::from_secs(30);

    fn at(base: Instant, secs: u64) -> Instant {
        base + Duration::from_secs(secs)
    }

    #[test]
    fn a_navigation_that_is_not_answered_expires_after_the_timeout() {
        let t0 = Instant::now();
        let mut watch = NavWatch::default();
        watch.start(ViewId(1), "http://slow.example/", t0);
        assert!(watch.expired(at(t0, 29), T).is_empty());
        assert_eq!(watch.expired(at(t0, 30), T), vec![(ViewId(1), "http://slow.example/".to_owned())]);
        assert!(watch.is_waiting(ViewId(1)));
        assert_eq!(watch.next_deadline(T), Some(at(t0, 30)));
    }

    #[test]
    fn a_stopped_or_failed_navigation_never_expires() {
        let t0 = Instant::now();
        let mut watch = NavWatch::default();
        watch.start(ViewId(1), "https://a.example/", t0);
        watch.end(ViewId(1));
        assert!(watch.expired(at(t0, 600), T).is_empty());
        assert!(!watch.is_waiting(ViewId(1)));
        assert_eq!(watch.next_deadline(T), None);
    }

    #[test]
    fn a_page_that_starts_to_arrive_is_answering_but_headers_alone_are_not() {
        let t0 = Instant::now();
        let mut watch = NavWatch::default();
        watch.start(ViewId(1), "http://stall.example/", t0);
        // The start of a load (0.1) and a committed blank document stay at the first value.
        watch.progress(ViewId(1), 0.1);
        assert!(watch.is_waiting(ViewId(1)));
        assert_eq!(watch.expired(at(t0, 31), T).len(), 1);
        // Content arriving (Chromium jumps to 0.7) ends the wait for good.
        watch.progress(ViewId(1), 0.7);
        assert!(!watch.is_waiting(ViewId(1)));
        assert!(watch.expired(at(t0, 600), T).is_empty());
    }

    #[test]
    fn a_new_address_restarts_the_clock_and_the_same_one_does_not() {
        let t0 = Instant::now();
        let mut watch = NavWatch::default();
        watch.start(ViewId(1), "https://a.example/", t0);
        // The same address again (the engine reporting it) keeps the first start.
        watch.start(ViewId(1), "https://a.example/", at(t0, 20));
        assert_eq!(watch.expired(at(t0, 30), T).len(), 1);
        // The fallback to HTTP or a redirect is a new navigation.
        watch.start(ViewId(1), "http://a.example/", at(t0, 25));
        assert!(watch.expired(at(t0, 40), T).is_empty());
        assert_eq!(watch.expired(at(t0, 55), T).len(), 1);
        assert_eq!(watch.url_of(ViewId(1)), Some("http://a.example/"));
    }

    #[test]
    fn views_are_independent_and_listed_in_order() {
        let t0 = Instant::now();
        let mut watch = NavWatch::default();
        watch.start(ViewId(3), "https://c.example/", t0);
        watch.start(ViewId(2), "https://b.example/", at(t0, 10));
        let late = watch.expired(at(t0, 45), T);
        assert_eq!(late.iter().map(|(v, _)| v.0).collect::<Vec<_>>(), vec![2, 3]);
        watch.end(ViewId(3));
        assert_eq!(watch.expired(at(t0, 45), T).len(), 1);
    }

    #[test]
    fn zero_means_chromiums_own_timeout() {
        let t0 = Instant::now();
        let mut watch = NavWatch::default();
        watch.start(ViewId(1), "http://slow.example/", t0);
        assert!(watch.expired(at(t0, 100_000), Duration::ZERO).is_empty());
        assert_eq!(watch.next_deadline(Duration::ZERO), None);
    }

    #[test]
    fn only_server_addresses_are_watched() {
        let t0 = Instant::now();
        let mut watch = NavWatch::default();
        for url in [
            "axion://home/",
            "about:blank",
            "file:///tmp/x.html",
            "view-source:https://a/",
            "data:text/html,x",
        ] {
            watch.start(ViewId(1), url, t0);
            assert!(!watch.is_waiting(ViewId(1)), "{url}");
        }
        assert!(watchable("HTTPS://A.example/"));
        assert!(watchable("ftp://a.example/"));
        // A watched navigation to an own page (the error page itself) ends the watch.
        watch.start(ViewId(1), "http://a.example/", t0);
        watch.start(ViewId(1), "axion://error/?u=x", t0);
        assert!(!watch.is_waiting(ViewId(1)));
    }
}

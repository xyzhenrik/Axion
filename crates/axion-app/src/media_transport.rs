//! The Playlist downloader's way to the network: Chromium's own stack (see
//! `axion_engine::fetch`), so a hoster sees the request its player's page made: the same TLS
//! handshake, user agent, client hints, proxy settings and profile cookies.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use axion_engine::fetch::{self, FetchBody, FetchRequest};
use axion_mediadl::{Transport, WireReply};

/// How long a host may stay silent before the transfer is given up.
const IDLE: Duration = Duration::from_secs(60);

/// The engine's network stack as a downloader transport.
#[derive(Debug)]
pub struct BrowserTransport {
    /// Send and keep the profile's cookies (Shields' decision for the video's site).
    cookies: bool,
}

impl BrowserTransport {
    /// `None` when the engine is not running (the downloader's own client takes over).
    pub fn shared(cookies: bool) -> Option<Arc<dyn Transport>> {
        fetch::available().then(|| Arc::new(Self { cookies }) as Arc<dyn Transport>)
    }
}

impl Transport for BrowserTransport {
    fn managed(&self) -> bool {
        true
    }

    fn get(&self, url: &str, headers: &[(String, String)], cancel: &AtomicBool) -> Result<WireReply, String> {
        let request = FetchRequest { url: url.to_owned(), headers: headers.to_vec(), cookies: self.cookies };
        let fetch = fetch::start(request).map_err(|e| e.to_string())?;
        let (status, reply_headers) = fetch.head(Duration::from_secs(30), cancel)?;
        // The body reader polls its own flag; a stopped download drops it (which cancels).
        let body = FetchBody::new(fetch, IDLE, Arc::new(AtomicBool::new(false)));
        Ok(WireReply { status, headers: reply_headers, body: Box::new(body) })
    }
}

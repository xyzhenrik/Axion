//! How a request reaches the network: the browser's own stack, or a plain HTTP client.
//!
//! The right way to fetch what a page's player fetched is to let the browser do it: its TLS
//! handshake, user agent, client hints, cookie store (with `SameSite`), proxy settings and
//! connection reuse are then the page's own. The app hands such a transport in through
//! [`crate::Identity::transport`]. Without one (tests, no engine) a small `ureq` client is
//! used and [`crate::Identity::request_headers`] fills in what a browser would add.

use std::io::Read;
use std::sync::atomic::AtomicBool;
#[cfg(feature = "ureq")]
use std::time::Duration;

/// A response whose body is still to be read.
pub struct WireReply {
    pub status: u16,
    /// Lower-case names.
    pub headers: Vec<(String, String)>,
    pub body: Box<dyn Read + Send>,
}

impl WireReply {
    pub fn header(&self, name: &str) -> String {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    }
}

/// One GET, redirects not followed (the caller follows them, so every hop is judged on its own).
pub trait Transport: Send + Sync + std::fmt::Debug {
    /// The browser's own stack: it adds user agent, cookies, client hints and language itself.
    fn managed(&self) -> bool;

    /// Sends the request; returns when the response head is there. `cancel` stops it.
    fn get(&self, url: &str, headers: &[(String, String)], cancel: &AtomicBool) -> Result<WireReply, String>;
}

/// What stands in when there is no transport and no built-in client: every request fails.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoTransport;

impl Transport for NoTransport {
    fn managed(&self) -> bool {
        false
    }

    fn get(&self, _: &str, _: &[(String, String)], _: &AtomicBool) -> Result<WireReply, String> {
        Err("no network transport".into())
    }
}

/// The fallback: `ureq`.
#[cfg(feature = "ureq")]
#[derive(Clone)]
pub struct UreqTransport {
    agent: ureq::Agent,
}

#[cfg(feature = "ureq")]
impl std::fmt::Debug for UreqTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("UreqTransport")
    }
}

#[cfg(feature = "ureq")]
impl Default for UreqTransport {
    fn default() -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .timeout_recv_body(None)
            .http_status_as_error(false)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .build()
            .into();
        Self { agent }
    }
}

#[cfg(feature = "ureq")]
impl Transport for UreqTransport {
    fn managed(&self) -> bool {
        false
    }

    fn get(
        &self,
        url: &str,
        headers: &[(String, String)],
        _cancel: &AtomicBool,
    ) -> Result<WireReply, String> {
        let mut request = self.agent.get(url);
        for (name, value) in headers {
            request = request.header(name.as_str(), value.as_str());
        }
        let response = request.call().map_err(|e| e.to_string())?;
        let status = response.status().as_u16();
        let out: Vec<(String, String)> = response
            .headers()
            .iter()
            .filter_map(|(k, v)| Some((k.as_str().to_ascii_lowercase(), v.to_str().ok()?.to_owned())))
            .collect();
        let body = response.into_body().into_with_config().limit(u64::MAX).reader();
        Ok(WireReply { status, headers: out, body: Box::new(body) })
    }
}

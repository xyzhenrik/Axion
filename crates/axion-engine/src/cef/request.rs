//! What the request handler asks of the user: web logins, certificate errors, client
//! certificates (all reported as [`EngineEvent::Dialog`], see `dialogs.rs`), the privacy
//! headers every request carries, and what the page info popover shows of a connection.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use cef::sys::{cef_cert_status_t, cef_ssl_content_status_t, cef_ssl_version_t};
use cef::*;
use sha2::Digest;

use super::dialogs::{Waiting, raise};
use super::network::Network;
use crate::dialogs::{
    CertErrorKind, CertSummary, DialogAnswer, DialogId, DialogRequest, MixedContent, SecurityInfo, hex_colons,
};
use crate::{EngineEvent, ViewId};

static SEND_DNT: AtomicBool = AtomicBool::new(false);
static SEND_GPC: AtomicBool = AtomicBool::new(false);

/// Seconds between 1601-01-01 (Chromium's time origin) and the Unix epoch.
const WINDOWS_TO_UNIX_S: i64 = 11_644_473_600;

pub(super) fn set_privacy_headers(dnt: bool, gpc: bool) {
    SEND_DNT.store(dnt, Ordering::Relaxed);
    SEND_GPC.store(gpc, Ordering::Relaxed);
}

/// Logins the user gave for sites (`origin` -> the `Authorization: Basic ...` header value),
/// sent with every request to that origin. Chromium's own login prompt hook is not reached in
/// this runtime, so a 401 is answered by the browser asking and loading the page again.
static LOGINS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

/// A 401 the browser was asked about, waiting for the user.
struct Challenge {
    view: ViewId,
    origin: String,
    url: String,
}

static CHALLENGES: Mutex<Option<HashMap<u64, Challenge>>> = Mutex::new(None);

/// `scheme://host[:port]` of an http(s) URL, lower case.
pub(super) fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    Some(format!("{scheme}://{}", authority.to_ascii_lowercase()))
}

/// The scheme and realm a `WWW-Authenticate` header asks for (`Basic realm="Staging"`).
pub(super) fn parse_challenge(header: &str) -> Option<(String, String)> {
    let header = header.trim();
    let (scheme, rest) = header.split_once(char::is_whitespace).unwrap_or((header, ""));
    if scheme.is_empty() {
        return None;
    }
    let realm = rest
        .split(',')
        .find_map(|part| {
            let (key, value) = part.trim().split_once('=')?;
            key.trim().eq_ignore_ascii_case("realm").then(|| value.trim().trim_matches('"').to_owned())
        })
        .unwrap_or_default();
    Some((scheme.to_owned(), realm))
}

/// `Basic base64(user:password)`.
pub(super) fn basic_value(user: &str, password: &str) -> String {
    use base64::Engine as _;
    format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}")))
}

/// A web response with status 401: the browser asks the user for a login (Basic only: the
/// other schemes need Chromium's own login machinery) and loads the page again with it.
/// Runs on the network thread.
pub(super) fn challenge(
    net: &Network,
    browser_id: i32,
    view: ViewId,
    request: &Request,
    response: &Response,
) {
    let url = CefString::from(&request.url()).to_string();
    let Some(origin) = origin_of(&url) else { return };
    let header = CefString::from(&response.header_by_name(Some(&"WWW-Authenticate".into()))).to_string();
    let Some((scheme, realm)) = parse_challenge(&header) else { return };
    if !scheme.eq_ignore_ascii_case("basic") {
        return;
    }
    // A login that was refused is dropped, so the user can type another.
    if let Some(logins) = LOGINS.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
        logins.remove(&origin);
    }
    let id = super::dialogs::next_id();
    CHALLENGES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_with(HashMap::new)
        .insert(id, Challenge { view, origin: origin.clone(), url: url.clone() });
    let host = origin.split_once("://").map_or(origin.as_str(), |(_, h)| h);
    let (host, port) = host.rsplit_once(':').map_or((host, 0), |(h, p)| (h, p.parse().unwrap_or(0)));
    let request = DialogRequest::Auth { host: host.to_owned(), port, realm, scheme, origin, proxy: false };
    net.emit_for(browser_id, EngineEvent::Dialog { view, id: DialogId(id), request });
}

/// The answer to a [`challenge`]: `Some(None)` was one (nothing more to do), `Some(Some(url))`
/// was one answered with a login (load `url` again), `None` is not one of ours.
pub(super) fn answer_challenge(view: ViewId, id: DialogId, answer: &DialogAnswer) -> Option<Option<String>> {
    let waiting = {
        let mut waits = CHALLENGES.lock().unwrap_or_else(PoisonError::into_inner);
        let waits = waits.as_mut()?;
        match waits.get(&id.0) {
            Some(c) if c.view == view => waits.remove(&id.0)?,
            Some(_) => return Some(None),
            None => return None,
        }
    };
    match answer {
        DialogAnswer::Auth(Some((user, password))) => {
            LOGINS
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get_or_insert_with(HashMap::new)
                .insert(waiting.origin, basic_value(user, password));
            Some(Some(waiting.url))
        }
        _ => Some(None),
    }
}

/// Adds `DNT: 1` / `Sec-GPC: 1` and a login the user gave to a web request.
pub(super) fn apply_privacy_headers(request: &mut Request) {
    let (dnt, gpc) = (SEND_DNT.load(Ordering::Relaxed), SEND_GPC.load(Ordering::Relaxed));
    let url = CefString::from(&request.url()).to_string();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return;
    }
    let login = origin_of(&url).and_then(|origin| {
        LOGINS.lock().unwrap_or_else(PoisonError::into_inner).as_ref().and_then(|l| l.get(&origin).cloned())
    });
    if let Some(value) = login {
        request.set_header_by_name(Some(&"Authorization".into()), Some(&value.as_str().into()), 0);
    }
    if !dnt && !gpc {
        return;
    }
    if dnt {
        request.set_header_by_name(Some(&"DNT".into()), Some(&"1".into()), 1);
    }
    if gpc {
        request.set_header_by_name(Some(&"Sec-GPC".into()), Some(&"1".into()), 1);
    }
}

fn principal_name(principal: Option<X509CertPrincipal>) -> String {
    principal.map(|p| CefString::from(&p.display_name()).to_string()).unwrap_or_default()
}

fn unix_seconds(time: Basetime) -> i64 {
    if time.val == 0 { 0 } else { time.val / 1_000_000 - WINDOWS_TO_UNIX_S }
}

fn bytes_of(value: Option<BinaryValue>) -> Vec<u8> {
    let Some(value) = value else { return Vec::new() };
    let (data, size) = (value.raw_data(), value.size());
    if data.is_null() || size == 0 {
        return Vec::new();
    }
    // SAFETY: `raw_data` points at `size` bytes owned by `value`, which is alive for the copy.
    unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size) }.to_vec()
}

/// What a certificate says about itself.
pub(super) fn summarize(cert: &X509Certificate) -> CertSummary {
    let der = bytes_of(cert.derencoded());
    CertSummary {
        subject: principal_name(cert.subject()),
        issuer: principal_name(cert.issuer()),
        valid_from: unix_seconds(cert.valid_start()),
        valid_to: unix_seconds(cert.valid_expiry()),
        serial: hex_colons(&bytes_of(cert.serial_number())),
        sha256: if der.is_empty() { String::new() } else { hex_colons(&sha2::Sha256::digest(&der)) },
        chain_len: cert.issuer_chain_size(),
    }
}

fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    match authority.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => host.to_owned(),
        _ => authority.to_owned(),
    }
}

/// A web site (not a proxy) asks for a login: reported to the browser.
pub(super) struct Login {
    pub origin: String,
    pub host: String,
    pub port: i32,
    pub realm: String,
    pub scheme: String,
}

pub(super) fn web_login(net: &Network, browser_id: i32, view: ViewId, login: Login, callback: &AuthCallback) {
    let request = DialogRequest::Auth {
        host: login.host,
        port: u16::try_from(login.port).unwrap_or(0),
        realm: login.realm,
        scheme: login.scheme,
        origin: login.origin,
        proxy: false,
    };
    let (id, event) = raise(view, browser_id, request, Waiting::Auth(callback.clone()));
    net.emit_for(id, event);
}

/// A certificate error of a page load: reported with what the certificate says.
pub(super) fn certificate_error(
    net: &Network,
    browser_id: i32,
    view: ViewId,
    code: i32,
    url: &str,
    ssl: Option<&mut Sslinfo>,
    callback: &Callback,
) {
    let cert = ssl.and_then(|s| s.x509_certificate()).as_ref().map(summarize).unwrap_or_default();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    let expired = cert.valid_to != 0 && cert.valid_to < now;
    let request = DialogRequest::CertificateError {
        url: url.to_owned(),
        host: host_of(url),
        kind: CertErrorKind::from_net_error(code, expired),
        code,
        cert,
    };
    let (id, event) = raise(view, browser_id, request, Waiting::Certificate(callback.clone()));
    net.emit_for(id, event);
}

/// The site asks for a client certificate.
pub(super) fn client_certificate(
    net: &Network,
    browser_id: i32,
    view: ViewId,
    host: String,
    port: i32,
    certificates: &[Option<X509Certificate>],
    callback: &SelectClientCertificateCallback,
) {
    let certs: Vec<X509Certificate> = certificates.iter().flatten().cloned().collect();
    let summaries = certs.iter().map(summarize).collect();
    let request =
        DialogRequest::ClientCertificate { host, port: u16::try_from(port).unwrap_or(0), certs: summaries };
    let waiting = Waiting::ClientCertificate { callback: callback.clone(), certs };
    let (id, event) = raise(view, browser_id, request, waiting);
    net.emit_for(id, event);
}

fn protocol_name(version: cef_ssl_version_t) -> &'static str {
    use cef_ssl_version_t::*;
    match version {
        SSL_CONNECTION_VERSION_SSL2 => "SSL 2",
        SSL_CONNECTION_VERSION_SSL3 => "SSL 3",
        SSL_CONNECTION_VERSION_TLS1 => "TLS 1.0",
        SSL_CONNECTION_VERSION_TLS1_1 => "TLS 1.1",
        SSL_CONNECTION_VERSION_TLS1_2 => "TLS 1.2",
        SSL_CONNECTION_VERSION_TLS1_3 => "TLS 1.3",
        SSL_CONNECTION_VERSION_QUIC => "QUIC",
        _ => "",
    }
}

/// How secure the page the browser shows is.
pub(super) fn security_info(browser: &Browser) -> Option<SecurityInfo> {
    let entry = browser.host()?.visible_navigation_entry()?;
    let url = CefString::from(&entry.url()).to_string();
    let Some(status) = entry.sslstatus() else {
        return Some(SecurityInfo { url, ..SecurityInfo::default() });
    };
    // The statuses are bit sets Chromium combines: read as numbers.
    let content = *status.content_status().as_ref() as u32;
    let cert_status = *status.cert_status().as_ref() as u32;
    let not_errors = cef_cert_status_t::CERT_STATUS_IS_EV as u32
        | cef_cert_status_t::CERT_STATUS_REV_CHECKING_ENABLED as u32
        | cef_cert_status_t::CERT_STATUS_SHA1_SIGNATURE_PRESENT as u32
        | cef_cert_status_t::CERT_STATUS_NO_REVOCATION_MECHANISM as u32
        | cef_cert_status_t::CERT_STATUS_UNABLE_TO_CHECK_REVOCATION as u32;
    let mixed = if content & cef_ssl_content_status_t::SSL_CONTENT_RAN_INSECURE_CONTENT as u32 != 0 {
        MixedContent::Ran
    } else if content & cef_ssl_content_status_t::SSL_CONTENT_DISPLAYED_INSECURE_CONTENT as u32 != 0 {
        MixedContent::Displayed
    } else {
        MixedContent::None
    };
    Some(SecurityInfo {
        url,
        secure: status.is_secure_connection() != 0,
        cert_error: cert_status & !not_errors != 0,
        mixed,
        protocol: protocol_name(*status.sslversion().as_ref()).to_owned(),
        cert: status.x509_certificate().as_ref().map(summarize),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_of_urls() {
        assert_eq!(host_of("https://example.com/a?b"), "example.com");
        assert_eq!(host_of("https://example.com:8443/"), "example.com");
        assert_eq!(host_of("https://user@example.com"), "example.com");
    }

    #[test]
    fn challenges_are_parsed() {
        assert_eq!(
            parse_challenge("Basic realm=\"Staging\""),
            Some(("Basic".to_owned(), "Staging".to_owned()))
        );
        assert_eq!(
            parse_challenge("Digest realm=\"a b\", nonce=\"x\""),
            Some(("Digest".to_owned(), "a b".to_owned()))
        );
        assert_eq!(parse_challenge("Basic"), Some(("Basic".to_owned(), String::new())));
        assert_eq!(parse_challenge(""), None);
    }

    #[test]
    fn origins_and_basic_values() {
        assert_eq!(origin_of("https://Example.com:8443/a?b").as_deref(), Some("https://example.com:8443"));
        assert_eq!(origin_of("http://u@h.com/x").as_deref(), Some("http://h.com"));
        assert_eq!(origin_of("axion://x"), None);
        assert_eq!(basic_value("ada", "secret"), "Basic YWRhOnNlY3JldA==");
    }

    #[test]
    fn chromium_time_converts() {
        assert_eq!(unix_seconds(Basetime { val: 0 }), 0);
        assert_eq!(unix_seconds(Basetime { val: WINDOWS_TO_UNIX_S * 1_000_000 }), 0);
        assert_eq!(unix_seconds(Basetime { val: (WINDOWS_TO_UNIX_S + 86_400) * 1_000_000 }), 86_400);
    }
}

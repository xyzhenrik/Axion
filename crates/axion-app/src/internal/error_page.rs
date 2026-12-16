//! "Can't open page": what a tab shows when its address could not be loaded (the name does not
//! resolve, the server refuses or does not answer, the connection is secured badly, ...).
//!
//! Two ways lead to the same page (`error.js`, styled like Axion's other pages):
//!
//! - A load that **failed** (Chromium knows why, usually at once): Chromium has committed its own
//!   error document for the failed address, so the tab's history entry, Back/Forward, Reload
//!   and the saved session already behave. Axion only replaces that document's content with its
//!   own page ([`inject_script`]); nothing is navigated, nothing can leave the page.
//! - A load that **never answered** (the navigation timeout, `network.navigation_timeout_seconds`):
//!   nothing was committed, so the tab navigates to `axion://error/?...` ([`error_url`]) after the
//!   browser stopped the load. The browser shows the failed address for that tab, as it does for
//!   the first kind.
//!
//! The pure parts are here: which net errors get a page ([`classify`]), their names, the address of
//! the page and the "Search for ..." offer.

use axion_i18n::tr;
use url::Url;

pub const HOST: &str = "error";

/// The script of the page, shared by both ways.
pub const SCRIPT: &str = include_str!("error.js");

/// What went wrong, in the words the page uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The name does not resolve (`ERR_NAME_NOT_RESOLVED`).
    NotFound,
    /// The server refused, dropped or reset the connection.
    Refused,
    /// No answer in time (Chromium's timeouts and Axion's navigation timeout).
    Timeout,
    /// No network at all.
    Offline,
    /// No route to the server.
    Unreachable,
    /// The secure connection could not be made (protocol, cipher or version problems).
    Secure,
    /// Something blocked the request (a policy, an extension, an unsafe port).
    Blocked,
    TooManyRedirects,
    /// The answer was empty or not HTTP.
    BadResponse,
    /// A `file:` address without a file.
    FileMissing,
    /// The proxy could not be used.
    Proxy,
    Other,
}

impl Kind {
    pub const ALL: [Kind; 12] = [
        Kind::NotFound,
        Kind::Refused,
        Kind::Timeout,
        Kind::Offline,
        Kind::Unreachable,
        Kind::Secure,
        Kind::Blocked,
        Kind::TooManyRedirects,
        Kind::BadResponse,
        Kind::FileMissing,
        Kind::Proxy,
        Kind::Other,
    ];

    /// The name in the page's address and strings.
    pub fn key(self) -> &'static str {
        match self {
            Kind::NotFound => "notfound",
            Kind::Refused => "refused",
            Kind::Timeout => "timeout",
            Kind::Offline => "offline",
            Kind::Unreachable => "unreachable",
            Kind::Secure => "secure",
            Kind::Blocked => "blocked",
            Kind::TooManyRedirects => "redirects",
            Kind::BadResponse => "response",
            Kind::FileMissing => "missing",
            Kind::Proxy => "proxy",
            Kind::Other => "other",
        }
    }

    pub fn from_key(key: &str) -> Kind {
        Kind::ALL.into_iter().find(|k| k.key() == key).unwrap_or(Kind::Other)
    }
}

/// The page an address could not be loaded for. `own_page`: the tab shows `axion://error/`
/// itself (a timeout) instead of Chromium's document with Axion's content (a failed load).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageError {
    /// The address that could not be loaded.
    pub url: String,
    /// Chromium's net error (negative), `-7` for Axion's own timeout.
    pub code: i32,
    pub kind: Kind,
    pub own_page: bool,
}

impl PageError {
    /// The error for a load that failed with `code` (`None`: no page for that one, see
    /// [`classify`]).
    pub fn failed(url: &str, code: i32) -> Option<PageError> {
        Some(PageError { url: url.to_owned(), code, kind: classify(code)?, own_page: false })
    }

    /// The error for a navigation that never got an answer.
    pub fn timed_out(url: &str) -> PageError {
        PageError { url: url.to_owned(), code: ERR_TIMED_OUT, kind: Kind::Timeout, own_page: true }
    }
}

/// `ERR_TIMED_OUT`: what Axion's own navigation timeout reports.
pub const ERR_TIMED_OUT: i32 = -7;

/// Which kind of page a failed load gets; `None` when it gets none:
///
/// - `-3` (aborted: a new navigation, Stop) is not an error,
/// - `-200..=-299` are certificate errors, which have their own warning and decision UI,
/// - `-301`/`-302` (disallowed or unknown scheme) are handed to the desktop, not shown.
pub fn classify(code: i32) -> Option<Kind> {
    if code >= 0 || code == -3 || (-299..=-200).contains(&code) || code == -301 || code == -302 {
        return None;
    }
    Some(match code {
        -105 | -137 => Kind::NotFound,
        -100 | -101 | -102 | -103 | -104 | -15 | -21 | -23 => Kind::Refused,
        -7 | -118 | -805 => Kind::Timeout,
        -106 => Kind::Offline,
        -109 | -121 => Kind::Unreachable,
        -107 | -113 | -110 | -112 | -114 | -116 | -117 | -141 | -142 | -153 | -157 | -158 | -164 => {
            Kind::Secure
        }
        -20 | -22 | -27 | -29 | -30 | -31 | -32 | -312 | -10 => Kind::Blocked,
        -310 => Kind::TooManyRedirects,
        -320 | -321 | -322 | -323 | -324 | -325 | -326 | -327 | -328 | -329 | -330 | -332 | -333 | -334
        | -335 | -337 | -338 | -339 | -340 | -341 | -342 | -343 | -344 | -345 | -346 | -347 | -348 | -349
        | -350 | -351 => Kind::BadResponse,
        -6 => Kind::FileMissing,
        -111 | -115 | -120 | -130 | -131 | -336 => Kind::Proxy,
        _ => Kind::Other,
    })
}

/// Chromium's name for a net error (`-105` is `ERR_NAME_NOT_RESOLVED`); `NET_ERROR(-n)` for one
/// without a name here.
pub fn code_name(code: i32) -> String {
    let name = match code {
        -2 => "ERR_FAILED",
        -6 => "ERR_FILE_NOT_FOUND",
        -7 => "ERR_TIMED_OUT",
        -10 => "ERR_ACCESS_DENIED",
        -15 => "ERR_SOCKET_NOT_CONNECTED",
        -20 => "ERR_BLOCKED_BY_CLIENT",
        -21 => "ERR_NETWORK_CHANGED",
        -22 => "ERR_BLOCKED_BY_ADMINISTRATOR",
        -27 => "ERR_BLOCKED_BY_RESPONSE",
        -29 => "ERR_CLEARTEXT_NOT_PERMITTED",
        -30 => "ERR_BLOCKED_BY_CSP",
        -100 => "ERR_CONNECTION_CLOSED",
        -101 => "ERR_CONNECTION_RESET",
        -102 => "ERR_CONNECTION_REFUSED",
        -103 => "ERR_CONNECTION_ABORTED",
        -104 => "ERR_CONNECTION_FAILED",
        -105 => "ERR_NAME_NOT_RESOLVED",
        -106 => "ERR_INTERNET_DISCONNECTED",
        -107 => "ERR_SSL_PROTOCOL_ERROR",
        -109 => "ERR_ADDRESS_UNREACHABLE",
        -110 => "ERR_SSL_CLIENT_AUTH_CERT_NEEDED",
        -111 => "ERR_TUNNEL_CONNECTION_FAILED",
        -113 => "ERR_SSL_VERSION_OR_CIPHER_MISMATCH",
        -115 => "ERR_PROXY_AUTH_UNSUPPORTED",
        -118 => "ERR_CONNECTION_TIMED_OUT",
        -120 => "ERR_SOCKS_CONNECTION_FAILED",
        -121 => "ERR_SOCKS_CONNECTION_HOST_UNREACHABLE",
        -130 => "ERR_PROXY_CONNECTION_FAILED",
        -131 => "ERR_MANDATORY_PROXY_CONFIGURATION_FAILED",
        -137 => "ERR_NAME_RESOLUTION_FAILED",
        -300 => "ERR_INVALID_URL",
        -310 => "ERR_TOO_MANY_REDIRECTS",
        -312 => "ERR_UNSAFE_PORT",
        -320 => "ERR_INVALID_RESPONSE",
        -324 => "ERR_EMPTY_RESPONSE",
        -336 => "ERR_NO_SUPPORTED_PROXIES",
        -337 => "ERR_HTTP2_PROTOCOL_ERROR",
        -501 => "ERR_INSECURE_RESPONSE",
        _ => return format!("NET_ERROR({code})"),
    };
    name.to_owned()
}

/// What the page offers when the name was not found: a web search for the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Search {
    /// What is searched for (shown on the button).
    pub text: String,
    /// The search results page.
    pub url: String,
}

/// The longest address the search offer is made for.
const SEARCH_TEXT_MAX: usize = 80;

/// "Search for ..." for an address whose name was not found: the address without its scheme
/// (`intern.mangoclient.com`, `nonexistent`). Only for plain web addresses (no user, port, query
/// or fragment: those are not something somebody typed meaning a search). `search_template`
/// is the search engine's address with `{}` where the words go.
pub fn search_offer(failed_url: &str, kind: Kind, search_template: &str) -> Option<Search> {
    if kind != Kind::NotFound || !search_template.contains("{}") {
        return None;
    }
    let url = Url::parse(failed_url).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    let host = url.host_str()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    let path = url.path().trim_end_matches('/');
    let text = format!("{host}{path}");
    if text.is_empty() || text.chars().count() > SEARCH_TEXT_MAX {
        return None;
    }
    Some(Search { url: search_template.replace("{}", &crate::url::encode_query(&text)), text })
}

/// Whether `url` is one a Try Again may load (a web, file or ftp address; never one of Axion's
/// own pages, javascript: or data:).
pub fn reloadable(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https" | "ftp" | "file"))
}

/// The address of the page for `error`, with the search offer.
pub fn error_url(error: &PageError, search: Option<&Search>) -> String {
    let mut query = url::form_urlencoded::Serializer::new(String::new());
    query
        .append_pair("u", &error.url)
        .append_pair("c", &error.code.to_string())
        .append_pair("k", error.kind.key())
        .append_pair("n", &code_name(error.code));
    if let Some(search) = search {
        query.append_pair("q", &search.text).append_pair("s", &search.url);
    }
    format!("axion://{HOST}/?{}", query.finish())
}

/// Reads the address of an error page (`None` for any other address).
pub fn parse(page_url: &str) -> Option<PageError> {
    let url = Url::parse(page_url).ok()?;
    if url.scheme() != "axion" || url.host_str() != Some(HOST) {
        return None;
    }
    let get = |key: &str| url.query_pairs().find(|(k, _)| k == key).map(|(_, v)| v.into_owned());
    Some(PageError {
        url: get("u").unwrap_or_default(),
        code: get("c").and_then(|c| c.parse().ok()).unwrap_or(-2),
        kind: Kind::from_key(&get("k").unwrap_or_default()),
        own_page: true,
    })
}

/// The page's title and the texts `error.js` uses (key, translation).
pub fn strings() -> Vec<(&'static str, String)> {
    let s = |k: &'static str, v: &str| (k, v.to_owned());
    vec![
        s("__title", tr("Can't open page")),
        // Headlines, per kind.
        s("title_notfound", tr("Can't find the server")),
        s("title_refused", tr("Can't connect to the server")),
        s("title_timeout", tr("The server isn't responding")),
        s("title_offline", tr("You're not connected to the Internet")),
        s("title_unreachable", tr("Can't reach the server")),
        s("title_secure", tr("Can't make a secure connection")),
        s("title_blocked", tr("This address is blocked")),
        s("title_redirects", tr("Too many redirects")),
        s("title_response", tr("The server sent an invalid response")),
        s("title_missing", tr("Can't find the file")),
        s("title_proxy", tr("Can't connect to the proxy")),
        s("title_other", tr("Can't open the page")),
        // What happened, per kind ({host} is the site).
        s(
            "body_notfound",
            tr("Axion can't find {host}. The address may be misspelled, or the site may no longer exist."),
        ),
        s(
            "body_refused",
            tr("Axion couldn't connect to {host}. The server refused or dropped the connection."),
        ),
        s("body_timeout", tr("{host} didn't answer in time, so Axion stopped waiting.")),
        s("body_offline", tr("Axion can't reach {host} because this computer has no Internet connection.")),
        s("body_unreachable", tr("There is no network route from this computer to {host}.")),
        s("body_secure", tr("{host} doesn't offer a secure connection that Axion can use.")),
        s("body_blocked", tr("Axion, a setting or an extension blocked the request to {host}.")),
        s("body_redirects", tr("{host} redirects in a loop, so the page can't open.")),
        s("body_response", tr("{host} answered with something Axion can't read.")),
        s("body_missing", tr("There is no file at this address.")),
        s("body_proxy", tr("Axion couldn't connect to {host} through the proxy it uses.")),
        s("body_other", tr("Something went wrong while loading {host}.")),
        s("body_nohost", tr("Something went wrong while loading this page.")),
        // A likely cause, per kind.
        s(
            "hint_notfound",
            tr(
                "If other sites open, check the spelling. If none do, check your network connection or DNS settings.",
            ),
        ),
        s(
            "hint_refused",
            tr("The server may be down, or a firewall or proxy may be blocking the connection."),
        ),
        s(
            "hint_timeout",
            tr(
                "The server may be busy or offline, or your network may be blocking it. Try again in a moment.",
            ),
        ),
        s("hint_offline", tr("Check your cable, Wi-Fi or VPN, then try again.")),
        s(
            "hint_unreachable",
            tr(
                "Check your network or VPN settings, or whether this address only works from another network.",
            ),
        ),
        s(
            "hint_secure",
            tr("The site's security setup may be outdated or broken. Don't enter private information on it."),
        ),
        s("hint_blocked", tr("Check Shields, your extensions and the site settings for this address.")),
        s("hint_redirects", tr("Clearing the cookies of this site sometimes fixes it.")),
        s("hint_response", tr("The server may be set up wrongly. Try again later.")),
        s("hint_missing", tr("The file may have been moved or deleted.")),
        s("hint_proxy", tr("Check the network settings of the connection or proxy, then try again.")),
        s("hint_other", tr("Try again in a moment.")),
        // Buttons and facts.
        s("Try Again", tr("Try Again")),
        s("Search for", tr("Search for \"{text}\"")),
        s("Address", tr("Address")),
        s("Error", tr("Error")),
    ]
}

/// The stylesheet's rules for the page are in `internal.css`; this is the script that replaces
/// Chromium's error document with the page. It does nothing unless the frame shows a Chromium
/// error document (`chrome-error:`), so a load that was cancelled or handed over meanwhile never
/// loses a real page.
///
/// `css` is the shared stylesheet (with the accent), `language` the interface language code.
pub fn inject_script(
    error: &PageError,
    search: Option<&Search>,
    strings: &[(&'static str, String)],
    css: &str,
    language: &str,
) -> String {
    let strings: serde_json::Map<String, serde_json::Value> =
        strings.iter().map(|(k, v)| ((*k).to_owned(), serde_json::Value::String(v.clone()))).collect();
    let params = serde_json::json!({
        "u": error.url,
        "c": error.code.to_string(),
        "k": error.kind.key(),
        "n": code_name(error.code),
        "q": search.map(|s| s.text.as_str()).unwrap_or(""),
        "s": search.map(|s| s.url.as_str()).unwrap_or(""),
    });
    let payload = serde_json::json!({ "params": params, "strings": strings });
    let title = strings.get("__title").and_then(|v| v.as_str()).unwrap_or("").to_owned();
    let skeleton = format!(
        "<!doctype html><html lang=\"{}\"><head><meta charset=\"utf-8\">\
<meta name=\"color-scheme\" content=\"light dark\"></head><body></body></html>",
        language.replace(|c: char| !(c.is_ascii_alphanumeric() || c == '-'), "")
    );
    format!(
        "(function () {{\n\
if (location.protocol !== 'chrome-error:') return;\n\
try {{\n\
document.open(); document.write({skeleton}); document.close();\n\
var sheet = new CSSStyleSheet(); sheet.replaceSync({css}); document.adoptedStyleSheets = [sheet];\n\
document.title = {title};\n\
window.__axError = {payload};\n\
}} catch (e) {{ return; }}\n\
{SCRIPT}\n\
}})();",
        skeleton = serde_json::Value::String(skeleton),
        css = serde_json::Value::String(css.to_owned()),
        title = serde_json::Value::String(title),
        payload = payload.to_string().replace("</", "<\\/"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_common_failures_are_classified() {
        assert_eq!(classify(-105), Some(Kind::NotFound));
        assert_eq!(classify(-102), Some(Kind::Refused));
        assert_eq!(classify(-101), Some(Kind::Refused));
        assert_eq!(classify(-7), Some(Kind::Timeout));
        assert_eq!(classify(-118), Some(Kind::Timeout));
        assert_eq!(classify(-106), Some(Kind::Offline));
        assert_eq!(classify(-109), Some(Kind::Unreachable));
        assert_eq!(classify(-107), Some(Kind::Secure));
        assert_eq!(classify(-113), Some(Kind::Secure));
        assert_eq!(classify(-20), Some(Kind::Blocked));
        assert_eq!(classify(-312), Some(Kind::Blocked));
        assert_eq!(classify(-310), Some(Kind::TooManyRedirects));
        assert_eq!(classify(-324), Some(Kind::BadResponse));
        assert_eq!(classify(-6), Some(Kind::FileMissing));
        assert_eq!(classify(-130), Some(Kind::Proxy));
        assert_eq!(classify(-2), Some(Kind::Other));
        assert_eq!(classify(-999), Some(Kind::Other));
    }

    #[test]
    fn aborts_certificates_and_handed_over_schemes_get_no_page() {
        assert_eq!(classify(-3), None, "a new navigation or Stop");
        for cert in [-200, -201, -202, -205, -299] {
            assert_eq!(classify(cert), None, "{cert} has the certificate UI");
        }
        assert_eq!(classify(-301), None);
        assert_eq!(classify(-302), None);
        assert_eq!(classify(0), None);
        assert_eq!(classify(7), None);
    }

    #[test]
    fn names_follow_chromium() {
        assert_eq!(code_name(-105), "ERR_NAME_NOT_RESOLVED");
        assert_eq!(code_name(-102), "ERR_CONNECTION_REFUSED");
        assert_eq!(code_name(-118), "ERR_CONNECTION_TIMED_OUT");
        assert_eq!(code_name(-12345), "NET_ERROR(-12345)");
    }

    #[test]
    fn every_kind_has_all_its_texts() {
        let strings = strings();
        let has = |key: String| strings.iter().any(|(k, v)| *k == key && !v.is_empty());
        for kind in Kind::ALL {
            assert!(has(format!("title_{}", kind.key())), "{kind:?}");
            assert!(has(format!("body_{}", kind.key())), "{kind:?}");
            assert!(has(format!("hint_{}", kind.key())), "{kind:?}");
            assert_eq!(Kind::from_key(kind.key()), kind);
        }
        assert_eq!(Kind::from_key("nonsense"), Kind::Other);
    }

    #[test]
    fn the_address_round_trips_with_awkward_urls() {
        let error = PageError {
            url: "https://a.example/x?y=1&z=%C3%A9#f".into(),
            code: -105,
            kind: Kind::NotFound,
            own_page: true,
        };
        let url = error_url(&error, None);
        assert!(url.starts_with("axion://error/?u=https%3A%2F%2Fa.example"), "{url}");
        assert!(!url.contains("&z="), "the address is one encoded value: {url}");
        assert_eq!(parse(&url), Some(error));
        assert_eq!(parse("https://error/?u=x"), None);
        assert_eq!(parse("axion://crashed/?u=x"), None);
        assert_eq!(parse("nonsense"), None);
    }

    #[test]
    fn a_page_script_cannot_be_smuggled_through_the_address() {
        let error = PageError {
            url: "http://x.example/\"><script>alert(1)</script>".into(),
            code: -102,
            kind: Kind::Refused,
            own_page: false,
        };
        let script = inject_script(&error, None, &strings(), ":root{}", "en\"; alert(1)");
        assert!(!script.contains("</script>"), "the payload never closes a script element");
        assert!(script.contains("chrome-error:"), "only Chromium's error document is replaced");
        assert!(script.contains("lang=\\\"en"), "{script}");
        assert!(!script.contains("alert(1)\\\""), "the language is cleaned");
    }

    #[test]
    fn a_bare_word_or_host_that_was_not_found_offers_a_search() {
        let tpl = "https://search.example/?q={}";
        let s = search_offer("http://intern.mangoclient.com/", Kind::NotFound, tpl).expect("offer");
        assert_eq!(s.text, "intern.mangoclient.com");
        assert_eq!(s.url, "https://search.example/?q=intern.mangoclient.com");
        let s = search_offer("http://nonexistent/", Kind::NotFound, tpl).expect("offer");
        assert_eq!(s.text, "nonexistent");
        let s = search_offer("https://www.example.com/some/path/", Kind::NotFound, tpl).expect("offer");
        assert_eq!(s.text, "example.com/some/path");
        assert_eq!(s.url, "https://search.example/?q=example.com%2Fsome%2Fpath");
    }

    #[test]
    fn other_failures_and_other_addresses_offer_no_search() {
        let tpl = "https://search.example/?q={}";
        assert_eq!(search_offer("http://a.example/", Kind::Refused, tpl), None);
        assert_eq!(search_offer("http://a.example/?q=1", Kind::NotFound, tpl), None);
        assert_eq!(search_offer("http://a.example:81/", Kind::NotFound, tpl), None);
        assert_eq!(search_offer("http://u:p@a.example/", Kind::NotFound, tpl), None);
        assert_eq!(search_offer("ftp://a.example/", Kind::NotFound, tpl), None);
        assert_eq!(search_offer("http://a.example/", Kind::NotFound, "https://search.example/"), None);
        let long = format!("http://{}.example/", "a".repeat(100));
        assert_eq!(search_offer(&long, Kind::NotFound, tpl), None);
    }

    #[test]
    fn only_web_addresses_can_be_tried_again() {
        assert!(reloadable("https://a.example/"));
        assert!(reloadable("file:///tmp/x.html"));
        assert!(!reloadable("axion://error/"));
        assert!(!reloadable("javascript:alert(1)"));
        assert!(!reloadable("data:text/html,x"));
        assert!(!reloadable(""));
    }

    #[test]
    fn the_stylesheet_is_flat_and_self_contained() {
        let css = include_str!("internal.css");
        let page: String = css.split("/* Error page").nth(1).expect("the error page rules").to_owned();
        assert!(!page.contains("backdrop-filter"), "no glass on web pages");
        assert!(!page.contains("url("), "no external requests");
        assert!(!page.contains("@import"));
        assert!(page.contains("prefers-color-scheme") || css.contains("prefers-color-scheme"));
    }
}

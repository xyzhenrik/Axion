//! `axion://crashed/`: "This page crashed". Shown in a tab whose renderer process ended (a crash,
//! an out-of-memory kill, "End process" in the task manager) instead of leaving a blank tab.
//! What it shows travels in its own address (`?u=<page address>&r=<reason>`); the Reload button
//! posts `reload`, and the browser then loads the address read from the tab itself.

use axion_i18n::tr;
use url::Url;

pub const HOST: &str = "crashed";

/// The address of the crash page for `page_url`; `reason` is what the engine reported.
pub fn crashed_url(page_url: &str, reason: &str) -> String {
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("u", page_url)
        .append_pair("r", reason)
        .finish();
    format!("axion://{HOST}/?{query}")
}

/// What a crash page's address holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrashParams {
    /// The page that crashed.
    pub url: String,
    pub reason: String,
}

/// Reads a crash page's address (`None` for any other address).
pub fn parse(page_url: &str) -> Option<CrashParams> {
    let url = Url::parse(page_url).ok()?;
    if url.scheme() != "axion" || url.host_str() != Some(HOST) {
        return None;
    }
    let get = |key: &str| url.query_pairs().find(|(k, _)| k == key).map(|(_, v)| v.into_owned());
    Some(CrashParams { url: get("u").unwrap_or_default(), reason: get("r").unwrap_or_default() })
}

/// Whether `url` is an address the Reload button may load again: a web page, never one of
/// Axion's own pages (the crash page itself included).
pub fn reloadable(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https" | "file" | "ftp"))
}

pub fn strings() -> Vec<(&'static str, String)> {
    let s = |k: &'static str, v: &str| (k, v.to_owned());
    vec![
        s("__title", tr("This page crashed")),
        s("title", tr("This page crashed")),
        s(
            "body",
            tr(
                "The process that shows {host} ended unexpectedly. It may have run out of memory, or it was ended on purpose. Your other tabs are not affected.",
            ),
        ),
        s(
            "body_unknown",
            tr("The process that shows this page ended unexpectedly. Your other tabs are not affected."),
        ),
        s("Reload", tr("Reload")),
        s("Details", tr("Details")),
        s("Hide details", tr("Hide details")),
        s("Address", tr("Address")),
        s("Reason", tr("Reason")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_round_trips() {
        let url = crashed_url("https://a.example/x?y=1&z=2#f", "Crashed, code 11");
        let params = parse(&url).expect("params");
        assert_eq!(params.url, "https://a.example/x?y=1&z=2#f");
        assert_eq!(params.reason, "Crashed, code 11");
    }

    #[test]
    fn other_addresses_are_refused() {
        assert_eq!(parse("https://crashed/?u=x"), None);
        assert_eq!(parse("axion://warning/?u=x"), None);
        assert_eq!(parse("not a url"), None);
    }

    #[test]
    fn only_web_addresses_reload() {
        assert!(reloadable("https://a.example/"));
        assert!(!reloadable("axion://tasks/"));
        assert!(!reloadable("javascript:alert(1)"));
        assert!(!reloadable(""));
    }
}

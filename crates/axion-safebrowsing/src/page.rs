//! The address of the warning page (`axion://warning/?...`) and how the browser reads it back.
//!
//! The page is Axion's own (served by the browser, see `axion-app`'s internal pages); the warning
//! travels in its query so each tab has its own and the page needs no state. The browser never
//! trusts the page's message for *what* to continue to: it reads the tab's address again with
//! [`parse`].

use url::Url;

use crate::{Warning, WarningKind};

/// The host of the page: `axion://warning/`.
pub const HOST: &str = "warning";

/// The address that shows `warning` in place of the page.
pub fn warning_url(warning: &Warning) -> String {
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("k", warning.kind.name())
        .append_pair("u", &warning.url)
        .append_pair("m", &warning.matched)
        .append_pair("l", &warning.list)
        .append_pair("t", &warning.list_updated.to_string())
        .finish();
    format!("axion://{HOST}/?{query}")
}

/// What a warning page's address says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageParams {
    pub kind: WarningKind,
    /// The address that was warned about (`http(s)` only).
    pub url: String,
    pub matched: String,
    pub list: String,
    pub list_updated: u64,
}

/// Reads a warning page's address; `None` for any other address or one with a bad payload.
pub fn parse(page_url: &str) -> Option<PageParams> {
    let url = Url::parse(page_url).ok()?;
    if url.scheme() != "axion" || url.host_str() != Some(HOST) {
        return None;
    }
    let mut params = PageParams {
        kind: WarningKind::Phishing,
        url: String::new(),
        matched: String::new(),
        list: String::new(),
        list_updated: 0,
    };
    let mut kind = None;
    for (key, value) in url.query_pairs() {
        match &*key {
            "k" => kind = WarningKind::from_name(&value),
            "u" => params.url = value.into_owned(),
            "m" => params.matched = value.into_owned(),
            "l" => params.list = value.into_owned(),
            "t" => params.list_updated = value.parse().unwrap_or(0),
            _ => {}
        }
    }
    params.kind = kind?;
    // Only web addresses can be continued to.
    let target = Url::parse(&params.url).ok()?;
    matches!(target.scheme(), "http" | "https").then_some(params)
}

impl PageParams {
    /// The host the user would visit, as exceptions name it.
    pub fn host(&self) -> Option<String> {
        crate::host::target(&self.url).map(|t| t.host)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warning(url: &str) -> Warning {
        Warning {
            kind: WarningKind::Malware,
            url: url.into(),
            host: "bad.example".into(),
            matched: "bad.example".into(),
            list: "A list & more".into(),
            report_url: String::new(),
            list_updated: 1_800_000_000,
        }
    }

    #[test]
    fn a_warning_round_trips_through_its_address() {
        let w = warning("https://bad.example/a?b=1&c=%20#frag");
        let page = warning_url(&w);
        assert!(page.starts_with("axion://warning/?"), "{page}");
        let back = parse(&page).unwrap();
        assert_eq!(back.kind, WarningKind::Malware);
        assert_eq!(back.url, w.url);
        assert_eq!(
            (back.list.as_str(), back.matched.as_str(), back.list_updated),
            ("A list & more", "bad.example", 1_800_000_000)
        );
        assert_eq!(back.host().as_deref(), Some("bad.example"));
    }

    #[test]
    fn other_addresses_and_bad_payloads_are_refused() {
        assert_eq!(parse("https://warning/?k=malware&u=https://a.example/"), None);
        assert_eq!(parse("axion://tasks/"), None);
        assert_eq!(parse("axion://warning/"), None);
        assert_eq!(parse("axion://warning/?k=nope&u=https://a.example/"), None);
        // The page can only lead to web addresses.
        assert_eq!(parse("axion://warning/?k=malware&u=file:///etc/passwd"), None);
        assert_eq!(parse("axion://warning/?k=malware&u=javascript:alert(1)"), None);
        assert_eq!(parse("axion://warning/?k=malware&u=axion://tasks/"), None);
    }
}

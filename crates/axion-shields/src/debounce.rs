//! Debouncing: links that go through a tracking redirector (`https://l.facebook.com/l.php?u=...`)
//! lead to the address the redirector would send the browser to, so the tracker never sees the
//! click.
//!
//! The rules follow the shape of Brave's debounce list: URL patterns (`*://host/path?*`, `*` is a
//! wildcard) that say where the target address is (a query parameter, plain or base64). The
//! embedded set is `resources/debounce.json`; Brave's own list can be loaded with
//! [`Debouncer::from_json`] (only the `redirect` and `base64,redirect` actions are used). A rule
//! only fires when the target is on another site (eTLD+1) than the redirector, so the links of a
//! site to itself stay as they are.

use std::sync::OnceLock;

use base64::Engine as _;
use url::Url;

use crate::site;

const EMBEDDED: &str = include_str!("../resources/debounce.json");
/// Redirectors that point at redirectors are followed this far.
const MAX_HOPS: usize = 4;

#[derive(Debug, thiserror::Error)]
pub enum DebounceError {
    #[error("the debounce rules are not valid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the debounce rules are not a list of rules")]
    Shape,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Redirect,
    Base64Redirect,
}

/// `scheme://host/path?query` with `*` wildcards (host: not across `/`, rest: anything).
#[derive(Clone, Debug)]
struct Pattern {
    scheme: String,
    host: String,
    rest: String,
}

impl Pattern {
    fn parse(pattern: &str) -> Option<Self> {
        let (scheme, after) = pattern.split_once("://")?;
        let (host, rest) = match after.find('/') {
            Some(i) => (&after[..i], &after[i..]),
            None => (after, "/*"),
        };
        Some(Self {
            scheme: scheme.to_ascii_lowercase(),
            host: host.to_ascii_lowercase(),
            rest: rest.to_owned(),
        })
    }

    fn matches(&self, url: &Url) -> bool {
        let Some(host) = url.host_str() else { return false };
        if !glob(&self.scheme, url.scheme()) || !glob(&self.host, host) {
            return false;
        }
        let mut rest = url.path().to_owned();
        if let Some(query) = url.query() {
            rest.push('?');
            rest.push_str(query);
        }
        glob(&self.rest, &rest)
    }
}

/// Whether `text` matches `pattern`, where `*` stands for any run of characters.
fn glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let (mut star, mut mark) = (None, 0);
    while ti < t.len() {
        if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if pi < p.len() && p[pi] == t[ti] {
            pi += 1;
            ti += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

#[derive(Clone, Debug)]
struct Rule {
    include: Vec<Pattern>,
    exclude: Vec<Pattern>,
    action: Action,
    param: String,
}

/// A set of debounce rules.
#[derive(Clone, Debug, Default)]
pub struct Debouncer {
    rules: Vec<Rule>,
}

impl Debouncer {
    /// The embedded set.
    pub fn embedded() -> &'static Self {
        static SET: OnceLock<Debouncer> = OnceLock::new();
        // The embedded file is covered by a test; an empty set (no debouncing) is the fallback.
        SET.get_or_init(|| Self::from_json(EMBEDDED).unwrap_or_default())
    }

    /// Rules in Brave's JSON shape: `[{"include": [...], "exclude": [...], "action": "redirect",
    /// "param": "u"}]`. Rules with another action are skipped.
    pub fn from_json(json: &str) -> Result<Self, DebounceError> {
        let value: serde_json::Value = serde_json::from_str(json)?;
        let list = value.as_array().ok_or(DebounceError::Shape)?;
        let patterns = |v: Option<&serde_json::Value>| -> Vec<Pattern> {
            v.and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|p| Pattern::parse(p.as_str()?)).collect())
                .unwrap_or_default()
        };
        let mut rules = Vec::new();
        for item in list {
            let action = match item.get("action").and_then(|a| a.as_str()) {
                Some("redirect") => Action::Redirect,
                Some("base64,redirect") => Action::Base64Redirect,
                _ => continue,
            };
            let Some(param) = item.get("param").and_then(|p| p.as_str()).filter(|p| !p.is_empty()) else {
                continue;
            };
            let include = patterns(item.get("include"));
            if include.is_empty() {
                continue;
            }
            rules.push(Rule {
                include,
                exclude: patterns(item.get("exclude")),
                action,
                param: param.to_owned(),
            });
        }
        Ok(Self { rules })
    }

    /// The address `url` leads to when it is a tracking redirector, `None` otherwise. Chains of
    /// redirectors are followed to the end.
    pub fn target(&self, url: &str) -> Option<String> {
        let mut current = url.to_owned();
        for _ in 0..MAX_HOPS {
            match self.step(&current) {
                Some(next) => current = next,
                None => break,
            }
        }
        (current != url).then_some(current)
    }

    fn step(&self, url: &str) -> Option<String> {
        let parsed = Url::parse(url).ok()?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return None;
        }
        for rule in &self.rules {
            if !rule.include.iter().any(|p| p.matches(&parsed))
                || rule.exclude.iter().any(|p| p.matches(&parsed))
            {
                continue;
            }
            let Some((_, value)) = parsed.query_pairs().find(|(k, _)| *k == rule.param) else { continue };
            let Some(target) = decode(&value, rule.action) else { continue };
            // Only when the site changes: a site's own links stay.
            if site::is_cross_site(url, &target) {
                return Some(target);
            }
        }
        None
    }
}

/// The http(s) address a parameter value holds.
fn decode(value: &str, action: Action) -> Option<String> {
    let text = match action {
        Action::Redirect => value.to_owned(),
        Action::Base64Redirect => {
            // Bing prefixes its base64 with `a1`.
            let candidates = [value, value.strip_prefix("a1").unwrap_or(value)];
            candidates.iter().find_map(|c| {
                [
                    base64::engine::general_purpose::URL_SAFE_NO_PAD,
                    base64::engine::general_purpose::STANDARD_NO_PAD,
                ]
                .iter()
                .find_map(|engine| engine.decode(c.trim_end_matches('=')).ok())
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .filter(|t| t.starts_with("http://") || t.starts_with("https://"))
            })?
        }
    };
    let parsed = Url::parse(&text).ok()?;
    matches!(parsed.scheme(), "http" | "https").then(|| parsed.into())
}

/// [`Debouncer::target`] with the embedded rules.
pub fn target(url: &str) -> Option<String> {
    Debouncer::embedded().target(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs() {
        assert!(glob("*://x.com/*", "https://x.com/a"));
        assert!(glob("/l.php?*", "/l.php?u=1"));
        assert!(!glob("*.facebook.com", "evilfacebook.com"));
        assert!(glob("*.facebook.com", "l.facebook.com"));
        assert!(glob("*", ""));
    }

    #[test]
    fn the_embedded_rules_parse() {
        assert!(Debouncer::embedded().rules.len() >= 15);
    }

    #[test]
    fn facebook_and_google_redirectors_are_skipped() {
        let fb = "https://l.facebook.com/l.php?u=https%3A%2F%2Fnews.example%2Fa%3Fx%3D1&h=AT0";
        assert_eq!(target(fb).as_deref(), Some("https://news.example/a?x=1"));
        let g = "https://www.google.com/url?sa=t&url=https%3A%2F%2Fnews.example%2Fa&usg=x";
        assert_eq!(target(g).as_deref(), Some("https://news.example/a"));
        let g2 = "https://www.google.de/url?q=https%3A%2F%2Fnews.example%2F";
        assert_eq!(target(g2).as_deref(), Some("https://news.example/"));
    }

    #[test]
    fn only_a_change_of_site_counts() {
        // A redirector pointing back at its own site is a normal link.
        let own = "https://l.facebook.com/l.php?u=https%3A%2F%2Fwww.facebook.com%2Fgroups";
        assert_eq!(target(own), None);
        assert_eq!(target("https://news.example/a?u=https%3A%2F%2Fother.example"), None);
    }

    #[test]
    fn parameters_that_are_no_addresses_do_nothing() {
        assert_eq!(target("https://l.facebook.com/l.php?u=javascript%3Aalert(1)"), None);
        assert_eq!(target("https://l.facebook.com/l.php?u=notaurl"), None);
        assert_eq!(target("https://l.facebook.com/l.php?v=https%3A%2F%2Fa.example"), None);
        assert_eq!(target("ftp://l.facebook.com/l.php?u=https%3A%2F%2Fa.example"), None);
    }

    #[test]
    fn base64_redirects_decode() {
        // Bing: `a1` + url-safe base64 of the address.
        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode("https://news.example/story");
        let url = format!("https://www.bing.com/ck/a?!&&p=1&u=a1{b64}&ntb=1");
        assert_eq!(target(&url).as_deref(), Some("https://news.example/story"));
    }

    #[test]
    fn chains_are_followed_and_custom_sets_load() {
        let google = "https://www.google.com/url?q=https%3A%2F%2Fnews.example%2F";
        let outer = format!(
            "https://l.facebook.com/l.php?u={}",
            url::form_urlencoded::byte_serialize(google.as_bytes()).collect::<String>()
        );
        assert_eq!(target(&outer).as_deref(), Some("https://news.example/"));
        let custom = Debouncer::from_json(
            r#"[{"include":["*://go.example/*"],"exclude":["*://go.example/keep*"],"action":"redirect","param":"to"},
                {"include":["*://x.example/*"],"action":"regex-path","param":"to"}]"#,
        )
        .expect("parses");
        assert_eq!(custom.rules.len(), 1, "unsupported actions are skipped");
        assert_eq!(
            custom.target("https://go.example/a?to=https%3A%2F%2Fdest.example%2F").as_deref(),
            Some("https://dest.example/")
        );
        assert_eq!(custom.target("https://go.example/keep?to=https%3A%2F%2Fdest.example%2F"), None);
        assert!(matches!(Debouncer::from_json("{}"), Err(DebounceError::Shape)));
        assert!(Debouncer::from_json("nope").is_err());
    }
}

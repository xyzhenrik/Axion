//! What the address field turns into: a URL to load, or a search.

/// Turns address-field input into a URL. Anything that doesn't look like an address becomes a
/// search with `search_url` (where `{}` is replaced by the encoded query).
pub fn resolve_input(input: &str, search_url: &str) -> Option<String> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }
    if has_scheme(input) {
        return Some(input.to_owned());
    }
    if is_address(input) {
        let host = input.split(['/', '?', '#']).next().unwrap_or(input);
        let local = host.starts_with("localhost") || host.starts_with("127.") || host.starts_with("[::1]");
        let scheme = if local { "http" } else { "https" };
        return Some(format!("{scheme}://{input}"));
    }
    Some(search_url.replace("{}", &encode_query(input)))
}

fn has_scheme(input: &str) -> bool {
    let lower = input.to_ascii_lowercase();
    lower.contains("://")
        || ["about:", "data:", "file:", "chrome:", "view-source:", "mailto:"]
            .iter()
            .any(|s| lower.starts_with(s))
}

/// Whether address-field input is meant as an address (rather than a search).
pub fn is_address(input: &str) -> bool {
    let input = input.trim();
    has_scheme(input) || (!input.contains(char::is_whitespace) && looks_like_host(input))
}

fn looks_like_host(input: &str) -> bool {
    let host = input.split(['/', '?', '#']).next().unwrap_or(input);
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    if host.starts_with('[') {
        return host.contains(']');
    }
    let name = host.split(':').next().unwrap_or(host);
    if name.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let labels: Vec<&str> = name.split('.').collect();
    labels.len() >= 2
        && labels.iter().all(|l| !l.is_empty() && l.chars().all(|c| c.is_alphanumeric() || c == '-'))
        // A TLD of letters (example.com) or a dotted IPv4 address.
        && (labels.last().is_some_and(|tld| tld.chars().all(char::is_alphabetic))
            || (labels.len() == 4 && labels.iter().all(|l| l.parse::<u8>().is_ok())))
}

/// Percent-encodes a search query (spaces become `+`).
pub(crate) fn encode_query(query: &str) -> String {
    let mut out = String::with_capacity(query.len() * 3);
    for byte in query.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The short form shown in the address bar when it isn't being edited: the host without `www.`.
pub fn display_host(url: &str) -> String {
    // The kill-switch page stands in for the page it blocked.
    if let Some((original, _)) = crate::network::parse_blocked_url(url) {
        return display_host(&original);
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return if url == "about:blank" { String::new() } else { url.to_owned() };
    };
    if scheme == "file" {
        return rest.rsplit('/').next().unwrap_or(rest).to_owned();
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    host.strip_prefix("www.").unwrap_or(host).to_owned()
}

/// Known search engines' result pages: a host (or a host ending in `.domain` when it starts
/// with `.`), the result path (`None`: any path) and the query parameters to read.
const KNOWN_ENGINES: [(&str, Option<&str>, &[&str]); 8] = [
    ("google.", Some("/search"), &["q"]),
    ("duckduckgo.com", None, &["q"]),
    ("bing.com", Some("/search"), &["q"]),
    ("search.brave.com", Some("/search"), &["q"]),
    ("startpage.com", Some("/sp/search"), &["query", "q"]),
    ("startpage.com", Some("/do/search"), &["query", "q"]),
    ("ecosia.org", Some("/search"), &["q"]),
    ("html.duckduckgo.com", Some("/html"), &["q"]),
];

/// The search words of a search engine's result page (`https://www.google.com/search?q=10%2B10`
/// gives `10+10`): the built-in engines, and `templates` (search addresses with `{}` or `%s`
/// where the query goes, as the user's own engines and the default engine have them). `None`
/// for any other page, or when the query is empty.
pub fn search_query(url: &str, templates: &[&str]) -> Option<String> {
    let parts = UrlParts::of(url)?;
    let known = KNOWN_ENGINES.iter().find_map(|(host, path, params)| {
        let host_ok = if let Some(prefix) = host.strip_suffix('.') {
            // google.com, google.de, google.co.uk: the name before the public suffix.
            parts.host.split('.').next() == Some(prefix)
        } else {
            parts.host == *host || parts.host.ends_with(&format!(".{host}"))
        };
        (host_ok && path.is_none_or(|p| parts.path == p))
            .then(|| params.iter().find_map(|p| parts.param(p)))?
    });
    let query = known.or_else(|| {
        templates.iter().find_map(|t| {
            let t = t.replace("%s", "{}");
            let tp = UrlParts::of(&t)?;
            if tp.host != parts.host || tp.path != parts.path {
                return None;
            }
            let name = tp.pairs().find(|(_, v)| *v == "{}").map(|(k, _)| k)?;
            parts.param(name)
        })
    })?;
    let query = query.trim().to_owned();
    (!query.is_empty()).then_some(query)
}

/// A URL's host (lower case, no `www.` kept), path and query string.
struct UrlParts<'a> {
    host: String,
    path: &'a str,
    query: &'a str,
}

impl<'a> UrlParts<'a> {
    fn of(url: &'a str) -> Option<Self> {
        let (scheme, rest) = url.split_once("://")?;
        if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
            return None;
        }
        let rest = rest.split('#').next().unwrap_or(rest);
        let (before, query) = rest.split_once('?').unwrap_or((rest, ""));
        let (authority, path) = before.find('/').map_or((before, "/"), |i| (&before[..i], &before[i..]));
        let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
        let host = host.split(':').next().unwrap_or(host).to_ascii_lowercase();
        let host = host.strip_prefix("www.").map(str::to_owned).unwrap_or(host);
        let path = if path.len() > 1 { path.trim_end_matches('/') } else { path };
        Some(Self { host, path, query })
    }

    fn pairs(&self) -> impl Iterator<Item = (&'a str, &'a str)> {
        let query: &'a str = self.query;
        query.split('&').filter(|p| !p.is_empty()).map(|p| p.split_once('=').unwrap_or((p, "")))
    }

    /// The decoded value of parameter `name`.
    fn param(&self, name: &str) -> Option<String> {
        self.pairs().find(|(k, _)| *k == name).map(|(_, v)| decode_query(v))
    }
}

/// Undoes [`encode_query`]: `+` is a space, `%XX` a byte (invalid UTF-8 is replaced).
fn decode_query(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3])
                    .ok()
                    .and_then(|h| u8::from_str_radix(h, 16).ok());
                match hex {
                    Some(b) => {
                        out.push(b);
                        i += 2;
                    }
                    None => out.push(b'%'),
                }
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_queries_of_result_pages() {
        let q = |u| search_query(u, &[]);
        assert_eq!(q("https://www.google.com/search?q=10%2B10&sca_esv=1").as_deref(), Some("10+10"));
        assert_eq!(
            q("https://www.google.de/search?client=x&q=liquid+glass").as_deref(),
            Some("liquid glass")
        );
        assert_eq!(q("https://duckduckgo.com/?q=%C3%A4pfel&ia=web").as_deref(), Some("äpfel"));
        assert_eq!(q("https://www.bing.com/search?q=rust+lang&form=QBLH").as_deref(), Some("rust lang"));
        assert_eq!(q("https://search.brave.com/search?q=c%2B%2B&source=web").as_deref(), Some("c++"));
        assert_eq!(q("https://www.startpage.com/sp/search?query=tea").as_deref(), Some("tea"));
        assert_eq!(q("https://www.startpage.com/do/search?q=tea").as_deref(), Some("tea"));
        assert_eq!(q("https://www.ecosia.org/search?method=index&q=trees").as_deref(), Some("trees"));
        // Not a result page, or no query.
        assert_eq!(q("https://www.google.com/maps?q=berlin"), None);
        assert_eq!(q("https://duckduckgo.com/?q="), None);
        assert_eq!(q("https://example.com/search?q=x"), None);
        assert_eq!(q("https://www.googleapis.com/search?q=x"), None);
        assert_eq!(q("about:blank"), None);
        // A trailing lone `%` stays as it is.
        assert_eq!(q("https://www.bing.com/search?q=100%").as_deref(), Some("100%"));
    }

    #[test]
    fn search_queries_of_the_users_engines() {
        let templates =
            ["https://de.wikipedia.org/w/index.php?search=%s&title=Spezial", "https://s.example/find?x={}"];
        let q = |u| search_query(u, &templates);
        assert_eq!(
            q("https://de.wikipedia.org/w/index.php?title=Spezial&search=Glas").as_deref(),
            Some("Glas")
        );
        assert_eq!(q("https://s.example/find?x=a+b").as_deref(), Some("a b"));
        assert_eq!(q("https://s.example/other?x=a"), None);
        assert_eq!(q("https://de.wikipedia.org/wiki/Glas"), None);
    }

    const SEARCH: &str = "https://search.example/?q={}";

    #[test]
    fn addresses() {
        let r = |s| resolve_input(s, SEARCH).unwrap();
        assert_eq!(r("example.com"), "https://example.com");
        assert_eq!(r("  en.wikipedia.org/wiki/Glass "), "https://en.wikipedia.org/wiki/Glass");
        assert_eq!(r("localhost:8080/app"), "http://localhost:8080/app");
        assert_eq!(r("192.168.1.1"), "https://192.168.1.1");
        assert_eq!(r("http://example.com"), "http://example.com");
        assert_eq!(r("about:blank"), "about:blank");
    }

    #[test]
    fn searches() {
        let r = |s| resolve_input(s, SEARCH).unwrap();
        assert_eq!(r("liquid glass"), "https://search.example/?q=liquid+glass");
        assert_eq!(r("rust"), "https://search.example/?q=rust");
        assert_eq!(r("c++ & c#"), "https://search.example/?q=c%2B%2B+%26+c%23");
        assert_eq!(r("version 1.2"), "https://search.example/?q=version+1.2");
        assert_eq!(r("äpfel"), "https://search.example/?q=%C3%A4pfel");
        assert!(resolve_input("   ", SEARCH).is_none());
    }

    #[test]
    fn hosts() {
        assert_eq!(display_host("https://www.tidewater.travel/notes?id=3"), "tidewater.travel");
        assert_eq!(display_host("http://user@localhost:3000/"), "localhost:3000");
        assert_eq!(display_host("about:blank"), "");
    }
}

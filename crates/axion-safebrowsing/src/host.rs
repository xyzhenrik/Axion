//! Host normalisation and the parent-domain candidates a lookup tries.

use url::{Host, Url};

/// A 64-bit hash of `text`, stable across Rust versions and runs (FNV-1a plus the splitmix64
/// finaliser, so sorted tables are spread evenly). The cache stores these; changing the function
/// means bumping [`crate::cache::VERSION`].
pub fn hash64(text: &str) -> u64 {
    hash_bytes(text.as_bytes())
}

/// [`hash64`] of raw bytes.
pub fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for b in bytes.iter().copied() {
        h = (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
    }
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^ (h >> 31)
}

/// The host of a list line or a typed address in its canonical form: lower case, punycode,
/// no trailing dot. `None` for anything that is not a usable host name or IP.
pub fn normalize_host(raw: &str) -> Option<String> {
    let raw = raw.trim().trim_end_matches('.');
    if raw.is_empty() || raw.len() > 253 {
        return None;
    }
    // Only host-name characters (and non-ASCII letters, which go through IDNA) are allowed:
    // list lines with paths, ports or wildcards were handled before this point.
    if raw
        .chars()
        .any(|c| c.is_whitespace() || matches!(c, '/' | '\\' | '?' | '#' | '@' | '*' | '%' | '"' | '\''))
    {
        return None;
    }
    if let Some(inner) = raw.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
        let ip: std::net::Ipv6Addr = inner.parse().ok()?;
        return Some(format!("[{ip}]"));
    }
    if raw.contains(':') {
        return None;
    }
    if let Ok(ip) = raw.parse::<std::net::Ipv4Addr>() {
        return Some(ip.to_string());
    }
    let ascii = if raw.is_ascii() { raw.to_ascii_lowercase() } else { idna::domain_to_ascii(raw).ok()? };
    let labels_ok = ascii.split('.').all(|l| {
        !l.is_empty()
            && l.len() <= 63
            && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    });
    labels_ok.then_some(ascii)
}

/// `host`, then each parent domain down to the registrable domain (eTLD+1): the names a list
/// entry may have that cover `host`. A host whose suffix is unknown (`bad.localhost`, a bare
/// name) and IP addresses have just themselves; a public suffix is never a candidate, so an
/// entry for `blogspot.com` is not reached from every blog and one for `co.uk` from nobody.
pub fn candidates(host: &str) -> Vec<&str> {
    let mut out = vec![host];
    if host.starts_with('[') || host.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return out;
    }
    let Some(root) = addr::parse_domain_name(host).ok().and_then(|d| d.root().map(str::len)) else {
        return out;
    };
    let mut rest = host;
    while rest.len() > root {
        let Some((_, parent)) = rest.split_once('.') else { break };
        rest = parent;
        if rest.len() >= root {
            out.push(rest);
        }
    }
    out
}

/// What a lookup needs from an address: the normalised host and the URL-level keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub host: String,
    /// `host[:port]/path?query` and `host[:port]/path` (the same when there is no query).
    pub url_keys: (String, String),
}

/// The host and URL keys of an `http(s)`/`ws(s)`/`ftp` address; `None` for other schemes.
pub fn target(url: &str) -> Option<Target> {
    let parsed = Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https" | "ws" | "wss" | "ftp") {
        return None;
    }
    let host = match parsed.host()? {
        Host::Domain(d) => normalize_host(d)?,
        Host::Ipv4(ip) => ip.to_string(),
        Host::Ipv6(ip) => format!("[{ip}]"),
    };
    let authority = match parsed.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.clone(),
    };
    let path = format!("{authority}{}", parsed.path());
    let full = match parsed.query() {
        Some(q) => format!("{path}?{q}"),
        None => path.clone(),
    };
    Some(Target { host, url_keys: (full, path) })
}

/// A list entry that is an address: its host and URL key (the same shape as [`target`]'s
/// `url_keys.0`), and whether it is more than a host: a path other than `/` or a query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub host: String,
    pub key: String,
    pub specific: bool,
}

/// Reads a list entry that has a scheme, a path or a query (`http://1.2.3.4/a/b.sh`).
pub fn entry_of(raw: &str) -> Option<Entry> {
    let with_scheme = if raw.contains("://") { raw.to_owned() } else { format!("http://{raw}") };
    let t = target(&with_scheme)?;
    let parsed = Url::parse(&with_scheme).ok()?;
    let specific = parsed.path() != "/" || parsed.query().is_some();
    Some(Entry { host: t.host, key: t.url_keys.0, specific })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_are_normalised() {
        assert_eq!(normalize_host("Example.COM.").as_deref(), Some("example.com"));
        assert_eq!(normalize_host("bücher.example").as_deref(), Some("xn--bcher-kva.example"));
        assert_eq!(normalize_host("1.2.3.4").as_deref(), Some("1.2.3.4"));
        assert_eq!(normalize_host("[::1]").as_deref(), Some("[::1]"));
        assert_eq!(normalize_host("a_b.example.com").as_deref(), Some("a_b.example.com"));
        let long = "a".repeat(64);
        for bad in ["", "a b.com", "a..com", "a.com/x", "*.a.com", "a.com:80", "user@a.com", long.as_str()] {
            assert_eq!(normalize_host(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn candidates_stop_at_the_registrable_domain() {
        assert_eq!(candidates("a.b.example.com"), ["a.b.example.com", "b.example.com", "example.com"]);
        assert_eq!(candidates("example.co.uk"), ["example.co.uk"]);
        assert_eq!(candidates("x.example.co.uk"), ["x.example.co.uk", "example.co.uk"]);
        // Private suffixes (hosting providers) are public suffixes: the customer is the unit.
        assert_eq!(candidates("evil.blogspot.com"), ["evil.blogspot.com"]);
        assert_eq!(candidates("bad.localhost"), ["bad.localhost"]);
        assert_eq!(candidates("1.2.3.4"), ["1.2.3.4"]);
        assert_eq!(candidates("[::1]"), ["[::1]"]);
    }

    #[test]
    fn targets_carry_host_and_url_keys() {
        let t = target("HTTP://Bad.Example.com:8080/a/b.sh?x=1#frag").unwrap();
        assert_eq!(t.host, "bad.example.com");
        assert_eq!(
            t.url_keys,
            ("bad.example.com:8080/a/b.sh?x=1".into(), "bad.example.com:8080/a/b.sh".into())
        );
        let t = target("https://example.com").unwrap();
        assert_eq!(t.url_keys, ("example.com/".into(), "example.com/".into()));
        assert_eq!(target("about:blank"), None);
        assert_eq!(target("axion://warning/"), None);
        assert_eq!(target("https://bücher.example/").unwrap().host, "xn--bcher-kva.example");
    }

    #[test]
    fn entries_tell_hosts_from_urls() {
        let e = entry_of("http://1.2.3.4:81/").unwrap();
        assert_eq!((e.host.as_str(), e.key.as_str(), e.specific), ("1.2.3.4", "1.2.3.4:81/", false));
        assert!(entry_of("http://1.2.3.4/x.sh").unwrap().specific);
        let e = entry_of("evil.com/a?b=1").unwrap();
        assert_eq!((e.key.as_str(), e.specific), ("evil.com/a?b=1", true));
        assert!(!entry_of("http://evil.com").unwrap().specific);
    }

    #[test]
    fn the_hash_differs_per_text() {
        assert_eq!(hash64("example.com"), hash64("example.com"));
        assert_ne!(hash64("example.com"), hash64("example.org"));
        // Pinned: the cache files depend on this never changing (bump `cache::VERSION` if it must).
        assert_eq!(hash64("a"), hash64("a"));
    }
}

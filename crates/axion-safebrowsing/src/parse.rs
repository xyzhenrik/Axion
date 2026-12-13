//! Reading a downloaded list: one entry per line, in any of the common shapes.
//!
//! - bare hosts (`evil.example`), `*.evil.example` and `||evil.example^` (a host and its subdomains)
//! - hosts-file lines (`0.0.0.0 evil.example`, `127.0.0.1 evil.example`)
//! - URLs (`http://1.2.3.4/bin/x.sh?id=1`): entries with a path or query match that address
//!   only; a URL without either is a host entry
//! - comments (`#`, `!`, `;`, `//`, and `[Adblock]` headers), blank lines and anything that is
//!   not a host or URL are skipped (and counted).

use crate::host::{entry_of, hash64, normalize_host};

/// The hashed entries of one list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    /// Hashes of host names, sorted and unique.
    pub hosts: Vec<u64>,
    /// Hashes of `host[:port]/path[?query]` keys, sorted and unique.
    pub urls: Vec<u64>,
    /// Lines that were neither comments nor usable entries.
    pub skipped: usize,
}

impl Parsed {
    pub fn len(&self) -> usize {
        self.hosts.len() + self.urls.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Parses a list's text. The text is untrusted: nothing in it is interpreted beyond being a
/// host or URL to compare addresses against.
pub fn parse_list(text: &str) -> Parsed {
    let mut parsed = Parsed::default();
    for line in text.strip_prefix('\u{feff}').unwrap_or(text).lines() {
        match entry_of_line(line) {
            Line::Ignore => {}
            Line::Bad => parsed.skipped += 1,
            Line::Host(host) => parsed.hosts.push(hash64(&host)),
            Line::Url(key) => parsed.urls.push(hash64(&key)),
        }
    }
    parsed.hosts.sort_unstable();
    parsed.hosts.dedup();
    parsed.urls.sort_unstable();
    parsed.urls.dedup();
    parsed
}

#[derive(Debug, PartialEq, Eq)]
enum Line {
    Ignore,
    Bad,
    Host(String),
    Url(String),
}

fn is_ip(token: &str) -> bool {
    token.parse::<std::net::IpAddr>().is_ok()
}

fn entry_of_line(line: &str) -> Line {
    let line = line.trim();
    if line.is_empty() || line.starts_with(['#', '!', ';', '[']) || line.starts_with("//") {
        return Line::Ignore;
    }
    // A trailing comment.
    let line = match line.find(" #").or_else(|| line.find("\t#")) {
        Some(i) => line[..i].trim_end(),
        None => line,
    };
    let mut tokens = line.split_whitespace();
    let Some(first) = tokens.next() else { return Line::Ignore };
    let token = match tokens.next() {
        // A hosts file: `0.0.0.0 evil.example`. Its own name for this computer is no entry.
        Some(second) if is_ip(first) => {
            if matches!(second, "localhost" | "localhost.localdomain" | "local" | "broadcasthost") {
                return Line::Ignore;
            }
            second
        }
        // Anything else with more than one word is not a list entry.
        Some(_) => return Line::Bad,
        None => first,
    };
    let token = token.strip_prefix("||").unwrap_or(token).trim_end_matches('^');
    let token = token.strip_prefix("*.").unwrap_or(token);
    if token.contains("://") || token.contains('/') || token.contains('?') {
        return match entry_of(token) {
            Some(e) if e.specific => Line::Url(e.key),
            // A URL without path or query names a host (on any port).
            Some(e) => Line::Host(e.host),
            None => Line::Bad,
        };
    }
    match normalize_host(token) {
        // A bare IP in a hosts file's first column is not an entry; a lone IP is.
        Some(host) => Line::Host(host),
        None => Line::Bad,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(h: &str) -> u64 {
        hash64(h)
    }

    #[test]
    fn bare_hosts_and_comments() {
        let p = parse_list(
            "# comment\n! other\n; x\n// y\n[Adblock Plus]\n\nEvil.Example\nevil.example\nb.example # why\n",
        );
        assert_eq!(p.hosts.len(), 2);
        assert!(p.hosts.contains(&host("evil.example")) && p.hosts.contains(&host("b.example")));
        assert_eq!((p.urls.len(), p.skipped), (0, 0));
    }

    #[test]
    fn the_hosts_file_format() {
        let p = parse_list(
            "127.0.0.1 localhost\n::1 localhost\n0.0.0.0 bad.example\n127.0.0.1\tworse.example\n0.0.0.0 0.0.0.0\n",
        );
        assert!(p.hosts.contains(&host("bad.example")));
        assert!(p.hosts.contains(&host("worse.example")));
        assert!(!p.hosts.contains(&host("localhost")));
        assert_eq!(p.hosts.len(), 3, "the last line is the IP 0.0.0.0 itself");
    }

    #[test]
    fn url_lists_keep_paths_and_queries() {
        let p = parse_list(
            "http://1.2.3.4:8080/bin/x.sh\nhttps://Evil.example/a?id=1#f\nhttp://host.example/\nhttp://other.example\n",
        );
        assert_eq!(p.urls.len(), 2);
        assert!(p.urls.contains(&hash64("1.2.3.4:8080/bin/x.sh")));
        assert!(p.urls.contains(&hash64("evil.example/a?id=1")));
        assert!(p.hosts.contains(&host("host.example")) && p.hosts.contains(&host("other.example")));
    }

    #[test]
    fn adblock_and_wildcard_forms_are_hosts() {
        let p = parse_list("||bad.example^\n*.worse.example\n");
        assert!(p.hosts.contains(&host("bad.example")) && p.hosts.contains(&host("worse.example")));
    }

    #[test]
    fn bad_lines_are_skipped_and_counted() {
        let p = parse_list("not a host line\nin valid..host\n<script>alert(1)</script>\nok.example\n");
        assert_eq!(p.hosts, vec![host("ok.example")]);
        assert_eq!(p.skipped, 3);
        assert_eq!(parse_list("").len(), 0);
        assert!(parse_list("\u{feff}\r\n\r\n").is_empty());
    }

    #[test]
    fn unicode_hosts_become_punycode() {
        let p = parse_list("bücher.example\n");
        assert_eq!(p.hosts, vec![host("xn--bcher-kva.example")]);
    }
}

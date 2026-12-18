//! Hosts and sites: a *site* is the registrable domain (eTLD+1), so `news.example.co.uk` and
//! `www.example.co.uk` are the same site.

use url::Url;

/// The URL's host without a leading `www.`, lower case. `None` for URLs without a host.
pub fn host(url: &str) -> Option<String> {
    let host = Url::parse(url).ok()?.host_str()?.to_ascii_lowercase();
    Some(host.strip_prefix("www.").map(str::to_owned).unwrap_or(host))
}

/// The URL's host, lower case, with a leading `www.` kept.
pub fn raw_host(url: &str) -> Option<String> {
    Some(Url::parse(url).ok()?.host_str()?.to_ascii_lowercase())
}

/// Whether `host` is one of `list` or a subdomain of one (entries are lower case host names).
pub fn host_in(host: &str, list: &[String]) -> bool {
    list.iter().any(|entry| {
        let entry = entry.trim().trim_start_matches('.').to_ascii_lowercase();
        !entry.is_empty()
            && (host == entry || host.strip_suffix(&entry).is_some_and(|rest| rest.ends_with('.')))
    })
}

/// The registrable domain of the URL's host (the host itself for IPs and unknown suffixes).
pub fn site(url: &str) -> Option<String> {
    let parsed = Url::parse(url).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if parsed.host().is_some_and(|h| !matches!(h, url::Host::Domain(_))) {
        return Some(host);
    }
    let root = addr::parse_domain_name(&host).ok().and_then(|d| d.root().map(str::to_owned));
    Some(root.unwrap_or(host))
}

/// Whether two URLs belong to different sites. Pages without a site (about:blank, data:)
/// count as the same site as anything, so they never trigger cross-site rules.
pub fn is_cross_site(a: &str, b: &str) -> bool {
    match (site(a), site(b)) {
        (Some(a), Some(b)) => a != b,
        _ => false,
    }
}

/// `url` on `https://` when it is a plain `http://` address of a public site: the address HTTPS
/// first tries. `None` for other schemes, addresses with their own port, local and private
/// hosts (`localhost`, `*.local`, IP addresses, single-label names), where HTTPS usually does
/// not exist and the upgrade would only delay the page.
pub fn https_upgrade(url: &str) -> Option<String> {
    let mut parsed = Url::parse(url).ok()?;
    if parsed.scheme() != "http" || parsed.port().is_some() {
        return None;
    }
    let url::Host::Domain(host) = parsed.host()? else { return None };
    let host = host.to_ascii_lowercase();
    let local = !host.contains('.')
        || host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
        || host.ends_with(".lan")
        || host.ends_with(".home.arpa");
    if local {
        return None;
    }
    parsed.set_scheme("https").ok()?;
    Some(parsed.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_http_of_public_sites_is_upgraded() {
        assert_eq!(
            https_upgrade("http://news.example/a?b=1#c").as_deref(),
            Some("https://news.example/a?b=1#c")
        );
        assert_eq!(https_upgrade("https://news.example/"), None);
        assert_eq!(https_upgrade("http://news.example:8080/"), None);
        assert_eq!(https_upgrade("http://localhost/"), None);
        assert_eq!(https_upgrade("http://printer.local/"), None);
        assert_eq!(https_upgrade("http://nas/"), None);
        assert_eq!(https_upgrade("http://192.168.0.2/"), None);
        assert_eq!(https_upgrade("http://[::1]/"), None);
        assert_eq!(https_upgrade("ftp://news.example/"), None);
    }

    #[test]
    fn host_lists_cover_subdomains_only() {
        let list = vec!["accounts.google.com".to_owned(), "Login.Live.com".to_owned()];
        assert!(host_in("accounts.google.com", &list));
        assert!(host_in("x.accounts.google.com", &list));
        assert!(host_in("login.live.com", &list));
        assert!(!host_in("evilaccounts.google.com", &list));
        assert!(!host_in("google.com", &list));
        assert!(!host_in("accounts.google.com.evil.net", &list));
        assert!(!host_in("anything.net", &[String::new()]));
    }

    #[test]
    fn hosts_and_sites() {
        assert_eq!(host("https://www.Example.com/a").as_deref(), Some("example.com"));
        assert_eq!(site("https://news.bbc.co.uk/").as_deref(), Some("bbc.co.uk"));
        assert_eq!(site("http://127.0.0.1:8080/").as_deref(), Some("127.0.0.1"));
        assert_eq!(site("about:blank"), None);
        assert!(is_cross_site("https://a.example.com/", "https://ads.net/x"));
        assert!(!is_cross_site("https://a.example.com/", "https://b.example.com/"));
        assert!(!is_cross_site("about:blank", "https://ads.net/"));
    }
}

//! The lists, loaded: sorted hash tables searched by binary search. A lookup hashes at most a
//! handful of strings (the host and its parent domains, the two URL keys) and does one binary
//! search per list and table: microseconds at a million entries, no allocation per entry, safe
//! to call on Chromium's IO thread.

use crate::cache::{Cache, ListData};
use crate::host::{Target, candidates, hash64};
use crate::{Kind, ListSpec};

/// One list in memory.
#[derive(Debug)]
struct Loaded {
    name: String,
    kind: Kind,
    report_url: String,
    fetched: u64,
    hosts: Vec<u64>,
    urls: Vec<u64>,
}

/// What a lookup found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub kind: Kind,
    /// The list's name.
    pub list: String,
    pub report_url: String,
    /// When the list was downloaded (unix seconds).
    pub fetched: u64,
    /// The host or `host/path` that matched.
    pub matched: String,
}

/// What Settings shows of a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListInfo {
    pub name: String,
    pub url: String,
    pub kind: Kind,
    pub enabled: bool,
    /// Entries in memory (`None`: not downloaded yet, or left out for the memory limit).
    pub entries: Option<usize>,
    /// When it was downloaded (unix seconds).
    pub fetched: Option<u64>,
    /// Not loaded because it would not fit `max_memory_mb`.
    pub over_budget: bool,
}

#[derive(Debug, Default)]
pub struct Matcher {
    lists: Vec<Loaded>,
}

impl Matcher {
    /// Loads the enabled lists from the cache in their order, each as long as the total stays
    /// within `max_bytes`; also what Settings shows of every list.
    pub fn load(specs: &[ListSpec], cache: &Cache, max_bytes: usize) -> (Self, Vec<ListInfo>) {
        let mut matcher = Self::default();
        let mut infos = Vec::with_capacity(specs.len());
        let mut used = 0;
        for spec in specs {
            let mut info = ListInfo {
                name: spec.name.clone(),
                url: spec.url.clone(),
                kind: spec.kind,
                enabled: spec.enabled,
                entries: None,
                fetched: None,
                over_budget: false,
            };
            if spec.enabled
                && let Some(data) = cache.read(&spec.url)
            {
                info.fetched = Some(data.fetched);
                if used + data.bytes() > max_bytes {
                    info.over_budget = true;
                    tracing::warn!(list = %spec.name, "Safe Browsing list left out: over the memory limit");
                } else {
                    used += data.bytes();
                    info.entries = Some(data.entries.len());
                    matcher.add(spec, data);
                }
            }
            infos.push(info);
        }
        (matcher, infos)
    }

    fn add(&mut self, spec: &ListSpec, data: ListData) {
        self.lists.push(Loaded {
            name: spec.name.clone(),
            // The user's choice of kind beats the one the file was written with.
            kind: spec.kind,
            report_url: spec.report_url.clone(),
            fetched: data.fetched,
            hosts: data.entries.hosts,
            urls: data.entries.urls,
        });
    }

    /// Tests and tools: a matcher from list text.
    pub fn from_text(lists: &[(ListSpec, &str)]) -> Self {
        let mut matcher = Self::default();
        for (spec, text) in lists {
            let entries = crate::parse::parse_list(text);
            matcher.add(spec, ListData { kind: spec.kind, fetched: 0, entries });
        }
        matcher
    }

    pub fn is_empty(&self) -> bool {
        self.lists.is_empty()
    }

    /// Entries in all loaded lists.
    pub fn entries(&self) -> usize {
        self.lists.iter().map(|l| l.hosts.len() + l.urls.len()).sum()
    }

    /// Memory the tables take.
    pub fn bytes(&self) -> usize {
        self.entries() * 8
    }

    /// The first list that names the address: its URL (host, port and path; with the query
    /// too when the entry has one) or its host or a parent domain of it.
    pub fn lookup(&self, target: &Target) -> Option<Hit> {
        if self.lists.is_empty() {
            return None;
        }
        let url_full = hash64(&target.url_keys.0);
        let url_path = hash64(&target.url_keys.1);
        let hosts: Vec<(&str, u64)> = candidates(&target.host).into_iter().map(|h| (h, hash64(h))).collect();
        for list in &self.lists {
            if !list.urls.is_empty() {
                if list.urls.binary_search(&url_full).is_ok() {
                    return Some(list.hit(target.url_keys.0.clone()));
                }
                if url_path != url_full && list.urls.binary_search(&url_path).is_ok() {
                    return Some(list.hit(target.url_keys.1.clone()));
                }
            }
            for (host, hash) in &hosts {
                if list.hosts.binary_search(hash).is_ok() {
                    return Some(list.hit((*host).to_owned()));
                }
            }
        }
        None
    }
}

impl Loaded {
    fn hit(&self, matched: String) -> Hit {
        Hit {
            kind: self.kind,
            list: self.name.clone(),
            report_url: self.report_url.clone(),
            fetched: self.fetched,
            matched,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::target;

    fn spec(name: &str, kind: Kind) -> ListSpec {
        ListSpec {
            name: name.into(),
            url: format!("https://lists.example/{name}"),
            kind,
            enabled: true,
            report_url: String::new(),
        }
    }

    fn lookup(m: &Matcher, url: &str) -> Option<Hit> {
        m.lookup(&target(url).unwrap())
    }

    #[test]
    fn hosts_and_their_subdomains_match() {
        let m = Matcher::from_text(&[(spec("phish", Kind::Phishing), "evil.example\n0.0.0.0 worse.test\n")]);
        let hit = lookup(&m, "https://evil.example/login").unwrap();
        assert_eq!(
            (hit.kind, hit.list.as_str(), hit.matched.as_str()),
            (Kind::Phishing, "phish", "evil.example")
        );
        assert_eq!(lookup(&m, "http://a.b.evil.example:8080/x").unwrap().matched, "evil.example");
        // A trailing dot (the absolute form of a name) and capitals are the same host.
        assert!(lookup(&m, "https://EVIL.example./").is_some());
        assert!(lookup(&m, "https://worse.test/").is_some());
        // A different registrable domain or a sibling is not covered.
        assert_eq!(lookup(&m, "https://notevil.example/"), None);
        assert_eq!(lookup(&m, "https://example/"), None);
        assert_eq!(lookup(&m, "https://good.example/"), None);
    }

    #[test]
    fn a_listed_subdomain_does_not_list_its_parent_or_siblings() {
        let m = Matcher::from_text(&[(spec("l", Kind::Malware), "bad.example.com\n")]);
        assert!(lookup(&m, "https://bad.example.com/").is_some());
        assert!(lookup(&m, "https://x.bad.example.com/").is_some());
        assert_eq!(lookup(&m, "https://example.com/"), None);
        assert_eq!(lookup(&m, "https://good.example.com/"), None);
    }

    #[test]
    fn hosting_providers_are_not_listed_as_a_whole() {
        // `blogspot.com` is a public suffix: one bad blog does not make the others bad, and an
        // entry for the provider itself is not reached from its customers.
        let m = Matcher::from_text(&[(spec("l", Kind::Phishing), "blogspot.com\nbad.blogspot.com\n")]);
        assert!(lookup(&m, "https://bad.blogspot.com/").is_some());
        assert_eq!(lookup(&m, "https://good.blogspot.com/"), None);
    }

    #[test]
    fn url_entries_match_their_address_only() {
        let m = Matcher::from_text(&[(
            spec("urls", Kind::Malware),
            "http://1.2.3.4/bin/x.sh\nhttps://files.example/a?id=7\nhttp://5.6.7.8:8080/p\n",
        )]);
        assert!(lookup(&m, "http://1.2.3.4/bin/x.sh").is_some());
        // A path entry matches with any query, a query entry only with that query.
        assert!(lookup(&m, "http://1.2.3.4/bin/x.sh?cache=1").is_some());
        assert_eq!(lookup(&m, "http://1.2.3.4/bin/y.sh"), None);
        assert_eq!(lookup(&m, "http://1.2.3.4/"), None);
        assert!(lookup(&m, "https://files.example/a?id=7").is_some());
        assert_eq!(lookup(&m, "https://files.example/a?id=8"), None);
        assert_eq!(lookup(&m, "https://files.example/a"), None);
        assert!(lookup(&m, "http://5.6.7.8:8080/p").is_some());
        assert_eq!(lookup(&m, "http://5.6.7.8/p"), None);
        assert_eq!(lookup(&m, "http://files.example/other"), None);
    }

    #[test]
    fn the_first_list_wins_and_the_hit_names_it() {
        let m = Matcher::from_text(&[
            (spec("one", Kind::Unwanted), "a.example\n"),
            (spec("two", Kind::Malware), "a.example\nb.example\n"),
        ]);
        assert_eq!(lookup(&m, "http://a.example/").unwrap().list, "one");
        assert_eq!(lookup(&m, "http://b.example/").unwrap().list, "two");
        assert_eq!((m.entries(), m.bytes()), (3, 24));
    }

    #[test]
    fn the_memory_limit_leaves_later_lists_out() {
        let dir = std::env::temp_dir().join(format!("axion-sb-mem-{}", std::process::id()));
        let cache = Cache::new(dir.clone());
        let specs = [spec("a", Kind::Phishing), spec("b", Kind::Malware), spec("c", Kind::Malware)];
        for (s, text) in specs.iter().zip(["a.example\nb.example\n", "c.example\nd.example\n", "e.example\n"])
        {
            let entries = crate::parse::parse_list(text);
            cache.write(&s.url, &ListData { kind: s.kind, fetched: 7, entries }).unwrap();
        }
        // Room for 3 entries: the first list (2) fits, the second (2) does not, the third (1) does.
        let (m, infos) = Matcher::load(&specs, &cache, 24);
        assert_eq!(
            infos.iter().map(|i| (i.entries, i.over_budget)).collect::<Vec<_>>(),
            [(Some(2), false), (None, true), (Some(1), false)]
        );
        assert_eq!(m.entries(), 3);
        assert_eq!(infos[0].fetched, Some(7));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn disabled_and_missing_lists_are_not_loaded() {
        let dir = std::env::temp_dir().join(format!("axion-sb-off-{}", std::process::id()));
        let cache = Cache::new(dir.clone());
        let mut off = spec("off", Kind::Phishing);
        off.enabled = false;
        cache
            .write(
                &off.url,
                &ListData { kind: off.kind, fetched: 1, entries: crate::parse::parse_list("x.example\n") },
            )
            .unwrap();
        let (m, infos) = Matcher::load(&[off, spec("never", Kind::Phishing)], &cache, usize::MAX);
        assert!(m.is_empty());
        assert_eq!(infos.iter().map(|i| i.entries).collect::<Vec<_>>(), [None, None]);
        std::fs::remove_dir_all(dir).ok();
    }
}

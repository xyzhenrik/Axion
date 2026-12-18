//! The Apple export: Shields' filter lists as WebKit content blocker rule lists
//! (`WKContentRuleList`), plus the matcher the apps count blocked requests with.
//!
//! WebKit applies content blockers itself, from compiled JSON lists, with no callback per request
//! and no per-request code, so the export is *static*. What follows from that:
//!
//! - **Levels.** `net` holds every network rule restricted to third-party loads (Standard: first
//!   party stays alone; rules that are explicitly first-party only are left out of it);
//!   `net-first-party` holds the first-party counterparts and is attached on top of `net` for
//!   Aggressive. Off attaches nothing. The app picks the lists per site (a per-site level is "which
//!   lists this tab has"), so changing a level never recompiles anything.
//! - **Exceptions** (`@@` rules, `#@#`) are `ignore-previous-rules` rules. WebKit applies them
//!   only inside their own list, so every chunk of a family repeats the family's exceptions.
//! - **Size.** WebKit refuses lists above 150 000 rules; a family is split into chunks of at
//!   most `max_rules` rules (exceptions included).
//! - **Cosmetic filters** become `css-display-none` rules (`cosmetic` family, attached when
//!   `hide_ad_elements` is on). Scriptlets, `$redirect` stand-ins, `$removeparam` and anything the
//!   adblock-rust converter cannot express are not part of the export.
//! - **Third-party cookies** are a tiny `cookies` list (`block-cookies` for third-party loads,
//!   with sign-in hosts excepted).
//! - **First-party protection** (Brave's standard-mode rule): every chunk of the third-party
//!   `net` family ends with an `ignore-previous-rules` rule for first-party loads, so a rule that
//!   slipped through without a party restriction can never block a site's own resources.
//! - **Mixed content** is a tiny, always attached `mixed-content` list: `make-https` for the
//!   `http://` subresources of `https://` pages (local addresses excepted).
//!
//! The lists are compiled by the app and named by a hash of their content, so a list WebKit has
//! compiled already is found again by name and never rebuilt. Converting the (large) filter
//! lists is cached in the shields directory by a hash of the list texts.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use adblock::content_blocking::{CbAction, CbLoadType, CbResourceType, CbRule, CbTrigger, CbType};
use adblock::lists::{FilterSet, ParseOptions, RuleTypes};

use crate::lists::{self, Engines};
use crate::{ResourceKind, Settings, Shields, Verdict};

/// Bumped whenever the generated rules change for the same input.
const FORMAT_VERSION: u32 = 2;
/// The directory (below the shields directory) of the export.
const DIR: &str = "webkit";
const ENGINE_FILE: &str = "engine";
const POPUPS_FILE: &str = "popups";

/// WebKit's own limit on the rules of one content blocker list.
pub const WEBKIT_MAX_RULES: usize = 150_000;

#[derive(Debug, thiserror::Error)]
pub enum WebkitError {
    #[error("reading or writing the content blocker files failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("encoding the content blocker rules failed: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the filter lists could not be converted")]
    Convert,
    #[error("the exceptions alone ({exceptions}) fill a list of {max} rules")]
    TooManyExceptions { exceptions: usize, max: usize },
}

/// Which part of the protection a rule list is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    /// Third-party ad and tracker rules (Standard and Aggressive).
    Network,
    /// The first-party counterparts (Aggressive only, on top of `Network`).
    NetworkFirstParty,
    /// Ad placeholders hidden (`shields.hide_ad_elements`).
    Cosmetic,
    /// Third-party cookies blocked (`shields.block_third_party_cookies`).
    Cookies,
    /// `http://` subresources of `https://` pages upgraded (always attached, at every level).
    MixedContent,
}

impl Family {
    pub fn name(self) -> &'static str {
        match self {
            Self::Network => "net",
            Self::NetworkFirstParty => "net-first-party",
            Self::Cosmetic => "cosmetic",
            Self::Cookies => "cookies",
            Self::MixedContent => "mixed-content",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        [Self::Network, Self::NetworkFirstParty, Self::Cosmetic, Self::Cookies, Self::MixedContent]
            .into_iter()
            .find(|f| f.name() == name)
    }
}

/// One rule list file of the export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleList {
    /// A name that contains a hash of the content: a list WebKit has under this name is this list.
    pub identifier: String,
    pub family: Family,
    pub rule_count: usize,
    /// The JSON file (the source of `WKContentRuleListStore.compileContentRuleList`).
    pub path: PathBuf,
}

/// What the export is built from besides the filter lists.
#[derive(Clone, Debug)]
pub struct ExportSettings {
    /// Rules per list at most (WebKit allows [`WEBKIT_MAX_RULES`]).
    pub max_rules: usize,
    pub block_third_party_cookies: bool,
    /// Hosts that keep their cookies as third parties (sign-in providers).
    pub sign_in_hosts: Vec<String>,
}

impl Default for ExportSettings {
    fn default() -> Self {
        Self { max_rules: WEBKIT_MAX_RULES, block_third_party_cookies: true, sign_in_hosts: Vec::new() }
    }
}

/// Where the cached raw text of the list at `url` lives (the app downloads into it).
pub fn list_path(shields_dir: &Path, url: &str) -> PathBuf {
    lists::list_path(shields_dir, url)
}

/// The lists that are missing or older than `max_age` (all of them with `force`): their address
/// and the file to write the downloaded text to.
pub fn lists_to_download(
    shields_dir: &Path,
    urls: &[String],
    max_age: Duration,
    force: bool,
) -> Vec<(String, PathBuf)> {
    urls.iter()
        .filter_map(|url| {
            let path = list_path(shields_dir, url);
            let fresh = std::fs::metadata(&path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age <= max_age);
            (force || !fresh).then(|| (url.clone(), path))
        })
        .collect()
}

/// The extra redirect resources and scriptlets (`shields.resources_url`, Brave's set by
/// default) to download when missing or older than `max_age` (always with `force`): their
/// address and the file to write the text to. Empty when no address is set.
pub fn resources_to_download(
    shields_dir: &Path,
    url: &str,
    max_age: Duration,
    force: bool,
) -> Option<(String, PathBuf)> {
    if url.trim().is_empty() {
        return None;
    }
    let path = crate::resources::extra_path(shields_dir);
    let fresh = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age <= max_age);
    (force || !fresh).then(|| (url.to_owned(), path))
}

/// Hash of the cached list texts (what the converted rules and the matcher are built from), and
/// the texts.
fn source_hash(shields_dir: &Path, urls: &[String]) -> (u64, Vec<String>) {
    let mut texts = Vec::new();
    let mut bytes: Vec<u8> = FORMAT_VERSION.to_le_bytes().to_vec();
    for url in urls {
        if let Ok(text) = std::fs::read_to_string(list_path(shields_dir, url)) {
            bytes.extend(url.bytes());
            bytes.push(0);
            bytes.extend(lists::hash64(text.bytes()).to_le_bytes());
            texts.push(text);
        }
    }
    (lists::hash64(bytes), texts)
}

/// Converts the lists to rule lists (every family split into chunks of at most `max_rules`).
pub fn convert(texts: &[String], max_rules: usize) -> Result<Vec<(Family, Vec<CbRule>)>, WebkitError> {
    let (blocks, exceptions) = convert_kind(texts, RuleTypes::NetworkOnly)?;
    let (cosmetic, cosmetic_exceptions) = convert_kind(texts, RuleTypes::CosmeticOnly)?;
    let mut third = Vec::new();
    let mut first = Vec::new();
    for rule in blocks {
        match rule.trigger.load_type.as_slice() {
            [] => {
                let mut as_third = rule.clone();
                as_third.trigger.load_type = vec![CbLoadType::ThirdParty];
                third.push(as_third);
                let mut as_first = rule;
                as_first.trigger.load_type = vec![CbLoadType::FirstParty];
                first.push(as_first);
            }
            [CbLoadType::FirstParty] => first.push(rule),
            _ => third.push(rule),
        }
    }
    let mut out = Vec::new();
    // The standard list's last rule protects first-party loads (see the module docs).
    let mut third_tail = exceptions.clone();
    third_tail.push(first_party_protection());
    for (family, rules, tail) in [
        (Family::Network, third, &third_tail),
        (Family::NetworkFirstParty, first, &exceptions),
        (Family::Cosmetic, cosmetic, &cosmetic_exceptions),
    ] {
        for chunk in chunks(&rules, tail, max_rules)? {
            out.push((family, chunk));
        }
    }
    Ok(out)
}

/// Blocking rules and exception rules of one kind of filters, in the order WebKit needs.
fn convert_kind(texts: &[String], rule_types: RuleTypes) -> Result<(Vec<CbRule>, Vec<CbRule>), WebkitError> {
    // Debug mode keeps each filter's source line, which the conversion needs.
    let mut set = FilterSet::new(true);
    for text in texts {
        set.add_filter_list(text.clone(), ParseOptions { rule_types, ..ParseOptions::default() });
    }
    let (rules, _used) = set.into_content_blocking().map_err(|()| WebkitError::Convert)?;
    Ok(rules.into_iter().partition(|r| r.action.typ != CbType::IgnorePreviousRules))
}

/// The rule that ends the standard list: first-party loads ignore everything before it.
pub fn first_party_protection() -> CbRule {
    CbRule {
        action: CbAction { typ: CbType::IgnorePreviousRules, selector: None },
        trigger: CbTrigger {
            url_filter: ".*".into(),
            load_type: vec![CbLoadType::FirstParty],
            ..Default::default()
        },
    }
}

/// The mixed-content list: `http://` subresources of `https://` pages are loaded over `https://`.
/// One rule per resource type (a set of types would serialize in a random order and change the
/// list's name), local addresses excepted. Documents are not part of it: a navigation is
/// upgraded by the app, which can fall back.
pub fn mixed_content_rules() -> Vec<CbRule> {
    let mut rules: Vec<CbRule> = [
        CbResourceType::Image,
        CbResourceType::StyleSheet,
        CbResourceType::Script,
        CbResourceType::Font,
        CbResourceType::Raw,
        CbResourceType::SvgDocument,
        CbResourceType::Media,
    ]
    .into_iter()
    .map(|kind| CbRule {
        action: CbAction { typ: CbType::MakeHttps, selector: None },
        trigger: CbTrigger {
            url_filter: "^http://".into(),
            resource_type: Some(HashSet::from([kind])),
            if_top_url: Some(vec!["^https://".into()]),
            ..Default::default()
        },
    })
    .collect();
    // WebKit's url-filter has no alternation: one exception per kind of local address.
    for local in [
        "^http://localhost[:/]",
        "^http://127\\.0\\.0\\.1[:/]",
        "^http://\\[::1\\][:/]",
        "^http://[^/:]*\\.localhost[:/]",
        "^http://[^/:]*\\.local[:/]",
    ] {
        rules.push(CbRule {
            action: CbAction { typ: CbType::IgnorePreviousRules, selector: None },
            trigger: CbTrigger { url_filter: local.into(), ..Default::default() },
        });
    }
    rules
}

/// `rules` in lists of at most `max` rules, each ending with all `exceptions`.
fn chunks(rules: &[CbRule], exceptions: &[CbRule], max: usize) -> Result<Vec<Vec<CbRule>>, WebkitError> {
    if rules.is_empty() {
        return Ok(Vec::new());
    }
    let room = max.saturating_sub(exceptions.len());
    if room == 0 {
        return Err(WebkitError::TooManyExceptions { exceptions: exceptions.len(), max });
    }
    Ok(rules.chunks(room).map(|part| part.iter().chain(exceptions).cloned().collect()).collect())
}

/// The cookies list: third-party loads lose their cookies, except to the sign-in hosts.
pub fn cookie_rules(sign_in_hosts: &[String]) -> Vec<CbRule> {
    let mut rules = vec![CbRule {
        action: adblock::content_blocking::CbAction { typ: CbType::BlockCookies, selector: None },
        trigger: adblock::content_blocking::CbTrigger {
            url_filter: ".*".into(),
            load_type: vec![CbLoadType::ThirdParty],
            ..Default::default()
        },
    }];
    for host in sign_in_hosts {
        let host = host.trim().trim_start_matches('.').to_ascii_lowercase();
        let valid =
            !host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
        if !valid {
            continue;
        }
        let escaped = host.replace('.', "\\.");
        // The host itself, and any subdomain of it.
        for prefix in ["", "[^/:]*\\."] {
            rules.push(CbRule {
                action: adblock::content_blocking::CbAction {
                    typ: CbType::IgnorePreviousRules,
                    selector: None,
                },
                trigger: adblock::content_blocking::CbTrigger {
                    url_filter: format!("^https?://{prefix}{escaped}[:/]"),
                    ..Default::default()
                },
            });
        }
    }
    rules
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(tmp, path)
}

/// Writes one list's JSON (named by its content) and describes it.
fn write_list(dir: &Path, family: Family, index: usize, rules: &[CbRule]) -> Result<RuleList, WebkitError> {
    let json = serde_json::to_string(rules)?;
    let identifier = format!("axion-{}-{index}-{:016x}", family.name(), lists::hash64(json.bytes()));
    let path = dir.join(format!("{identifier}.json"));
    write_atomic(&path, json.as_bytes())?;
    Ok(RuleList { identifier, family, rule_count: rules.len(), path })
}

/// Builds (or finds, when the cached lists did not change) the rule lists of the cached filter
/// lists `urls` in `shields_dir`, writing their JSON under `shields_dir/webkit`. Slow for large
/// lists the first time: call it off the main thread.
pub fn build_rule_lists(
    shields_dir: &Path,
    urls: &[String],
    settings: &ExportSettings,
) -> Result<Vec<RuleList>, WebkitError> {
    let dir = shields_dir.join(DIR);
    std::fs::create_dir_all(&dir)?;
    let (hash, texts) = source_hash(shields_dir, urls);
    let key = format!("{hash:016x} {}", settings.max_rules);
    let manifest = dir.join("manifest.txt");
    let mut lists = match read_manifest(&manifest, &key, &dir) {
        Some(lists) => lists,
        None if texts.is_empty() => Vec::new(),
        None => {
            let mut lists = Vec::new();
            let mut counts: HashMap<Family, usize> = HashMap::new();
            for (family, rules) in convert(&texts, settings.max_rules)? {
                let index = counts.entry(family).or_insert(0);
                lists.push(write_list(&dir, family, *index, &rules)?);
                *index += 1;
            }
            let mut text = format!("{key}\n");
            for list in &lists {
                text.push_str(&format!("{}\t{}\t{}\n", list.family.name(), list.identifier, list.rule_count));
            }
            write_atomic(&manifest, text.as_bytes())?;
            lists
        }
    };
    if settings.block_third_party_cookies {
        lists.push(write_list(&dir, Family::Cookies, 0, &cookie_rules(&settings.sign_in_hosts))?);
    }
    lists.push(write_list(&dir, Family::MixedContent, 0, &mixed_content_rules())?);
    // Files of older builds (other list texts, other sign-in hosts) are not needed any more.
    let keep: HashSet<String> =
        lists.iter().map(|l| format!("{}.json", l.identifier)).chain(["manifest.txt".to_owned()]).collect();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_engine = name.starts_with(ENGINE_FILE) || name.starts_with(POPUPS_FILE);
            if !keep.contains(&name) && !is_engine {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    Ok(lists)
}

/// The manifest's lists when it was written for `key` and all its files are there.
fn read_manifest(manifest: &Path, key: &str, dir: &Path) -> Option<Vec<RuleList>> {
    let text = std::fs::read_to_string(manifest).ok()?;
    let mut lines = text.lines();
    if lines.next()? != key {
        return None;
    }
    let mut out = Vec::new();
    for line in lines {
        let mut parts = line.split('\t');
        let family = Family::from_name(parts.next()?)?;
        let identifier = parts.next()?.to_owned();
        let rule_count = parts.next()?.parse().ok()?;
        let path = dir.join(format!("{identifier}.json"));
        if !path.is_file() {
            return None;
        }
        out.push(RuleList { identifier, family, rule_count, path });
    }
    Some(out)
}

impl Shields {
    /// A Shields (the matcher: levels, `check_request`, `allow_navigation`, tracking
    /// parameters) over the filter lists the app downloaded into `shields_dir`. The compiled
    /// engines are cached by a hash of the list texts, so a start with unchanged lists only
    /// deserializes. Slow the first time: call it off the main thread.
    pub fn from_cached_lists(shields_dir: &Path, settings: Settings) -> Arc<Self> {
        let dir = shields_dir.join(DIR);
        let _ = std::fs::create_dir_all(&dir);
        let (hash, texts) = source_hash(shields_dir, &settings.lists);
        let mut engines = load_engines(&dir, hash).unwrap_or_else(|| {
            let mut network = FilterSet::new(false);
            let mut popups = FilterSet::new(false);
            for text in &texts {
                popups.add_filter_list(lists::popup_rules(text), ParseOptions::default());
                network.add_filter_list(text.clone(), ParseOptions::default());
            }
            let engines = Engines {
                network: adblock::Engine::new_with_filter_set(network),
                popups: adblock::Engine::new_with_filter_set(popups),
                resources: crate::ResourceInfo::default(),
            };
            let _ = write_atomic(
                &dir.join(format!("{ENGINE_FILE}-{hash:016x}.dat")),
                &engines.network.serialize(),
            );
            let _ = write_atomic(
                &dir.join(format!("{POPUPS_FILE}-{hash:016x}.dat")),
                &engines.popups.serialize(),
            );
            engines
        });
        // The embedded uBlock Origin set plus the extra set the app downloaded (Brave's).
        engines.use_resources(Some(shields_dir));
        let shields = Shields::with_engines(engines, settings, shields_dir.to_path_buf());
        shields.ready.store(!texts.is_empty(), Ordering::Relaxed);
        shields
    }

    /// A Shields without filter lists yet (levels, tracking parameters and the like work; nothing
    /// is on a block list), to be replaced by [`Shields::from_cached_lists`] once that is built.
    pub fn without_lists(shields_dir: &Path, settings: Settings) -> Arc<Self> {
        let shields = Shields::with_engines(Engines::empty(), settings, shields_dir.to_path_buf());
        shields.ready.store(false, Ordering::Relaxed);
        shields
    }

    /// Whether Shields would block this request on this page (the request failed in the page
    /// and the app wants to know whether Shields is the reason).
    pub fn would_block(&self, url: &str, page_url: &str, kind: ResourceKind) -> bool {
        matches!(self.check_request(url, page_url, kind), Verdict::Block | Verdict::Substitute(_))
    }

    /// Like [`Shields::would_block`] for a request of the frame at `frame_url` (which decides
    /// what is third-party) of the tab showing `page_url` (which decides the level).
    pub fn would_block_from(&self, url: &str, frame_url: &str, page_url: &str, kind: ResourceKind) -> bool {
        matches!(
            self.check_request_from(url, frame_url, page_url, kind),
            Verdict::Block | Verdict::Substitute(_)
        )
    }
}

fn load_engines(dir: &Path, hash: u64) -> Option<Engines> {
    let load = |name: &str| {
        let bytes = std::fs::read(dir.join(format!("{name}-{hash:016x}.dat"))).ok()?;
        let mut engine = adblock::Engine::default();
        engine.deserialize(&bytes).ok()?;
        Some(engine)
    };
    Some(Engines {
        network: load(ENGINE_FILE)?,
        popups: load(POPUPS_FILE)?,
        resources: crate::ResourceInfo::default(),
    })
}

impl ResourceKind {
    /// The kind named by its filter-list type (`script`, `image`, `xmlhttprequest`, ...);
    /// `Other` for anything else.
    pub fn from_name(name: &str) -> Self {
        [
            Self::Document,
            Self::Subdocument,
            Self::Stylesheet,
            Self::Script,
            Self::Image,
            Self::Font,
            Self::Media,
            Self::Object,
            Self::Xhr,
            Self::Ping,
            Self::Websocket,
        ]
        .into_iter()
        .find(|k| k.as_str() == name)
        .unwrap_or(Self::Other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../tests/fixtures/webkit-list.txt");

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("axion-webkit-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("lists")).expect("temp dir");
        dir
    }

    fn family(out: &[(Family, Vec<CbRule>)], family: Family) -> Vec<&CbRule> {
        out.iter().filter(|(f, _)| *f == family).flat_map(|(_, r)| r).collect()
    }

    fn blocks(rules: &[&CbRule], needle: &str) -> bool {
        rules.iter().any(|r| r.action.typ == CbType::Block && r.trigger.url_filter.contains(needle))
    }

    #[test]
    fn network_rules_split_by_party() {
        let out = convert(&[FIXTURE.to_owned()], WEBKIT_MAX_RULES).expect("converts");
        let third = family(&out, Family::Network);
        let first = family(&out, Family::NetworkFirstParty);
        // A rule without a party is third-party in `net` and first-party in `net-first-party`.
        assert!(blocks(&third, "ads"));
        assert!(blocks(&first, "ads"));
        assert!(blocks(&third, "tracker"));
        assert!(!blocks(&first, "tracker"));
        assert!(blocks(&first, "firstparty-ads"));
        assert!(!blocks(&third, "firstparty-ads"));
        for rule in third.iter().filter(|r| r.action.typ == CbType::Block) {
            assert_eq!(rule.trigger.load_type, vec![CbLoadType::ThirdParty], "{rule:?}");
        }
    }

    #[test]
    fn exceptions_come_last_in_every_list() {
        let out = convert(&[FIXTURE.to_owned()], WEBKIT_MAX_RULES).expect("converts");
        for (_, rules) in &out {
            if let Some(i) = rules.iter().position(|r| r.action.typ == CbType::IgnorePreviousRules) {
                assert!(rules[i..].iter().all(|r| r.action.typ == CbType::IgnorePreviousRules));
            }
        }
        let net = family(&out, Family::Network);
        assert!(
            net.iter()
                .any(|r| r.action.typ == CbType::IgnorePreviousRules
                    && r.trigger.url_filter.contains("allowed"))
        );
    }

    #[test]
    fn the_standard_list_ends_with_the_first_party_protection() {
        let out = convert(&[FIXTURE.to_owned()], WEBKIT_MAX_RULES).expect("converts");
        let lists: Vec<_> = out.iter().filter(|(f, _)| *f == Family::Network).collect();
        assert!(!lists.is_empty());
        for (_, rules) in lists {
            let last = rules.last().expect("rules");
            assert_eq!(last.action.typ, CbType::IgnorePreviousRules);
            assert_eq!(last.trigger.url_filter, ".*");
            assert_eq!(last.trigger.load_type, vec![CbLoadType::FirstParty]);
        }
    }

    #[test]
    fn mixed_content_is_upgraded_on_secure_pages_only() {
        let rules = mixed_content_rules();
        let upgrades: Vec<_> = rules.iter().filter(|r| r.action.typ == CbType::MakeHttps).collect();
        assert!(upgrades.len() >= 6);
        for rule in &upgrades {
            assert_eq!(rule.trigger.if_top_url.as_deref(), Some(&["^https://".to_owned()][..]));
            let kinds = rule.trigger.resource_type.as_ref().expect("a type");
            assert_eq!(kinds.len(), 1, "one type per rule keeps the list's name stable");
            assert!(!kinds.contains(&CbResourceType::Document));
        }
        // Local addresses keep http, and the exceptions come after the upgrades.
        let first_exception =
            rules.iter().position(|r| r.action.typ == CbType::IgnorePreviousRules).expect("exceptions");
        assert!(rules[first_exception..].iter().all(|r| r.action.typ == CbType::IgnorePreviousRules));
        assert!(rules.iter().any(|r| r.trigger.url_filter.contains("localhost")));
        assert_eq!(
            serde_json::to_string(&mixed_content_rules()).expect("json"),
            serde_json::to_string(&mixed_content_rules()).expect("json"),
            "deterministic"
        );
    }

    #[test]
    fn the_mixed_content_list_is_always_part_of_the_export() {
        let dir = temp("mixed");
        // Not even a filter list: the always-on list is there.
        let none = build_rule_lists(&dir, &[], &ExportSettings::default()).expect("builds");
        assert!(none.iter().any(|l| l.family == Family::MixedContent));
        let off = ExportSettings { block_third_party_cookies: false, ..ExportSettings::default() };
        let without_cookies = build_rule_lists(&dir, &[], &off).expect("builds");
        assert!(without_cookies.iter().any(|l| l.family == Family::MixedContent));
        assert_eq!(Family::from_name("mixed-content"), Some(Family::MixedContent));
    }

    #[test]
    fn the_extra_resources_are_downloaded_when_stale() {
        let dir = temp("resources");
        let day = Duration::from_secs(86_400);
        assert_eq!(resources_to_download(&dir, "", day, true), None);
        let (url, path) = resources_to_download(&dir, "https://x.example/r.json", day, false).expect("due");
        assert_eq!(url, "https://x.example/r.json");
        std::fs::write(&path, "[]").expect("write");
        assert_eq!(resources_to_download(&dir, &url, day, false), None, "fresh");
        assert!(resources_to_download(&dir, &url, day, true).is_some(), "forced");
    }

    #[test]
    fn the_frame_decides_what_is_third_party() {
        let dir = temp("frame");
        let url = "https://lists.example/list.txt".to_owned();
        std::fs::write(list_path(&dir, &url), FIXTURE).expect("write list");
        let shields = Shields::from_cached_lists(&dir, Settings { lists: vec![url], ..Settings::default() });
        let page = "https://news.site/story";
        // From the page itself a request to ads.example is third-party; from an ads.example frame
        // it is the frame's own resource and Standard leaves it alone.
        assert!(shields.would_block_from("https://ads.example/x.js", page, page, ResourceKind::Script));
        assert!(!shields.would_block_from(
            "https://ads.example/x.js",
            "https://ads.example/frame",
            page,
            ResourceKind::Script
        ));
    }

    #[test]
    fn cosmetic_filters_hide_elements() {
        let out = convert(&[FIXTURE.to_owned()], WEBKIT_MAX_RULES).expect("converts");
        let cosmetic = family(&out, Family::Cosmetic);
        let hides = |sel: &str| {
            cosmetic
                .iter()
                .any(|r| r.action.typ == CbType::CssDisplayNone && r.action.selector.as_deref() == Some(sel))
        };
        assert!(hides(".ad-slot"));
        assert!(hides(".sponsored"));
        // Site-scoped hiding keeps its domain.
        assert!(cosmetic.iter().any(|r| r.trigger.if_domain.is_some()));
    }

    #[test]
    fn big_families_split_and_keep_their_exceptions() {
        let mut text = String::from("@@||ok.example^\n");
        for i in 0..25 {
            text.push_str(&format!("||ads{i}.example^\n"));
        }
        let out = convert(&[text], 10).expect("converts");
        let net: Vec<_> = out.iter().filter(|(f, _)| *f == Family::Network).collect();
        assert!(net.len() > 1);
        for (_, rules) in &net {
            assert!(rules.len() <= 10);
            assert!(
                rules.iter().any(|r| r.trigger.url_filter.contains("ok")),
                "each chunk has the exception"
            );
        }
        assert!(matches!(
            convert(&["@@||a.example^\n@@||b.example^\n||c.example^\n".to_owned()], 2),
            Err(WebkitError::TooManyExceptions { .. })
        ));
    }

    #[test]
    fn cookie_rules_except_the_sign_in_hosts() {
        let rules = cookie_rules(&["accounts.google.com".into(), "bad host!".into(), String::new()]);
        assert_eq!(rules[0].action.typ, CbType::BlockCookies);
        assert_eq!(rules.len(), 3, "block rule plus the host and its subdomains");
        assert!(rules[1..].iter().all(|r| r.action.typ == CbType::IgnorePreviousRules));
        assert!(rules[1].trigger.url_filter.contains("accounts\\.google\\.com"));
    }

    #[test]
    fn the_export_is_cached_by_the_list_texts() {
        let dir = temp("cache");
        let url = "https://lists.example/list.txt".to_owned();
        std::fs::write(list_path(&dir, &url), FIXTURE).expect("write list");
        let settings = ExportSettings::default();
        let first = build_rule_lists(&dir, std::slice::from_ref(&url), &settings).expect("builds");
        for wanted in [Family::Network, Family::Cosmetic, Family::Cookies] {
            assert!(first.iter().any(|l| l.family == wanted), "{wanted:?}");
        }
        for list in &first {
            let json = std::fs::read_to_string(&list.path).expect("file");
            let rules: Vec<CbRule> = serde_json::from_str(&json).expect("valid rules");
            assert_eq!(rules.len(), list.rule_count);
        }
        let ids = |l: &[RuleList]| l.iter().map(|l| l.identifier.clone()).collect::<Vec<_>>();
        let again = build_rule_lists(&dir, std::slice::from_ref(&url), &settings).expect("builds");
        assert_eq!(ids(&first), ids(&again), "unchanged lists give the same names");
        // New list text: new names, old files gone.
        std::fs::write(list_path(&dir, &url), format!("{FIXTURE}||more.example^\n")).expect("write list");
        let changed = build_rule_lists(&dir, std::slice::from_ref(&url), &settings).expect("builds");
        assert_ne!(ids(&first), ids(&changed));
        assert!(!first[0].path.exists());
        let off = ExportSettings { block_third_party_cookies: false, ..settings };
        let without = build_rule_lists(&dir, &[url], &off).expect("builds");
        assert!(without.iter().all(|l| l.family != Family::Cookies));
    }

    #[test]
    fn the_matcher_follows_levels_and_cached_lists() {
        let dir = temp("matcher");
        let url = "https://lists.example/list.txt".to_owned();
        std::fs::write(list_path(&dir, &url), FIXTURE).expect("write list");
        let settings = Settings { lists: vec![url], ..Settings::default() };
        let shields = Shields::from_cached_lists(&dir, settings.clone());
        assert!(shields.is_ready());
        let page = "https://news.site/story";
        assert!(shields.would_block("https://ads.example/x.js", page, ResourceKind::Script));
        assert!(!shields.would_block("https://news.site/app.js", page, ResourceKind::Script));
        assert!(!shields.would_block("https://ads.example/allowed/x.js", page, ResourceKind::Script));
        shields.set_site_level("news.site", Some(crate::Level::Off));
        assert!(!shields.would_block("https://ads.example/x.js", page, ResourceKind::Script));
        // A second start uses the cached engine and decides the same.
        let again = Shields::from_cached_lists(&dir, settings);
        assert!(again.would_block("https://ads.example/x.js", page, ResourceKind::Script));
        assert_eq!(ResourceKind::from_name("xmlhttprequest"), ResourceKind::Xhr);
        assert_eq!(ResourceKind::from_name("nonsense"), ResourceKind::Other);
    }

    #[test]
    fn stale_lists_are_the_missing_or_forced_ones() {
        let dir = temp("stale");
        let have = "https://a.example/a.txt".to_owned();
        let missing = "https://b.example/b.txt".to_owned();
        std::fs::write(list_path(&dir, &have), "||x.example^").expect("write list");
        let urls = [have, missing.clone()];
        let day = Duration::from_secs(86_400);
        let due = lists_to_download(&dir, &urls, day, false);
        assert_eq!(due.iter().map(|(u, _)| u.clone()).collect::<Vec<_>>(), vec![missing]);
        assert_eq!(lists_to_download(&dir, &urls, day, true).len(), 2);
    }
}

//! Redirect resources and scriptlets: what `$redirect=` rules answer with and what `##+js(...)`
//! rules inject. Without them every `$redirect` rule is a hard block (video players wait for
//! an ad SDK that never answers) and every scriptlet rule is dropped.
//!
//! The base set is uBlock Origin's, embedded (`resources/resources.json`, built by
//! `tools/build-shield-resources.mjs` from a pinned uBlock Origin tag; see that script for how
//! to refresh it). The list update also downloads an extra set (Brave's, by default) into the
//! cache directory; its entries are added to the embedded ones, replacing same-named ones.

use std::path::Path;

use adblock::resources::{MimeType, Resource, ResourceType};
use base64::Engine as _;

/// The embedded uBlock Origin set.
const EMBEDDED: &[u8] = include_bytes!("../resources/resources.json");
const EMBEDDED_VERSION: &str = include_str!("../resources/resources.version");
/// Where the downloaded extra set is kept, inside the cache directory.
const EXTRA_FILE: &str = "resources-extra.json";
/// Extra sets bigger than this are refused (Brave's is 2 MB).
#[cfg_attr(not(feature = "download"), allow(dead_code))]
const MAX_EXTRA_BYTES: u64 = 16 * 1024 * 1024;

/// The file the extra set is kept in, inside the cache directory.
pub(crate) fn extra_path(cache_dir: &Path) -> std::path::PathBuf {
    cache_dir.join(EXTRA_FILE)
}

/// What is loaded, for the settings page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResourceInfo {
    /// Scriptlets that `+js(...)` rules can name.
    pub scriptlets: usize,
    /// Resources that `$redirect=` rules can name.
    pub redirects: usize,
    /// Where they come from, e.g. "uBlock Origin 1.77.4".
    pub version: String,
}

pub(crate) struct ResourceSet {
    pub resources: Vec<Resource>,
    pub info: ResourceInfo,
}

fn parse(bytes: &[u8]) -> Option<Vec<Resource>> {
    match serde_json::from_slice(bytes) {
        Ok(resources) => Some(resources),
        Err(e) => {
            tracing::warn!("the Shields resources are unusable: {e}");
            None
        }
    }
}

/// A scriptlet: a function the page script calls by name (a helper `*.fn` is neither a
/// scriptlet nor a redirect).
fn is_scriptlet(resource: &Resource, from_extra: bool) -> bool {
    let ResourceType::Mime(MimeType::ApplicationJavascript) = &resource.kind else {
        return matches!(resource.kind, ResourceType::Template);
    };
    if from_extra {
        // Brave's are whole scripts for `+js(brave-fix)`-style rules.
        return true;
    }
    let text = base64::engine::general_purpose::STANDARD.decode(&resource.content).unwrap_or_default();
    text.starts_with(b"function")
}

/// The embedded set plus the downloaded extra set in `cache_dir` (if any).
pub(crate) fn load(cache_dir: Option<&Path>) -> ResourceSet {
    let mut base = parse(EMBEDDED).unwrap_or_default();
    let mut version = EMBEDDED_VERSION.trim().to_owned();
    let extra = cache_dir
        .and_then(|dir| std::fs::read(dir.join(EXTRA_FILE)).ok())
        .and_then(|bytes| parse(&bytes))
        .filter(|extra| !extra.is_empty())
        .unwrap_or_default();
    if !extra.is_empty() {
        let names: std::collections::HashSet<&str> = extra.iter().map(|r| r.name.as_str()).collect();
        base.retain(|r| !names.contains(r.name.as_str()));
        version.push_str(" + downloaded set");
    }
    let mut info = ResourceInfo { version, ..ResourceInfo::default() };
    for (set, from_extra) in [(&base, false), (&extra, true)] {
        for r in set.iter().filter(|r| !r.name.ends_with(".fn")) {
            if is_scriptlet(r, from_extra) {
                info.scriptlets += 1;
            } else {
                info.redirects += 1;
            }
        }
    }
    base.extend(extra);
    ResourceSet { resources: base, info }
}

/// Downloads the extra set from `url` into `cache_dir` (or removes the cached one when `url`
/// is empty). A download that does not parse as resources is thrown away.
#[cfg(feature = "download")]
pub(crate) fn update_extra(agent: &ureq::Agent, url: &str, cache_dir: &Path) {
    let path = cache_dir.join(EXTRA_FILE);
    if url.is_empty() {
        let _ = std::fs::remove_file(path);
        return;
    }
    let bytes = agent
        .get(url)
        .call()
        .and_then(|mut r| r.body_mut().with_config().limit(MAX_EXTRA_BYTES).read_to_vec());
    match bytes {
        Ok(bytes) if parse(&bytes).is_some_and(|r| !r.is_empty()) => {
            let tmp = path.with_extension("tmp");
            if std::fs::write(&tmp, &bytes).and_then(|()| std::fs::rename(&tmp, &path)).is_err() {
                tracing::warn!("could not save the Shields resources");
            }
        }
        Ok(_) => tracing::warn!(%url, "the downloaded Shields resources are empty or unusable"),
        Err(e) => tracing::warn!(%url, "the Shields resources download failed: {e}"),
    }
}

/// A redirect resource as the engine hands it out: `data:<mime>;base64,<body>`.
pub(crate) fn decode_data_url(url: &str) -> Option<(String, Vec<u8>)> {
    let rest = url.strip_prefix("data:")?;
    let (mime, body) = rest.split_once(";base64,")?;
    let body = base64::engine::general_purpose::STANDARD.decode(body).ok()?;
    Some((mime.to_owned(), body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_set_loads() {
        let set = load(None);
        assert!(set.info.scriptlets > 40, "{:?}", set.info);
        assert!(set.info.redirects > 30, "{:?}", set.info);
        assert!(set.info.version.starts_with("uBlock Origin"), "{:?}", set.info);
        let find =
            |name: &str| set.resources.iter().find(|r| r.name == name || r.aliases.iter().any(|a| a == name));
        for name in ["noopmp4-1s", "google-ima.js", "google-ima3", "noop.txt", "empty", "1x1.gif", "nooptext"]
        {
            assert!(find(name).is_some(), "{name} is missing");
        }
        for name in
            ["set-constant.js", "abort-on-property-read.js", "json-prune.js", "nowoif.js", "nostif.js"]
        {
            assert!(find(name).is_some(), "{name} is missing");
        }
    }

    #[test]
    fn data_urls_decode() {
        assert_eq!(
            decode_data_url("data:text/plain;base64,aGk="),
            Some(("text/plain".into(), b"hi".to_vec()))
        );
        assert_eq!(decode_data_url("https://x/"), None);
    }

    #[test]
    fn an_extra_set_adds_and_replaces() {
        let dir = std::env::temp_dir().join(format!("axion-shields-extra-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let extra = r#"[{"name":"brave-fix.js","aliases":[],"kind":{"mime":"application/javascript"},"content":"eA=="},
            {"name":"noop.txt","aliases":[],"kind":{"mime":"text/plain"},"content":"eA=="}]"#;
        std::fs::write(dir.join(EXTRA_FILE), extra).expect("write");
        let base = load(None);
        let set = load(Some(&dir));
        assert_eq!(set.info.scriptlets, base.info.scriptlets + 1);
        assert_eq!(set.info.redirects, base.info.redirects);
        assert_eq!(set.resources.len(), base.resources.len() + 1);
        assert!(set.info.version.contains("downloaded"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

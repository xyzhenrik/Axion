//! A profile's per-site settings and remembered permissions, for the Apple apps' "Website
//! Settings". The same tables the desktop browser's Settings › Websites reads
//! (`site_settings` and `site_permissions` in `axion-store`; the desktop's key names are in
//! `axion-app/src/settings/site_settings.rs`: `content.javascript`, `content.images`,
//! `content.popups`, `content.autoplay`, `content.cookies`, `zoom`, `muted`).
//!
//! The core only stores; which keys exist and what a value means is the frontend's rule (the
//! Apple apps keep their key names in `AxionKit/SiteSettings.swift`).

use crate::{FfiError, Profile, lock, now};

/// One stored per-site value.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SiteValueRecord {
    /// The site key (`example.com`: lower case, no `www.`).
    pub host: String,
    pub key: String,
    pub value: String,
}

/// A remembered permission decision of a site.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SitePermissionRecord {
    /// `https://example.com`.
    pub origin: String,
    /// `microphone`, `camera`, `geolocation`, ...
    pub kind: String,
    pub allowed: bool,
    /// Unix seconds.
    pub decided: i64,
}

#[uniffi::export]
impl Profile {
    /// The site key of an address (`https://www.Example.com/x` is `example.com`), `None` for an
    /// address without a host (files, the start page).
    pub fn site_host_of(&self, url: String) -> Option<String> {
        axion_store::site_host(&url)
    }

    /// Every site's values for the keys that start with `prefix` (empty: all of them), by host.
    pub fn site_values(&self, prefix: String) -> Result<Vec<SiteValueRecord>, FfiError> {
        Ok(lock(&self.store)
            .site_settings_prefixed(&prefix)?
            .into_iter()
            .map(|(host, key, value)| SiteValueRecord { host, key, value })
            .collect())
    }

    /// Sets a site's value for `key`; `None` removes it (the site follows the default again).
    /// An empty `host` is refused silently.
    pub fn set_site_value(&self, host: String, key: String, value: Option<String>) -> Result<(), FfiError> {
        let host = host.trim().to_ascii_lowercase();
        if host.is_empty() || key.is_empty() {
            return Ok(());
        }
        Ok(lock(&self.store).set_site_setting(&host, &key, value.as_deref())?)
    }

    /// Removes every one of a site's values for the given keys.
    pub fn clear_site_values(&self, host: String, keys: Vec<String>) -> Result<(), FfiError> {
        let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
        Ok(lock(&self.store).clear_site_settings(&host.trim().to_ascii_lowercase(), &keys)?)
    }

    /// Every remembered permission decision, by origin and kind.
    pub fn site_permissions(&self) -> Result<Vec<SitePermissionRecord>, FfiError> {
        Ok(lock(&self.store)
            .site_permissions()?
            .into_iter()
            .map(|p| SitePermissionRecord {
                origin: p.origin,
                kind: p.kind,
                allowed: p.allowed,
                decided: p.decided,
            })
            .collect())
    }

    /// Remembers a site's decision for a kind (`Some(true)`: allowed); `None` forgets it, so the
    /// site is asked (or follows `permissions.*`) again.
    pub fn set_site_permission(
        &self,
        origin: String,
        kind: String,
        allowed: Option<bool>,
    ) -> Result<(), FfiError> {
        if origin.trim().is_empty() || kind.is_empty() {
            return Ok(());
        }
        Ok(lock(&self.store).set_site_permission(origin.trim(), &kind, allowed, now())?)
    }
}

#[cfg(test)]
mod tests {
    use crate::tests::{profile, temp};

    #[test]
    fn the_site_key_drops_www_and_case() {
        let dir = temp();
        let p = profile(&dir);
        assert_eq!(p.site_host_of("https://www.Example.com/x?y#z".into()).as_deref(), Some("example.com"));
        assert_eq!(p.site_host_of("http://example.com:8080/".into()).as_deref(), Some("example.com:8080"));
        assert_eq!(p.site_host_of("file:///tmp/a.html".into()), None);
        assert_eq!(p.site_host_of("axion://home/".into()), None);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn site_values_roundtrip_by_prefix() {
        let dir = temp();
        let p = profile(&dir);
        p.set_site_value("Example.com".into(), "content.javascript".into(), Some("block".into())).unwrap();
        p.set_site_value("example.com".into(), "zoom".into(), Some("1.0000".into())).unwrap();
        p.set_site_value("other.org".into(), "content.popups".into(), Some("allow".into())).unwrap();
        // The desktop's own keys (muted, shields) are in the same table and not listed under
        // another prefix.
        let content = p.site_values("content.".into()).unwrap();
        assert_eq!(content.len(), 2);
        assert_eq!(content[0].host, "example.com");
        assert_eq!(content[0].key, "content.javascript");
        assert_eq!(content[1].host, "other.org");
        assert_eq!(p.site_values("zoom".into()).unwrap().len(), 1);
        assert_eq!(p.site_values(String::new()).unwrap().len(), 3);
        // None removes; clearing a site removes its listed keys only.
        p.set_site_value("other.org".into(), "content.popups".into(), None).unwrap();
        assert_eq!(p.site_values("content.".into()).unwrap().len(), 1);
        p.clear_site_values("example.com".into(), vec!["content.javascript".into()]).unwrap();
        let rest = p.site_values(String::new()).unwrap();
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].key, "zoom");
        // An empty host or key stores nothing.
        p.set_site_value(" ".into(), "zoom".into(), Some("1".into())).unwrap();
        p.set_site_value("a.com".into(), String::new(), Some("1".into())).unwrap();
        assert_eq!(p.site_values(String::new()).unwrap().len(), 1);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn permissions_roundtrip() {
        let dir = temp();
        let p = profile(&dir);
        p.set_site_permission("https://meet.example".into(), "camera".into(), Some(true)).unwrap();
        p.set_site_permission("https://meet.example".into(), "microphone".into(), Some(false)).unwrap();
        let all = p.site_permissions().unwrap();
        assert_eq!(all.len(), 2);
        assert!(all.iter().any(|r| r.kind == "camera" && r.allowed));
        assert!(all.iter().any(|r| r.kind == "microphone" && !r.allowed));
        p.set_site_permission("https://meet.example".into(), "camera".into(), None).unwrap();
        assert_eq!(p.site_permissions().unwrap().len(), 1);
        std::fs::remove_dir_all(dir).ok();
    }
}

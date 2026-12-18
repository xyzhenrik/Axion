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

/// A site the user pinned to, or removed from, the start page's top sites.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct TopSiteOverrideRecord {
    /// The registrable domain (`example.com`).
    pub host: String,
    pub url: String,
    pub title: String,
    /// Order among the pinned sites.
    pub position: i64,
    /// Removed: never listed from history again (until restored).
    pub hidden: bool,
}

#[uniffi::export]
impl Profile {
    /// The pinned and removed top sites, pinned ones in their order (the start page's edit mode).
    pub fn top_site_overrides(&self) -> Result<Vec<TopSiteOverrideRecord>, FfiError> {
        Ok(lock(&self.store)
            .top_site_overrides()?
            .into_iter()
            .map(|o| TopSiteOverrideRecord {
                host: o.host,
                url: o.url,
                title: o.title,
                position: o.position,
                hidden: o.hidden,
            })
            .collect())
    }

    /// The key a top site is pinned or removed under (its registrable domain).
    pub fn top_site_key(&self, host: String) -> String {
        axion_store::top_site_key(host.trim())
    }

    /// Pins a site to the top sites (an existing pin keeps its place; new pins go last).
    pub fn pin_top_site(&self, host: String, url: String, title: String) -> Result<(), FfiError> {
        if host.trim().is_empty() {
            return Ok(());
        }
        Ok(lock(&self.store).pin_top_site(host.trim(), &url, &title)?)
    }

    /// Removes a site from the top sites (also unpins it).
    pub fn hide_top_site(&self, host: String) -> Result<(), FfiError> {
        if host.trim().is_empty() {
            return Ok(());
        }
        Ok(lock(&self.store).hide_top_site(host.trim())?)
    }

    /// Unpins a site (it may still show from history).
    pub fn unpin_top_site(&self, host: String) -> Result<(), FfiError> {
        if host.trim().is_empty() {
            return Ok(());
        }
        Ok(lock(&self.store).unpin_top_site(host.trim())?)
    }

    /// Brings back every removed top site.
    pub fn restore_hidden_top_sites(&self) -> Result<(), FfiError> {
        Ok(lock(&self.store).restore_hidden_top_sites()?)
    }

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
    fn top_sites_can_be_pinned_in_order_and_removed() {
        let dir = temp();
        let p = profile(&dir);
        assert_eq!(p.top_site_key("www.news.example.co.uk".into()), "example.co.uk");
        p.pin_top_site("b.org".into(), "https://b.org/".into(), "B".into()).unwrap();
        p.pin_top_site("a.org".into(), "https://a.org/".into(), "A".into()).unwrap();
        let order: Vec<_> = p.top_site_overrides().unwrap().into_iter().map(|o| o.host).collect();
        assert_eq!(order, ["b.org", "a.org"], "pins keep the order they were made in");
        // Pinning again keeps the place; unpinning and pinning again puts it last.
        p.pin_top_site("b.org".into(), "https://b.org/".into(), "B2".into()).unwrap();
        assert_eq!(p.top_site_overrides().unwrap()[0].title, "B2");
        p.unpin_top_site("b.org".into()).unwrap();
        p.pin_top_site("b.org".into(), "https://b.org/".into(), "B".into()).unwrap();
        let order: Vec<_> = p.top_site_overrides().unwrap().into_iter().map(|o| o.host).collect();
        assert_eq!(order, ["a.org", "b.org"]);
        // Removing hides (and unpins); restoring brings every removed site back.
        p.hide_top_site("a.org".into()).unwrap();
        let hidden: Vec<_> = p.top_site_overrides().unwrap().into_iter().filter(|o| o.hidden).collect();
        assert_eq!(hidden.len(), 1);
        assert_eq!(hidden[0].host, "a.org");
        p.restore_hidden_top_sites().unwrap();
        assert!(p.top_site_overrides().unwrap().iter().all(|o| !o.hidden));
        // An empty host does nothing.
        p.pin_top_site(" ".into(), String::new(), String::new()).unwrap();
        assert_eq!(p.top_site_overrides().unwrap().len(), 1);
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

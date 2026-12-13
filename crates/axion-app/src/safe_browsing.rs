//! Glue between Safe Browsing (`axion-safebrowsing`) and the browser: the settings from the
//! config, the engine's request policy (a wrapper that asks Safe Browsing first and leaves
//! everything else to the policy it wraps) and the words for blocked downloads.

use std::sync::Arc;
use std::time::Duration;

use axion_config::{Config, SafeKind};
use axion_engine::{NavigationRequest, RequestPolicy, RequestVerdict, ResourceKind, ResourceRequest};
use axion_i18n::tr;
use axion_safebrowsing::{Action, Context, Kind, ListSpec, SafeBrowsing, Settings, Warning, WarningKind};

pub fn kind(kind: SafeKind) -> Kind {
    match kind {
        SafeKind::Phishing => Kind::Phishing,
        SafeKind::Malware => Kind::Malware,
        SafeKind::Unwanted => Kind::Unwanted,
    }
}

/// The library's settings from `[safe_browsing]`.
pub fn settings(config: &Config) -> Settings {
    let c = &config.safe_browsing;
    Settings {
        enabled: c.enabled,
        check_subframes: c.check_subframes,
        heuristics: c.heuristics,
        lists: c
            .lists
            .iter()
            .filter(|l| !l.url.trim().is_empty())
            .map(|l| ListSpec {
                name: if l.name.trim().is_empty() {
                    crate::url::display_host(&l.url)
                } else {
                    l.name.clone()
                },
                url: l.url.trim().to_owned(),
                kind: kind(l.kind),
                enabled: l.enabled,
                report_url: l.report_url.trim().to_owned(),
            })
            .collect(),
        update_interval: Duration::from_secs_f32(c.update_hours.max(1.0) * 3600.0),
        max_memory_bytes: c.max_memory_mb as usize * 1024 * 1024,
        exceptions: c
            .exceptions
            .iter()
            .map(|h| h.trim().to_ascii_lowercase())
            .filter(|h| !h.is_empty())
            .collect(),
    }
}

/// What the Downloads sheet says about a download that was refused.
pub fn blocked_download_text(kind: WarningKind) -> String {
    match kind {
        WarningKind::Phishing => tr("Blocked: known phishing source"),
        WarningKind::Unwanted => tr("Blocked: known unwanted software source"),
        _ => tr("Blocked: known malware source"),
    }
    .to_owned()
}

fn resource_context(kind: ResourceKind) -> Context {
    match kind {
        ResourceKind::Document => Context::MainFrame,
        ResourceKind::Subdocument => Context::Subframe,
        _ => Context::Subresource,
    }
}

/// Asks Safe Browsing about every request, then the wrapped policy.
pub struct SafePolicy {
    pub inner: Arc<dyn RequestPolicy>,
    pub safe: Arc<SafeBrowsing>,
}

impl RequestPolicy for SafePolicy {
    fn check_request(&self, request: &ResourceRequest<'_>) -> RequestVerdict {
        match self.safe.decide(request.url, request.page_url, resource_context(request.kind)) {
            Action::Allow => {}
            // The page is replaced by the warning page (the tab never connects to the site).
            Action::Interstitial(w) => {
                tracing::info!(host = %w.host, kind = ?w.kind, list = %w.list, "Safe Browsing: warning page");
                return RequestVerdict::Redirect(axion_safebrowsing::page::warning_url(&w));
            }
            Action::Block(w) => {
                tracing::info!(host = %w.host, kind = ?w.kind, list = %w.list, "Safe Browsing: request blocked");
                return RequestVerdict::Block;
            }
        }
        self.inner.check_request(request)
    }

    fn allow_cookies(&self, url: &str, page_url: &str) -> bool {
        self.inner.allow_cookies(url, page_url)
    }

    fn allow_navigation(&self, navigation: &NavigationRequest<'_>) -> bool {
        self.inner.allow_navigation(navigation)
    }

    fn allow_navigation_initiator(&self, page_url: &str, initiator: &str, url: &str) -> bool {
        self.inner.allow_navigation_initiator(page_url, initiator, url)
    }

    fn page_script(&self, url: &str, page_url: &str) -> Option<String> {
        self.inner.page_script(url, page_url)
    }

    fn allow_popup(
        &self,
        opener_url: &str,
        opener_frame: Option<&str>,
        url: &str,
        user_gesture: bool,
    ) -> bool {
        self.inner.allow_popup(opener_url, opener_frame, url, user_gesture)
    }

    fn check_download(&self, url: &str, page_url: &str) -> Option<String> {
        match self.safe.decide(url, page_url, Context::Download) {
            Action::Block(Warning { kind, .. }) => Some(blocked_download_text(kind)),
            _ => self.inner.check_download(url, page_url),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_become_one_enabled_phishing_list() {
        let s = settings(&Config::default());
        assert!(s.enabled && s.check_subframes && s.heuristics);
        assert_eq!(s.lists.len(), 1);
        assert_eq!((s.lists[0].kind, s.lists[0].enabled), (Kind::Phishing, true));
        assert_eq!(s.update_interval, Duration::from_secs(24 * 3600));
        assert_eq!(s.max_memory_bytes, 32 * 1024 * 1024);
    }

    #[test]
    fn empty_urls_are_dropped_and_names_default_to_the_host() {
        let mut config = Config::default();
        config.safe_browsing.lists = vec![
            axion_config::SafeList {
                name: String::new(),
                url: " https://lists.example/x.txt ".into(),
                ..Default::default()
            },
            axion_config::SafeList { name: "empty".into(), url: "  ".into(), ..Default::default() },
        ];
        config.safe_browsing.exceptions = vec![" Bad.Example ".into(), String::new()];
        config.safe_browsing.update_hours = 0.1;
        let s = settings(&config);
        assert_eq!(s.lists.len(), 1);
        assert_eq!(
            (s.lists[0].name.as_str(), s.lists[0].url.as_str()),
            ("lists.example", "https://lists.example/x.txt")
        );
        assert_eq!(s.exceptions, vec!["bad.example".to_owned()]);
        assert_eq!(s.update_interval, Duration::from_secs(3600), "at least an hour");
    }

    #[test]
    fn blocked_downloads_say_why() {
        assert_eq!(blocked_download_text(WarningKind::Malware), "Blocked: known malware source");
        assert_eq!(blocked_download_text(WarningKind::Phishing), "Blocked: known phishing source");
        assert_eq!(blocked_download_text(WarningKind::Unwanted), "Blocked: known unwanted software source");
    }
}

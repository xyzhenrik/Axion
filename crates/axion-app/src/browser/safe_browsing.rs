//! The browser's side of Safe Browsing: what the warning page's buttons do, the exceptions the
//! user makes, and the Downloads entry of a refused download. The decisions themselves are
//! `axion-safebrowsing`'s; the request policy that asks it is `crate::safe_browsing`.

use super::*;
use axion_safebrowsing::page::{self, PageParams};

impl Browser {
    /// A message from the warning page of `view`: `back`, `proceed` (with `remember`) or `report`.
    /// What to continue to is read from the tab's own address, never from the message.
    pub(super) fn warning_message(&mut self, view: ViewId, message: &str) {
        let Some((url, private, can_back)) =
            find_tab(&self.tabs, &self.parked, view).map(|t| (t.url.clone(), t.private, t.can_go_back))
        else {
            return;
        };
        let Some(params) = page::parse(&url) else { return };
        let Ok(message) = serde_json::from_str::<serde_json::Value>(message) else { return };
        match message.get("action").and_then(|a| a.as_str()) {
            Some("back") => {
                if can_back {
                    self.engine.go_back(view);
                } else {
                    // A tab that opened on the warning has nothing to go back to.
                    let home = self.config.general.effective_homepage().to_owned();
                    self.engine.navigate(view, &home);
                }
            }
            Some("proceed") => {
                let remember = message.get("remember").and_then(|r| r.as_bool()).unwrap_or(false);
                self.safe_proceed(view, &params, private, remember);
            }
            Some("report") => self.safe_report(&params),
            _ => {}
        }
    }

    /// "Visit this site anyway": the host is let through for this run (private tabs: for the
    /// private tabs), or for good when `remember` is set and the tab is not private.
    fn safe_proceed(&mut self, view: ViewId, params: &PageParams, private: bool, remember: bool) {
        let Some(host) = params.host() else { return };
        if private {
            self.safe.add_exception(&host, axion_safebrowsing::Scope::Private);
        } else if remember && !params.kind.is_heuristic() {
            if !self.config.safe_browsing.exceptions.contains(&host) {
                self.config.safe_browsing.exceptions.push(host.clone());
                self.config_dirty_since.get_or_insert(Instant::now());
                self.safe.set_settings(crate::safe_browsing::settings(&self.config));
                self.refresh_settings();
            }
        } else {
            self.safe.add_exception(&host, axion_safebrowsing::Scope::Session);
        }
        tracing::info!(%host, private, remember, "Safe Browsing: visiting anyway");
        self.engine.navigate(view, &params.url);
    }

    /// "Report a false positive": opens the list's issue tracker (nothing is sent).
    fn safe_report(&mut self, params: &PageParams) {
        let url = self
            .config
            .safe_browsing
            .lists
            .iter()
            .find(|l| l.name == params.list)
            .map(|l| l.report_url.trim().to_owned())
            .filter(|u| u.starts_with("https://") || u.starts_with("http://"));
        let Some(url) = url else { return };
        if let Err(e) = self.open_tab(&url, true) {
            tracing::warn!("opening the list's issue tracker failed: {e:#}");
        }
    }

    /// The engine refused a download before it began: it is listed as failed with the reason.
    pub(super) fn download_blocked(&mut self, url: &str, reason: &str) {
        self.next_blocked_download += 1;
        let file_name = url
            .split(['?', '#'])
            .next()
            .and_then(|p| p.rsplit('/').find(|s| !s.is_empty()))
            .unwrap_or("download");
        let info = axion_engine::DownloadInfo {
            // Engine ids count up from 1; these count down from the top.
            id: u32::MAX - self.next_blocked_download,
            url: url.to_owned(),
            original_url: url.to_owned(),
            path: std::path::PathBuf::new(),
            file_name: file_name.to_owned(),
            mime_type: String::new(),
            received_bytes: 0,
            total_bytes: -1,
            speed: 0,
            state: axion_engine::DownloadState::Failed,
        };
        let note = format!("{}{reason}", crate::downloads::BLOCKED_MARK);
        self.downloads.borrow_mut().update_noted(
            info,
            &note,
            self.store.as_ref(),
            &self.config,
            unix_now(),
            false,
        );
    }
}

//! What the browser does when a page's renderer process ends: it shows Axion's own "This page
//! crashed" page (`axion://crashed/`, see `internal/crashed.rs`) in the tab, whose Reload
//! button loads the page again. Without `tabs.crash_page` the page is reloaded at once instead.

use super::*;
use crate::internal::crashed;

impl Browser {
    /// The renderer of `view` ended. With `tabs.crash_page` the tab shows the crash page (the
    /// address of the page that died is in its own address); otherwise, and for tabs that do
    /// not show a web page, the page is loaded again, but not more than once per
    /// `RENDERER_RELOAD_GAP` per view (a page that crashes at once would otherwise loop).
    pub(super) fn renderer_gone(&mut self, view: ViewId, reason: &str) {
        let shown = find_tab(&self.tabs, &self.parked, view).map(|t| t.url.clone());
        if self.config.tabs.crash_page
            && let Some(url) = shown.filter(|u| crashed::reloadable(u))
        {
            tracing::warn!(?view, reason, "showing the crash page after the renderer ended");
            self.engine.navigate(view, &crashed::crashed_url(&url, reason));
            return;
        }
        let now = Instant::now();
        let again =
            self.renderer_reloads.get(&view).is_none_or(|t| now.duration_since(*t) >= RENDERER_RELOAD_GAP);
        if again {
            tracing::warn!(?view, reason, "reloading the page after its renderer ended");
            self.renderer_reloads.insert(view, now);
            self.engine.reload(view, false);
        } else {
            tracing::warn!(
                ?view,
                reason,
                "the renderer ended again right after a reload; leaving the tab as it is"
            );
        }
    }

    /// Reload (toolbar, shortcut) on a crash page loads the page that crashed; whether it was
    /// one.
    pub(super) fn reload_crashed_page(&mut self, view: ViewId) -> bool {
        let Some(url) = find_tab(&self.tabs, &self.parked, view).map(|t| t.url.clone()) else { return false };
        let Some(params) = crashed::parse(&url) else { return false };
        if crashed::reloadable(&params.url) {
            self.engine.navigate(view, &params.url);
        }
        true
    }

    /// A message from the crash page of `view`: `reload`. The address to load is read from the
    /// tab's own address, never from the message.
    pub(super) fn crashed_message(&mut self, view: ViewId, message: &str) {
        let Some(url) = find_tab(&self.tabs, &self.parked, view).map(|t| t.url.clone()) else { return };
        let Some(params) = crashed::parse(&url) else { return };
        let Ok(message) = serde_json::from_str::<serde_json::Value>(message) else { return };
        if message.get("action").and_then(|a| a.as_str()) == Some("reload")
            && crashed::reloadable(&params.url)
        {
            self.engine.navigate(view, &params.url);
        }
    }

    /// Once per start (in the window that drives the process): when an earlier run left a crash
    /// report, asks whether to look at it. Nothing is sent anywhere.
    pub(super) fn offer_crash_report(&mut self) {
        if self.crash_offer_checked || !self.drives_process() || self.private_window {
            return;
        }
        self.crash_offer_checked = true;
        if !self.config.data.crash_reports || self.update_alert.is_open() {
            return;
        }
        let pending = crate::crash_report::pending(&self.profile_dir);
        if pending.is_empty() {
            // No report, but the last run did not exit cleanly: a native crash, a kill or a
            // power cut leaves only the log (`logging::claim_marker`).
            if crate::logging::previous_run_crashed().is_some() {
                self.update_alert.show(AlertView {
                    icon: Some(Icon::Info),
                    title: tr("Axion quit unexpectedly").to_owned(),
                    lines: vec![
                        tr("The last run of Axion did not end normally. Its log file may say why. \
                            It stays on this computer and is never sent anywhere.")
                        .to_owned(),
                    ],
                    primary: Some((tr("Show Logs").to_owned(), Tone::Accent)),
                    secondary: Some(tr("Dismiss").to_owned()),
                    dismissable: true,
                    ..Default::default()
                });
                self.crash_offer = Some(Vec::new());
            }
            return;
        }
        self.update_alert.show(AlertView {
            icon: Some(Icon::Info),
            title: tr("Axion quit unexpectedly").to_owned(),
            lines: vec![
                tr("A crash report was saved on this computer. It holds the error, where it happened \
                        and the Axion version. It is never sent anywhere.")
                .to_owned(),
            ],
            primary: Some((tr("Show Report").to_owned(), Tone::Accent)),
            secondary: Some(tr("Dismiss").to_owned()),
            dismissable: true,
            ..Default::default()
        });
        self.crash_offer = Some(pending);
    }

    /// The answer to the crash report alert: the newest report opens in a tab ("Show Report");
    /// either way the reports count as seen.
    pub(super) fn crash_offer_answered(&mut self, action: AlertAction) {
        let Some(pending) = self.crash_offer.take() else { return };
        self.update_alert.close();
        if pending.is_empty() {
            // The offer to look at the logs.
            if action == AlertAction::Primary {
                self.show_logs();
            }
            return;
        }
        let newest = pending.last().and_then(|p| crate::crash_report::mark_seen(p));
        for older in pending.iter().rev().skip(1) {
            crate::crash_report::mark_seen(older);
        }
        if action == AlertAction::Primary
            && let Some(url) = newest.and_then(|p| url::Url::from_file_path(p).ok())
            && let Err(e) = self.open_tab(url.as_str(), true)
        {
            tracing::warn!("opening the crash report failed: {e:#}");
        }
    }

    /// Opens the folder of the log files in the file manager, with `axion.log` selected.
    pub(super) fn show_logs(&mut self) {
        match crate::logging::log_file_path() {
            Some(file) if file.exists() => crate::downloads::show_in_folder(&file),
            Some(file) => match file.parent() {
                Some(dir) => crate::downloads::open_path(dir),
                None => tracing::warn!("no log folder"),
            },
            None => tracing::warn!("no log folder"),
        }
    }
}

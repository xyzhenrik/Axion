//! Pages that could not be loaded, and loads that are never answered.
//!
//! Two things used to leave a tab on the page it came from (the start page, say) with the new
//! address and a spinner, or on Chromium's own English/German error page:
//!
//! - A load that **fails** (`EngineEvent::LoadFailed`): Chromium commits its error document for
//!   the failed address; once that is on screen the browser replaces its content with Axion's
//!   "Can't open page" (`internal/error_page.rs`). The tab keeps the failed address, its history
//!   entry and Reload, and Chromium's automatic retries (which would keep restarting the load)
//!   are stopped.
//! - A load that is **never answered** (no response, a connect that hangs): after
//!   `network.navigation_timeout_seconds` the load is stopped and the tab navigates to
//!   `axion://error/` ("The server isn't responding"). Stop and Esc cancel a load that has not
//!   committed and give the old page's address back.
//!
//! The tab's `error` says it shows such a page; it keeps the failed page out of the history.

use std::collections::HashMap;

use super::*;
use crate::internal::error_page::{self, PageError};
use crate::nav_watch::NavWatch;

/// The address of the document Chromium shows for a failed load.
const CHROMIUM_ERROR_DOCUMENT: &str = "chrome-error://chromewebdata/";

/// State of the failed-load handling, per view.
#[derive(Default)]
pub(super) struct LoadErrors {
    /// The navigations that no server answered yet.
    pub watch: NavWatch,
    /// Loads that failed, until their load ends (Chromium has committed its error document by
    /// then).
    failed: HashMap<ViewId, PageError>,
}

impl Browser {
    /// A main-frame load failed and the HTTPS fallback has nothing to say about it: this tab
    /// shows "Can't open page" once Chromium's error document is there.
    pub(super) fn load_error_failed(&mut self, view: ViewId, url: &str, code: i32) {
        self.load_errors.watch.end(view);
        let Some(error) = PageError::failed(url, code).filter(|e| error_page::reloadable(&e.url)) else {
            return;
        };
        if find_tab(&self.tabs, &self.parked, view).is_none() {
            return;
        }
        self.load_errors.failed.insert(view, error);
    }

    /// The main frame committed a document (`url` is its address).
    pub(super) fn load_error_committed(&mut self, view: ViewId, url: &str) {
        // What the engine shows now. The native start page is drawn while this says `axion://home/`
        // (see `start_home_view`): a navigation that left the start page for a page that could not
        // load used to keep it on screen, because Chromium reports no new address for a failed load.
        self.start_ui.engine_urls.insert(view, url.to_owned());
        // A server that committed but sent no content yet has not answered (see `NavWatch`);
        // only an address no server serves (an own page, the error document) ends the wait.
        if !crate::nav_watch::watchable(url) {
            self.load_errors.watch.end(view);
        }
        // Chromium's error document is the failed load's (`LoadFailed` comes first, the load
        // ends after it); any other document is a page.
        if url.starts_with("chrome-error:") {
            return;
        }
        self.load_errors.failed.remove(&view);
        let own = error_page::parse(url);
        if let Some(tab) = tab_mut(&mut self.tabs, &mut self.parked, view) {
            match own {
                // The page of a navigation that was never answered: the tab keeps the address.
                Some(error) => {
                    tab.url.clone_from(&error.url);
                    tab.committed_url.clone_from(&error.url);
                    tab.error = Some(error);
                }
                None => {
                    tab.error = None;
                    tab.committed_url = url.to_owned();
                }
            }
            self.tabs_changed = true;
        }
    }

    /// The main frame's address changed (not necessarily committed). A navigation that is still
    /// waiting for its server and now has another address (a redirect, the HTTP fallback)
    /// restarts its timeout.
    pub(super) fn load_error_address(&mut self, view: ViewId, url: &str) {
        if self.load_errors.watch.is_waiting(view) {
            self.load_errors.watch.start(view, url, Instant::now());
        }
    }

    /// Chromium's load progress of the view.
    pub(super) fn load_error_progress(&mut self, view: ViewId, progress: f64) {
        self.load_errors.watch.progress(view, progress);
    }

    /// The view started or ended loading.
    pub(super) fn load_error_loading(&mut self, view: ViewId, loading: bool) {
        if loading {
            // A new load: whatever was shown as an error is not any more.
            self.load_errors.failed.remove(&view);
            if let Some(tab) = tab_mut(&mut self.tabs, &mut self.parked, view) {
                tab.error = None;
                let url = tab.url.clone();
                self.load_errors.watch.start(view, &url, Instant::now());
            }
            return;
        }
        self.load_errors.watch.end(view);
        // The failed load is over and Chromium's error document is up: the tab is an error page.
        let Some(error) = self.load_errors.failed.remove(&view) else { return };
        self.start_ui.engine_urls.insert(view, CHROMIUM_ERROR_DOCUMENT.to_owned());
        if let Some(tab) = tab_mut(&mut self.tabs, &mut self.parked, view) {
            tab.url.clone_from(&error.url);
            tab.committed_url.clone_from(&error.url);
            tab.error = Some(error);
            self.tabs_changed = true;
            self.show_error_page(view);
        }
    }

    /// Puts Axion's page into the error document Chromium committed for the tab, and stops
    /// Chromium's automatic reload of it.
    fn show_error_page(&mut self, view: ViewId) {
        let Some(error) = find_tab(&self.tabs, &self.parked, view).and_then(|t| t.error.clone()) else {
            return;
        };
        if error.own_page {
            return;
        }
        let search = self.error_search(&error);
        let current = axion_i18n::language();
        let language = axion_i18n::LANGUAGES.iter().find(|i| i.language == current).map_or("en", |i| i.code);
        let css = crate::internal::page_css(&self.config.appearance.accent.to_string());
        let script =
            error_page::inject_script(&error, search.as_ref(), &error_page::strings(), &css, language);
        tracing::info!(?view, url = %error.url, code = error.code, kind = ?error.kind, "showing the error page");
        self.engine.run_script(view, &script, false);
        // Chromium retries failed loads by itself (1 s, 5 s, 30 s ...), which would load the
        // page again under the user; the stop ends that.
        self.engine.stop(view);
    }

    fn error_search(&self, error: &PageError) -> Option<error_page::Search> {
        error_page::search_offer(&error.url, error.kind, &self.config.general.search_url)
    }

    /// Every frame: stops the navigations that have waited too long for their server.
    pub(super) fn load_errors_tick(&mut self) {
        let timeout = self.navigation_timeout();
        let now = Instant::now();
        for (view, url) in self.load_errors.watch.expired(now, timeout) {
            // A sign-in or certificate question is the user's to answer, not the server's.
            if self.dialogs_pending(view) {
                self.load_errors.watch.restart(view, now);
                continue;
            }
            self.navigation_timed_out(view, &url);
        }
    }

    fn navigation_timeout(&self) -> Duration {
        Duration::from_secs(u64::from(self.config.network.navigation_timeout_seconds))
    }

    /// When the next navigation runs out (so an idle window wakes up for it).
    pub(super) fn load_errors_deadline(&self) -> Option<Instant> {
        self.load_errors.watch.next_deadline(self.navigation_timeout())
    }

    /// The server did not answer in time: the load stops and the tab says so.
    fn navigation_timed_out(&mut self, view: ViewId, url: &str) {
        self.load_errors.watch.end(view);
        let Some(tab) = find_tab(&self.tabs, &self.parked, view) else { return };
        if !tab.loading {
            return;
        }
        tracing::warn!(?view, %url, "the server did not answer in time; stopping the load");
        // The secure upgrade of that address is not waited for any more either.
        self.dialogs.https.loaded(url);
        self.engine.stop(view);
        let error = PageError::timed_out(url);
        let page = error_page::error_url(&error, None);
        if let Some(tab) = tab_mut(&mut self.tabs, &mut self.parked, view) {
            tab.url.clone_from(&error.url);
            tab.committed_url.clone_from(&error.url);
            tab.error = Some(error);
            self.tabs_changed = true;
        }
        self.engine.navigate(view, &page);
    }

    /// Stop (the button, the shortcut) and Esc in the address field: the load ends; a page that
    /// had not answered yet is given up on, and the tab shows the previous page's address again.
    pub(super) fn stop_navigation(&mut self, view: ViewId) {
        let unanswered = self.load_errors.watch.is_waiting(view);
        self.engine.stop(view);
        self.load_errors.watch.end(view);
        if !unanswered {
            return;
        }
        let Some(tab) = tab_mut(&mut self.tabs, &mut self.parked, view) else { return };
        if !tab.committed_url.is_empty() && tab.url != tab.committed_url {
            tab.url = tab.committed_url.clone();
            self.tabs_changed = true;
        }
    }

    /// Esc in the address field while the page loads stops it (as Safari does).
    pub(super) fn escape_stops_loading(&mut self) {
        let Some(view) = self.active_view() else { return };
        if self.tabs.active().is_some_and(|t| t.loading) {
            self.stop_navigation(view);
        }
    }

    /// Reload (toolbar, shortcut): on a page that never answered the address loads again; on a
    /// crash page the page that crashed does. Whether it was one of those.
    pub(super) fn reload_error_page(&mut self, view: ViewId) -> bool {
        let Some(error) = find_tab(&self.tabs, &self.parked, view).and_then(|t| t.error.clone()) else {
            return false;
        };
        if !error.own_page {
            return false;
        }
        if error_page::reloadable(&error.url) {
            self.engine.navigate(view, &error.url);
        }
        true
    }

    /// The view closed.
    pub(super) fn load_error_closed(&mut self, view: ViewId) {
        self.load_errors.watch.end(view);
        self.load_errors.failed.remove(&view);
    }

    /// Capture aids (`--open=go:ADDRESS,wait:MS,stop,esc,back,forward,reload`) that drive a tab
    /// through navigations and their failures for screenshots. Whether `what` was one.
    pub(super) fn nav_aid(&mut self, what: &str, now: Instant) -> bool {
        let Some(view) = self.active_view() else { return false };
        tracing::info!(aid = what, "capture aid");
        match what {
            "stop" => self.stop_navigation(view),
            "esc" => {
                self.edit_address();
                self.escape_stops_loading();
                self.end_address_editing();
            }
            // Presses the page's Try Again button.
            "retry" => self.engine.run_script(
                view,
                "(function () { var b = document.querySelector('.err-actions .btn.primary'); if (b) b.click(); })();",
                false,
            ),
            "back" => self.engine.go_back(view),
            "forward" => self.engine.go_forward(view),
            "reload" => {
                if !self.reload_crashed_page(view) && !self.reload_error_page(view) {
                    self.engine.reload(view, false);
                }
            }
            other => {
                if let Some(text) = other.strip_prefix("go:") {
                    self.navigate_from_address(text);
                } else if let Some(ms) = other.strip_prefix("wait:").and_then(|m| m.parse::<u64>().ok()) {
                    if let Some((at, _)) = self.open_at.as_mut() {
                        *at = now + Duration::from_millis(ms);
                    }
                } else {
                    return false;
                }
            }
        }
        true
    }
}

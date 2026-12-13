//! The browser's side of exporting/importing bookmarks and history as files and of folder
//! sync: Settings asks, `crate::exchange` and `crate::sync` work on threads, and this applies
//! what comes back (the status rows, the sidebar lists, the configuration synced in).

use super::*;
use crate::settings::{ExchangeRequest, SyncRequest};

impl Browser {
    /// A click on one of the export/import rows.
    pub(super) fn exchange_request(&mut self, request: ExchangeRequest) {
        if self.exchanger.borrow().running() {
            return;
        }
        self.settings.set_exchange(true, None);
        self.exchanger.borrow_mut().start(request, &self.config);
    }

    /// Capture aids: "exchange:KIND:PATH" with KIND export-bookmarks, import-bookmarks,
    /// export-history or import-history (no file dialog), "sync:pass:TEXT" (the passphrase),
    /// "sync:now".
    pub(super) fn data_sync_capture(&mut self, what: &str) {
        match what.split_once(':') {
            Some(("exchange", rest)) => {
                let Some((kind, path)) = rest.split_once(':') else { return };
                let request = match kind {
                    "export-bookmarks" => ExchangeRequest::ExportBookmarks,
                    "import-bookmarks" => ExchangeRequest::ImportBookmarks,
                    "export-history" => ExchangeRequest::ExportHistory,
                    "import-history" => ExchangeRequest::ImportHistory,
                    _ => return,
                };
                self.settings.set_exchange(true, None);
                self.exchanger.borrow_mut().start_with(request, &self.config, Some(path.into()));
                self.settings.scroll_later(520.0);
                self.settings.select_page(PaneId::General, None);
                self.open_settings();
            }
            Some(("sync", rest)) => {
                self.settings.scroll_later(900.0);
                self.settings.select_page(PaneId::Account, None);
                self.open_settings();
                match rest.split_once(':') {
                    Some(("pass", text)) => self
                        .sync_request(SyncRequest::SetPassphrase(zeroize::Zeroizing::new(text.to_owned()))),
                    _ => self.sync_request(SyncRequest::SyncNow),
                }
            }
            _ => tracing::warn!("--open={what} is not a known step"),
        }
    }

    /// Progress and results of the export/import job. Call every frame.
    pub(super) fn exchange_pump(&mut self) {
        if !self.polls_services() {
            return;
        }
        let Some(update) = self.exchanger.borrow_mut().poll() else { return };
        self.settings.set_exchange(update.busy, update.status);
        if update.data_changed {
            self.import_refresh_views();
        }
        self.refresh_settings();
    }

    /// A click in the Sync section.
    pub(super) fn sync_request(&mut self, request: SyncRequest) {
        match request {
            SyncRequest::ChooseFolder => self.sync.borrow().choose_folder(),
            SyncRequest::SetPassphrase(pass) => {
                self.sync.borrow_mut().set_passphrase(&pass);
                self.config.sync.enabled = true;
                self.config_dirty_since.get_or_insert(Instant::now());
                self.sync_start(true);
            }
            SyncRequest::SyncNow => self.sync_start(true),
            SyncRequest::Stop => {
                self.sync.borrow_mut().stop();
                self.config.sync.enabled = false;
                self.config.sync.folder.clear();
                self.config_dirty_since.get_or_insert(Instant::now());
            }
        }
        self.sync_refresh_view();
        self.refresh_settings();
    }

    fn sync_start(&mut self, force: bool) {
        // Extra windows share the account's files; one window syncs.
        if self.window_profile.is_some() || self.config.sync.folder.is_empty() {
            return;
        }
        let settings = if self.config.sync.settings {
            axion_sync::local::settings_view(&self.config)
        } else {
            std::collections::BTreeMap::new()
        };
        self.sync.borrow_mut().start(&self.config, settings, force);
    }

    fn sync_refresh_view(&mut self) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let view = self.sync.borrow().view(&self.config, now);
        self.settings.set_sync_view(view);
    }

    /// Folder choice, finished rounds and the next round's start. Call every frame.
    pub(super) fn sync_pump(&mut self) {
        if !self.polls_services() {
            return;
        }
        let folder = self.sync.borrow_mut().take_folder();
        if let Some(path) = folder {
            self.config.sync.folder = path.to_string_lossy().into_owned();
            self.config.sync.enabled = true;
            self.config_dirty_since.get_or_insert(Instant::now());
            self.sync_start(false);
        }
        let done = self.sync.borrow_mut().poll();
        if let Some(done) = done {
            if !done.settings.is_empty() {
                let applied = axion_sync::local::apply_settings(&mut self.config, &done.settings);
                if !applied.rejected.is_empty() {
                    self.sync.borrow_mut().forget(&applied.rejected);
                }
                if applied.applied > 0 {
                    self.settings_outcome(Outcome::Changed);
                }
            }
            match &done.result {
                Ok(summary) => {
                    tracing::info!(
                        stored = summary.stored,
                        wrote = summary.wrote,
                        files = summary.files,
                        "sync round finished"
                    );
                    if summary.stored > 0 {
                        self.import_refresh_views();
                    }
                }
                Err(e) => tracing::warn!("sync round failed: {e}"),
            }
        }
        if self.sync.borrow().due(&self.config) {
            self.sync_start(false);
        }
        // The status line is only built while Settings is open.
        if self.settings.is_open() {
            self.sync_refresh_view();
        }
    }
}

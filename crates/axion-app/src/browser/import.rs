//! The browser's side of importing from other browsers: Settings › Data & Downloads and the
//! first-run introduction ask, `crate::import` works on threads, and this applies what
//! comes back to the interface (the sidebar lists, the bookmarks bar, the start page).

use super::*;
use crate::import::{self, Event, Finished};
use crate::onboarding::ImportChoice;
use crate::settings::{ImportRequest, ImportSource, ImportStatus};
use axion_import::Wanted;

impl Browser {
    /// The Data page opened: look for browsers again (the list is kept until the answer comes).
    pub(super) fn import_page_opened(&mut self) {
        self.settings.set_import_available(self.importer.available());
        self.settings.set_import_icons_default(self.config.import.favicons);
        self.importer.scan(&self.config);
    }

    /// A click in the import group.
    pub(super) fn import_request(&mut self, request: ImportRequest) {
        match request {
            ImportRequest::ChooseFile => self.importer.choose_file(),
            ImportRequest::Run { sources, bookmarks, history, icons } => {
                let picked: Vec<_> =
                    sources.iter().filter_map(|&i| self.importer.sources().get(i).cloned()).collect();
                if picked.is_empty() || !(bookmarks || history) {
                    return;
                }
                self.settings.set_import_busy(true);
                self.importer.run(picked, Wanted { bookmarks, history }, icons, &self.config);
            }
        }
    }

    /// The browsers the introduction offers, found without reading their databases.
    pub(super) fn onboarding_import_choices(&mut self) -> Vec<ImportChoice> {
        self.importer
            .offer()
            .iter()
            .map(|s| ImportChoice {
                label: s.label(),
                detail: match (s.has_bookmarks, s.has_history) {
                    (true, true) => tr("Bookmarks and history").to_owned(),
                    (true, false) => tr("Bookmarks").to_owned(),
                    _ => tr("History").to_owned(),
                },
                selected: s.primary,
            })
            .collect()
    }

    /// Capture aids (`--open=import:…`): the import choices without a pointer.
    pub(super) fn import_capture(&mut self, what: &str) {
        let import = &mut self.settings.import;
        match what.split_once(':') {
            Some(("source", n)) => {
                if let Some(s) = n.parse::<usize>().ok().and_then(|i| import.selected.get_mut(i)) {
                    *s = !*s;
                }
            }
            Some(("file", path)) => {
                self.settings.set_import_status(None);
                self.settings.set_import_busy(true);
                self.importer.run_file(path.into(), &self.config);
            }
            _ => match what {
                "bookmarks" => import.bookmarks = !import.bookmarks,
                "history" => import.history = !import.history,
                "icons" => import.icons = !import.icons,
                "run" if import.can_run() => {
                    let sources = (0..import.selected.len()).filter(|&i| import.selected[i]).collect();
                    let request = ImportRequest::Run {
                        sources,
                        bookmarks: import.bookmarks,
                        history: import.history,
                        icons: import.icons,
                    };
                    self.import_request(request);
                }
                _ => tracing::warn!("--open=import:{what} is not a known step"),
            },
        }
        self.settings.invalidate();
    }

    /// The introduction's import step was left with these browsers checked.
    pub(super) fn onboarding_import(&mut self, picks: Vec<usize>) {
        let sources: Vec<_> = picks.iter().filter_map(|&i| self.importer.offered().get(i).cloned()).collect();
        if sources.is_empty() || !self.importer.available() {
            return;
        }
        let icons = self.config.import.favicons;
        self.importer.run(sources, Wanted::ALL, icons, &self.config);
    }

    /// Results of background work: the scan, a chosen file, a finished import. Call every frame.
    pub(super) fn import_pump(&mut self) {
        for event in self.importer.poll() {
            match event {
                Event::Scanned(sources) => {
                    let rows = sources
                        .iter()
                        .map(|s| ImportSource {
                            label: s.label(),
                            bookmarks: s.bookmark_count,
                            history: s.history_count,
                        })
                        .collect();
                    self.settings.set_import_sources(Some(rows));
                }
                Event::FileChosen(path) => {
                    self.settings.set_import_status(None);
                    self.settings.set_import_busy(true);
                    self.importer.run_file(path, &self.config);
                }
                Event::Finished(finished) => self.import_finished(finished),
            }
            self.refresh_settings();
        }
    }

    fn import_finished(&mut self, finished: Finished) {
        self.settings.set_import_busy(false);
        let status = match finished.result {
            Ok(report) => {
                let text = import::summary(&report, finished.wanted);
                tracing::info!(
                    bookmarks = report.bookmarks_added,
                    history = report.history_added,
                    icons = report.icons_added,
                    existing = report.existing(),
                    "import finished"
                );
                if report.bookmarks_added + report.history_added + report.icons_added > 0 {
                    self.import_refresh_views();
                    let summary = import::toast_text(&report, finished.wanted);
                    self.announce(crate::platform::notify::Message::new(summary, "", "transfer.complete"));
                }
                ImportStatus { text, error: false }
            }
            Err(error) => {
                tracing::warn!("import failed: {error}");
                ImportStatus { text: tr_fmt!("Import failed: {error}", error = error), error: true }
            }
        };
        self.settings.set_import_status(Some(status));
    }

    /// New bookmarks and history are in the store: the lists, the bookmarks bar and the start
    /// page's top sites show them.
    fn import_refresh_views(&mut self) {
        // Icons were written to the cache folder behind the icon cache's back.
        self.favicons.rescan_disk();
        self.bookmarks_changed = true;
        if let Some((panel, _)) = self.panel {
            self.show_panel_with(panel, true);
        }
        self.refresh_home_pages();
    }
}

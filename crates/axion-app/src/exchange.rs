//! Exporting and importing bookmarks and history as files (General › Bookmarks and History),
//! the app's side: the desktop's file dialogs and the work itself on background threads, with
//! progress for the status row. The formats and the merging are `axion-import`.
//!
//! The export format follows the file name the dialog returns (`.html`, `.json`, `.csv`), so
//! one row per direction is enough; the dialog starts with the usual name for the data.
//!
//! Like the importers, this writes into the store of the open account through a connection
//! of its own.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use axion_config::Config;
use axion_i18n::{tr, tr_fmt};
use axion_import::{BookmarkFormat, HistoryFormat, Limits, Report, Wanted};
use axion_store::Store;

use crate::downloads::{Choose, choose_portal, choose_save_portal, spawn};
use crate::settings::{ExchangeRequest, ImportStatus};

/// How the job is going.
#[derive(Clone, Debug, Default)]
struct Shared {
    /// What the status row says while the job runs.
    progress: Option<String>,
    /// The result, once there is one: (status, store data changed).
    done: Option<(ImportStatus, bool)>,
}

pub struct Exchanger {
    shared: Arc<Mutex<Shared>>,
    store_path: Option<PathBuf>,
    icon_dir: Option<PathBuf>,
    running: bool,
}

/// What [`Exchanger::poll`] reports.
pub struct Update {
    pub busy: bool,
    pub status: Option<ImportStatus>,
    /// Bookmarks or history changed: the lists should be rebuilt.
    pub data_changed: bool,
}

/// "axion-bookmarks-2026-12-13.html"
pub fn default_name(request: ExchangeRequest, unix: i64) -> String {
    let date: String = axion_import::to_iso(unix).chars().take(10).collect();
    match request {
        ExchangeRequest::ExportBookmarks => format!("axion-bookmarks-{date}.html"),
        _ => format!("axion-history-{date}.json"),
    }
}

/// The bookmark format a file name asks for (HTML unless `.json`).
pub fn bookmark_format(path: &Path) -> BookmarkFormat {
    match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("json") => BookmarkFormat::Json,
        _ => BookmarkFormat::Html,
    }
}

/// The history format a file name asks for (JSON unless `.csv`).
pub fn history_format(path: &Path) -> HistoryFormat {
    match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("csv") => HistoryFormat::Csv,
        _ => HistoryFormat::Json,
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

impl Exchanger {
    pub fn new(store_path: Option<PathBuf>, icon_dir: Option<PathBuf>) -> Self {
        Self { shared: Arc::default(), store_path, icon_dir, running: false }
    }

    pub fn running(&self) -> bool {
        self.running
    }

    /// Starts `request`: the file dialog opens on a thread, then the work follows.
    pub fn start(&mut self, request: ExchangeRequest, config: &Config) {
        self.start_with(request, config, None);
    }

    /// Like [`Self::start`]; with `file` the dialog is skipped (capture aids).
    pub fn start_with(&mut self, request: ExchangeRequest, config: &Config, file: Option<PathBuf>) {
        let Some(store_path) = self.store_path.clone() else { return };
        if self.running {
            return;
        }
        self.running = true;
        if let Ok(mut s) = self.shared.lock() {
            *s = Shared::default();
        }
        let shared = Arc::clone(&self.shared);
        let icon_dir = self.icon_dir.clone();
        let limits = crate::import::limits(config);
        let max_history = config.import.max_file_history_items as usize;
        let batch = config.import.batch_size.max(1) as usize;
        spawn("exchange", move || {
            let result =
                run(request, file, &store_path, icon_dir.as_deref(), &limits, (max_history, batch), &shared);
            if let Ok(mut s) = shared.lock() {
                s.progress = None;
                s.done = Some(match result {
                    Ok(Some((text, changed))) => (ImportStatus { text, error: false }, changed),
                    // The dialog was cancelled: nothing to say.
                    Ok(None) => (ImportStatus { text: String::new(), error: false }, false),
                    Err(error) => {
                        let text = match request {
                            ExchangeRequest::ExportBookmarks | ExchangeRequest::ExportHistory => {
                                tr_fmt!("Export failed: {error}", error = error)
                            }
                            _ => tr_fmt!("Import failed: {error}", error = error),
                        };
                        (ImportStatus { text, error: true }, false)
                    }
                });
            }
        });
    }

    /// The job's state since the last call; `None` while nothing changed.
    pub fn poll(&mut self) -> Option<Update> {
        if !self.running {
            return None;
        }
        let Ok(mut s) = self.shared.lock() else { return None };
        if let Some((status, data_changed)) = s.done.take() {
            self.running = false;
            let status = (!status.text.is_empty()).then_some(status);
            return Some(Update { busy: false, status, data_changed });
        }
        let text = s.progress.clone().unwrap_or_else(|| tr("Working…").to_owned());
        Some(Update { busy: true, status: Some(ImportStatus { text, error: false }), data_changed: false })
    }
}

type Outcome = Result<Option<(String, bool)>, String>;

fn run(
    request: ExchangeRequest,
    file: Option<PathBuf>,
    store_path: &Path,
    icon_dir: Option<&Path>,
    limits: &Limits,
    (max_history, batch): (usize, usize),
    shared: &Arc<Mutex<Shared>>,
) -> Outcome {
    let progress = |text: String| {
        if let Ok(mut s) = shared.lock() {
            s.progress = Some(text);
        }
    };
    let store = || Store::open(store_path).map_err(|e| e.to_string());
    let folder = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    match request {
        ExchangeRequest::ExportBookmarks => {
            let name = default_name(request, unix_now());
            let Some(path) = save_to(file, tr("Export Bookmarks"), &name, &folder)? else { return Ok(None) };
            progress(tr("Exporting…").to_owned());
            let n = axion_import::export_bookmarks(&store()?, &path, bookmark_format(&path))
                .map_err(|e| e.to_string())?;
            Ok(Some((
                tr_fmt!(
                    "Exported {items} to {file}",
                    items = crate::import::bookmarks_text(n),
                    file = file_name(&path)
                ),
                false,
            )))
        }
        ExchangeRequest::ExportHistory => {
            let name = default_name(request, unix_now());
            let Some(path) = save_to(file, tr("Export History"), &name, &folder)? else { return Ok(None) };
            let store = store()?;
            let n =
                axion_import::export_history(&store, &path, history_format(&path), usize::MAX, &mut |n| {
                    progress(tr_fmt!("Exporting… {count} entries", count = crate::import::group_digits(n)));
                })
                .map_err(|e| e.to_string())?;
            Ok(Some((
                tr_fmt!(
                    "Exported {items} to {file}",
                    items = crate::import::history_text(n),
                    file = file_name(&path)
                ),
                false,
            )))
        }
        ExchangeRequest::ImportBookmarks => {
            let Some(path) = open_from(file, tr("Import Bookmarks"), Choose::Bookmarks)? else {
                return Ok(None);
            };
            progress(tr("Reading…").to_owned());
            let data = axion_import::read_file(&path, limits).map_err(|e| e.to_string())?;
            let store = store()?;
            let counts =
                axion_import::merge_bookmarks(&store, &data.bookmarks, unix_now(), batch, &mut |n| {
                    progress(tr_fmt!("Importing… {count} bookmarks", count = crate::import::group_digits(n)));
                })
                .map_err(|e| e.to_string())?;
            // An Axion bookmark file (JSON) brings its reading list along.
            let reading =
                store.import_reading_list(&data.reading_list, unix_now()).map_err(|e| e.to_string())?;
            let mut report = Report {
                bookmarks_added: counts.added,
                bookmarks_existing: counts.existing,
                reading_added: reading.added,
                reading_existing: reading.existing,
                ..Report::default()
            };
            if let Some(dir) = icon_dir {
                report.icons_added = axion_import::write_icons(dir, &data.icons).added;
            }
            let text = crate::import::summary(&report, Wanted { bookmarks: true, history: false });
            Ok(Some((text, report.bookmarks_added + report.reading_added + report.icons_added > 0)))
        }
        ExchangeRequest::ImportHistory => {
            let Some(path) = open_from(file, tr("Import History"), Choose::History)? else { return Ok(None) };
            let store = store()?;
            let done = axion_import::import_history_file(&store, &path, max_history, batch, &mut |n| {
                progress(tr_fmt!("Importing… {count} entries", count = crate::import::group_digits(n)));
            })
            .map_err(|e| e.to_string())?;
            let report =
                Report { history_added: done.added, history_existing: done.existing, ..Report::default() };
            let text = crate::import::summary(&report, Wanted { bookmarks: false, history: true });
            Ok(Some((text, done.added + done.existing > 0)))
        }
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

fn save_to(
    preset: Option<PathBuf>,
    title: &str,
    name: &str,
    folder: &Path,
) -> Result<Option<PathBuf>, String> {
    match preset {
        Some(path) => Ok(Some(path)),
        None => choose_save(title, name, folder),
    }
}

fn open_from(preset: Option<PathBuf>, title: &str, what: Choose) -> Result<Option<PathBuf>, String> {
    match preset {
        Some(path) => Ok(Some(path)),
        None => choose_open(title, what),
    }
}

fn choose_save(title: &str, name: &str, folder: &Path) -> Result<Option<PathBuf>, String> {
    choose_save_portal(title, name, folder)
        .map_err(|e| tr_fmt!("The file dialog is not available ({error})", error = e))
}

fn choose_open(title: &str, what: Choose) -> Result<Option<PathBuf>, String> {
    choose_portal(title, what).map_err(|e| tr_fmt!("The file dialog is not available ({error})", error = e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_formats() {
        assert_eq!(
            default_name(ExchangeRequest::ExportBookmarks, 1_781_345_109),
            "axion-bookmarks-2026-06-13.html"
        );
        assert_eq!(default_name(ExchangeRequest::ExportHistory, 0), "axion-history-1970-01-01.json");
        assert_eq!(bookmark_format(Path::new("x.JSON")), BookmarkFormat::Json);
        assert_eq!(bookmark_format(Path::new("x.html")), BookmarkFormat::Html);
        assert_eq!(bookmark_format(Path::new("x")), BookmarkFormat::Html);
        assert_eq!(history_format(Path::new("x.csv")), HistoryFormat::Csv);
        assert_eq!(history_format(Path::new("x.json")), HistoryFormat::Json);
    }
}

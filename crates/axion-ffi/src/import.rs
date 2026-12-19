//! Importing bookmarks, history and the Reading List from the browsers installed on the Mac
//! (Safari, Chrome and the other Chromium browsers, Firefox and its relatives): finding their
//! profiles under `~/Library`, reading them (`axion-import`) and merging into the open profile.
//!
//! Reading blocks (databases are copied first): the apps call these off the main thread, one
//! source at a time, which also gives them a progress count. Site icons are not imported (the
//! apps keep their own icon cache); passwords go through the vault's CSV import.

use axion_import::{Family, Home, Limits, Report, Source, Wanted};

use crate::{FfiError, Profile, lock, now};

/// Which kind of browser a source is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ImportFamily {
    Chromium,
    Firefox,
    Safari,
}

impl From<Family> for ImportFamily {
    fn from(family: Family) -> Self {
        match family {
            Family::Chromium => Self::Chromium,
            Family::Firefox => Self::Firefox,
            Family::Safari => Self::Safari,
        }
    }
}

/// One profile of one installed browser.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ImportSourceRecord {
    /// Stable between runs (browser, install kind, profile directory); pass it to
    /// [`Profile::import_from_source`].
    pub id: String,
    pub browser: String,
    /// "Default", "Person 1", ... (empty for Safari).
    pub profile: String,
    /// "Google Chrome · Default".
    pub label: String,
    pub family: ImportFamily,
    pub has_bookmarks: bool,
    pub has_history: bool,
    /// How many there are; `None` when they could not be counted (Safari without Full Disk
    /// Access, a locked database).
    pub bookmark_count: Option<u32>,
    pub history_count: Option<u32>,
    /// The most recently used source: the one to preselect.
    pub primary: bool,
    /// Safari's files are there but macOS refuses to open them (the app has no Full Disk Access).
    pub needs_full_disk_access: bool,
}

/// What importing one source did.
#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct ImportResultRecord {
    pub bookmarks_added: u32,
    /// Bookmarks whose address was bookmarked already (left as they are).
    pub bookmarks_existing: u32,
    pub history_added: u32,
    pub history_existing: u32,
    pub reading_added: u32,
    pub reading_existing: u32,
    /// Parts that could not be read while others could.
    pub warnings: Vec<String>,
    /// Nothing was read because macOS refused access to Safari's files.
    pub needs_full_disk_access: bool,
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn record(source: &Source) -> ImportSourceRecord {
    ImportSourceRecord {
        id: source.id.clone(),
        browser: source.browser.clone(),
        profile: source.profile.clone(),
        label: source.label(),
        family: source.family.into(),
        has_bookmarks: source.has_bookmarks,
        has_history: source.has_history,
        bookmark_count: source.bookmark_count.map(count),
        history_count: source.history_count.map(count),
        primary: source.primary,
        needs_full_disk_access: source.family == Family::Safari
            && axion_import::safari_access_denied(&source.dir),
    }
}

/// The caps from `import.*` in the configuration; icons are off (see the module docs).
fn limits(config: &axion_config::Config) -> Limits {
    let c = &config.import;
    const MB: u64 = 1024 * 1024;
    Limits {
        max_history_items: c.max_history_items as usize,
        max_bookmarks: c.max_bookmarks as usize,
        max_db_bytes: u64::from(c.max_database_mb) * MB,
        max_text_bytes: u64::from(c.max_file_mb) * MB,
        favicons: false,
        max_favicon_bytes: c.max_favicon_bytes as usize,
        max_favicons: c.max_favicons as usize,
    }
}

fn result(report: Report) -> ImportResultRecord {
    ImportResultRecord {
        bookmarks_added: count(report.bookmarks_added),
        bookmarks_existing: count(report.bookmarks_existing),
        history_added: count(report.history_added),
        history_existing: count(report.history_existing),
        reading_added: count(report.reading_added),
        reading_existing: count(report.reading_existing),
        warnings: report.warnings,
        needs_full_disk_access: false,
    }
}

/// The browsers found under `home` (the user's home directory) with what they hold. This reads
/// the databases: call it off the main thread. Safari is listed whenever `~/Library/Safari`
/// exists; its counts are missing, and `needs_full_disk_access` is set, while macOS blocks it.
#[uniffi::export]
pub fn import_scan_sources(home: String) -> Vec<ImportSourceRecord> {
    let limits = limits(&axion_config::Config::default());
    axion_import::scan(&Home::new(home), &limits).iter().map(record).collect()
}

#[uniffi::export]
impl Profile {
    /// Imports `bookmarks` and/or `history` (and Safari's Reading List with the bookmarks) from
    /// the source `source_id` found under `home`. What the profile has already, by address, is
    /// kept. Blocks while reading: call it off the main thread.
    pub fn import_from_source(
        &self,
        home: String,
        source_id: String,
        bookmarks: bool,
        history: bool,
    ) -> Result<ImportResultRecord, FfiError> {
        let source = axion_import::detect(&Home::new(home))
            .into_iter()
            .find(|s| s.id == source_id)
            .ok_or_else(|| FfiError::InvalidInput { message: "that browser is no longer there".into() })?;
        if source.family == Family::Safari && axion_import::safari_access_denied(&source.dir) {
            return Ok(ImportResultRecord { needs_full_disk_access: true, ..ImportResultRecord::default() });
        }
        let limits = limits(&lock(&self.config));
        let data = axion_import::read(&source, Wanted { bookmarks, history }, &limits)
            .map_err(|e| FfiError::InvalidInput { message: e.to_string() })?;
        let report = axion_import::apply(&lock(&self.store), &data, now())
            .map_err(|e| FfiError::Store { message: e.to_string() })?;
        Ok(result(report))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{profile, temp};

    fn home_with_browsers() -> std::path::PathBuf {
        let home = temp();
        axion_import::fixtures::fake_home(&home, now());
        home
    }

    #[test]
    fn scans_and_imports_a_source_once() {
        let home = home_with_browsers();
        let sources = import_scan_sources(home.to_string_lossy().into_owned());
        let firefox = sources.iter().find(|s| s.browser == "Firefox").unwrap();
        assert_eq!(firefox.family, ImportFamily::Firefox);
        assert_eq!((firefox.bookmark_count, firefox.history_count), (Some(3), Some(5)));
        assert!(firefox.primary);
        assert!(!firefox.needs_full_disk_access);

        let dir = temp();
        let p = profile(&dir);
        let home_text = home.to_string_lossy().into_owned();
        let first = p.import_from_source(home_text.clone(), firefox.id.clone(), true, true).unwrap();
        assert_eq!((first.bookmarks_added, first.history_added), (3, 5));
        assert_eq!(p.bookmarks().unwrap().len(), 3);
        let again = p.import_from_source(home_text.clone(), firefox.id.clone(), true, true).unwrap();
        assert_eq!((again.bookmarks_added, again.bookmarks_existing), (0, 3));
        assert_eq!(again.history_added, 0);
        // Only bookmarks asked for: no history is read.
        let chrome = sources.iter().find(|s| s.label == "Google Chrome · Person 1").unwrap();
        let only = p.import_from_source(home_text.clone(), chrome.id.clone(), true, false).unwrap();
        assert_eq!((only.history_added, only.history_existing), (0, 0));
        assert!(only.bookmarks_added > 0);
        // A browser that went away is an error, not a crash.
        assert!(p.import_from_source(home_text, "nobody:native0:x".into(), true, true).is_err());
        std::fs::remove_dir_all(home).ok();
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn safari_without_full_disk_access_says_so() {
        use std::os::unix::fs::PermissionsExt;
        let home = temp();
        let safari = home.join("Library/Safari");
        std::fs::create_dir_all(&safari).unwrap();
        for name in ["Bookmarks.plist", "History.db"] {
            let file = safari.join(name);
            std::fs::write(&file, b"x").unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
        }
        // Running as root nothing is denied: the test cannot say anything then.
        if std::fs::File::open(safari.join("Bookmarks.plist")).is_ok() {
            std::fs::remove_dir_all(home).ok();
            return;
        }
        let home_text = home.to_string_lossy().into_owned();
        let sources = import_scan_sources(home_text.clone());
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].family, ImportFamily::Safari);
        assert!(sources[0].needs_full_disk_access);
        assert_eq!(sources[0].bookmark_count, None);
        let dir = temp();
        let p = profile(&dir);
        let out = p.import_from_source(home_text, sources[0].id.clone(), true, true).unwrap();
        assert!(out.needs_full_disk_access);
        assert_eq!((out.bookmarks_added, out.history_added), (0, 0));
        std::fs::remove_dir_all(home).ok();
        std::fs::remove_dir_all(dir).ok();
    }
}

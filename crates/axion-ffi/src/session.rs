//! Session restore for the Apple apps: the open windows' tabs (address, title, pin, group,
//! selection, back/forward list) in the SAME tables the desktop browser writes (`axion-store`:
//! the first window in `session_tabs`/`session_groups`, the others in `session_windows`), so a
//! profile restores the same tabs on every platform.
//!
//! The desktop's write guard holds here too: the session is only written once it was READ in
//! this process ([`Profile::load_session`]), so a read that failed (a busy or locked database,
//! a damaged row) is never followed by a write of the app's new, smaller state over what is
//! stored. While writing is blocked, or a write fails, the open tabs go to a recovery file
//! (`session-recovery-<time>.json` next to the database, the newest `data.session_recovery_keep`
//! stay), as on the desktop.
//!
//! The store keeps no scroll position (the desktop restores it from its own engine state); the
//! Apple apps keep WebKit's per-tab state (exact back/forward list and scroll) in their caches
//! and use the entries stored here when that is missing.

use std::time::Duration;

use axion_config::START_PAGE_URL;
use axion_store::{SessionEntry, SessionGroup, SessionHistory, SessionState, SessionTab, SessionWindow};

use crate::{FfiError, Profile, lock, now};

/// The meta key of the fold of the tabs outside every group (the desktop's, so the sidebars
/// agree).
const UNGROUPED_FOLDED_META: &str = "sidebar.ungrouped_folded";

/// One entry of a tab's back/forward list.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SessionEntryRecord {
    pub url: String,
    pub title: String,
}

/// A saved tab.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SessionTabRecord {
    /// The page's address; empty for the start page.
    pub url: String,
    pub title: String,
    /// Unix seconds when it was last shown.
    pub last_viewed: i64,
    /// The tab group it belongs to (`SessionGroupRecord::id` of its window); `None`: the tabs
    /// outside every group.
    pub group_id: Option<u32>,
    pub pinned: bool,
    /// The selected tab of its set (the tabs outside every group, or its group).
    pub selected_in_set: bool,
    /// Its back/forward list, oldest first; empty: only `url`.
    pub history: Vec<SessionEntryRecord>,
    /// Index into `history` of the page shown.
    pub history_index: u32,
    /// A private tab: never written (a save drops it; a load never returns one).
    pub is_private: bool,
}

/// A saved tab group.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SessionGroupRecord {
    /// Unique within its window.
    pub id: u32,
    pub name: String,
    /// The colour's stable key (`blue`, `red`, `orange`, `yellow`, `green`, `purple`, `pink`,
    /// `grey`).
    pub color: String,
    pub collapsed: bool,
    /// Its place in the list of groups (ascending).
    pub position: i64,
    /// The icon's stable key; empty for the default.
    pub icon: String,
}

/// A saved window: its tabs (the tabs outside every group first, then each group's) and groups.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SessionWindowRecord {
    pub tabs: Vec<SessionTabRecord>,
    /// Index into `tabs` of the window's selected tab.
    pub active: u32,
    pub groups: Vec<SessionGroupRecord>,
    /// The tabs outside every group are folded in the sidebar.
    pub ungrouped_folded: bool,
}

/// What the process knows about the stored session (the desktop's `SessionGuard`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SessionGuard {
    /// Not read yet: nothing may be written.
    #[default]
    Unread,
    /// Read fine (with tabs, or empty): it may be written.
    Read,
    /// Every read so far failed: nothing may be written.
    ReadFailed,
}

/// The session side of a [`Profile`]: the guard and the last state written to a recovery file
/// (each distinct state is dumped once).
#[derive(Default)]
pub(crate) struct SessionKeeping {
    guard: SessionGuard,
    dumped: Option<SessionState>,
}

#[uniffi::export]
impl Profile {
    /// Whether a launch reopens the last session's tabs: `tabs.restore_session`, unless
    /// `preferences.startup.open_pages` names pages to open instead (the desktop's startup
    /// plan).
    pub fn restores_session_at_launch(&self) -> bool {
        let config = lock(&self.config);
        let startup = &config.preferences.startup;
        let pages = startup.open_pages && startup.pages.iter().any(|p| !p.trim().is_empty());
        !pages && config.tabs.restore_session
    }

    /// Whether every saved window comes back as a window of its own (`window.restore_windows`);
    /// off, the other windows' tabs and groups come back in the first window.
    pub fn restores_windows(&self) -> bool {
        lock(&self.config).window.restore_windows
    }

    /// The saved session: its windows, the first one first (an empty list for a fresh
    /// profile). Tries again a few times while the database is busy
    /// (`data.session_read_retries`, `data.session_read_retry_ms` doubling). Reading it lifts
    /// the write guard of [`Self::save_session`], so call this once at launch even when the
    /// tabs are not restored (`tabs.restore_session` off). An error means the session could not
    /// be read: saving stays paused (the stored rows are copied to `session_tabs_backup`), and
    /// the app must not take it for an empty session.
    pub fn load_session(&self) -> Result<Vec<SessionWindowRecord>, FfiError> {
        let (retries, pause) = {
            let config = lock(&self.config);
            let data = &config.data;
            (data.session_read_retries, Duration::from_millis(u64::from(data.session_read_retry_ms)))
        };
        let store = lock(&self.store);
        let mut keeping = lock(&self.session);
        let mut wait = pause;
        let mut attempts = 0;
        loop {
            attempts += 1;
            match store.read_session_state(&[UNGROUPED_FOLDED_META]) {
                Ok(state) => {
                    keeping.guard = SessionGuard::Read;
                    return Ok(window_records(state));
                }
                Err(e) if attempts > retries => {
                    keeping.guard = SessionGuard::ReadFailed;
                    // Best effort: the error below is what the app shows.
                    let _ = store.backup_session_rows();
                    return Err(FfiError::Store {
                        message: format!("the saved session could not be read ({e}); saving it is paused"),
                    });
                }
                Err(_) => {
                    std::thread::sleep(wait);
                    wait = wait.saturating_mul(2);
                }
            }
        }
    }

    /// Replaces the saved session with these windows (the first one first), private tabs left
    /// out, back/forward lists cut to `tabs.restore_history_max` entries (none with
    /// `tabs.restore_history` off). Returns true when it was written; false when the session
    /// was never read in this process ([`Self::load_session`] not called, or it failed): then
    /// what is stored stays untouched and the tabs go to a recovery file instead. A failed
    /// write is an error (the tabs went to a recovery file too).
    pub fn save_session(&self, windows: Vec<SessionWindowRecord>) -> Result<bool, FfiError> {
        let (keep_history, max_history, keep_dumps) = {
            let config = lock(&self.config);
            (
                config.tabs.restore_history,
                config.tabs.restore_history_max as usize,
                config.data.session_recovery_keep as usize,
            )
        };
        let state = session_state(windows, keep_history.then_some(max_history));
        let mut keeping = lock(&self.session);
        if keeping.guard != SessionGuard::Read {
            self.dump(&mut keeping, &state, keep_dumps);
            return Ok(false);
        }
        let mut others = state.windows.clone();
        // The first window's fold lives in `meta`, the others' in their documents.
        let folded = state.meta.first().cloned().flatten();
        for window in &mut others {
            window.bounds = None;
        }
        let result = lock(&self.store).save_session_windows(
            &state.tabs,
            state.active,
            &state.groups,
            &[(UNGROUPED_FOLDED_META, folded.as_deref())],
            &others,
        );
        match result {
            Ok(()) => {
                keeping.dumped = None;
                Ok(true)
            }
            Err(e) => {
                self.dump(&mut keeping, &state, keep_dumps);
                Err(e.into())
            }
        }
    }
}

impl Profile {
    /// Writes the tabs to a recovery file next to the database (once per distinct state; an
    /// empty session is never dumped).
    fn dump(&self, keeping: &mut SessionKeeping, state: &SessionState, keep: usize) {
        let empty = state.tabs.is_empty() && state.windows.iter().all(|w| w.tabs.is_empty());
        if empty || keeping.dumped.as_ref() == Some(state) {
            return;
        }
        if axion_store::write_recovery_dump(&self.profile_dir, now(), state, keep).is_ok() {
            keeping.dumped = Some(state.clone());
        }
    }
}

/// The store's state from the app's windows: private tabs dropped (the selection moved to a
/// tab that is written), start pages as `axion://home/`, lists cut to `max_history` entries
/// (`None`: no lists).
fn session_state(windows: Vec<SessionWindowRecord>, max_history: Option<usize>) -> SessionState {
    let mut converted = windows.into_iter().map(|w| store_window(w, max_history));
    let first = converted.next().unwrap_or_default();
    SessionState {
        tabs: first.tabs,
        active: first.active,
        groups: first.groups,
        meta: vec![first.folded.then(|| "1".to_owned())],
        windows: converted.collect(),
    }
}

fn store_window(window: SessionWindowRecord, max_history: Option<usize>) -> SessionWindow {
    let wanted = window.active as usize;
    let mut tabs = Vec::new();
    let mut active = None;
    for (i, tab) in window.tabs.into_iter().enumerate() {
        if tab.is_private {
            continue;
        }
        if i == wanted {
            active = Some(tabs.len());
        }
        tabs.push(store_tab(tab, max_history));
    }
    // The selected tab was private (or the index was off): the selected tab of the tabs
    // outside every group, else the first.
    let active = active.or_else(|| tabs.iter().position(|t| t.group.is_none() && t.set_active)).unwrap_or(0);
    SessionWindow {
        tabs,
        active,
        groups: window.groups.into_iter().map(store_group).collect(),
        folded: window.ungrouped_folded,
        bounds: None,
    }
}

fn store_tab(tab: SessionTabRecord, max_history: Option<usize>) -> SessionTab {
    let url = if tab.url.trim().is_empty() { START_PAGE_URL.to_owned() } else { tab.url };
    let history = max_history.and_then(|max| {
        let entries: Vec<SessionEntry> = tab
            .history
            .into_iter()
            .map(|e| SessionEntry {
                url: if e.url.trim().is_empty() { START_PAGE_URL.to_owned() } else { e.url },
                title: e.title,
            })
            .collect();
        limited_history(entries, tab.history_index as usize, max)
    });
    SessionTab {
        url,
        title: tab.title,
        last_viewed: tab.last_viewed,
        group: tab.group_id,
        pinned: tab.pinned,
        set_active: tab.selected_in_set,
        history,
    }
}

/// A list of at most `max` entries around `current` (the ones farthest from it go first, as
/// on the desktop); `None` when it holds no more than the page shown.
fn limited_history(mut entries: Vec<SessionEntry>, current: usize, max: usize) -> Option<SessionHistory> {
    let mut current = current.min(entries.len().checked_sub(1)?);
    let max = max.max(1);
    while entries.len() > max {
        let before = current;
        let after = entries.len() - 1 - current;
        if before >= after && before > 0 {
            entries.remove(0);
            current -= 1;
        } else {
            entries.pop();
        }
    }
    (entries.len() > 1).then_some(SessionHistory { entries, current })
}

fn store_group(group: SessionGroupRecord) -> SessionGroup {
    let color = if group.color.trim().is_empty() { "blue".to_owned() } else { group.color };
    SessionGroup {
        id: group.id,
        name: group.name,
        color,
        collapsed: group.collapsed,
        position: group.position,
        icon: group.icon,
    }
}

/// The app's windows from the store's state (the first window from the legacy tables).
fn window_records(state: SessionState) -> Vec<SessionWindowRecord> {
    let folded = state.meta.first().cloned().flatten().is_some_and(|v| v == "1");
    let first =
        SessionWindow { tabs: state.tabs, active: state.active, groups: state.groups, folded, bounds: None };
    let mut out = Vec::with_capacity(1 + state.windows.len());
    if !first.tabs.is_empty() || !first.groups.is_empty() {
        out.push(window_record(first));
    }
    out.extend(state.windows.into_iter().filter(|w| !w.tabs.is_empty()).map(window_record));
    out
}

fn window_record(window: SessionWindow) -> SessionWindowRecord {
    let active = window.active.min(window.tabs.len().saturating_sub(1));
    SessionWindowRecord {
        active: u32::try_from(active).unwrap_or(0),
        tabs: window.tabs.into_iter().map(tab_record).collect(),
        groups: window
            .groups
            .into_iter()
            .map(|g| SessionGroupRecord {
                id: g.id,
                name: g.name,
                color: g.color,
                collapsed: g.collapsed,
                position: g.position,
                icon: g.icon,
            })
            .collect(),
        ungrouped_folded: window.folded,
    }
}

/// The start page's address (and an empty one) reads back as empty.
fn app_url(url: String) -> String {
    if url == START_PAGE_URL { String::new() } else { url }
}

fn tab_record(tab: SessionTab) -> SessionTabRecord {
    let (history, history_index) = match tab.history {
        Some(h) => (
            h.entries
                .into_iter()
                .map(|e| SessionEntryRecord { url: app_url(e.url), title: e.title })
                .collect(),
            u32::try_from(h.current).unwrap_or(0),
        ),
        None => (Vec::new(), 0),
    };
    SessionTabRecord {
        url: app_url(tab.url),
        title: tab.title,
        last_viewed: tab.last_viewed,
        group_id: tab.group,
        pinned: tab.pinned,
        selected_in_set: tab.set_active,
        history,
        history_index,
        is_private: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{profile, temp};

    fn entry(url: &str) -> SessionEntryRecord {
        SessionEntryRecord { url: url.into(), title: format!("T {url}") }
    }

    fn tab(url: &str, group: Option<u32>) -> SessionTabRecord {
        SessionTabRecord {
            url: url.into(),
            title: format!("T {url}"),
            last_viewed: 42,
            group_id: group,
            pinned: false,
            selected_in_set: false,
            history: Vec::new(),
            history_index: 0,
            is_private: false,
        }
    }

    fn group(id: u32, name: &str) -> SessionGroupRecord {
        SessionGroupRecord {
            id,
            name: name.into(),
            color: "green".into(),
            collapsed: false,
            position: i64::from(id),
            icon: String::new(),
        }
    }

    fn two_windows() -> Vec<SessionWindowRecord> {
        let mut pinned = tab("https://a.example/", None);
        pinned.pinned = true;
        let mut work = tab("https://w.example/2", Some(3));
        work.selected_in_set = true;
        work.history =
            vec![entry("https://w.example/1"), entry("https://w.example/2"), entry("https://w.example/3")];
        work.history_index = 1;
        let mut start = tab("", None);
        start.selected_in_set = true;
        let first = SessionWindowRecord {
            tabs: vec![pinned, start, work],
            active: 2,
            groups: vec![group(3, "Work")],
            ungrouped_folded: true,
        };
        let mut second_tab = tab("https://b.example/", None);
        second_tab.selected_in_set = true;
        let second = SessionWindowRecord {
            tabs: vec![second_tab],
            active: 0,
            groups: Vec::new(),
            ungrouped_folded: false,
        };
        vec![first, second]
    }

    #[test]
    fn nothing_is_written_before_the_session_was_read() {
        let dir = temp();
        let p = profile(&dir);
        assert!(!p.save_session(two_windows()).unwrap());
        // The tabs went to a recovery file instead, once.
        assert_eq!(axion_store::recovery_dumps(&dir).len(), 1);
        assert!(!p.save_session(two_windows()).unwrap());
        assert_eq!(axion_store::recovery_dumps(&dir).len(), 1);
        assert!(p.load_session().unwrap().is_empty());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn windows_round_trip_through_the_desktop_tables() {
        let dir = temp();
        let p = profile(&dir);
        assert!(p.load_session().unwrap().is_empty());
        let saved = two_windows();
        assert!(p.save_session(saved.clone()).unwrap());
        // A relaunch: a new profile object over the same files.
        drop(p);
        let p = profile(&dir);
        let loaded = p.load_session().unwrap();
        assert_eq!(loaded, saved);
        // The desktop reads the first window from the legacy tables, start page as axion://home/.
        let state = lock(&p.store).read_session_state(&[UNGROUPED_FOLDED_META]).unwrap();
        assert_eq!(state.tabs.len(), 3);
        assert_eq!(state.tabs[1].url, START_PAGE_URL);
        assert_eq!(state.active, 2);
        assert_eq!(state.groups[0].name, "Work");
        assert_eq!(state.meta, [Some("1".to_owned())]);
        assert_eq!(state.windows.len(), 1);
        let history = state.tabs[2].history.as_ref().unwrap();
        assert_eq!((history.entries.len(), history.current), (3, 1));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn private_tabs_are_never_written() {
        let dir = temp();
        let p = profile(&dir);
        p.load_session().unwrap();
        let mut private = tab("https://secret.example/", None);
        private.is_private = true;
        let mut normal = tab("https://open.example/", None);
        normal.selected_in_set = true;
        let window = SessionWindowRecord {
            tabs: vec![normal, private],
            active: 1,
            groups: Vec::new(),
            ungrouped_folded: false,
        };
        assert!(p.save_session(vec![window]).unwrap());
        let loaded = p.load_session().unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].tabs.len(), 1);
        assert_eq!(loaded[0].tabs[0].url, "https://open.example/");
        // The selection moved to the set's selected tab.
        assert_eq!(loaded[0].active, 0);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_failed_read_keeps_the_stored_session() {
        let dir = temp();
        let p = profile(&dir);
        p.load_session().unwrap();
        assert!(p.save_session(two_windows()).unwrap());
        drop(p);
        // The session table cannot be read (another schema, a damaged file): the read fails.
        std::fs::write(dir.join("config.toml"), "[data]\nsession_read_retries = 0\n").unwrap();
        let raw = rusqlite::Connection::open(dir.join(crate::DATABASE_FILE)).unwrap();
        raw.execute_batch("ALTER TABLE session_tabs RENAME TO session_tabs_hidden;").unwrap();
        let p = profile(&dir);
        assert!(matches!(p.load_session(), Err(FfiError::Store { .. })));
        raw.execute_batch("ALTER TABLE session_tabs_hidden RENAME TO session_tabs;").unwrap();
        drop(raw);
        // An empty window does not overwrite what is stored (it is not dumped either).
        let empty =
            SessionWindowRecord { tabs: Vec::new(), active: 0, groups: Vec::new(), ungrouped_folded: false };
        assert!(!p.save_session(vec![empty]).unwrap());
        assert!(axion_store::recovery_dumps(&dir).is_empty());
        drop(p);
        let p = profile(&dir);
        assert_eq!(p.load_session().unwrap(), two_windows());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn the_startup_plan_follows_the_desktops_keys() {
        let dir = temp();
        let p = profile(&dir);
        assert!(p.restores_session_at_launch());
        assert!(p.restores_windows());
        std::fs::write(dir.join("config.toml"), "[tabs]\nrestore_session = false\n").unwrap();
        p.reload_config().unwrap();
        assert!(!p.restores_session_at_launch());
        std::fs::write(
            dir.join("config.toml"),
            "[preferences.startup]\nopen_pages = true\npages = [\"https://e.org/\"]\n[window]\nrestore_windows = false\n",
        )
        .unwrap();
        p.reload_config().unwrap();
        assert!(!p.restores_session_at_launch());
        assert!(!p.restores_windows());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn history_is_cut_around_the_shown_page() {
        let entries: Vec<SessionEntry> =
            (1..=6).map(|i| SessionEntry { url: i.to_string(), title: String::new() }).collect();
        let h = limited_history(entries.clone(), 4, 3).unwrap();
        assert_eq!(h.entries.iter().map(|e| e.url.as_str()).collect::<Vec<_>>(), ["4", "5", "6"]);
        assert_eq!(h.current, 1);
        assert!(limited_history(entries[..1].to_vec(), 0, 5).is_none());
        assert!(limited_history(Vec::new(), 0, 5).is_none());
        // An index past the end points at the last entry.
        assert_eq!(limited_history(entries, 99, 50).unwrap().current, 5);
    }
}

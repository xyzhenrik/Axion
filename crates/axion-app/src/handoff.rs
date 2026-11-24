//! Handing a tab from one Axion window (process) to another.
//!
//! Every window is a process of its own, so a live Chromium page cannot move between them.
//! What moves is the tab's *state*: address, title, back/forward list, scroll position, zoom,
//! pinned and muted. The receiving window opens a tab with that state (the pages load again).
//!
//! The record travels as a small file in the profile's `handoff/` directory. The dragged tab
//! offers the file's `file://` URL as `text/uri-list`, which is the one drop format winit
//! delivers on X11 (`HoveredFile`/`DroppedFile`); a window that gets such a path recognises a
//! record by its directory and extension and adopts it. The receiver answers by writing an
//! acknowledgement next to the record; the source tab closes only after it reads one, so a
//! failed hand-off keeps the tab where it is (and a tab is never in two windows).

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Value, json};

/// Extension of a record file.
pub const EXTENSION: &str = "axiontab";
/// Extension of the acknowledgement next to it.
const ACK_EXTENSION: &str = "ack";
/// Directory of the records inside the account's profile directory.
const DIR_NAME: &str = "handoff";
/// Records older than this are leftovers of a crashed drag.
const STALE_AFTER: Duration = Duration::from_secs(60 * 60);
/// Longest record accepted (bytes): history titles and URLs are bounded, a larger file is not ours.
const MAX_RECORD_BYTES: u64 = 4 * 1024 * 1024;
const FORMAT: u64 = 1;

/// One back/forward list entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub url: String,
    pub title: String,
}

/// Everything about a tab that travels.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    /// The account the tab belongs to: only windows of the same account adopt it.
    pub account: String,
    /// The process that wrote it and the tab's view number there (a drop back on the source
    /// window is a reorder, not an adoption).
    pub pid: u32,
    pub view: u32,
    pub url: String,
    pub title: String,
    /// The back/forward list (oldest first), empty while it is not known (yet).
    pub history: Vec<Entry>,
    /// Which of `history` is the page shown.
    pub current: usize,
    /// Scroll position of the shown page (CSS px).
    pub scroll: (f64, f64),
    pub zoom: f64,
    pub pinned: bool,
    pub muted: bool,
}

impl Record {
    pub fn to_json(&self) -> String {
        let history: Vec<Value> =
            self.history.iter().map(|e| json!({"url": e.url, "title": e.title})).collect();
        json!({
            "format": FORMAT,
            "account": self.account,
            "pid": self.pid,
            "view": self.view,
            "url": self.url,
            "title": self.title,
            "history": history,
            "current": self.current,
            "scroll": [self.scroll.0, self.scroll.1],
            "zoom": self.zoom,
            "pinned": self.pinned,
            "muted": self.muted,
        })
        .to_string()
    }

    /// `None` for anything that is not a record of this format.
    pub fn from_json(text: &str) -> Option<Self> {
        let v: Value = serde_json::from_str(text).ok()?;
        if v.get("format")?.as_u64()? != FORMAT {
            return None;
        }
        let str_of = |key: &str| v.get(key).and_then(Value::as_str).map(str::to_owned);
        let history = v
            .get("history")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|e| {
                        Some(Entry {
                            url: e.get("url")?.as_str()?.to_owned(),
                            title: e.get("title").and_then(Value::as_str).unwrap_or_default().to_owned(),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let scroll = v.get("scroll").and_then(Value::as_array);
        let scroll = (
            scroll.and_then(|s| s.first()).and_then(Value::as_f64).unwrap_or(0.0),
            scroll.and_then(|s| s.get(1)).and_then(Value::as_f64).unwrap_or(0.0),
        );
        let mut record = Self {
            account: str_of("account")?,
            pid: u32::try_from(v.get("pid")?.as_u64()?).ok()?,
            view: u32::try_from(v.get("view")?.as_u64()?).ok()?,
            url: str_of("url")?,
            title: str_of("title").unwrap_or_default(),
            history,
            current: v.get("current").and_then(Value::as_u64).unwrap_or(0) as usize,
            scroll,
            zoom: v.get("zoom").and_then(Value::as_f64).unwrap_or(0.0),
            pinned: v.get("pinned").and_then(Value::as_bool).unwrap_or(false),
            muted: v.get("muted").and_then(Value::as_bool).unwrap_or(false),
        };
        record.normalize();
        Some(record)
    }

    /// Keeps `current` inside the list, and the list consistent with the shown address: a list
    /// that does not end up on `url` (a navigation after it was read) is replaced by `url` alone.
    pub fn normalize(&mut self) {
        if self.history.is_empty() {
            self.current = 0;
            return;
        }
        self.current = self.current.min(self.history.len() - 1);
        if self.history[self.current].url != self.url && !self.url.is_empty() {
            self.history = vec![Entry { url: self.url.clone(), title: self.title.clone() }];
            self.current = 0;
        }
    }

    /// At most `max` entries (at least the current one), the ones nearest to the current page.
    pub fn limit_history(&mut self, max: usize) {
        let max = max.max(1);
        if self.history.len() <= max {
            return;
        }
        let current = self.current.min(self.history.len() - 1);
        let start = current.saturating_sub(max / 2).min(self.history.len() - max);
        self.history = self.history[start..start + max].to_vec();
        self.current = current - start;
    }

    /// Replaces the list (read from the engine) and keeps it only if it is the tab's own.
    pub fn set_history(&mut self, history: Vec<Entry>, current: usize, max: usize) {
        self.history = history;
        self.current = current;
        self.limit_history(max);
        self.normalize();
    }
}

/// How a receiver answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ack {
    /// A window opened the tab: the source closes its own.
    Adopted,
    /// It was dropped back on the window it came from: reordered there, nothing to close.
    Reordered,
    /// The receiver could not take it (other account, unreadable record): the source keeps it.
    Failed,
}

impl Ack {
    fn word(self) -> &'static str {
        match self {
            Self::Adopted => "adopted",
            Self::Reordered => "reordered",
            Self::Failed => "failed",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text.trim() {
            "adopted" => Some(Self::Adopted),
            "reordered" => Some(Self::Reordered),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }

    /// What the source does with its tab after this answer.
    pub fn closes_source_tab(self) -> bool {
        self == Self::Adopted
    }
}

/// The directory of the records of the account whose profile is `profile`.
pub fn dir(profile: &Path) -> PathBuf {
    profile.join(DIR_NAME)
}

/// A fresh record path for tab `view` of process `pid`.
pub fn new_path(dir: &Path, pid: u32, view: u32, now: SystemTime) -> PathBuf {
    let ms = now.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    dir.join(format!("tab-{pid}-{view}-{ms}.{EXTENSION}"))
}

fn ack_path(record: &Path) -> PathBuf {
    record.with_extension(ACK_EXTENSION)
}

/// Whether `path` (as a drop delivers it) is a record file in `dir`.
pub fn is_record(path: &Path, dir: &Path) -> bool {
    if path.extension().and_then(|e| e.to_str()) != Some(EXTENSION) {
        return false;
    }
    let (Some(parent), Ok(dir)) = (path.parent(), dir.canonicalize()) else { return false };
    parent.canonicalize().is_ok_and(|p| p == dir)
}

/// Writes `data` to `path` atomically (a reader sees the old or the new file, never half).
fn write_atomic(path: &Path, data: &str) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, data)?;
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    std::fs::rename(&tmp, path)
}

/// Creates the directory (private to the user) and removes leftovers of old drags.
pub fn prepare(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt as _;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    prune(dir, SystemTime::now());
    Ok(())
}

fn prune(dir: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .is_some_and(|age| age > STALE_AFTER);
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

pub fn write_record(path: &Path, record: &Record) -> io::Result<()> {
    write_atomic(path, &record.to_json())
}

pub fn read_record(path: &Path) -> Option<Record> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_RECORD_BYTES {
        return None;
    }
    Record::from_json(&std::fs::read_to_string(path).ok()?)
}

pub fn write_ack(record: &Path, ack: Ack) -> io::Result<()> {
    write_atomic(&ack_path(record), ack.word())
}

pub fn read_ack(record: &Path) -> Option<Ack> {
    Ack::parse(&std::fs::read_to_string(ack_path(record)).ok()?)
}

/// Removes the record and its answer.
pub fn remove(record: &Path) {
    let _ = std::fs::remove_file(record);
    let _ = std::fs::remove_file(ack_path(record));
}

/// A drag's hand-off, from the source's side: waits for the receiver's answer.
#[derive(Debug)]
pub struct Outgoing {
    pub path: PathBuf,
    /// Set once the drag ended: the answer is awaited until then + the wait.
    deadline: Option<Instant>,
}

/// What waiting for the answer came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// Nothing yet; the drag is on, or the answer may still come.
    Pending,
    Answered(Ack),
    /// Nobody answered in time: nobody adopted the tab.
    TimedOut,
}

impl Outgoing {
    pub fn new(path: PathBuf) -> Self {
        Self { path, deadline: None }
    }

    /// The drag ended at `now`; an answer is awaited for `wait` more.
    pub fn ended(&mut self, now: Instant, wait: Duration) {
        self.deadline = Some(now + wait);
    }

    pub fn poll(&self, now: Instant) -> Wait {
        if let Some(ack) = read_ack(&self.path) {
            return Wait::Answered(ack);
        }
        match self.deadline {
            Some(at) if now >= at => Wait::TimedOut,
            _ => Wait::Pending,
        }
    }

    /// When to look again (`None` while the drag is on: its end wakes the window).
    pub fn next_check(&self, now: Instant, every: Duration) -> Option<Instant> {
        self.deadline.map(|at| (now + every).min(at))
    }
}

/// One step of restoring a tab's back/forward list in the receiving tab.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Navigate(String),
    Back,
    Scroll(f64, f64),
    Done,
}

/// Rebuilds the back/forward list: the tab starts on the oldest entry, then loads every later
/// one (each load adds a history entry), and goes back to the entry that was shown. Called once
/// per finished load (or when a step stalls), it says what to do next.
#[derive(Clone, Debug)]
pub struct Replay {
    entries: Vec<Entry>,
    current: usize,
    scroll: (f64, f64),
    /// Entries loaded so far.
    loaded: usize,
    back_left: usize,
    scrolled: bool,
}

impl Replay {
    /// `None` when there is nothing to rebuild (one entry, no scroll).
    pub fn new(record: &Record) -> Option<Self> {
        let scroll_wanted = record.scroll.0.abs() > 0.5 || record.scroll.1.abs() > 0.5;
        if record.history.len() <= 1 && !scroll_wanted {
            return None;
        }
        Some(Self {
            entries: record.history.clone(),
            current: record.current,
            scroll: record.scroll,
            loaded: 1,
            back_left: 0,
            scrolled: false,
        })
    }

    /// The address the tab is created with: the oldest entry of the list.
    pub fn first_url(&self) -> Option<&str> {
        self.entries.first().map(|e| e.url.as_str())
    }

    /// The page that was loading finished (or the step stalled).
    pub fn next(&mut self) -> Step {
        if self.loaded < self.entries.len() {
            let url = self.entries[self.loaded].url.clone();
            self.loaded += 1;
            if self.loaded == self.entries.len() {
                self.back_left = self.entries.len() - 1 - self.current.min(self.entries.len() - 1);
            }
            return Step::Navigate(url);
        }
        if self.back_left > 0 {
            self.back_left -= 1;
            return Step::Back;
        }
        if !self.scrolled {
            self.scrolled = true;
            return Step::Scroll(self.scroll.0, self.scroll.1);
        }
        Step::Done
    }
}

/// The script that scrolls the page back to where it was.
pub fn scroll_script(x: f64, y: f64) -> String {
    format!("window.scrollTo({{left: {x:.0}, top: {y:.0}, behavior: 'instant'}});")
}

/// The console message prefix and script that report the scroll position (see
/// `EngineEvent::PageMessage`).
pub const SCROLL_REPORT: &str = "\u{1}axion:scroll:";

pub fn scroll_probe_script() -> String {
    format!(
        "console.debug('{SCROLL_REPORT}' + Math.round(window.scrollX) + ',' + Math.round(window.scrollY));"
    )
}

/// Reads a scroll report (see [`scroll_probe_script`]).
pub fn parse_scroll_report(message: &str) -> Option<(f64, f64)> {
    let (x, y) = message.strip_prefix(SCROLL_REPORT)?.split_once(',')?;
    Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(url: &str) -> Entry {
        Entry { url: url.into(), title: format!("t {url}") }
    }

    fn record() -> Record {
        Record {
            account: "default".into(),
            pid: 42,
            view: 7,
            url: "https://c.test/".into(),
            title: "C".into(),
            history: vec![entry("https://a.test/"), entry("https://b.test/"), entry("https://c.test/")],
            current: 2,
            scroll: (0.0, 1200.0),
            zoom: 1.5,
            pinned: true,
            muted: true,
        }
    }

    #[test]
    fn record_round_trips() {
        let r = record();
        assert_eq!(Record::from_json(&r.to_json()), Some(r));
    }

    #[test]
    fn foreign_json_is_not_a_record() {
        assert_eq!(Record::from_json("{}"), None);
        assert_eq!(Record::from_json("not json"), None);
        assert_eq!(Record::from_json(r#"{"format":2,"account":"a","pid":1,"view":1,"url":"x"}"#), None);
    }

    #[test]
    fn a_history_that_does_not_end_on_the_address_is_replaced() {
        let mut r = record();
        r.url = "https://elsewhere.test/".into();
        r.normalize();
        assert_eq!(r.history, vec![Entry { url: "https://elsewhere.test/".into(), title: "C".into() }]);
        assert_eq!(r.current, 0);
        let mut r = record();
        r.current = 99;
        r.normalize();
        assert_eq!(r.current, 2);
    }

    #[test]
    fn long_histories_keep_the_entries_around_the_current_page() {
        let mut r = record();
        r.history = (0..10).map(|i| entry(&format!("https://x.test/{i}"))).collect();
        r.current = 5;
        r.url = "https://x.test/5".into();
        r.limit_history(4);
        let urls: Vec<_> = r.history.iter().map(|e| e.url.as_str()).collect();
        assert_eq!(urls, ["https://x.test/3", "https://x.test/4", "https://x.test/5", "https://x.test/6"]);
        assert_eq!(r.history[r.current].url, "https://x.test/5");
        // At the ends the window stays inside the list.
        r.history = (0..10).map(|i| entry(&format!("https://x.test/{i}"))).collect();
        r.current = 9;
        r.limit_history(3);
        assert_eq!(r.history.len(), 3);
        assert_eq!(r.history[r.current].url, "https://x.test/9");
        r.history = (0..10).map(|i| entry(&format!("https://x.test/{i}"))).collect();
        r.current = 0;
        r.limit_history(3);
        assert_eq!(r.history[r.current].url, "https://x.test/0");
    }

    #[test]
    fn replay_rebuilds_the_list_and_scrolls() {
        let mut r = record();
        r.current = 1;
        r.url = "https://b.test/".into();
        let mut replay = Replay::new(&r).expect("history to rebuild");
        assert_eq!(replay.first_url(), Some("https://a.test/"));
        assert_eq!(replay.next(), Step::Navigate("https://b.test/".into()));
        assert_eq!(replay.next(), Step::Navigate("https://c.test/".into()));
        // Stands on the newest entry; the shown one is one back.
        assert_eq!(replay.next(), Step::Back);
        assert_eq!(replay.next(), Step::Scroll(0.0, 1200.0));
        assert_eq!(replay.next(), Step::Done);
        assert_eq!(replay.next(), Step::Done);
    }

    #[test]
    fn replay_of_the_newest_entry_goes_straight_to_the_scroll() {
        let mut replay = Replay::new(&record()).expect("history to rebuild");
        assert_eq!(replay.next(), Step::Navigate("https://b.test/".into()));
        assert_eq!(replay.next(), Step::Navigate("https://c.test/".into()));
        assert_eq!(replay.next(), Step::Scroll(0.0, 1200.0));
    }

    #[test]
    fn nothing_to_replay_for_a_single_page_without_scroll() {
        let mut r = record();
        r.history = vec![entry("https://c.test/")];
        r.current = 0;
        r.scroll = (0.0, 0.0);
        assert!(Replay::new(&r).is_none());
        r.scroll = (0.0, 30.0);
        let mut replay = Replay::new(&r).expect("scroll to restore");
        assert_eq!(replay.next(), Step::Scroll(0.0, 30.0));
    }

    #[test]
    fn only_an_adoption_closes_the_source_tab() {
        assert!(Ack::Adopted.closes_source_tab());
        assert!(!Ack::Reordered.closes_source_tab());
        assert!(!Ack::Failed.closes_source_tab());
    }

    #[test]
    fn scroll_reports_parse() {
        assert_eq!(parse_scroll_report("\u{1}axion:scroll:10,2400"), Some((10.0, 2400.0)));
        assert_eq!(parse_scroll_report("\u{1}axion:scroll:x,1"), None);
        assert_eq!(parse_scroll_report("other"), None);
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("axion-handoff-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn the_source_waits_for_an_answer_and_gives_up_without_one() {
        let dir = scratch("ack");
        prepare(&dir).expect("dir");
        let path = new_path(&dir, 1, 2, SystemTime::now());
        write_record(&path, &record()).expect("write");
        assert!(is_record(&path, &dir));
        assert_eq!(read_record(&path), Some(record()));

        let mut out = Outgoing::new(path.clone());
        let t0 = Instant::now();
        // The drag is on: nothing to decide yet.
        assert_eq!(out.poll(t0), Wait::Pending);
        out.ended(t0, Duration::from_millis(500));
        assert_eq!(out.poll(t0 + Duration::from_millis(100)), Wait::Pending);
        // No answer in time: nobody adopted it, the tab stays.
        assert_eq!(out.poll(t0 + Duration::from_millis(501)), Wait::TimedOut);
        // A late answer still counts (the receiver was slow, not absent).
        write_ack(&path, Ack::Adopted).expect("ack");
        assert_eq!(out.poll(t0 + Duration::from_secs(5)), Wait::Answered(Ack::Adopted));
        remove(&path);
        assert_eq!(read_ack(&path), None);
        assert_eq!(read_record(&path), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_records_in_the_handoff_directory_are_recognised() {
        let dir = scratch("dir");
        prepare(&dir).expect("dir");
        let other = scratch("other");
        std::fs::create_dir_all(&other).expect("dir");
        let inside = dir.join("tab-1-1-1.axiontab");
        let outside = other.join("tab-1-1-1.axiontab");
        let wrong_ext = dir.join("tab-1-1-1.txt");
        for p in [&inside, &outside, &wrong_ext] {
            std::fs::write(p, "{}").expect("file");
        }
        assert!(is_record(&inside, &dir));
        assert!(!is_record(&outside, &dir));
        assert!(!is_record(&wrong_ext, &dir));
        assert!(!is_record(&dir.join("missing/../tab.axiontab"), &dir));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn stale_records_are_pruned() {
        let dir = scratch("prune");
        prepare(&dir).expect("dir");
        let old = dir.join("tab-1-1-1.axiontab");
        std::fs::write(&old, "{}").expect("file");
        prune(&dir, SystemTime::now());
        assert!(old.exists());
        prune(&dir, SystemTime::now() + STALE_AFTER + Duration::from_secs(1));
        assert!(!old.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

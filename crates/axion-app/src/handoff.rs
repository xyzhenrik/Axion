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

use axion_engine::CookieData;
use serde_json::{Value, json};

/// Extension of a record file.
pub const EXTENSION: &str = "axiontab";
/// Extension of the acknowledgement next to it.
const ACK_EXTENSION: &str = "ack";
/// Extension of the marker that says the record is complete.
const READY_EXTENSION: &str = "ready";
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
    /// A private tab: only a private window takes it (and its cookies come along into that
    /// window's private profile, never a normal one).
    pub private: bool,
    /// The cookies of the sites the tab visited: the receiving window has a Chromium profile
    /// of its own, so the logins travel with the tab.
    pub cookies: Vec<CookieData>,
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
            "private": self.private,
            "cookies": self.cookies.iter().map(cookie_json).collect::<Vec<_>>(),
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
            private: v.get("private").and_then(Value::as_bool).unwrap_or(false),
            cookies: v
                .get("cookies")
                .and_then(Value::as_array)
                .map(|list| list.iter().filter_map(cookie_from_json).collect())
                .unwrap_or_default(),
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

pub(crate) fn cookie_json(c: &CookieData) -> Value {
    json!({
        "n": c.name, "v": c.value, "d": c.domain, "p": c.path,
        "s": c.secure, "h": c.http_only, "ss": c.same_site, "e": c.expires,
    })
}

pub(crate) fn cookie_from_json(v: &Value) -> Option<CookieData> {
    Some(CookieData {
        name: v.get("n")?.as_str()?.to_owned(),
        value: v.get("v")?.as_str()?.to_owned(),
        domain: v.get("d")?.as_str()?.to_owned(),
        path: v.get("p").and_then(Value::as_str).unwrap_or("/").to_owned(),
        secure: v.get("s").and_then(Value::as_bool).unwrap_or(false),
        http_only: v.get("h").and_then(Value::as_bool).unwrap_or(false),
        same_site: v.get("ss").and_then(Value::as_i64).and_then(|n| i32::try_from(n).ok()).unwrap_or(0),
        expires: v.get("e").and_then(Value::as_i64),
    })
}

/// The cookies that belong to the tab: those a page of one of `urls` can see (the cookie's
/// domain is the page's host or a parent of it), at most `max` of them.
pub fn relevant_cookies(all: Vec<CookieData>, urls: &[&str], max: usize) -> Vec<CookieData> {
    let hosts: Vec<String> = urls.iter().filter_map(|u| host_of(u)).collect();
    all.into_iter()
        .filter(|c| {
            let domain = c.domain.trim_start_matches('.').to_ascii_lowercase();
            !domain.is_empty() && hosts.iter().any(|h| h == &domain || h.ends_with(&format!(".{domain}")))
        })
        .take(max)
        .collect()
}

fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?.split(':').next()?;
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

/// What a window does with a tab record dropped on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The tab came from this very window (dragged out and back in): it is only reordered,
    /// and no window is created or closed.
    Reorder,
    /// Another window's tab joins this one.
    Adopt,
    /// Not for this window: the source keeps the tab.
    Refuse(Refusal),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    OtherAccount,
    /// Private tabs and normal tabs never mix: a private tab does not go into the normal
    /// tabs, nor a normal one among private ones.
    OtherKind,
}

/// The window's side of a hand-off.
#[derive(Clone, Copy, Debug)]
pub struct Window<'a> {
    pub account: &'a str,
    pub pid: u32,
    /// Private tabs are the shown group.
    pub private_shown: bool,
}

/// Decides what the window does with `record`.
pub fn admit(record: &Record, window: &Window) -> Verdict {
    if record.account != window.account {
        Verdict::Refuse(Refusal::OtherAccount)
    } else if record.pid == window.pid {
        Verdict::Reorder
    } else if record.private != window.private_shown {
        Verdict::Refuse(Refusal::OtherKind)
    } else {
        Verdict::Adopt
    }
}

/// Whether the window closes once its shown tab `view_count` is handed away: a window holds
/// nothing else when the other group is empty or it is a private window (whose only job is its
/// private tabs).
pub fn closes_with_last_tab(shown_tabs: usize, other_group_tabs: usize, private_window: bool) -> bool {
    shown_tabs == 1 && (other_group_tabs == 0 || private_window)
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

fn ready_path(record: &Path) -> PathBuf {
    record.with_extension(READY_EXTENSION)
}

/// The source says the record is complete (history, scroll position and cookies are in, or the
/// wait for them ran out): a window started for the tab may adopt it now.
pub fn mark_ready(record: &Path) -> io::Result<()> {
    write_atomic(&ready_path(record), "ready")
}

pub fn is_ready(record: &Path) -> bool {
    ready_path(record).exists()
}

/// What the source tells a window it started *before* the tab left the strip (the window
/// boots while the tab is still being dragged), by a marker file beside the record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Marker {
    /// The tab is off the strip: take it now (hidden).
    Adopt,
    /// Show the window (and, where the display server allows, let it follow the pointer).
    /// The file holds the time (ms since the epoch), for the latency log.
    Go,
}

impl Marker {
    fn extension(self) -> &'static str {
        match self {
            Self::Adopt => "adopt",
            Self::Go => "go",
        }
    }
}

pub fn set_marker(record: &Path, marker: Marker) -> io::Result<()> {
    let ms = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    write_atomic(&record.with_extension(marker.extension()), &ms.to_string())
}

/// When (ms since the epoch) the source set `marker`.
pub fn marker_time(record: &Path, marker: Marker) -> Option<u128> {
    std::fs::read_to_string(record.with_extension(marker.extension())).ok()?.trim().parse().ok()
}

/// The process that wrote the record at `path` (its name is `tab-PID-VIEW-MS.axiontab`).
pub fn source_pid(path: &Path) -> Option<u32> {
    path.file_name()?.to_str()?.strip_prefix("tab-")?.split('-').next()?.parse().ok()
}

pub fn has_marker(record: &Path, marker: Marker) -> bool {
    record.with_extension(marker.extension()).exists()
}

/// Whether the source has what it asked for: the back/forward list (when it reads one), the
/// scroll position and the cookies (when they travel), or `now` is past the end of the wait.
pub fn state_complete(
    history_read: bool,
    scroll_read: bool,
    cookies_read: bool,
    now: Instant,
    deadline: Instant,
) -> bool {
    (history_read && scroll_read && cookies_read) || now >= deadline
}

/// Waits (blocking, `every` apart) until the record is marked ready, at most `max`. A window
/// that was started for a tab calls this before it takes it: its process start took longer
/// than the state's wait in nearly all cases, so it rarely sleeps at all.
pub fn wait_ready(record: &Path, max: Duration, every: Duration) -> bool {
    let end = Instant::now() + max;
    loop {
        if is_ready(record) {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(every);
    }
}

/// A new window made for a tab stays unseen until the tab has its first picture (or `timeout`
/// has passed): it opens showing the tab, as if the tab itself had become the window, and the
/// answer that closes the source's tab is given at that moment.
#[derive(Clone, Copy, Debug)]
pub struct Reveal {
    pub since: Instant,
    pub timeout: Duration,
    /// The window's own chrome settles (its first frames lay out the toolbar and its springs)
    /// before it shows.
    pub settle: Duration,
    /// Shows without waiting for the tab's picture (a window that follows the pointer is there
    /// at once; the page fills in).
    pub eager: bool,
}

impl Reveal {
    pub fn new(since: Instant, timeout: Duration, settle: Duration) -> Self {
        Self { since, timeout, settle, eager: false }
    }

    /// A window that shows as soon as the chrome has settled, picture or not.
    pub fn eager(since: Instant, timeout: Duration, settle: Duration) -> Self {
        Self { since, timeout, settle, eager: true }
    }

    /// Whether the window shows now: the chrome has settled and the tab has a picture and is
    /// not loading its first page any more, or the timeout ran out.
    pub fn due(&self, now: Instant, has_picture: bool, loading: bool) -> bool {
        let age = now.duration_since(self.since);
        ((self.eager || (has_picture && !loading)) && age >= self.settle) || age >= self.timeout
    }

    pub fn deadline(&self) -> Instant {
        self.since + self.timeout
    }
}

/// Removes the record and its answer.
pub fn remove(record: &Path) {
    let _ = std::fs::remove_file(record);
    let _ = std::fs::remove_file(ack_path(record));
    let _ = std::fs::remove_file(ready_path(record));
    for marker in [Marker::Adopt, Marker::Go] {
        let _ = std::fs::remove_file(record.with_extension(marker.extension()));
    }
}

/// Takes the cookies out of the record file: the receiver has them, and they (private tabs'
/// too) should not stay on disk until the source cleans up.
pub fn strip_cookies(path: &Path) {
    if let Some(mut record) = read_record(path)
        && !record.cookies.is_empty()
    {
        record.cookies.clear();
        let _ = write_record(path, &record);
    }
}

/// A drag's hand-off, from the source's side: waits for the receiver's answer. The record
/// (and the answer) is deleted when this is dropped: the answer came, the wait ran out, the
/// drag failed or the window quit.
#[derive(Debug)]
pub struct Outgoing {
    pub path: PathBuf,
    /// Set once the drag ended: the answer is awaited until then + the wait.
    deadline: Option<Instant>,
}

impl Drop for Outgoing {
    fn drop(&mut self) {
        remove(&self.path);
    }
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
            private: false,
            cookies: vec![CookieData {
                name: "sid".into(),
                value: "x y".into(),
                domain: ".c.test".into(),
                path: "/".into(),
                secure: true,
                http_only: true,
                same_site: 2,
                expires: Some(1_900_000_000),
            }],
        }
    }

    fn window(private_shown: bool) -> Window<'static> {
        Window { account: "default", pid: 1, private_shown }
    }

    #[test]
    fn a_tab_dropped_back_on_its_own_window_only_reorders() {
        let r = record();
        let mine = Window { pid: r.pid, ..window(false) };
        assert_eq!(admit(&r, &mine), Verdict::Reorder);
        assert_eq!(admit(&r, &window(false)), Verdict::Adopt);
    }

    #[test]
    fn private_and_normal_tabs_never_mix() {
        let mut r = record();
        assert_eq!(admit(&r, &window(true)), Verdict::Refuse(Refusal::OtherKind));
        r.private = true;
        assert_eq!(admit(&r, &window(false)), Verdict::Refuse(Refusal::OtherKind));
        assert_eq!(admit(&r, &window(true)), Verdict::Adopt);
        r.account = "other".into();
        assert_eq!(admit(&r, &window(true)), Verdict::Refuse(Refusal::OtherAccount));
    }

    #[test]
    fn an_emptied_window_closes_but_not_the_source_that_has_more() {
        assert!(closes_with_last_tab(1, 0, false));
        assert!(!closes_with_last_tab(1, 2, false));
        assert!(!closes_with_last_tab(2, 0, false));
        // A private window ignores its (unused) normal group.
        assert!(closes_with_last_tab(1, 1, true));
    }

    #[test]
    fn only_the_visited_sites_cookies_travel() {
        let c = |d: &str| CookieData { name: "a".into(), domain: d.into(), ..Default::default() };
        let all = vec![c(".example.com"), c("www.example.com"), c("other.org"), c("ample.com"), c("")];
        let kept = relevant_cookies(all, &["https://www.example.com/a?b", "about:blank"], 10);
        let domains: Vec<_> = kept.iter().map(|c| c.domain.as_str()).collect();
        assert_eq!(domains, [".example.com", "www.example.com"]);
        let many = vec![c("a.test"); 5];
        assert_eq!(relevant_cookies(many, &["http://a.test:8080/"], 2).len(), 2);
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
    fn cookies_leave_the_disk_when_the_receiver_has_them_and_the_record_when_the_source_is_done() {
        let dir = scratch("cookies");
        prepare(&dir).expect("dir");
        let path = new_path(&dir, 1, 3, SystemTime::now());
        let mut private = record();
        private.private = true;
        write_record(&path, &private).expect("write");
        assert!(!read_record(&path).expect("read").cookies.is_empty());
        // The receiver took them: the rest of the record is still there for the source.
        strip_cookies(&path);
        let left = read_record(&path).expect("still a record");
        assert!(left.cookies.is_empty());
        assert_eq!(left.url, private.url);
        assert!(!std::fs::read_to_string(&path).expect("text").contains("sid"));
        // The source going away (answer, timeout, failure or quit) drops its Outgoing.
        write_ack(&path, Ack::Adopted).expect("ack");
        drop(Outgoing::new(path.clone()));
        assert_eq!(read_record(&path), None);
        assert_eq!(read_ack(&path), None);
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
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
    fn a_new_window_waits_for_the_ready_mark_and_the_source_marks_when_it_has_the_state() {
        let dir = std::env::temp_dir().join(format!("axion-ready-{}", std::process::id()));
        prepare(&dir).expect("dir");
        let path = new_path(&dir, 1, 2, SystemTime::now());
        write_record(&path, &record()).expect("record");
        assert!(!is_ready(&path));
        assert!(!wait_ready(&path, Duration::from_millis(30), Duration::from_millis(5)), "not marked");
        mark_ready(&path).expect("mark");
        assert!(wait_ready(&path, Duration::from_millis(30), Duration::from_millis(5)));
        // Removing the record takes the mark and the answer with it.
        write_ack(&path, Ack::Adopted).expect("ack");
        remove(&path);
        assert!(!is_ready(&path) && read_ack(&path).is_none() && !path.exists());
        let _ = std::fs::remove_dir_all(&dir);
        // The state is complete when all of it arrived, or the wait ran out.
        let now = Instant::now();
        let later = now + Duration::from_millis(600);
        assert!(!state_complete(true, false, true, now, later), "the scroll position is missing");
        assert!(state_complete(true, true, true, now, later));
        assert!(state_complete(false, false, false, later, later), "the wait ran out");
    }

    #[test]
    fn a_new_window_shows_with_the_picture_of_its_tab_or_at_the_timeout() {
        let t0 = Instant::now();
        let reveal = Reveal::new(t0, Duration::from_millis(5000), Duration::from_millis(150));
        assert!(!reveal.due(t0, false, true), "nothing yet: no blank window");
        assert!(!reveal.due(t0 + Duration::from_millis(200), true, true), "still loading its first page");
        assert!(!reveal.due(t0 + Duration::from_millis(200), false, false), "loaded but no picture yet");
        assert!(!reveal.due(t0 + Duration::from_millis(100), true, false), "the chrome has not settled");
        assert!(reveal.due(t0 + Duration::from_millis(200), true, false), "picture there: show");
        assert!(reveal.due(reveal.deadline(), false, true), "the timeout shows it anyway");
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

    #[test]
    fn markers_steer_a_window_that_was_started_early() {
        let dir = scratch("markers");
        prepare(&dir).expect("dir");
        let record = dir.join("tab-4242-7-1000.axiontab");
        assert_eq!(source_pid(&record), Some(4242));
        assert_eq!(source_pid(Path::new("/x/other.axiontab")), None);
        assert!(!has_marker(&record, Marker::Adopt) && !has_marker(&record, Marker::Go));
        set_marker(&record, Marker::Adopt).expect("adopt");
        assert!(has_marker(&record, Marker::Adopt) && !has_marker(&record, Marker::Go));
        set_marker(&record, Marker::Go).expect("go");
        let at = marker_time(&record, Marker::Go).expect("a time");
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        assert!(now >= at && now - at < 5000, "the go carries its time");
        std::fs::write(&record, "{}").expect("record");
        remove(&record);
        assert!(!has_marker(&record, Marker::Adopt) && !has_marker(&record, Marker::Go), "removed with it");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_eager_window_shows_without_a_picture_once_its_chrome_settled() {
        let t0 = Instant::now();
        let (timeout, settle) = (Duration::from_millis(5000), Duration::from_millis(30));
        let eager = Reveal::eager(t0, timeout, settle);
        assert!(!eager.due(t0, false, true), "its chrome settles first");
        assert!(eager.due(t0 + settle, false, true), "then it shows: the page fills in behind it");
        let plain = Reveal::new(t0, timeout, settle);
        assert!(!plain.due(t0 + settle, false, true), "the usual window waits for the picture");
    }
}

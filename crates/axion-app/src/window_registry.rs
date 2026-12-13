//! Where the account's windows are, so a tab dragged out of one can be dropped into another.
//!
//! Every window is a process of its own and none knows the others' geometry. Each window
//! publishes where its client area and its tab zones are (screen px, window pt) as a small file
//! `windows/<pid>.win` next to the hand-off records of the account (the account's profile
//! directory: windows of other accounts never see each other, and a window whose process is gone
//! is ignored). The window that drags a tab (the torn-off tab's own window, see
//! `crate::tabtear`) asks [`drop_target`] which window's tab zone is under the pointer, tells
//! that window over its socket ([`Msg::Hover`]: it opens a gap and shows the tab's pill there),
//! and when the button goes up offers it the tab's hand-off record ([`Msg::Adopt`]). The
//! receiver answers in the record's `.ack` file as it does for every hand-off (`crate::handoff`),
//! and the source closes its tab only when that answer says the tab was adopted.
//!
//! Private windows publish themselves like any other but only ever meet private windows, and the
//! other way round ([`drop_target`] and the receiver's `handoff::admit` both check it).
//!
//! The pointer's place on the screen needs the display server to tell (X11, XWayland, see
//! `crate::platform::pointer`); native Wayland has no such thing, so a drag there stays inside
//! its own window (the registry is never asked).

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// A rectangle in the window's logical px.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Zone {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Zone {
    pub fn contains(&self, p: (f32, f32)) -> bool {
        p.0 >= self.x && p.0 < self.x + self.w && p.1 >= self.y && p.1 < self.y + self.h
    }
}

/// One window as it publishes itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Geometry {
    pub pid: u32,
    pub account: String,
    pub private: bool,
    /// The window listens on the instance (hub) socket, not on a window socket of its own.
    pub hub: bool,
    /// The window's client area on the screen (physical px).
    pub origin: (i32, i32),
    pub size: (u32, u32),
    pub scale: f32,
    /// Where dropping a tab inserts it (the tab strip, the tab bar's band or the sidebar), in
    /// window pt.
    pub zones: Vec<Zone>,
    /// When the window was last focused (ms since the epoch): the stacking hint (the window
    /// the user used last is taken to be on top).
    pub focused_at: u64,
    /// The window shows and can take a tab (not minimized, not a window that is itself being
    /// dragged).
    pub open: bool,
}

impl Geometry {
    pub fn encode(&self) -> String {
        json!({
            "pid": self.pid,
            "account": self.account,
            "private": self.private,
            "hub": self.hub,
            "x": self.origin.0,
            "y": self.origin.1,
            "w": self.size.0,
            "h": self.size.1,
            "scale": self.scale,
            "zones": self.zones.iter().map(|z| json!([z.x, z.y, z.w, z.h])).collect::<Vec<_>>(),
            "focused_at": self.focused_at,
            "open": self.open,
        })
        .to_string()
    }

    pub fn decode(text: &str) -> Option<Self> {
        let v: Value = serde_json::from_str(text).ok()?;
        let int = |k: &str| v.get(k).and_then(Value::as_i64);
        let flag = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
        let zones = v
            .get("zones")?
            .as_array()?
            .iter()
            .filter_map(|z| {
                let n = |i: usize| z.get(i).and_then(Value::as_f64).map(|f| f as f32);
                Some(Zone { x: n(0)?, y: n(1)?, w: n(2)?, h: n(3)? })
            })
            .collect();
        Some(Self {
            pid: u32::try_from(int("pid")?).ok()?,
            account: v.get("account")?.as_str()?.to_owned(),
            private: flag("private"),
            hub: flag("hub"),
            origin: (i32::try_from(int("x")?).ok()?, i32::try_from(int("y")?).ok()?),
            size: (u32::try_from(int("w")?).ok()?, u32::try_from(int("h")?).ok()?),
            scale: v.get("scale")?.as_f64()? as f32,
            zones,
            focused_at: v.get("focused_at").and_then(Value::as_u64).unwrap_or(0),
            open: flag("open"),
        })
    }

    /// Whether the screen point `p` (physical px) is inside the window.
    pub fn contains(&self, p: (i32, i32)) -> bool {
        p.0 >= self.origin.0
            && p.1 >= self.origin.1
            && i64::from(p.0) < i64::from(self.origin.0) + i64::from(self.size.0)
            && i64::from(p.1) < i64::from(self.origin.1) + i64::from(self.size.1)
    }

    /// The screen point `p` (physical px) in the window's pt.
    pub fn to_window(&self, p: (i32, i32)) -> (f32, f32) {
        let s = if self.scale > 0.0 { self.scale } else { 1.0 };
        ((p.0 - self.origin.0) as f32 / s, (p.1 - self.origin.1) as f32 / s)
    }
}

/// The window the dragged tab is over.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub pid: u32,
    pub hub: bool,
    /// The pointer in that window's pt.
    pub at: (f32, f32),
}

/// The asking window.
#[derive(Clone, Copy, Debug)]
pub struct Me<'a> {
    pub pid: u32,
    pub account: &'a str,
    pub private: bool,
}

/// Which window's tab zone is under the screen point `p` (physical px): the topmost window
/// under it (by `focused_at`) when it is another window of this account of the same kind
/// (normal or private), is open and has a zone there. A window above another one that is not
/// accepting hides it: the pointer is over *that* window.
pub fn drop_target(windows: &[Geometry], p: (i32, i32), me: &Me) -> Option<Hit> {
    let top = windows
        .iter()
        .filter(|w| w.pid != me.pid && w.open && w.contains(p))
        .max_by_key(|w| (w.focused_at, w.pid))?;
    if top.account != me.account || top.private != me.private {
        return None;
    }
    let at = top.to_window(p);
    top.zones.iter().any(|z| z.contains(at)).then_some(Hit { pid: top.pid, hub: top.hub, at })
}

/// The slot (how many tabs lie before it) a tab dropped with its centre at window `x` takes in
/// a strip whose tabs start at `start` and are `widths` wide each (pt): after every tab whose
/// centre is left of `x`.
pub fn slot_at(x: f32, start: f32, widths: &[f32]) -> usize {
    let mut edge = start;
    let mut slot = 0;
    for w in widths {
        if edge + w / 2.0 < x {
            slot += 1;
        }
        edge += w;
    }
    slot
}

// ---- files ----

const DIR_NAME: &str = "windows";
const EXTENSION: &str = "win";

pub fn dir(profile: &Path) -> PathBuf {
    profile.join(DIR_NAME)
}

fn path_of(dir: &Path, pid: u32) -> PathBuf {
    dir.join(format!("{pid}.{EXTENSION}"))
}

/// Publishes `g` (atomically: a reader sees the old file or the new one, never half).
pub fn publish(dir: &Path, g: &Geometry) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = path_of(dir, g.pid);
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, g.encode())?;
    std::fs::rename(&tmp, path)
}

/// Takes the window out of the registry (it closes).
pub fn withdraw(dir: &Path, pid: u32) {
    let _ = std::fs::remove_file(path_of(dir, pid));
}

/// Every published window whose process still runs (`alive`); files of dead processes are
/// removed.
pub fn read_all(dir: &Path, alive: impl Fn(u32) -> bool) -> Vec<Geometry> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some(EXTENSION) {
            continue;
        }
        let Some(g) = std::fs::read_to_string(&path).ok().and_then(|t| Geometry::decode(&t)) else {
            continue;
        };
        if alive(g.pid) {
            out.push(g);
        } else {
            let _ = std::fs::remove_file(&path);
        }
    }
    out.sort_by_key(|g| g.pid);
    out
}

/// Publishes only when something changed and not more often than `every`.
#[derive(Debug)]
pub struct Publisher {
    last: Option<Geometry>,
    at: Option<Instant>,
    every: Duration,
}

impl Publisher {
    pub fn new(every: Duration) -> Self {
        Self { last: None, at: None, every }
    }

    pub fn set_interval(&mut self, every: Duration) {
        self.every = every;
    }

    /// Whether `g` is what was published last.
    pub fn same(&self, g: &Geometry) -> bool {
        self.last.as_ref() == Some(g)
    }

    /// Whether `g` is to be published now (and notes that it was).
    pub fn due(&mut self, g: &Geometry, now: Instant) -> bool {
        if self.last.as_ref() == Some(g) {
            return false;
        }
        if self.at.is_some_and(|at| now.duration_since(at) < self.every) {
            return false;
        }
        self.last = Some(g.clone());
        self.at = Some(now);
        true
    }

    /// When `due` can say yes again (for the wake-up).
    pub fn next(&self) -> Option<Instant> {
        self.at.map(|at| at + self.every)
    }
}

// ---- messages between windows ----

/// What the dragging window says to the window under the pointer (one line of JSON).
#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    /// A tab is over your zone at `at` (your pt); `title` is the pill's text.
    Hover { from: u32, at: (f32, f32), title: String },
    /// It left (or the drag was cancelled).
    HoverEnd { from: u32 },
    /// It was let go at `at`: here is its hand-off record, adopt it and answer in the
    /// record's `.ack`.
    Adopt { from: u32, at: (f32, f32), record: String },
}

impl Msg {
    pub fn encode(&self) -> String {
        match self {
            Self::Hover { from, at, title } => {
                json!({"kind": "hover", "from": from, "x": at.0, "y": at.1, "title": title})
            }
            Self::HoverEnd { from } => json!({"kind": "end", "from": from}),
            Self::Adopt { from, at, record } => {
                json!({"kind": "adopt", "from": from, "x": at.0, "y": at.1, "record": record})
            }
        }
        .to_string()
    }

    pub fn decode(text: &str) -> Option<Self> {
        let v: Value = serde_json::from_str(text).ok()?;
        let from = u32::try_from(v.get("from")?.as_u64()?).ok()?;
        let at = || Some((v.get("x")?.as_f64()? as f32, v.get("y")?.as_f64()? as f32));
        let text = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
        match v.get("kind")?.as_str()? {
            "hover" => Some(Self::Hover { from, at: at()?, title: text("title").unwrap_or_default() }),
            "end" => Some(Self::HoverEnd { from }),
            "adopt" => Some(Self::Adopt { from, at: at()?, record: text("record")? }),
            _ => None,
        }
    }
}

// ---- the dragging window's side ----

/// What the dragging window does.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Tell `hit`'s window where the tab is.
    Hover(Hit),
    /// Tell window `pid` the tab left.
    HoverEnd(u32),
    /// Offer the tab (its record) to `hit`'s window.
    Offer(Hit),
    /// The window adopted the tab: close it here.
    CloseSource,
    /// Nobody took it (refused, no answer, cancelled): the tab stays where it is.
    KeepSource,
}

#[derive(Clone, Debug, PartialEq)]
enum State {
    Idle,
    /// Over `hit`'s zone; the last [`Action::Hover`] went out at `sent`.
    Hovering {
        hit: Hit,
        sent: Instant,
    },
    /// Let go over `hit`'s zone: the record is not ready yet (its history and cookies are still
    /// being read).
    Waiting {
        hit: Hit,
        since: Instant,
    },
    /// The record was offered; the answer is awaited until `deadline`.
    Offered {
        deadline: Instant,
    },
}

/// The protocol of one tab dragged over other windows, from the dragging window's side.
#[derive(Debug)]
pub struct Merge {
    state: State,
    /// Hover messages go out at most this often to the same window while the pointer moves.
    hover_every: Duration,
    /// A pointer that rests is told again this often (the receiver closes the gap of a
    /// dragger that falls silent).
    keepalive: Duration,
    /// A record that is not ready this long after the release is offered anyway (it carries
    /// what it has).
    ready_wait: Duration,
    /// The answer to an offer is awaited this long.
    answer_wait: Duration,
}

impl Merge {
    pub fn new(
        hover_every: Duration,
        keepalive: Duration,
        ready_wait: Duration,
        answer_wait: Duration,
    ) -> Self {
        Self { state: State::Idle, hover_every, keepalive, ready_wait, answer_wait }
    }

    /// The window the tab hovers over, if any.
    pub fn hovering(&self) -> Option<u32> {
        match &self.state {
            State::Hovering { hit, .. } => Some(hit.pid),
            _ => None,
        }
    }

    /// Whether a tab is let go or offered and nothing says yet what became of it.
    pub fn in_flight(&self) -> bool {
        matches!(self.state, State::Waiting { .. } | State::Offered { .. })
    }

    /// The pointer moved (`over`: the window zone under it, if any).
    pub fn pointer(&mut self, over: Option<Hit>, now: Instant) -> Vec<Action> {
        let previous = match &self.state {
            State::Idle => None,
            State::Hovering { hit, sent } => Some((hit.clone(), *sent)),
            _ => return Vec::new(),
        };
        let mut out = Vec::new();
        match (previous, over) {
            (None, None) => {}
            (None, Some(hit)) => {
                out.push(Action::Hover(hit.clone()));
                self.state = State::Hovering { hit, sent: now };
            }
            (Some((old, _)), None) => {
                out.push(Action::HoverEnd(old.pid));
                self.state = State::Idle;
            }
            (Some((old, sent)), Some(hit)) => {
                if old.pid != hit.pid {
                    out.push(Action::HoverEnd(old.pid));
                    out.push(Action::Hover(hit.clone()));
                    self.state = State::Hovering { hit, sent: now };
                } else if hit.at != old.at && now.duration_since(sent) >= self.hover_every {
                    out.push(Action::Hover(hit.clone()));
                    self.state = State::Hovering { hit, sent: now };
                } else if hit.at != old.at {
                    // Not sent yet; the newest place is the one to send next.
                    self.state = State::Hovering { hit, sent };
                } else if now.duration_since(sent) >= self.keepalive {
                    out.push(Action::Hover(hit.clone()));
                    self.state = State::Hovering { hit, sent: now };
                }
            }
        }
        out
    }

    /// The button went up. `ready`: the tab's record is complete.
    pub fn released(&mut self, ready: bool, now: Instant) -> Vec<Action> {
        let State::Hovering { hit, .. } = std::mem::replace(&mut self.state, State::Idle) else {
            return Vec::new();
        };
        if ready {
            self.state = State::Offered { deadline: now + self.answer_wait };
            vec![Action::Offer(hit)]
        } else {
            self.state = State::Waiting { hit, since: now };
            Vec::new()
        }
    }

    /// The record is complete (or the wait for it ran out): offers it; an offer nobody
    /// answered in time keeps the tab.
    pub fn poll(&mut self, ready: bool, now: Instant) -> Vec<Action> {
        match &self.state {
            State::Waiting { hit, since } if ready || now.duration_since(*since) >= self.ready_wait => {
                let hit = hit.clone();
                self.state = State::Offered { deadline: now + self.answer_wait };
                vec![Action::Offer(hit)]
            }
            State::Offered { deadline } if now >= *deadline => {
                self.state = State::Idle;
                vec![Action::KeepSource]
            }
            _ => Vec::new(),
        }
    }

    /// The receiver answered (`adopted`: it took the tab). Only an answer to an offer counts.
    pub fn answered(&mut self, adopted: bool) -> Vec<Action> {
        if !matches!(self.state, State::Offered { .. }) {
            return Vec::new();
        }
        self.state = State::Idle;
        vec![if adopted { Action::CloseSource } else { Action::KeepSource }]
    }

    /// Escape, or the dragged tab went away. A tab that was let go stays offered (the receiver
    /// may have it already): only its answer, or the wait running out, decides.
    pub fn cancelled(&mut self) -> Vec<Action> {
        match std::mem::replace(&mut self.state, State::Idle) {
            State::Hovering { hit, .. } => vec![Action::HoverEnd(hit.pid), Action::KeepSource],
            held @ (State::Waiting { .. } | State::Offered { .. }) => {
                self.state = held;
                Vec::new()
            }
            State::Idle => Vec::new(),
        }
    }

    /// When to look again (for the wake-up).
    pub fn next_check(&self, now: Instant) -> Option<Instant> {
        match &self.state {
            State::Idle => None,
            State::Hovering { sent, .. } => Some((*sent + self.keepalive).max(now)),
            State::Waiting { since, .. } => {
                Some((now + Duration::from_millis(20)).min(*since + self.ready_wait))
            }
            State::Offered { deadline } => Some((now + Duration::from_millis(50)).min(*deadline)),
        }
    }
}

// ---- the receiving window's side ----

/// A tab hovering over this window's zone.
#[derive(Clone, Debug, PartialEq)]
pub struct Incoming {
    pub from: u32,
    pub at: (f32, f32),
    pub title: String,
    pub seen: Instant,
}

impl Incoming {
    /// A dragger that crashed or lost the window stops saying where it is: the gap closes
    /// after `timeout`.
    pub fn expired(&self, now: Instant, timeout: Duration) -> bool {
        now.duration_since(self.seen) >= timeout
    }
}

/// What the receiving window does with a message.
#[derive(Clone, Debug, PartialEq)]
pub enum Reaction {
    ShowGap(Incoming),
    HideGap,
    /// Adopt the record at `at` (the gap is gone).
    Adopt {
        record: PathBuf,
        at: (f32, f32),
    },
}

/// What `msg` makes of the gap shown now (`current`): a hover of another dragger replaces it,
/// an end of one that is not shown is ignored.
pub fn receive(current: Option<&Incoming>, msg: Msg, now: Instant) -> Option<Reaction> {
    match msg {
        Msg::Hover { from, at, title } => Some(Reaction::ShowGap(Incoming { from, at, title, seen: now })),
        Msg::HoverEnd { from } => current.filter(|c| c.from == from).map(|_| Reaction::HideGap),
        Msg::Adopt { record, at, .. } => Some(Reaction::Adopt { record: PathBuf::from(record), at }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(pid: u32, x: i32, y: i32, scale: f32) -> Geometry {
        Geometry {
            pid,
            account: "a".into(),
            origin: (x, y),
            size: (1000, 800),
            scale,
            zones: vec![Zone { x: 0.0, y: 40.0, w: 500.0, h: 30.0 }],
            open: true,
            ..Geometry::default()
        }
    }

    fn me(pid: u32) -> Me<'static> {
        Me { pid, account: "a", private: false }
    }

    #[test]
    fn geometry_and_messages_round_trip() {
        let mut g = win(7, -300, 20, 1.5);
        g.private = true;
        g.hub = true;
        g.focused_at = 123_456;
        assert_eq!(Geometry::decode(&g.encode()), Some(g));
        for msg in [
            Msg::Hover { from: 3, at: (12.5, 48.0), title: "A \"title\"\nwith a break".into() },
            Msg::HoverEnd { from: 3 },
            Msg::Adopt { from: 3, at: (200.0, 50.0), record: "/tmp/x/tab-3-1-5.axiontab".into() },
        ] {
            let line = msg.encode();
            assert!(!line.contains('\n'), "one line");
            assert_eq!(Msg::decode(&line), Some(msg));
        }
        assert_eq!(Msg::decode("{\"kind\":\"nope\",\"from\":1}"), None);
        assert_eq!(Msg::decode("garbage"), None);
        assert_eq!(Geometry::decode("{}"), None);
    }

    #[test]
    fn the_strip_under_the_pointer_is_found_with_the_windows_scale() {
        // Window B at (1000, 100) scaled 2: its strip is pt y 40..70, x 0..500: px 1000..2000
        // by 180..240.
        let windows = [win(1, 0, 0, 1.0), win(2, 1000, 100, 2.0)];
        let hit = drop_target(&windows, (1400, 200), &me(1)).expect("over B's strip");
        assert_eq!(hit.pid, 2);
        assert_eq!(hit.at, (200.0, 50.0));
        assert!(drop_target(&windows, (1400, 150), &me(1)).is_none(), "above the strip");
        assert!(drop_target(&windows, (1400, 241), &me(1)).is_none(), "below it");
        assert!(drop_target(&windows, (2001, 200), &me(1)).is_none(), "right of the zone");
        assert!(drop_target(&windows, (999, 200), &me(1)).is_none(), "left of B");
        // The asking window is never its own target.
        assert!(drop_target(&windows, (400, 50), &me(1)).is_none());
        assert_eq!(drop_target(&windows, (400, 50), &me(2)).map(|h| h.pid), Some(1));
    }

    #[test]
    fn the_window_on_top_hides_the_ones_below() {
        let mut under = win(2, 0, 0, 1.0);
        under.focused_at = 10;
        let mut over = win(3, 100, 0, 1.0);
        over.focused_at = 20;
        over.zones.clear();
        // The pointer is over both; 3 is on top and has no zone there: no target at all.
        assert!(drop_target(&[under.clone(), over.clone()], (150, 50), &me(1)).is_none());
        over.focused_at = 5;
        assert_eq!(drop_target(&[under, over], (150, 50), &me(1)).map(|h| h.pid), Some(2));
    }

    #[test]
    fn private_and_other_account_windows_never_exchange() {
        let mut private = win(2, 0, 0, 1.0);
        private.private = true;
        assert!(drop_target(&[private.clone()], (10, 50), &me(1)).is_none(), "normal tab, private window");
        let private_me = Me { private: true, ..me(1) };
        assert_eq!(drop_target(&[private], (10, 50), &private_me).map(|h| h.pid), Some(2));
        assert!(drop_target(&[win(2, 0, 0, 1.0)], (10, 50), &private_me).is_none(), "private tab, normal");
        let mut other = win(2, 0, 0, 1.0);
        other.account = "b".into();
        assert!(drop_target(&[other], (10, 50), &me(1)).is_none(), "another account");
        let mut minimized = win(2, 0, 0, 1.0);
        minimized.open = false;
        assert!(drop_target(&[minimized], (10, 50), &me(1)).is_none());
    }

    #[test]
    fn slots_follow_the_tab_centres() {
        let widths = [100.0, 100.0, 100.0];
        // Tabs at 10..110, 110..210, 210..310: centres 60, 160, 260.
        assert_eq!(slot_at(0.0, 10.0, &widths), 0);
        assert_eq!(slot_at(59.0, 10.0, &widths), 0);
        assert_eq!(slot_at(61.0, 10.0, &widths), 1);
        assert_eq!(slot_at(200.0, 10.0, &widths), 2);
        assert_eq!(slot_at(900.0, 10.0, &widths), 3);
        assert_eq!(slot_at(50.0, 10.0, &[]), 0);
        // A narrow pinned tab first.
        assert_eq!(slot_at(40.0, 0.0, &[30.0, 100.0]), 1);
    }

    #[test]
    fn files_are_published_read_and_withdrawn() {
        let dir = std::env::temp_dir().join(format!("axion-winreg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (a, b) = (win(1, 0, 0, 1.0), win(2, 50, 0, 1.0));
        publish(&dir, &a).unwrap();
        publish(&dir, &b).unwrap();
        assert_eq!(read_all(&dir, |_| true), vec![a.clone(), b]);
        // Process 2 is gone: its file goes.
        assert_eq!(read_all(&dir, |pid| pid == 1), vec![a.clone()]);
        assert_eq!(read_all(&dir, |_| true), vec![a]);
        assert_eq!(drop_target(&read_all(&dir, |_| true), (10, 50), &me(2)).map(|h| h.pid), Some(1));
        withdraw(&dir, 1);
        assert!(read_all(&dir, |_| true).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn publishing_is_rate_limited_and_only_on_change() {
        let t0 = Instant::now();
        let mut p = Publisher::new(Duration::from_millis(100));
        let mut g = win(1, 0, 0, 1.0);
        assert!(p.due(&g, t0), "the first one goes out");
        assert!(!p.due(&g, t0 + Duration::from_secs(5)), "unchanged: nothing");
        g.origin.0 = 10;
        assert!(!p.due(&g, t0 + Duration::from_millis(50)), "changed, but too soon");
        assert!(p.due(&g, t0 + Duration::from_millis(100)));
        assert_eq!(p.next(), Some(t0 + Duration::from_millis(200)));
    }

    fn merge() -> Merge {
        Merge::new(
            Duration::from_millis(40),
            Duration::from_millis(250),
            Duration::from_millis(500),
            Duration::from_millis(1000),
        )
    }

    fn hit(pid: u32, x: f32) -> Hit {
        Hit { pid, hub: false, at: (x, 50.0) }
    }

    #[test]
    fn hovering_tells_the_window_where_the_tab_is_but_not_too_often() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let mut m = merge();
        assert!(m.pointer(None, t0).is_empty());
        assert_eq!(m.pointer(Some(hit(2, 10.0)), t0), [Action::Hover(hit(2, 10.0))]);
        assert_eq!(m.hovering(), Some(2));
        assert!(m.pointer(Some(hit(2, 20.0)), t0 + ms(10)).is_empty(), "rate limited");
        assert!(m.pointer(Some(hit(2, 20.0)), t0 + ms(20)).is_empty());
        assert_eq!(m.pointer(Some(hit(2, 30.0)), t0 + ms(50)), [Action::Hover(hit(2, 30.0))]);
        // Another window: the old one is told first.
        assert_eq!(
            m.pointer(Some(hit(3, 5.0)), t0 + ms(60)),
            [Action::HoverEnd(2), Action::Hover(hit(3, 5.0))]
        );
        assert_eq!(m.pointer(None, t0 + ms(70)), [Action::HoverEnd(3)]);
        assert_eq!(m.hovering(), None);
    }

    #[test]
    fn a_resting_pointer_is_reported_now_and_then() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let mut m = merge();
        m.pointer(Some(hit(2, 10.0)), t0);
        assert!(m.pointer(Some(hit(2, 10.0)), t0 + ms(100)).is_empty(), "not yet");
        assert_eq!(m.pointer(Some(hit(2, 10.0)), t0 + ms(250)), [Action::Hover(hit(2, 10.0))]);
        assert!(m.pointer(Some(hit(2, 10.0)), t0 + ms(300)).is_empty());
        assert_eq!(m.next_check(t0 + ms(300)), Some(t0 + ms(500)), "the wake-up is the next report");
    }

    #[test]
    fn the_source_closes_only_after_the_receiver_confirms() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let mut m = merge();
        m.pointer(Some(hit(2, 10.0)), t0);
        // Let go with a complete record: offered, nothing closes yet.
        assert_eq!(m.released(true, t0 + ms(100)), [Action::Offer(hit(2, 10.0))]);
        assert!(m.in_flight());
        assert!(m.poll(true, t0 + ms(500)).is_empty(), "waiting is not closing");
        assert_eq!(m.answered(true), [Action::CloseSource]);
        assert!(!m.in_flight());
        assert!(m.answered(true).is_empty(), "one answer only");
    }

    #[test]
    fn a_refusal_a_timeout_and_a_cancel_keep_the_tab() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        // Refused.
        let mut m = merge();
        m.pointer(Some(hit(2, 10.0)), t0);
        m.released(true, t0);
        assert_eq!(m.answered(false), [Action::KeepSource]);
        // No answer in time.
        let mut m = merge();
        m.pointer(Some(hit(2, 10.0)), t0);
        m.released(true, t0);
        assert!(m.poll(true, t0 + ms(999)).is_empty());
        assert_eq!(m.poll(true, t0 + ms(1000)), [Action::KeepSource]);
        assert!(m.answered(true).is_empty(), "a late answer after the timeout does not close it");
        // Escape while hovering.
        let mut m = merge();
        m.pointer(Some(hit(2, 10.0)), t0);
        assert_eq!(m.cancelled(), [Action::HoverEnd(2), Action::KeepSource]);
        // Escape after the offer does not undo it.
        let mut m = merge();
        m.pointer(Some(hit(2, 10.0)), t0);
        m.released(true, t0);
        assert!(m.cancelled().is_empty());
        assert_eq!(m.answered(true), [Action::CloseSource]);
        // An answer with nothing offered closes nothing.
        let mut m = merge();
        assert!(m.answered(true).is_empty());
    }

    #[test]
    fn an_unfinished_record_is_waited_for_then_offered_anyway() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let mut m = merge();
        m.pointer(Some(hit(2, 10.0)), t0);
        assert!(m.released(false, t0).is_empty());
        assert!(m.in_flight());
        assert!(m.poll(false, t0 + ms(499)).is_empty());
        assert_eq!(m.poll(true, t0 + ms(100)), [Action::Offer(hit(2, 10.0))]);
        let mut m = merge();
        m.pointer(Some(hit(2, 10.0)), t0);
        m.released(false, t0);
        assert_eq!(m.poll(false, t0 + ms(500)), [Action::Offer(hit(2, 10.0))]);
    }

    #[test]
    fn letting_go_over_nothing_offers_nothing() {
        let mut m = merge();
        assert!(m.released(true, Instant::now()).is_empty());
        assert!(!m.in_flight());
    }

    #[test]
    fn the_receiver_shows_hides_and_adopts() {
        let now = Instant::now();
        let hover = Msg::Hover { from: 3, at: (10.0, 50.0), title: "T".into() };
        let Some(Reaction::ShowGap(g)) = receive(None, hover, now) else { panic!("gap") };
        assert_eq!((g.from, g.at), (3, (10.0, 50.0)));
        assert_eq!(receive(Some(&g), Msg::HoverEnd { from: 4 }, now), None, "someone else's end");
        assert_eq!(receive(Some(&g), Msg::HoverEnd { from: 3 }, now), Some(Reaction::HideGap));
        assert_eq!(
            receive(Some(&g), Msg::Adopt { from: 3, at: (30.0, 50.0), record: "/x/r.axiontab".into() }, now),
            Some(Reaction::Adopt { record: PathBuf::from("/x/r.axiontab"), at: (30.0, 50.0) })
        );
        assert!(!g.expired(now + Duration::from_millis(100), Duration::from_millis(600)));
        assert!(g.expired(now + Duration::from_millis(600), Duration::from_millis(600)));
    }
}

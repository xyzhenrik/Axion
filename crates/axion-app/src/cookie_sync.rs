//! The windows of one account share their logins.
//!
//! Every further window is a process of its own with a Chromium profile of its own (see
//! `crate::instance`: Chromium allows one process per profile directory), so cookies do not
//! reach it by themselves. This keeps them in step: the first window (the *hub*, which owns the
//! account's real profile and the instance socket) and every further window (a *member*,
//! listening on its window socket) read their cookie store every `general.window_cookie_sync_ms`
//! while more than one window is open, compare it with the last read, and send what changed
//! (cookies set, cookies gone) as a batch. Members send to the hub; the hub applies a batch and
//! passes it on to the other members. A new member says hello and gets the hub's whole store
//! first, so it opens with the account's logins; what it logs into goes to the hub's profile,
//! where it stays after the window closes.
//!
//! Echoes: a batch that was applied is recorded as the store's known state at once, and a read
//! that was asked for before the newest apply is thrown away (Chromium handles cookie calls in
//! order, so a later read sees what was set), so a change is never sent back as a change of
//! the receiver's.
//!
//! Not covered (see docs/macos/multi-window.md): localStorage, IndexedDB, service workers and
//! the HTTP cache stay per window; when two windows change the same cookie within one interval
//! the two can end up with each other's value until it changes again; partitioned (CHIPS)
//! cookies come back as unpartitioned ones. Private tabs and private windows never take part.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use axion_engine::CookieData;
use serde_json::{Value, json};

/// Name, domain and path: what identifies a cookie.
pub type Key = (String, String, String);

/// A cookie store, by key.
pub type Store = HashMap<Key, CookieData>;

pub fn key(c: &CookieData) -> Key {
    (c.name.clone(), c.domain.clone(), c.path.clone())
}

pub fn store_of(list: Vec<CookieData>) -> Store {
    list.into_iter().map(|c| (key(&c), c)).collect()
}

/// How long a member waits for the hub's answer before it says hello again, in intervals.
const HELLO_EVERY_INTERVALS: u32 = 3;

/// What changed between two reads of a store.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// New and changed cookies.
    pub set: Vec<CookieData>,
    /// Cookies that are gone (only their keys matter).
    pub removed: Vec<Key>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.set.is_empty() && self.removed.is_empty()
    }
}

/// What turns `old` into `new` (in a stable order).
pub fn diff(old: &Store, new: &Store) -> Changes {
    let mut set: Vec<CookieData> =
        new.iter().filter(|(k, c)| old.get(*k) != Some(*c)).map(|(_, c)| c.clone()).collect();
    let mut removed: Vec<Key> = old.keys().filter(|k| !new.contains_key(*k)).cloned().collect();
    set.sort_by_key(key);
    removed.sort();
    Changes { set, removed }
}

/// What travels between the windows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Batch {
    /// The sending process.
    pub from: u32,
    /// A member asks to take part (and for the whole store).
    pub hello: bool,
    /// `changes.set` is the hub's whole store (the answer to a hello).
    pub full: bool,
    pub changes: Changes,
}

impl Batch {
    pub fn encode(&self) -> String {
        let removed: Vec<Value> = self.changes.removed.iter().map(|(n, d, p)| json!([n, d, p])).collect();
        json!({
            "from": self.from,
            "hello": self.hello,
            "full": self.full,
            "set": self.changes.set.iter().map(crate::handoff::cookie_json).collect::<Vec<_>>(),
            "removed": removed,
        })
        .to_string()
    }

    pub fn decode(text: &str) -> Option<Self> {
        let v: Value = serde_json::from_str(text).ok()?;
        let flag = |name: &str| v.get(name).and_then(Value::as_bool).unwrap_or(false);
        let set = v
            .get("set")
            .and_then(Value::as_array)
            .map(|list| list.iter().filter_map(crate::handoff::cookie_from_json).collect())
            .unwrap_or_default();
        let removed = v
            .get("removed")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|k| {
                        let part = |i: usize| k.get(i).and_then(Value::as_str).map(str::to_owned);
                        Some((part(0)?, part(1)?, part(2)?))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(Self {
            from: u32::try_from(v.get("from")?.as_u64()?).ok()?,
            hello: flag("hello"),
            full: flag("full"),
            changes: Changes { set, removed },
        })
    }
}

/// What to do to a window's store for a batch: remove first (`Engine::remove_cookies`), then
/// set (`Engine::set_cookies`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Apply {
    pub remove: Vec<CookieData>,
    pub set: Vec<CookieData>,
}

impl Apply {
    pub fn is_empty(&self) -> bool {
        self.remove.is_empty() && self.set.is_empty()
    }
}

/// Whether a page at `path` gets a cookie of `cookie_path`.
fn path_hits(cookie_path: &str, path: &str) -> bool {
    path == cookie_path
        || (path.starts_with(cookie_path)
            && (cookie_path.ends_with('/') || path[cookie_path.len()..].starts_with('/')))
}

/// Whether a page at `host` gets a cookie of `domain`.
fn domain_hits(domain: &str, host: &str) -> bool {
    match domain.strip_prefix('.') {
        Some(parent) => host == parent || host.ends_with(&format!(".{parent}")),
        None => host == domain,
    }
}

/// The engine calls for `changes`, with `after` the store as it is to be afterwards: Chromium
/// removes by address and name, so the cookies of `after` such a removal also hits are set
/// again.
pub fn to_apply(changes: &Changes, after: &Store) -> Apply {
    let remove: Vec<CookieData> = changes
        .removed
        .iter()
        .map(|(name, domain, path)| CookieData {
            name: name.clone(),
            domain: domain.clone(),
            path: path.clone(),
            ..Default::default()
        })
        .collect();
    let mut set = changes.set.clone();
    let mut keys: std::collections::HashSet<Key> = set.iter().map(key).collect();
    for r in &remove {
        let host = r.domain.trim_start_matches('.');
        let path = if r.path.is_empty() { "/" } else { r.path.as_str() };
        let mut hit: Vec<&CookieData> = after
            .values()
            .filter(|c| c.name == r.name && domain_hits(&c.domain, host) && path_hits(&c.path, path))
            .collect();
        hit.sort_by_key(|c| key(c));
        for c in hit {
            if keys.insert(key(c)) {
                set.push(c.clone());
            }
        }
    }
    Apply { remove, set }
}

/// Where batches go: the hub's or a member's socket, by process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outgoing {
    /// To the hub (from a member).
    Hub(String),
    /// To the member that is process `pid` (from the hub).
    Member(u32, String),
}

#[derive(Debug)]
enum Role {
    /// The first window: the members it knows, and those still waiting for the whole store.
    Hub { members: BTreeSet<u32>, want_full: BTreeSet<u32> },
    /// A further window: whether the hub has answered its hello, and when it last said hello.
    Member { joined: bool, hello_at: Option<Instant> },
}

/// One window's side of the sync (see the module docs). The browser asks [`Self::poll`] when to
/// read the store, hands the reads to [`Self::read`] and the batches that arrive to
/// [`Self::receive`], and sends what they return.
#[derive(Debug)]
pub struct CookieSync {
    pid: u32,
    role: Role,
    interval: Duration,
    /// The store as of the last read (with what was applied since).
    known: Option<Store>,
    /// The cookies the last read actually found in this window's store. Only these can be
    /// reported as removed: a cookie that came in a batch but never showed up here (Chromium
    /// refused to set it) is not a removal, or a joining window would delete it from the hub.
    seen: Option<std::collections::HashSet<Key>>,
    /// The apply generation of the last read that counted (see [`Self::settled`]).
    read_done: Option<u64>,
    /// A read is under way, asked for at this apply generation.
    reading: Option<u64>,
    /// Counts the batches applied to the store.
    applied: u64,
    last_read: Option<Instant>,
}

impl CookieSync {
    pub fn hub(pid: u32, interval: Duration) -> Self {
        Self::new(pid, Role::Hub { members: BTreeSet::new(), want_full: BTreeSet::new() }, interval)
    }

    pub fn member(pid: u32, interval: Duration) -> Self {
        Self::new(pid, Role::Member { joined: false, hello_at: None }, interval)
    }

    fn new(pid: u32, role: Role, interval: Duration) -> Self {
        Self {
            pid,
            role,
            interval,
            known: None,
            seen: None,
            read_done: None,
            reading: None,
            applied: 0,
            last_read: None,
        }
    }

    /// A member has the account's cookies: the hub answered its hello, and a read of its own
    /// store asked for after everything was applied has come back (Chromium handles cookie
    /// calls in order, so the store holds them now). The hub always counts as settled.
    pub fn settled(&self) -> bool {
        match &self.role {
            Role::Hub { .. } => true,
            Role::Member { joined, .. } => *joined && self.read_done == Some(self.applied),
        }
    }

    pub fn set_interval(&mut self, interval: Duration) {
        self.interval = interval;
    }

    /// The members the hub knows.
    #[cfg(test)]
    fn members(&self) -> Vec<u32> {
        match &self.role {
            Role::Hub { members, .. } => members.iter().copied().collect(),
            Role::Member { .. } => Vec::new(),
        }
    }

    /// Whether other windows take part: only then is the store read at all.
    fn active(&self) -> bool {
        match &self.role {
            Role::Hub { members, .. } => !members.is_empty(),
            Role::Member { joined, .. } => *joined,
        }
    }

    /// What is due at `now`: whether to read the store (`Engine::request_profile_cookies`), and
    /// batches to send (a member's hello). `alive` tells whether a member process still runs.
    pub fn poll(&mut self, now: Instant, alive: impl Fn(u32) -> bool) -> (bool, Vec<Outgoing>) {
        let mut out = Vec::new();
        match &mut self.role {
            Role::Hub { members, want_full } => {
                members.retain(|&pid| alive(pid));
                want_full.retain(|pid| members.contains(pid));
                if members.is_empty() {
                    // Alone again: the next member starts from a fresh read.
                    self.known = None;
                    self.seen = None;
                }
            }
            Role::Member { joined: false, hello_at } => {
                let due =
                    hello_at.is_none_or(|at| now.duration_since(at) >= self.interval * HELLO_EVERY_INTERVALS);
                if due {
                    *hello_at = Some(now);
                    let hello = Batch { from: self.pid, hello: true, ..Default::default() };
                    out.push(Outgoing::Hub(hello.encode()));
                }
            }
            Role::Member { joined: true, .. } => {}
        }
        let wants_full = matches!(&self.role, Role::Hub { want_full, .. } if !want_full.is_empty());
        let due = self.last_read.is_none_or(|at| now.duration_since(at) >= self.interval) || wants_full;
        let read = (self.active() || wants_full) && self.reading.is_none() && due;
        if read {
            self.reading = Some(self.applied);
            self.last_read = Some(now);
        }
        (read, out)
    }

    /// A read of the store arrived: returns the batches with what changed in this window.
    pub fn read(&mut self, list: Vec<CookieData>) -> Vec<Outgoing> {
        let Some(asked_at) = self.reading.take() else { return Vec::new() };
        if asked_at != self.applied {
            // Asked for before a batch was applied: it may not show that batch yet.
            self.last_read = None;
            return Vec::new();
        }
        let now = store_of(list);
        let mut changes = match &self.known {
            Some(known) => diff(known, &now),
            // The first read is where comparing starts.
            None => Changes::default(),
        };
        // Only what this window had and lost is a removal (see `seen`).
        let before = changes.removed.len();
        changes.removed.retain(|k| self.seen.as_ref().is_some_and(|seen| seen.contains(k)));
        if changes.removed.len() < before {
            tracing::info!(
                kept = before - changes.removed.len(),
                "cookies from another window that this one never stored are not removed elsewhere"
            );
        }
        self.seen = Some(now.keys().cloned().collect());
        self.read_done = Some(asked_at);
        let mut out = Vec::new();
        if !changes.is_empty() {
            tracing::debug!(
                set = changes.set.len(),
                removed = changes.removed.len(),
                "cookies changed in this window"
            );
            let batch = Batch { from: self.pid, changes: changes.clone(), ..Default::default() }.encode();
            match &self.role {
                Role::Hub { members, want_full } => {
                    out.extend(
                        members
                            .iter()
                            .filter(|m| !want_full.contains(m))
                            .map(|&m| Outgoing::Member(m, batch.clone())),
                    );
                }
                Role::Member { .. } => out.push(Outgoing::Hub(batch)),
            }
        }
        if let Role::Hub { want_full, .. } = &mut self.role {
            let mut all: Vec<CookieData> = now.values().cloned().collect();
            all.sort_by_key(key);
            let full = Batch {
                from: self.pid,
                full: true,
                changes: Changes { set: all, removed: Vec::new() },
                ..Default::default()
            }
            .encode();
            out.extend(std::mem::take(want_full).into_iter().map(|m| Outgoing::Member(m, full.clone())));
        }
        self.known = Some(now);
        out
    }

    /// A batch from another window arrived: returns what to do to this window's store and the
    /// batches to pass on.
    pub fn receive(&mut self, text: &str) -> (Apply, Vec<Outgoing>) {
        let Some(batch) = Batch::decode(text) else {
            tracing::debug!("a cookie batch that is not one");
            return (Apply::default(), Vec::new());
        };
        if batch.from == self.pid {
            return (Apply::default(), Vec::new());
        }
        let mut out = Vec::new();
        match &mut self.role {
            Role::Hub { members, want_full } => {
                if members.insert(batch.from) || batch.hello {
                    // New (or back after the hub restarted): it gets the whole store first.
                    tracing::info!(member = batch.from, "another window shares this account's cookies");
                    want_full.insert(batch.from);
                }
                if !batch.changes.is_empty() {
                    let others = members.iter().filter(|&&m| m != batch.from && !want_full.contains(&m));
                    out.extend(others.map(|&m| Outgoing::Member(m, text.to_owned())));
                }
            }
            Role::Member { joined, .. } => {
                if batch.full && !*joined {
                    tracing::info!(
                        cookies = batch.changes.set.len(),
                        "took the account's cookies from the first window"
                    );
                }
                *joined |= batch.full;
            }
        }
        if batch.changes.is_empty() {
            return (Apply::default(), out);
        }
        // What the store will hold once this is applied (a full batch adds to it: cookies made
        // here before it came are sent on at the next read).
        let known = self.known.get_or_insert_with(Store::new);
        for c in &batch.changes.set {
            known.insert(key(c), c.clone());
        }
        for k in &batch.changes.removed {
            known.remove(k);
        }
        self.applied += 1;
        (to_apply(&batch.changes, known), out)
    }
}

/// Sends batches off the UI thread (a peer that hangs must not stall the window), in order.
pub struct Sender {
    jobs: mpsc::Sender<(PathBuf, String)>,
}

impl Sender {
    pub fn start() -> Option<Self> {
        let (jobs, queue) = mpsc::channel::<(PathBuf, String)>();
        std::thread::Builder::new()
            .name("cookie-sync".into())
            .spawn(move || {
                for (socket, batch) in queue {
                    if let Err(e) = crate::instance::send_sync(&socket, &batch) {
                        tracing::debug!(socket = %socket.display(), "a cookie batch did not arrive: {e}");
                    }
                }
            })
            .inspect_err(|e| tracing::warn!("cookie sync unavailable: {e}"))
            .ok()?;
        Some(Self { jobs })
    }

    pub fn send(&self, socket: PathBuf, batch: String) {
        // Fails only once the thread is gone.
        let _ = self.jobs.send((socket, batch));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cookie(name: &str, value: &str) -> CookieData {
        CookieData {
            name: name.into(),
            value: value.into(),
            domain: "a.example".into(),
            path: "/".into(),
            http_only: true,
            same_site: 2,
            expires: Some(1_900_000_000),
            ..Default::default()
        }
    }

    const MS: Duration = Duration::from_millis(1000);

    fn batches(out: &[Outgoing]) -> Vec<Batch> {
        out.iter()
            .map(|o| match o {
                Outgoing::Hub(t) | Outgoing::Member(_, t) => Batch::decode(t).expect("a batch"),
            })
            .collect()
    }

    #[test]
    fn diff_finds_set_changed_and_removed() {
        let old = store_of(vec![cookie("a", "1"), cookie("b", "1"), cookie("c", "1")]);
        let new = store_of(vec![cookie("a", "1"), cookie("b", "2"), cookie("d", "1")]);
        let changes = diff(&old, &new);
        assert_eq!(changes.set, [cookie("b", "2"), cookie("d", "1")]);
        assert_eq!(changes.removed, [key(&cookie("c", ""))]);
        assert!(diff(&new, &new).is_empty());
    }

    #[test]
    fn batches_survive_the_wire() {
        let batch = Batch {
            from: 42,
            hello: false,
            full: true,
            changes: Changes {
                set: vec![cookie("sid", "x\ny")],
                removed: vec![("n".into(), ".d".into(), "/p".into())],
            },
        };
        let text = batch.encode();
        assert!(!text.contains('\n'), "one line: {text}");
        assert_eq!(Batch::decode(&text), Some(batch));
        assert_eq!(Batch::decode("not json"), None);
    }

    #[test]
    fn removals_set_again_what_else_they_hit() {
        let at = |domain: &str, path: &str| CookieData {
            domain: domain.into(),
            path: path.into(),
            ..cookie("sid", "keep")
        };
        // Removing `sid` of www.a.example/app also hits the parent domain's and the shorter
        // path's `sid`, not another host's, a longer path's or another name.
        let after = store_of(vec![
            at(".a.example", "/"),
            at("www.a.example", "/"),
            at("www.a.example", "/application"),
            at("b.example", "/"),
            CookieData { name: "other".into(), ..at("www.a.example", "/") },
        ]);
        let removed = at("www.a.example", "/app");
        let changes = Changes { set: vec![cookie("new", "1")], removed: vec![key(&removed)] };
        let apply = to_apply(&changes, &after);
        assert_eq!(apply.remove.len(), 1);
        assert_eq!(key(&apply.remove[0]), key(&removed));
        assert_eq!(apply.set, [cookie("new", "1"), at(".a.example", "/"), at("www.a.example", "/")]);
        assert!(path_hits("/", "/x") && path_hits("/a/", "/a/b") && path_hits("/a", "/a/b"));
        assert!(!path_hits("/a", "/ab") && !path_hits("/a/b", "/a"));
        assert!(domain_hits(".a.example", "a.example") && domain_hits(".a.example", "x.a.example"));
        assert!(!domain_hits(".a.example", "ba.example") && !domain_hits("a.example", "x.a.example"));
    }

    #[test]
    fn a_window_alone_reads_nothing() {
        let mut hub = CookieSync::hub(1, MS);
        assert_eq!(hub.poll(Instant::now(), |_| true), (false, Vec::new()));
    }

    /// The whole exchange: a member joins, gets the hub's login, logs out, logs in again; the
    /// hub's own logout reaches it; nothing comes back as an echo.
    #[test]
    fn hub_and_member_stay_in_step() {
        let t0 = Instant::now();
        let mut hub = CookieSync::hub(1, MS);
        let mut member = CookieSync::member(2, MS);

        // The member says hello (and says it again only after a while).
        let (read, out) = member.poll(t0, |_| true);
        assert!(!read, "nothing to compare before it joined");
        let hello = match out.as_slice() {
            [Outgoing::Hub(text)] => text.clone(),
            other => panic!("a hello: {other:?}"),
        };
        assert!(member.poll(t0 + MS, |_| true).1.is_empty());

        // The hub takes it in, reads its store and answers with all of it.
        let (apply, out) = hub.receive(&hello);
        assert!(apply.is_empty() && out.is_empty());
        assert_eq!(hub.members(), [2]);
        let (read, _) = hub.poll(t0, |_| true);
        assert!(read);
        let out = hub.read(vec![cookie("sid", "alice")]);
        let full = match out.as_slice() {
            [Outgoing::Member(2, text)] => text.clone(),
            other => panic!("the whole store for the member: {other:?}"),
        };

        // The member applies it; its next read shows it and sends nothing back.
        let (apply, _) = member.receive(&full);
        assert_eq!(apply.set, [cookie("sid", "alice")]);
        let (read, _) = member.poll(t0 + 2 * MS, |_| true);
        assert!(read);
        assert!(member.read(vec![cookie("sid", "alice")]).is_empty(), "no echo");

        // The member logs out: the hub hears of it and removes the cookie.
        let (read, _) = member.poll(t0 + 3 * MS, |_| true);
        assert!(read);
        let out = member.read(Vec::new());
        let logout = batches(&out);
        assert_eq!(logout[0].changes.removed, [key(&cookie("sid", ""))]);
        let Outgoing::Hub(text) = &out[0] else { panic!("to the hub") };
        let (apply, passed_on) = hub.receive(text);
        assert_eq!(apply.remove.len(), 1);
        assert!(apply.set.is_empty());
        assert!(passed_on.is_empty(), "no other member");
        // The hub's next read (after the apply) shows the cookie gone: nothing to send.
        let (read, _) = hub.poll(t0 + 3 * MS, |_| true);
        assert!(read);
        assert!(hub.read(Vec::new()).is_empty(), "no echo");

        // The hub logs in as bob: the member gets it.
        let (read, _) = hub.poll(t0 + 5 * MS, |_| true);
        assert!(read);
        let out = hub.read(vec![cookie("sid", "bob")]);
        let Outgoing::Member(2, text) = &out[0] else { panic!("to the member") };
        let (apply, _) = member.receive(text);
        assert_eq!(apply.set, [cookie("sid", "bob")]);
    }

    #[test]
    fn a_read_asked_for_before_an_apply_is_dropped() {
        let t0 = Instant::now();
        let mut member = CookieSync::member(2, MS);
        let full = Batch {
            from: 1,
            full: true,
            changes: Changes { set: vec![cookie("sid", "a")], removed: vec![] },
            ..Default::default()
        };
        member.receive(&full.encode());
        let (read, _) = member.poll(t0, |_| true);
        assert!(read);
        // A batch arrives while the read is under way: the read may not show it.
        let later = Batch {
            from: 1,
            changes: Changes { set: vec![cookie("sid", "b")], removed: vec![] },
            ..Default::default()
        };
        member.receive(&later.encode());
        assert!(member.read(vec![cookie("sid", "a")]).is_empty(), "the stale read is not a change");
        // The next read comes at once.
        let (read, _) = member.poll(t0, |_| true);
        assert!(read);
        assert!(member.read(vec![cookie("sid", "b")]).is_empty());
    }

    #[test]
    fn the_hub_passes_changes_on_and_forgets_closed_windows() {
        let t0 = Instant::now();
        let mut hub = CookieSync::hub(1, MS);
        for pid in [2, 3] {
            hub.receive(&Batch { from: pid, hello: true, ..Default::default() }.encode());
        }
        hub.poll(t0, |_| true);
        assert_eq!(hub.read(Vec::new()).len(), 2, "both get the whole store");
        let change = Batch {
            from: 2,
            changes: Changes { set: vec![cookie("sid", "x")], removed: vec![] },
            ..Default::default()
        };
        let (_, out) = hub.receive(&change.encode());
        assert!(
            matches!(out.as_slice(), [Outgoing::Member(3, _)]),
            "passed to the other member only: {out:?}"
        );
        // Window 3 closes: the hub stops sending to it, and with nobody left stops reading.
        hub.poll(t0 + MS, |pid| pid != 3);
        assert_eq!(hub.members(), [2]);
        let (read, _) = hub.poll(t0 + 5 * MS, |_| false);
        assert!(!read);
        assert!(hub.members().is_empty());
    }

    /// A joining window whose Chromium refuses one of the hub's cookies must not report it as
    /// removed: the hub would delete the account's login (the user's real profile).
    #[test]
    fn a_cookie_the_member_never_stored_is_not_removed_from_the_hub() {
        let t0 = Instant::now();
        let mut member = CookieSync::member(2, MS);
        assert!(!member.settled(), "not before the hub answered");
        let full = Batch {
            from: 1,
            full: true,
            changes: Changes { set: vec![cookie("sid", "a"), cookie("odd", "x")], removed: vec![] },
            ..Default::default()
        };
        member.receive(&full.encode());
        assert!(!member.settled(), "joined, but its store was not read back yet");
        let (read, _) = member.poll(t0, |_| true);
        assert!(read);
        // Chromium stored `sid` but refused `odd`.
        let out = member.read(vec![cookie("sid", "a")]);
        assert!(out.is_empty(), "nothing to tell the hub: {:?}", batches(&out));
        assert!(member.settled());
        // What it did store and then lost is a removal.
        let (read, _) = member.poll(t0 + 2 * MS, |_| true);
        assert!(read);
        let out = member.read(Vec::new());
        assert_eq!(batches(&out)[0].changes.removed, [key(&cookie("sid", ""))]);
        // A later batch makes it unsettled until the next read.
        let later = Batch {
            from: 1,
            changes: Changes { set: vec![cookie("sid", "b")], removed: vec![] },
            ..Default::default()
        };
        member.receive(&later.encode());
        assert!(!member.settled());
    }

    #[test]
    fn a_hub_is_always_settled() {
        assert!(CookieSync::hub(1, MS).settled());
    }

    #[test]
    fn a_batch_of_its_own_is_ignored() {
        let mut hub = CookieSync::hub(1, MS);
        let own = Batch {
            from: 1,
            changes: Changes { set: vec![cookie("a", "1")], removed: vec![] },
            ..Default::default()
        };
        assert_eq!(hub.receive(&own.encode()), (Apply::default(), Vec::new()));
    }
}

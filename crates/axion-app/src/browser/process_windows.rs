//! What the process keeps about all of its windows together (step 6 of "one process per
//! account", docs/macos/multi-window-plan.md): the session's window list, the one tab
//! lifecycle planner over every window's tabs, which window the desktop's media controls
//! (MPRIS) follow, and the shared window for links that arrive while a window is fullscreen.
//!
//! Every window publishes here; the driver (`process_work.rs`) does the process's part:
//!
//! - **Session**: each window (not the driver, not a private window) publishes its tabs,
//!   groups and place a moment after they changed ([`ProcessWindows::publish_session`]); the
//!   driver writes its own tabs as the first window and the others' as the session's other
//!   windows, all in one transaction. A window the user closes leaves the session with its
//!   tabs; when the process quits, every window publishes once more before it closes.
//! - **Lifecycle**: each window publishes its tabs every check, the driver plans once over all
//!   of them against the process's memory use (`axion_tabs::Board`) and hands each window its
//!   transitions, which the window checks against its tabs now and carries out.
//! - **MPRIS**: each window publishes what it plays; the desktop shows the focused window's
//!   track, else the one that played last ([`MprisRouter`]), and its commands go there.
//! - **Link window**: links that arrive while a window is fullscreen share one window
//!   ([`LinkWindow`]).

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

use axion_engine::ViewId;
use axion_tabs::{Board, Planned, TabInfo};

use super::shared::WindowId;

/// The process's state about all windows (see the module docs).
#[derive(Default)]
pub(crate) struct ProcessWindows {
    sessions: RefCell<BTreeMap<u32, axion_store::SessionWindow>>,
    lifecycle: RefCell<Board<WindowId, ViewId>>,
    planned: RefCell<HashMap<WindowId, Vec<Planned<WindowId, ViewId>>>>,
    pub(crate) mpris: RefCell<MprisRouter>,
    link: RefCell<LinkWindow>,
    link_queue: RefCell<Vec<crate::instance::Request>>,
}

impl ProcessWindows {
    /// `window`'s part of the session now (`None`: it has none, a private window).
    pub(crate) fn publish_session(&self, window: WindowId, session: Option<axion_store::SessionWindow>) {
        let mut sessions = self.sessions.borrow_mut();
        match session {
            Some(s) => {
                sessions.insert(window.0, s);
            }
            None => {
                sessions.remove(&window.0);
            }
        }
    }

    /// The other windows' parts of the session (all but `driver`), in the order they opened.
    pub(crate) fn other_sessions(&self, driver: WindowId) -> Vec<axion_store::SessionWindow> {
        self.sessions.borrow().iter().filter(|(w, _)| **w != driver.0).map(|(_, s)| s.clone()).collect()
    }

    /// `window`'s tabs for the next plan.
    pub(crate) fn publish_tabs(&self, window: WindowId, tabs: Vec<TabInfo<ViewId>>) {
        self.lifecycle.borrow_mut().publish(window, tabs);
    }

    /// Plans over every window's tabs (the driver, once per check) and queues each window's
    /// transitions. Returns how many were planned. Each decision is logged once with its
    /// reason (idle time against the rule, or memory against the budget).
    pub(crate) fn plan_lifecycle(
        &self,
        policy: &axion_tabs::Policy,
        now: std::time::Instant,
        used: Option<u64>,
    ) -> usize {
        let planned = self.lifecycle.borrow_mut().plan_explained(policy, now, used);
        let count = planned.len();
        let mut queues = self.planned.borrow_mut();
        for p in planned {
            tracing::info!(
                window = p.window.0,
                transition = ?p.transition,
                "tab lifecycle planned: {}",
                p.reason
            );
            queues.entry(p.window).or_default().push(p);
        }
        count
    }

    /// The transitions planned for `window`'s tabs since it last looked.
    pub(crate) fn take_planned(&self, window: WindowId) -> Vec<Planned<WindowId, ViewId>> {
        self.planned.borrow_mut().remove(&window).unwrap_or_default()
    }

    /// `window` closed (the process goes on): its tabs leave the session and the planner,
    /// the media controls and the link window forget it.
    pub(crate) fn forget(&self, window: WindowId, keep_session: bool) {
        if !keep_session {
            self.sessions.borrow_mut().remove(&window.0);
        }
        self.lifecycle.borrow_mut().forget(window);
        self.planned.borrow_mut().remove(&window);
        self.mpris.borrow_mut().forget(window);
        let mut link = self.link.borrow_mut();
        if *link == LinkWindow::Open(window) {
            *link = LinkWindow::None;
        }
    }

    /// The link window now.
    pub(crate) fn link_window(&self) -> LinkWindow {
        self.link.borrow().clone()
    }

    /// A link window was asked for (it opens at the end of the loop iteration).
    pub(crate) fn link_window_requested(&self) {
        *self.link.borrow_mut() = LinkWindow::Opening;
    }

    /// A link that came while the link window opens: it goes there once it is open.
    pub(crate) fn queue_link(&self, request: crate::instance::Request) {
        self.link_queue.borrow_mut().push(request);
    }

    /// The window asked for links opened: it is the link window from now on. Returns the
    /// links that waited for it.
    pub(crate) fn link_window_opened(&self, window: WindowId) -> Vec<crate::instance::Request> {
        *self.link.borrow_mut() = LinkWindow::Open(window);
        std::mem::take(&mut *self.link_queue.borrow_mut())
    }

    /// Opening it failed: the next link asks again; the links that waited are returned (they
    /// open where they can).
    pub(crate) fn link_window_failed(&self) -> Vec<crate::instance::Request> {
        let mut link = self.link.borrow_mut();
        if *link == LinkWindow::Opening {
            *link = LinkWindow::None;
            return std::mem::take(&mut *self.link_queue.borrow_mut());
        }
        Vec::new()
    }
}

/// The window links share while a window is fullscreen
/// (`links.external_in_new_window = "fullscreen-only"`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum LinkWindow {
    #[default]
    None,
    /// Asked for, not open yet: the links that come meanwhile wait in the request's window.
    Opening,
    Open(WindowId),
}

/// Which window the desktop's media controls (MPRIS) are about: every window publishes what
/// it plays (`None`: nothing), and the controls show the focused window's track if it has
/// one, else the track of the window whose media started last (`media.desktop_controls_follow_focus`
/// off: always the latter).
#[derive(Default)]
pub(crate) struct MprisRouter {
    /// Per window, oldest change first: its track and whether it plays.
    tracks: Vec<(WindowId, crate::mpris::Track)>,
    /// What the controls were last given (to update them only on a change).
    shown: Option<(WindowId, crate::mpris::Track)>,
}

impl MprisRouter {
    /// `window`'s track now. A track that starts playing moves to the end (it played last).
    pub(crate) fn publish(&mut self, window: WindowId, track: Option<crate::mpris::Track>) {
        let at = self.tracks.iter().position(|(w, _)| *w == window);
        match (at, track) {
            (Some(i), Some(track)) => {
                let started = track.playing && !self.tracks[i].1.playing;
                self.tracks[i].1 = track;
                if started {
                    let entry = self.tracks.remove(i);
                    self.tracks.push(entry);
                }
            }
            (None, Some(track)) => self.tracks.push((window, track)),
            (Some(i), None) => {
                self.tracks.remove(i);
            }
            (None, None) => {}
        }
    }

    pub(crate) fn forget(&mut self, window: WindowId) {
        self.tracks.retain(|(w, _)| *w != window);
    }

    /// The window whose track the controls were given last.
    pub(crate) fn shown_window(&self) -> Option<WindowId> {
        self.shown.as_ref().map(|(w, _)| *w)
    }

    /// The window the controls are about: `front`'s (the focused window) when it has a track
    /// and `follow_focus`; else the newest playing track's window; else the newest track's.
    pub(crate) fn pick(&self, front: Option<WindowId>, follow_focus: bool) -> Option<WindowId> {
        if follow_focus
            && let Some(front) = front
            && self.tracks.iter().any(|(w, _)| *w == front)
        {
            return Some(front);
        }
        self.tracks.iter().rev().find(|(_, t)| t.playing).or_else(|| self.tracks.last()).map(|(w, _)| *w)
    }

    /// The track the controls should show now and whether it differs from what they were
    /// given last (`Some(None)`: clear them).
    pub(crate) fn changed(
        &mut self,
        front: Option<WindowId>,
        follow_focus: bool,
    ) -> Option<Option<crate::mpris::Track>> {
        let picked = self.pick(front, follow_focus);
        let now = picked.and_then(|w| self.tracks.iter().find(|(x, _)| *x == w).cloned());
        if now == self.shown {
            return None;
        }
        self.shown.clone_from(&now);
        Some(now.map(|(_, t)| t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(title: &str, playing: bool) -> crate::mpris::Track {
        crate::mpris::Track { title: title.to_owned(), playing, ..Default::default() }
    }

    #[test]
    fn the_controls_follow_the_focused_window_else_the_last_player() {
        let mut router = MprisRouter::default();
        let (a, b, c) = (WindowId(0), WindowId(1), WindowId(2));
        router.publish(a, Some(track("A", true)));
        router.publish(b, Some(track("B", false)));
        // Focus on a window without a track: the one playing.
        assert_eq!(router.pick(Some(c), true), Some(a));
        // Focus on B (paused): B, it is the focused window's.
        assert_eq!(router.pick(Some(b), true), Some(b));
        // Not following the focus: the one playing.
        assert_eq!(router.pick(Some(b), false), Some(a));
        // B starts playing: it played last.
        router.publish(b, Some(track("B", true)));
        assert_eq!(router.pick(Some(c), true), Some(b));
        assert_eq!(router.pick(Some(a), true), Some(a));
        // B's window closes.
        router.forget(b);
        assert_eq!(router.pick(None, true), Some(a));
        router.publish(a, None);
        assert_eq!(router.pick(Some(a), true), None);
    }

    #[test]
    fn the_controls_change_only_when_the_picked_track_does() {
        let mut router = MprisRouter::default();
        let (a, b) = (WindowId(0), WindowId(1));
        assert_eq!(router.changed(None, true), None, "nothing shown, nothing to show");
        router.publish(a, Some(track("A", true)));
        assert_eq!(router.changed(Some(b), true), Some(Some(track("A", true))));
        assert_eq!(router.changed(Some(b), true), None);
        router.publish(b, Some(track("B", false)));
        // The focus moves to B: its track.
        assert_eq!(router.changed(Some(b), true), Some(Some(track("B", false))));
        assert_eq!(router.changed(Some(a), true), Some(Some(track("A", true))));
        router.forget(a);
        router.forget(b);
        assert_eq!(router.changed(Some(a), true), Some(None), "cleared");
    }

    #[test]
    fn a_closed_window_leaves_the_session_unless_the_process_quits() {
        let windows = ProcessWindows::default();
        let session = |url: &str| axion_store::SessionWindow {
            tabs: vec![axion_store::SessionTab {
                url: url.to_owned(),
                title: String::new(),
                last_viewed: 0,
                group: None,
                pinned: false,
                set_active: true,
                history: None,
            }],
            ..Default::default()
        };
        windows.publish_session(WindowId(0), Some(session("d")));
        windows.publish_session(WindowId(2), Some(session("b")));
        windows.publish_session(WindowId(1), Some(session("a")));
        let urls = |w: &ProcessWindows| -> Vec<String> {
            w.other_sessions(WindowId(0)).iter().map(|s| s.tabs[0].url.clone()).collect()
        };
        assert_eq!(urls(&windows), ["a", "b"], "the driver's own is not among the others, open order");
        windows.forget(WindowId(1), false);
        assert_eq!(urls(&windows), ["b"]);
        windows.forget(WindowId(2), true);
        assert_eq!(urls(&windows), ["b"], "kept for the quit's save");
        windows.publish_session(WindowId(2), None);
        assert!(urls(&windows).is_empty());
    }

    #[test]
    fn the_link_window_is_forgotten_with_its_window() {
        let windows = ProcessWindows::default();
        assert_eq!(windows.link_window(), LinkWindow::None);
        windows.link_window_requested();
        assert_eq!(windows.link_window(), LinkWindow::Opening);
        let link = |url: &str| crate::instance::Request { urls: vec![url.to_owned()], ..Default::default() };
        windows.queue_link(link("a"));
        let waited = windows.link_window_opened(WindowId(3));
        assert_eq!(waited.len(), 1, "the link that came while it opened goes there");
        windows.forget(WindowId(2), false);
        assert_eq!(windows.link_window(), LinkWindow::Open(WindowId(3)));
        windows.forget(WindowId(3), false);
        assert_eq!(windows.link_window(), LinkWindow::None);
        windows.link_window_requested();
        windows.queue_link(link("b"));
        assert_eq!(windows.link_window_failed().len(), 1, "the waiting links are handed back");
        assert_eq!(windows.link_window(), LinkWindow::None);
        assert!(windows.link_window_failed().is_empty());
    }
}

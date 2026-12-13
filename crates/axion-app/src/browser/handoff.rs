//! The browser's side of handing tabs between windows (see `crate::handoff`): writing the
//! record of a tab that is dragged out, waiting for the receiver's answer, adopting a record
//! that is dropped on this window, and rebuilding the adopted tab's back/forward list.

use super::*;
use crate::handoff::{self, Ack, Marker, Record, Replay, Step, Wait};
use crate::tabdrag::{Target, bar_target, sidebar_target};
use crate::tabtear::{Action as TearAction, Phase as TearPhase, Platform as TearPlatform, Tear};

/// How often the answer to a hand-off is looked for once the drag has ended.
const ANSWER_POLL: Duration = Duration::from_millis(100);
/// A restore step that has not finished in this long is taken as done (a page that never
/// reports the end of its load, a history navigation that did not load).
const STEP_STALL: Duration = Duration::from_secs(12);

/// A tab that was dragged out with its state: kept until the receiver answers.
pub(super) struct HandoffOut {
    pub(super) out: handoff::Outgoing,
    record: Record,
    pub(super) view: ViewId,
    /// An empty drop (nothing took it) starts a new window for the tab.
    new_window: bool,
    /// The back/forward list and scroll position were read (they arrive a moment after the
    /// drag starts); the record is rewritten with each.
    history_read: bool,
    /// Where the new window goes (outer top-left, physical px), when known before the drop
    /// (a tab torn off inside the window).
    place: Option<(i32, i32)>,
    /// Where the drag was pressed (window, logical px): a system drag's drop point less this
    /// is the new window's place.
    grab: Option<Vec2>,
    /// The scroll position and the cookies were read (like `history_read`), and the end of the
    /// wait for them: then the record is marked ready for a new window to take.
    scroll_read: bool,
    cookies_read: bool,
    state_deadline: Instant,
    pub(super) marked_ready: bool,
}

/// A window made for a tab that is not shown yet: it shows when `gate` says so, and only then
/// answers the source (which closes its tab at that moment: the tab seems to have become the
/// window).
pub(super) struct PendingReveal {
    gate: handoff::Reveal,
    view: ViewId,
    record: PathBuf,
}

/// An adopted tab whose back/forward list is being rebuilt.
pub(super) struct ReplayRun {
    replay: Replay,
    /// A load has started since the last step: the next end of loading is its end.
    armed: bool,
    since: Instant,
}

/// A window that was started while its tab was still dragged (`--hold-adopt`): it boots hidden,
/// takes the tab when the source says so, shows when told, and (where the display server lets
/// it) follows the pointer until the button goes up.
pub(super) struct Hold {
    path: PathBuf,
    since: Instant,
    adopted: bool,
    shown: bool,
    /// Where the press was inside the window the tab left (logical px).
    follow: Option<Vec2>,
}

impl Hold {
    pub(super) fn new(path: PathBuf, follow: Option<Vec2>) -> Self {
        Self { path, since: Instant::now(), adopted: false, shown: false, follow }
    }
}

/// The source's side of a tab that is torn off the strip.
pub(super) struct TearOut {
    machine: Tear,
    view: ViewId,
    /// Where the press was and where the pointer is (window pt).
    start: Vec2,
    pos: Vec2,
    crossed: Option<Instant>,
}

impl TearOut {
    /// The window already shows and follows the pointer: the source stops drawing the torn tab.
    pub(super) fn window_shown(&self) -> bool {
        matches!(self.machine.phase(), TearPhase::Following | TearPhase::Merging)
    }
}

impl HandoffOut {
    pub(super) fn view_is(&self, view: ViewId) -> bool {
        self.view == view
    }
}

impl Browser {
    /// Writes the record of the tab that is about to be dragged out and asks the engine for
    /// what it needs (history, scroll position). `None` when hand-off is off, the tab is
    /// private, or the record cannot be written (the drag then carries just the link).
    pub(super) fn start_handoff(&mut self, view: ViewId, new_window: bool) -> Option<PathBuf> {
        let tabs = &self.config.tabs;
        if !tabs.drag_handoff || (self.private_mode && !tabs.drag_handoff_private) {
            return None;
        }
        let tab = find_tab(&self.tabs, &self.parked, view).filter(|t| t.private == self.private_mode)?;
        let record = Record {
            account: self.account_id.clone(),
            pid: std::process::id(),
            view: view.0,
            url: tab.url.clone(),
            title: tab.title.clone(),
            history: vec![handoff::Entry { url: tab.url.clone(), title: tab.title.clone() }],
            current: 0,
            scroll: (0.0, 0.0),
            zoom: tab.zoom,
            pinned: tab.pinned,
            muted: tab.muted,
            private: tab.private,
            cookies: Vec::new(),
        };
        let path =
            handoff::new_path(&self.handoff_dir, record.pid, record.view, std::time::SystemTime::now());
        if let Err(e) =
            handoff::prepare(&self.handoff_dir).and_then(|()| handoff::write_record(&path, &record))
        {
            tracing::warn!("tab hand-off unavailable: {e}");
            return None;
        }
        if self.config.tabs.drag_handoff_history {
            self.engine.request_nav_history(view);
        }
        if self.config.tabs.drag_handoff_cookies {
            self.engine.request_cookies(view);
        }
        self.engine.run_script(view, &handoff::scroll_probe_script(), false);
        tracing::info!(?view, path = %path.display(), "tab hand-off: record written");
        self.handoff_out = Some(HandoffOut {
            out: handoff::Outgoing::new(path.clone()),
            record,
            view,
            new_window,
            history_read: !self.config.tabs.drag_handoff_history,
            place: None,
            grab: None,
            scroll_read: false,
            cookies_read: !self.config.tabs.drag_handoff_cookies,
            state_deadline: Instant::now()
                + Duration::from_millis(u64::from(self.config.tabs.new_window_state_wait_ms)),
            marked_ready: false,
        });
        Some(path)
    }

    /// The outer top-left (physical px) of the window for a tab torn off from `start` to `to`
    /// (window pt): this window's place moved by the drag, where the display server tells
    /// windows where they are (not on Wayland: the new window goes where the system puts it).
    pub(in crate::browser) fn torn_off_place(&self, start: Vec2, to: Vec2) -> Option<(i32, i32)> {
        let origin = self.window.outer_position().ok()?;
        Some(crate::tabdrag::torn_off_origin((origin.x, origin.y), start, to, self.scale()))
    }

    /// The place of a window opened beside this one (outer top-left, physical px): this
    /// window's, moved right and down by `tabs.new_window_offset`.
    fn offset_place(&self) -> Option<(i32, i32)> {
        let origin = self.window.outer_position().ok()?;
        let d = (self.config.tabs.new_window_offset.max(0.0) * self.scale()).round() as i32;
        Some((origin.x + d, origin.y + d))
    }

    /// Notes where the tab being handed off was pressed (window, logical px), so the new
    /// window opens where the drag lets go (where the display server tells).
    pub(super) fn set_handoff_grab(&mut self, grab: Vec2) {
        if let Some(h) = &mut self.handoff_out {
            h.grab = Some(grab);
        }
    }

    /// Opens tab `view` (of the private tabs or the normal ones) in a window of its own:
    /// "Open Tab in New Window", and a tab torn off the tab bar or the sidebar (`place`: the
    /// new window's outer top-left, physical px). It travels as a drag out of the window
    /// would: with its state (history, scroll position, cookies) by hand-off, a private tab
    /// into a private window, and closes here once the new window has it. Without hand-off
    /// the new window opens its address and the tab closes at once (a private tab stays: it
    /// never leaves without its state).
    pub(super) fn open_tab_in_new_window(&mut self, view: ViewId, private: bool, place: Option<(i32, i32)>) {
        if self.is_locked() {
            return;
        }
        if private != self.private_mode {
            self.show_group(private);
        }
        let Some(tab) = find_tab(&self.tabs, &self.parked, view).cloned() else { return };
        if self.handoff_out.is_some() {
            // One hand-off at a time: the earlier one keeps its tab.
            self.drop_handoff("another tab is opened in a new window");
        }
        // Without a place (the menu command), the window opens a little right and down from this
        // one, where the display server lets a window be placed.
        let place = place.or_else(|| self.offset_place());
        if self.start_handoff(view, true).is_some() {
            if let Some(h) = &mut self.handoff_out {
                h.place = place;
            }
            // The new window starts at once (its process takes a while to come up); the back/
            // forward list, scroll position and cookies arrive meanwhile, and the record is
            // marked ready for it to take (`poll_handoff`).
            self.handoff_aid_at = Some((Instant::now(), crate::platform::dragout::Outcome::NotAccepted));
            tracing::info!(?view, ?place, "open tab in new window: handing it off");
            return;
        }
        if private {
            tracing::info!("open tab in new window: private hand-off is off, the tab stays");
            return;
        }
        let mut args = crate::instance::new_window_args(
            &self.account_id,
            self.new_window_size(),
            std::slice::from_ref(&tab.url),
        );
        if let Some((x, y)) = place {
            args.insert(1, format!("--position={x},{y}"));
        }
        match crate::instance::spawn_window(&args, None) {
            Ok(_) => {
                tracing::info!(?view, "open tab in new window: opened its address there");
                self.close_tab_in(private, view);
            }
            Err(e) => tracing::error!("open tab in new window: starting the window failed: {e}"),
        }
    }

    fn rewrite_handoff_record(&mut self) {
        if let Some(h) = &self.handoff_out
            && let Err(e) = handoff::write_record(&h.out.path, &h.record)
        {
            tracing::warn!("tab hand-off: updating the record failed: {e}");
        }
    }

    /// The engine read the dragged tab's back/forward list.
    pub(super) fn handoff_history(
        &mut self,
        view: ViewId,
        entries: Vec<axion_engine::NavEntry>,
        current: usize,
    ) {
        let max = self.config.tabs.drag_handoff_history_max as usize;
        let Some(h) = self.handoff_out.as_mut().filter(|h| h.view == view) else { return };
        let list = entries.into_iter().map(|e| handoff::Entry { url: e.url, title: e.title }).collect();
        h.record.set_history(list, current, max);
        h.history_read = true;
        tracing::info!(
            ?view,
            entries = h.record.history.len(),
            current = h.record.current,
            "tab hand-off: history read"
        );
        self.rewrite_handoff_record();
    }

    /// The engine read the cookies of the dragged tab's profile: those of the sites the tab
    /// visited travel with it.
    pub(super) fn handoff_cookies(&mut self, view: ViewId, all: Vec<axion_engine::CookieData>) {
        let max = self.config.tabs.drag_handoff_cookies_max as usize;
        let Some(h) = self.handoff_out.as_mut().filter(|h| h.view == view) else { return };
        let mut urls: Vec<&str> = h.record.history.iter().map(|e| e.url.as_str()).collect();
        urls.push(&h.record.url);
        h.record.cookies = handoff::relevant_cookies(all, &urls, max);
        h.cookies_read = true;
        tracing::info!(?view, cookies = h.record.cookies.len(), "tab hand-off: cookies read");
        self.rewrite_handoff_record();
    }

    /// A page message may be the scroll position of the dragged tab; true when it was.
    pub(super) fn handoff_scroll(&mut self, view: ViewId, message: &str) -> bool {
        let Some(scroll) = handoff::parse_scroll_report(message) else { return false };
        if let Some(h) = self.handoff_out.as_mut().filter(|h| h.view == view) {
            h.record.scroll = scroll;
            h.scroll_read = true;
            tracing::info!(?view, ?scroll, "tab hand-off: scroll position read");
            self.rewrite_handoff_record();
        }
        true
    }

    /// The drag out of the window ended: an empty drop opens a new window that adopts the tab;
    /// any drop waits for the answer of the window it landed on.
    pub(super) fn handoff_drag_ended(&mut self, outcome: crate::platform::dragout::Outcome) {
        let dropped = self.drag_out.as_ref().and_then(|d| d.drop_point());
        let (scale, size) = (self.scale(), self.new_window_size());
        let Some(h) = &mut self.handoff_out else { return };
        let delivered = outcome == crate::platform::dragout::Outcome::Delivered;
        let tabs = &self.config.tabs;
        if delivered {
            h.out.ended(Instant::now(), Duration::from_millis(u64::from(tabs.drag_handoff_ack_ms)));
            return;
        }
        if !h.new_window {
            // Nobody took it and no window is wanted: the tab stays.
            self.drop_handoff("not taken");
            return;
        }
        let wait = Duration::from_millis(u64::from(tabs.drag_handoff_new_window_ack_ms));
        h.out.ended(Instant::now(), wait);
        let path = h.out.path.clone();
        let mut extra = vec![format!("--adopt-tab={}", path.display())];
        if h.record.private {
            extra.push("--private-window".to_owned());
        }
        // Where it goes: known already (torn off), or where the system drag let go (X11).
        let place = h.place.or_else(|| {
            let (at, grab) = (dropped?, h.grab?);
            Some(crate::tabdrag::torn_off_origin(at, grab, Vec2::ZERO, scale))
        });
        if let Some((x, y)) = place {
            extra.push(format!("--position={x},{y}"));
        }
        let mut args = self.new_window_args_for(&extra);
        if let Some((w, h)) = size {
            // It keeps this window's size (a tab torn off in Safari does).
            args.push(format!("--size={w:.0}x{h:.0}"));
        } else if place.is_none() && self.window.is_maximized() && self.window.fullscreen().is_none() {
            // A maximized window's new window is maximized too, where the desktop puts it.
            args.push("--maximized".to_owned());
        }
        match crate::instance::spawn_window(&args, None) {
            Ok(_) => tracing::info!("tab hand-off: a new window was started for the tab"),
            // No window, so nothing can have adopted it: the tab stays.
            Err(e) => {
                tracing::error!("tab hand-off: starting a new window failed: {e}");
                self.drop_handoff("new window failed");
            }
        }
    }

    /// Forgets the hand-off without touching the tab (it stays in this window).
    pub(super) fn drop_handoff(&mut self, why: &str) {
        if let Some(h) = self.handoff_out.take() {
            tracing::info!(view = ?h.view, why, "tab hand-off: finished, record removed");
            handoff::remove(&h.out.path);
        }
    }

    /// Looks for the receiver's answer; once it is there the source tab closes (and the window,
    /// when it held nothing else). No answer in time keeps the tab.
    pub(super) fn poll_handoff(&mut self) {
        if let Some((at, outcome)) = self.handoff_aid_at
            && Instant::now() >= at
        {
            self.handoff_aid_at = None;
            self.handoff_drag_ended(outcome);
        }
        self.poll_hold();
        self.poll_replays();
        self.poll_reveal();
        if let Some(h) = self.handoff_out.as_mut()
            && !h.marked_ready
            && handoff::state_complete(
                h.history_read,
                h.scroll_read,
                h.cookies_read,
                Instant::now(),
                h.state_deadline,
            )
        {
            h.marked_ready = true;
            if let Err(e) = handoff::mark_ready(&h.out.path) {
                tracing::warn!("tab hand-off: marking the record ready failed: {e}");
            }
        }
        // The dragged tab stays until the button is up (its widget gets the drag).
        if self.bar_drag.is_some() || self.sidebar_drag.is_some() {
            return;
        }
        // A tab offered to another window: `merge_poll` closes it only when that window answered.
        if self.merge_poll() {
            return;
        }
        let Some(h) = &self.handoff_out else { return };
        match h.out.poll(Instant::now()) {
            Wait::Pending => {}
            Wait::TimedOut => self.drop_handoff("no answer"),
            Wait::Answered(ack) => {
                let view = h.view;
                tracing::info!(?view, ?ack, "tab hand-off: answered");
                self.drop_handoff(if ack.closes_source_tab() { "adopted elsewhere" } else { "kept" });
                if ack.closes_source_tab() {
                    self.close_handed_off_tab(view);
                }
            }
        }
    }

    /// The next time the answer should be looked at.
    pub(super) fn handoff_wakeup(&self) -> Option<Instant> {
        let from_replay = self.replays.values().map(|r| r.since + STEP_STALL).min();
        let from_aid = self.handoff_aid_at.map(|(at, _)| at);
        let from_state = self.handoff_out.as_ref().filter(|h| !h.marked_ready).map(|h| h.state_deadline);
        let from_hold = self
            .hold
            .as_ref()
            .map(|_| Instant::now() + Duration::from_millis(u64::from(self.config.tabs.tear_poll_ms.max(1))));
        let from_reveal =
            self.reveal_pending.as_ref().map(|r| (Instant::now() + ANSWER_POLL).min(r.gate.deadline()));
        let from_out = self.handoff_out.as_ref().and_then(|h| h.out.next_check(Instant::now(), ANSWER_POLL));
        let from_merge = self.merge_wakeup();
        [from_replay, from_out, from_aid, from_state, from_reveal, from_hold, from_merge]
            .into_iter()
            .flatten()
            .min()
    }

    pub(super) fn close_handed_off_tab(&mut self, view: ViewId) {
        let Some(index) = self.tabs.index_of(view) else { return };
        if handoff::closes_with_last_tab(self.tabs.len(), self.parked.len(), self.private_window) {
            // Its window held nothing else: it goes with the tab.
            tracing::info!("tab hand-off: the window is empty, closing it");
            self.close_last_tab_quietly(index);
            self.quit_at = Some(Instant::now());
        } else {
            self.close_tab(index);
        }
    }

    // ---- tearing a tab off the strip into a window of its own ----

    /// How a new window can be put under the pointer on this display server.
    fn tear_platform(&mut self) -> TearPlatform {
        if self.pointer_probe.is_none() {
            self.pointer_probe = PointerProbe::connect(&self.window);
        }
        if self.pointer_probe.is_some() { TearPlatform::Follow } else { TearPlatform::OnRelease }
    }

    /// Whether a dragged tab becomes a window of its own like Brave's (see `crate::tabtear`).
    fn tear_wanted(&self) -> bool {
        let tabs = &self.config.tabs;
        tabs.drag_tear_window
            && tabs.drag_handoff
            && !self.is_locked()
            && (!self.private_mode || tabs.drag_handoff_private)
    }

    /// A tab of the bar or the sidebar is dragged: `start` where it was pressed, `pos` the
    /// pointer (window pt), `torn` off its strip or list.
    pub(super) fn tear_drag(&mut self, view: ViewId, start: Vec2, pos: Vec2, torn: bool) {
        if self.tear.is_none() {
            if !self.tear_wanted() {
                return;
            }
            let platform = self.tear_platform();
            let mut machine = Tear::new(platform, self.config.tabs.drag_prewarm_window);
            let actions = machine.drag_started();
            self.tear = Some(TearOut { machine, view, start, pos, crossed: None });
            self.tear_run(actions);
        }
        let Some(t) = self.tear.as_mut().filter(|t| t.view == view) else { return };
        t.pos = pos;
        let actions = t.machine.zone(torn);
        if !actions.is_empty() && t.crossed.is_none() {
            t.crossed = Some(Instant::now());
            tracing::info!(?view, ?actions, "tab tear: the tab left the strip");
        }
        self.tear_run(actions);
    }

    /// The button went up on a dragged tab. Returns whether the tear took it (a window of its
    /// own: the caller must not reorder or open one itself).
    pub(super) fn tear_released(&mut self, view: ViewId) -> bool {
        let Some(t) = self.tear.as_mut().filter(|t| t.view == view) else { return false };
        let on_strip = t.machine.phase() == TearPhase::Prepared;
        let actions = t.machine.released();
        self.tear_run(actions);
        self.tear = None;
        !on_strip
    }

    /// Escape, or the dragged tab went away.
    pub(super) fn tear_cancelled(&mut self) {
        let Some(t) = self.tear.as_mut() else { return };
        let actions = t.machine.cancelled();
        self.tear_run(actions);
        self.tear = None;
    }

    /// The torn tab's window shows and follows the pointer: no floating copy in this window.
    pub(crate) fn tear_window_shown(&self) -> bool {
        self.tear.as_ref().is_some_and(TearOut::window_shown)
    }

    fn tear_run(&mut self, actions: Vec<TearAction>) {
        for action in actions {
            match action {
                TearAction::Prepare => self.tear_prepare(),
                TearAction::Adopt => self.tear_marker(Marker::Adopt),
                TearAction::Go => {
                    self.tear_marker(Marker::Go);
                    // From now on the answer of the new window is waited for.
                    let wait =
                        Duration::from_millis(u64::from(self.config.tabs.drag_handoff_new_window_ack_ms));
                    if let Some(h) = &mut self.handoff_out {
                        h.out.ended(Instant::now(), wait);
                    }
                }
                TearAction::Cancel => {
                    self.drop_handoff("the drag ended on the strip");
                }
                TearAction::Merge => {
                    // Not used: a tab torn off is a window of its own, and that window offers
                    // its tab to the window under the pointer (`browser/merge.rs`).
                    tracing::debug!("tab tear: merging is the torn window's part");
                }
            }
        }
    }

    fn tear_marker(&mut self, marker: Marker) {
        let Some(path) = self.handoff_out.as_ref().map(|h| h.out.path.clone()) else { return };
        if let Err(e) = handoff::set_marker(&path, marker) {
            tracing::warn!(?marker, "tab tear: telling the window failed: {e}");
        }
    }

    /// Starts the window process for the tab being dragged: it takes the tab when told.
    fn tear_prepare(&mut self) {
        let Some((view, start)) = self.tear.as_ref().map(|t| (t.view, t.start)) else { return };
        if self.handoff_out.is_some() {
            self.drop_handoff("a tab is torn off");
        }
        let follow = self.tear_platform() == TearPlatform::Follow;
        let Some(path) = self.start_handoff(view, true) else {
            tracing::info!(?view, "tab tear: no hand-off for this tab, it opens a window on release");
            self.tear = None;
            return;
        };
        let private = self.handoff_out.as_ref().is_some_and(|h| h.record.private);
        let mut extra = vec![format!("--adopt-tab={}", path.display()), "--hold-adopt".to_owned()];
        if private {
            extra.push("--private-window".to_owned());
        }
        if follow {
            extra.push(format!("--follow-drag={:.1},{:.1}", start.x, start.y));
        }
        let mut args = self.new_window_args_for(&extra);
        // It keeps this window's size; a maximized one's window is a smaller one when it follows
        // the pointer.
        let inner = self.window.inner_size().to_logical::<f64>(self.window.scale_factor());
        match self.new_window_size() {
            Some((w, h)) => args.push(format!("--size={w:.0}x{h:.0}")),
            None if follow => args.push(format!("--size={:.0}x{:.0}", inner.width * 0.8, inner.height * 0.8)),
            None => args.push("--maximized".to_owned()),
        }
        match crate::instance::spawn_window(&args, None) {
            Ok(pid) => tracing::info!(?view, pid, follow, "tab tear: the window process is starting"),
            Err(e) => {
                tracing::error!("tab tear: starting the window failed: {e}");
                self.drop_handoff("tear window failed");
                self.tear = None;
            }
        }
    }

    // ---- the window that was started for a tab that is being dragged ----

    /// Where a following window goes: the pointer's place on the screen less where the press
    /// was inside the window the tab left.
    fn follow_place(&mut self) -> Option<(i32, i32)> {
        let grab = self.hold.as_ref()?.follow?;
        if self.pointer_probe.is_none() {
            self.pointer_probe = PointerProbe::connect(&self.window);
        }
        let ((x, y), down) = self.pointer_probe.as_ref()?.global()?;
        down.then(|| crate::tabtear::follow_from_pointer((x, y), grab, self.scale()))
    }

    /// Waits for the source's markers, then follows the pointer until the button goes up.
    fn poll_hold(&mut self) {
        let limit = Duration::from_secs(u64::from(self.config.tabs.tear_hold_limit_s));
        let Some(h) = &self.hold else { return };
        if !h.adopted {
            let source_gone =
                handoff::source_pid(&h.path).is_some_and(|pid| !crate::instance::pid_alive(pid));
            if !h.path.exists() || source_gone || h.since.elapsed() > limit {
                tracing::info!("tab tear: the drag ended without this window, quitting");
                self.hold = None;
                self.quit_at = Some(Instant::now());
                return;
            }
            if handoff::has_marker(&h.path, Marker::Adopt) {
                let path = h.path.clone();
                if let Some(h) = self.hold.as_mut() {
                    h.adopted = true;
                }
                let started = Instant::now();
                if self.adopt_at_startup(&path) {
                    tracing::info!(
                        took_ms = started.elapsed().as_millis() as u64,
                        "tab tear: the window took the tab"
                    );
                } else {
                    self.hold = None;
                    self.quit_at = Some(Instant::now());
                }
            }
            return;
        }
        if !h.shown {
            return;
        }
        // Shown and following: under the pointer until the button goes up, unless that is over
        // another window's tab strip (it hides there, the strip shows the slot, and letting go
        // offers the tab to that window).
        if self.merge_poll() {
            return;
        }
        let grab = self.hold.as_ref().and_then(|h| h.follow);
        if self.pointer_probe.is_none() {
            self.pointer_probe = PointerProbe::connect(&self.window);
        }
        let global = self.pointer_probe.as_ref().and_then(PointerProbe::global);
        if let Some((p, true)) = global {
            if !self.merge_pointer(p, true)
                && let Some(grab) = grab
            {
                let place = crate::tabtear::follow_from_pointer(p, grab, self.scale());
                self.window.set_outer_position(winit::dpi::PhysicalPosition::new(place.0, place.1));
            }
            return;
        }
        if self.merge_release() {
            return;
        }
        tracing::info!("tab tear: the button is up, the window stays here");
        self.hold = None;
        self.merge_run = None;
    }

    // ---- receiving ----

    /// A record was dropped on this window at `at` (window coordinates, when known).
    pub(super) fn adopt_handoff(&mut self, path: &std::path::Path, at: Option<Vec2>, replace_blank: bool) {
        if handoff::read_ack(path).is_some() {
            return;
        }
        let Some(record) = handoff::read_record(path) else {
            tracing::warn!(path = %path.display(), "tab hand-off: unreadable record");
            let _ = handoff::write_ack(path, Ack::Failed);
            return;
        };
        // A private tab only goes among private tabs and a normal one among normal ones; a
        // locked private window still takes its tab (the lock screen covers it).
        let window = handoff::Window {
            account: &self.account_id,
            pid: std::process::id(),
            private_shown: self.private_mode,
        };
        let verdict = handoff::admit(&record, &window);
        if let handoff::Verdict::Refuse(why) = verdict {
            tracing::info!(?why, "tab hand-off: not for this window");
            let _ = handoff::write_ack(path, Ack::Failed);
            return;
        }
        let mine = verdict == handoff::Verdict::Reorder;
        let target = at.and_then(|p| self.drop_target(p));
        let index = target.map_or(usize::MAX, |t| if t.private { usize::MAX } else { t.index });
        if mine {
            // Dropped back on the window it came from: a reorder, nothing moves between windows.
            let view = ViewId(record.view);
            let Some(from) = self.tabs.index_of(view) else {
                let _ = handoff::write_ack(path, Ack::Failed);
                return;
            };
            let moved = if self.tabs.all()[from].pinned {
                self.tabs.move_tab(from, index)
            } else {
                self.tabs.place(from, index, target.and_then(|t| t.tab_group)).is_some()
            };
            tracing::info!(?view, from, to = index, moved, "tab hand-off: dropped back on its own window");
            self.tabs_changed = true;
            let _ = handoff::write_ack(path, Ack::Reordered);
            return;
        }
        let startup = replace_blank;
        let ack = match self.open_adopted_tab(&record, index, replace_blank) {
            Ok(()) => Ack::Adopted,
            Err(e) => {
                tracing::error!("tab hand-off: opening the tab failed: {e:#}");
                Ack::Failed
            }
        };
        // The cookies are in this window's profile now: off the disk at once.
        handoff::strip_cookies(path);
        if startup
            && ack == Ack::Adopted
            && let Some(view) = self.last_adopted
        {
            // The window stays unseen until the tab shows its page; then the source is answered.
            let timeout = Duration::from_millis(u64::from(self.config.tabs.new_window_reveal_timeout_ms));
            let settle = Duration::from_millis(u64::from(self.config.tabs.new_window_reveal_settle_ms));
            // A window of a torn-off tab shows as soon as it is told to, its page fills in.
            let gate = if self.hold.is_some() {
                let settle = Duration::from_millis(u64::from(self.config.tabs.tear_reveal_settle_ms));
                handoff::Reveal::eager(Instant::now(), timeout, settle)
            } else {
                handoff::Reveal::new(Instant::now(), timeout, settle)
            };
            self.reveal_pending = Some(PendingReveal { gate, view, record: path.to_path_buf() });
            return;
        }
        if let Err(e) = handoff::write_ack(path, ack) {
            // The source cannot learn that it was adopted: it keeps its tab, and so would we
            // have a duplicate. Take ours back out.
            tracing::error!("tab hand-off: the answer could not be written: {e}");
            if ack == Ack::Adopted {
                self.close_adopted_after_failed_ack();
            }
        }
    }

    fn open_adopted_tab(&mut self, record: &Record, index: usize, replace_blank: bool) -> Result<()> {
        let mut record = record.clone();
        if !self.config.tabs.drag_handoff_history {
            record.history.clear();
            record.current = 0;
        }
        record.limit_history(self.config.tabs.drag_handoff_history_max as usize);
        let replay = Replay::new(&record);
        let first = replay.as_ref().and_then(Replay::first_url).unwrap_or(&record.url).to_owned();
        if self.config.tabs.drag_handoff_cookies && !record.cookies.is_empty() {
            self.engine.set_cookies(record.private, &record.cookies);
        }
        let view = self.engine.create_view(&first, self.view_size(), record.private)?;
        let previous = self.tabs.active().map(|t| t.view);
        let mut tab = Tab::new(view, &first);
        tab.private = record.private;
        tab.title.clone_from(&record.title);
        tab.pinned = record.pinned;
        tab.muted = record.muted;
        if record.zoom.abs() > 1e-6 {
            tab.zoom = record.zoom;
        }
        if record.muted {
            self.engine.set_audio_muted(view, true);
        }
        // The shown group is the tab's own kind (`handoff::admit`).
        self.tabs.insert_at(index, tab, true);
        self.on_active_changed(previous);
        if let Some(replay) = replay {
            self.replays.insert(view, ReplayRun { replay, armed: false, since: Instant::now() });
        }
        if replace_blank {
            self.close_blank_start_tab(view, record.private);
        }
        self.tab_hold = None;
        self.tabs_changed = true;
        self.last_adopted = Some(view);
        tracing::info!(?view, url = %first, history = record.history.len(), "tab hand-off: tab adopted");
        Ok(())
    }

    /// A new window made for a dropped tab starts with the start page: it goes once the tab is in.
    fn close_blank_start_tab(&mut self, keep: ViewId, private: bool) {
        let blank = self.tabs.all().iter().position(|t| {
            t.view != keep && t.private == private && (is_home_url(&t.url) || t.url == "about:blank")
        });
        if let Some(index) = blank
            && self.tabs.len() > 1
            && let Some(tab) = self.tabs.remove(index)
        {
            self.engine.close_view(tab.view);
        }
    }

    fn close_adopted_after_failed_ack(&mut self) {
        if let Some(view) = self.last_adopted.take()
            && let Some(index) = self.tabs.index_of(view)
            && self.tabs.len() > 1
        {
            self.close_tab(index);
        }
    }

    /// A window started with `--adopt-tab=PATH` takes its tab while it is created, before its
    /// first frame: the tab is its only tab. Returns whether it did (else the window starts as
    /// usual). The source gets its answer once the window shows the tab (`poll_reveal`).
    pub(super) fn adopt_at_startup(&mut self, path: &std::path::Path) -> bool {
        if !self.config.tabs.drag_handoff {
            let _ = handoff::write_ack(path, Ack::Failed);
            return false;
        }
        // The source marks the record when it has the tab's history, scroll position and
        // cookies (its wait is shorter than a process start in nearly all cases).
        let wait = Duration::from_millis(u64::from(self.config.tabs.new_window_state_wait_ms) + 1500);
        if !handoff::wait_ready(path, wait, Duration::from_millis(10)) {
            tracing::warn!("tab hand-off: the record was not marked ready in time; taking it as it is");
        }
        let toggled = self.private_window && !self.private_mode;
        if toggled {
            self.toggle_private_mode();
        }
        self.adopt_handoff(path, None, true);
        let adopted = self.reveal_pending.is_some();
        if !adopted && toggled {
            self.toggle_private_mode();
        }
        adopted
    }

    /// Shows a window made for a tab once the tab has its page (or the timeout passed), and
    /// answers the source then: its tab goes at the moment this window appears.
    pub(super) fn poll_reveal(&mut self) {
        let Some(pending) = &self.reveal_pending else { return };
        // A window of a torn-off tab waits for the source's go.
        if self.hold.as_ref().is_some_and(|h| !handoff::has_marker(&h.path, Marker::Go)) {
            return;
        }
        let view = pending.view;
        let has_picture = self.engine.frame(view).is_some();
        let loading = find_tab(&self.tabs, &self.parked, view).is_none_or(|t| t.loading)
            || self.replays.contains_key(&view);
        if !pending.gate.due(Instant::now(), has_picture, loading) {
            return;
        }
        let Some(pending) = self.reveal_pending.take() else { return };
        // Following the pointer: it is put under it before it shows.
        if let Some(place) = self.follow_place() {
            self.window.set_outer_position(winit::dpi::PhysicalPosition::new(place.0, place.1));
        }
        self.window.set_visible(true);
        if let Some(h) = self.hold.as_mut() {
            h.shown = true;
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::SystemTime::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis());
            let torn_ms = handoff::marker_time(&h.path, Marker::Go);
            tracing::info!(
                after_go_ms = torn_ms.map(|t| now_ms.saturating_sub(t) as u64),
                follows = h.follow.is_some(),
                "tab tear: the window is shown"
            );
            if h.follow.is_none() {
                self.hold = None;
            }
        }
        self.tabs_changed = true;
        if let Some(delay) = self.capture_at_reveal.take()
            && let Some((_, at)) = &mut self.capture
        {
            *at = Instant::now() + delay;
        }
        self.request_redraw();
        tracing::info!(?view, "tab hand-off: the new window shows its tab, answering the source");
        if let Err(e) = handoff::write_ack(&pending.record, Ack::Adopted) {
            tracing::error!("tab hand-off: the answer could not be written: {e}");
            self.close_adopted_after_failed_ack();
        }
    }

    /// Where a tab dropped at `p` goes: its place among the bar's or the sidebar's tabs.
    fn drop_target(&self, p: Vec2) -> Option<Target> {
        // No tab of this window is "the source": a view that is not in the lists.
        let nobody = ViewId(u32::MAX);
        let sidebar = self.ui.frame(self.chrome.sidebar_node());
        if sidebar.contains(p) && sidebar.size.x > 1.0 {
            return Some(sidebar_target(&self.chrome.sidebar_layout(&self.ui), nobody, p.y));
        }
        let items = self.bar_tab_rows();
        let (top, bottom) = items.iter().fold((f32::MAX, f32::MIN), |(t, b), r| {
            (t.min(r.frame.origin.y), b.max(r.frame.origin.y + r.frame.size.y))
        });
        if items.is_empty() || p.y < top - 16.0 || p.y > bottom + 16.0 {
            return None;
        }
        let (index, tab_group) = bar_target(&items, nobody, None, p.x);
        tracing::debug!(
            ?p,
            centres = ?items.iter().map(|r| (r.index, r.frame.center().x)).collect::<Vec<_>>(),
            index,
            "tab hand-off: drop place in the bar"
        );
        Some(Target { private: false, index, tab_group, on_header: false })
    }

    // ---- rebuilding the list ----

    /// A loading state of an adopted tab: its next restore step when a load that we started ended.
    pub(super) fn replay_loading(&mut self, view: ViewId, loading: bool) {
        let Some(run) = self.replays.get_mut(&view) else { return };
        if loading {
            run.armed = true;
            run.since = Instant::now();
        } else if run.armed {
            self.replay_step(view);
        }
    }

    fn poll_replays(&mut self) {
        let stalled: Vec<ViewId> =
            self.replays.iter().filter(|(_, r)| r.since.elapsed() >= STEP_STALL).map(|(v, _)| *v).collect();
        for view in stalled {
            tracing::debug!(?view, "tab hand-off: a restore step stalled, going on");
            self.replay_step(view);
        }
    }

    fn replay_step(&mut self, view: ViewId) {
        if self.tabs.index_of(view).is_none() && self.parked.index_of(view).is_none() {
            self.replays.remove(&view);
            return;
        }
        let Some(run) = self.replays.get_mut(&view) else { return };
        run.armed = false;
        run.since = Instant::now();
        let step = run.replay.next();
        tracing::debug!(?view, ?step, "tab hand-off: restore step");
        match step {
            Step::Navigate(url) => self.engine.navigate(view, &url),
            Step::Back => self.engine.go_back(view),
            Step::Scroll(x, y) => {
                self.engine.run_script(view, &handoff::scroll_script(x, y), false);
                self.replays.remove(&view);
            }
            Step::Done => {
                self.replays.remove(&view);
            }
        }
    }

    /// The command line of a new window of this account (`extra` switches go first).
    fn new_window_args_for(&self, extra: &[String]) -> Vec<String> {
        let mut args = crate::instance::new_window_args(&self.account_id, None, &[]);
        args.extend(extra.iter().cloned());
        args
    }
}

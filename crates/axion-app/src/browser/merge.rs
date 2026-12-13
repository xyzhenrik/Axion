//! The browser's side of dropping a tab on another window of the account (see
//! `crate::window_registry`): publishing this window's place, answering a tab that hovers over
//! its strip or is offered to it, and, for the window that drags a tab, finding the window under
//! the pointer, telling it and offering the tab.

use std::path::Path;

use super::*;
use crate::window_registry::{self as reg, Action as MergeAction, Msg};

/// This window's entry in the registry.
pub(super) struct Registry {
    publisher: reg::Publisher,
    dir: PathBuf,
    /// Something that is published (place, size, zones, focus) may have changed.
    dirty: bool,
    /// The other windows as read from the files, and when.
    others: Option<(Instant, Vec<reg::Geometry>)>,
}

impl Registry {
    pub(super) fn new(profile: &Path, every: Duration) -> Self {
        Self { publisher: reg::Publisher::new(every), dir: reg::dir(profile), dirty: true, others: None }
    }
}

/// A tab of this window is dragged over other windows (or let go over one).
pub(super) struct MergeRun {
    machine: reg::Merge,
    /// The window is hidden while the tab is over another window's strip (it would cover the
    /// slot).
    hidden: bool,
    /// Test aid (`AXION_MERGE_AID`): the pointer does not come from the display server.
    aid: Option<(i32, i32)>,
}

pub(super) fn epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// `AXION_MERGE_AID=S` in an extra window (`member`): the first stage of the aid runs S seconds
/// after the window started.
pub(super) fn aid_from_env(member: bool) -> Option<(Instant, u8)> {
    let seconds: f32 = std::env::var("AXION_MERGE_AID").ok()?.parse().ok()?;
    member.then(|| (Instant::now() + Duration::from_secs_f32(seconds.max(0.0)), 0))
}

impl Browser {
    /// The registry's entry may be stale (the window moved, resized, took the focus, laid out
    /// again).
    pub(super) fn mark_registry_dirty(&mut self) {
        if let Some(r) = &mut self.window_registry {
            r.dirty = true;
        }
    }

    /// Where dropping a tab inserts it, in window pt: the tab bar's row (the strip, or the
    /// toolbar's for the compact bar) and the sidebar.
    fn drop_zones(&self) -> Vec<reg::Zone> {
        let mut zones = Vec::new();
        let zone =
            |f: axion_compositor::Rect| reg::Zone { x: f.origin.x, y: f.origin.y, w: f.size.x, h: f.size.y };
        let slot = if self.config.layout.tab_bar == axion_config::TabBarStyle::Separate {
            crate::chrome::KitSlot::TabBar
        } else {
            crate::chrome::KitSlot::Toolbar
        };
        let bar = self
            .chrome
            .kit_slot(&self.ui, slot)
            .or_else(|| self.chrome.kit_slot(&self.ui, crate::chrome::KitSlot::Toolbar));
        zones.extend(bar.filter(|f| f.size.x > 1.0 && f.size.y > 1.0).map(zone));
        let sidebar = self.ui.frame(self.chrome.sidebar_node());
        if sidebar.size.x > 1.0 && sidebar.size.y > 1.0 {
            zones.push(zone(sidebar));
        }
        zones
    }

    /// This window as the others see it; `None` where the display server does not say where
    /// windows are (native Wayland).
    fn window_geometry(&self) -> Option<reg::Geometry> {
        let origin = self.window.inner_position().ok()?;
        let size = self.window.inner_size();
        // A minimized window takes no tab (test runs, which keep their windows minimized so
        // they never cover the desktop, count as open: `AXION_NO_FOCUS`).
        let minimized = self.window.is_minimized() == Some(true) && focus_allowed();
        let open = !self.is_locked()
            && !minimized
            && self.window.is_visible() != Some(false)
            && self.hold.is_none()
            && self.reveal_pending.is_none()
            && self.merge_run.is_none();
        Some(reg::Geometry {
            pid: std::process::id(),
            account: self.account_id.clone(),
            private: self.private_mode,
            hub: self.window_profile.is_none(),
            origin: (origin.x, origin.y),
            size: (size.width, size.height),
            scale: self.scale(),
            zones: self.drop_zones(),
            focused_at: self.focused_at_ms,
            open,
        })
    }

    /// Publishes this window's place when it changed (called every pump) and handles what the
    /// other windows said.
    pub(super) fn pump_window_registry(&mut self) {
        self.pump_incoming();
        if self.window_registry.is_none() {
            return;
        }
        if !self.config.tabs.drop_on_other_windows {
            return;
        }
        if !self.window_registry.as_ref().is_some_and(|r| r.dirty) {
            return;
        }
        let every = Duration::from_millis(u64::from(self.config.tabs.window_geometry_ms));
        let geometry = self.window_geometry();
        let Some(r) = &mut self.window_registry else { return };
        r.publisher.set_interval(every);
        let Some(g) = geometry else {
            if r.dirty {
                tracing::debug!("window registry: no window geometry on this display server");
            }
            r.dirty = false;
            return;
        };
        if r.publisher.same(&g) {
            r.dirty = false;
        } else if r.publisher.due(&g, Instant::now()) {
            r.dirty = false;
            match reg::publish(&r.dir, &g) {
                Ok(()) => tracing::debug!(?g, "window registry: published"),
                Err(e) => tracing::debug!("window registry: publishing failed: {e}"),
            }
        }
    }

    /// The window goes: its entry goes.
    pub(super) fn withdraw_window(&self) {
        if let Some(r) = &self.window_registry {
            reg::withdraw(&r.dir, std::process::id());
        }
    }

    /// When the registry needs a look again (a changed entry waits for the rate limit; a gap
    /// waits to expire; a tab being dragged or offered).
    pub(super) fn merge_wakeup(&self) -> Option<Instant> {
        let now = Instant::now();
        let from_publish = self
            .window_registry
            .as_ref()
            .filter(|r| r.dirty)
            .map(|r| r.publisher.next().map_or(now, |at| at.max(now)));
        let timeout = Duration::from_millis(u64::from(self.config.tabs.merge_hover_timeout_ms));
        let from_gap = self.incoming.as_ref().map(|i| i.seen + timeout);
        let from_run = self.merge_run.as_ref().and_then(|m| m.machine.next_check(now));
        [from_publish, from_gap, from_run].into_iter().flatten().min()
    }

    // ---- receiving ----

    fn pump_incoming(&mut self) {
        let now = Instant::now();
        let lines = self.launches.as_ref().map(crate::instance::Inbox::drain_window).unwrap_or_default();
        for line in lines {
            let Some(msg) = Msg::decode(&line) else { continue };
            // A locked window shows nothing and takes nothing.
            if self.is_locked() || !self.config.tabs.drop_on_other_windows {
                continue;
            }
            match reg::receive(self.incoming.as_ref(), msg, now) {
                Some(reg::Reaction::ShowGap(incoming)) => {
                    self.incoming = Some(incoming);
                    self.request_redraw();
                }
                Some(reg::Reaction::HideGap) => {
                    self.incoming = None;
                    self.request_redraw();
                }
                Some(reg::Reaction::Adopt { record, at }) => {
                    self.incoming = None;
                    self.adopt_offered(&record, at);
                    self.request_redraw();
                }
                None => {}
            }
        }
        let timeout = Duration::from_millis(u64::from(self.config.tabs.merge_hover_timeout_ms));
        if self.incoming.as_ref().is_some_and(|i| i.expired(now, timeout)) {
            tracing::debug!("tab merge: the hovering tab stopped reporting, closing the gap");
            self.incoming = None;
            self.request_redraw();
        }
    }

    /// A tab was let go over this window's strip: adopts its record there. Only records of this
    /// account's hand-off directory count; `adopt_handoff` refuses what does not belong (a
    /// private tab among normal ones and the other way round) and writes the answer.
    fn adopt_offered(&mut self, record: &Path, at: (f32, f32)) {
        if !crate::handoff::is_record(record, &self.handoff_dir) {
            tracing::warn!(path = %record.display(), "tab merge: not a record of this account, ignored");
            return;
        }
        tracing::info!(path = %record.display(), ?at, "tab merge: a tab was dropped on this window");
        self.adopt_handoff(record, Some(Vec2::new(at.0, at.1)), false);
        if focus_allowed() {
            self.window.focus_window();
        }
    }

    // ---- dragging ----

    /// The window under the screen point `p` whose tab zone it is over, from the registry
    /// (read at most every `tabs.window_geometry_ms`).
    fn merge_hit(&mut self, p: (i32, i32)) -> Option<reg::Hit> {
        let every = Duration::from_millis(u64::from(self.config.tabs.window_geometry_ms));
        let r = self.window_registry.as_mut()?;
        let now = Instant::now();
        if r.others.as_ref().is_none_or(|(at, _)| now.duration_since(*at) >= every) {
            r.others = Some((now, reg::read_all(&r.dir, crate::instance::pid_alive)));
        }
        let (_, windows) = r.others.as_ref()?;
        let me = reg::Me { pid: std::process::id(), account: &self.account_id, private: self.private_mode };
        reg::drop_target(windows, p, &me)
    }

    /// Whether a torn-off window may be dropped on another one (the pointer's place on the
    /// screen is known and the registry runs).
    fn merge_possible(&self) -> bool {
        self.config.tabs.drop_on_other_windows && self.window_registry.is_some() && !self.is_locked()
    }

    fn merge_machine(&self) -> reg::Merge {
        let tabs = &self.config.tabs;
        reg::Merge::new(
            Duration::from_millis(u64::from(tabs.merge_hover_ms)),
            Duration::from_millis(u64::from(tabs.merge_hover_timeout_ms / 3)),
            Duration::from_millis(u64::from(tabs.merge_ready_wait_ms)),
            Duration::from_millis(u64::from(tabs.drag_handoff_ack_ms)),
        )
    }

    /// The pointer of a window that follows it (or the aid's) is at `p` with the button down.
    /// Returns whether the window is hidden (over another window's strip): it must not follow.
    pub(super) fn merge_pointer(&mut self, p: (i32, i32), hide: bool) -> bool {
        if !self.merge_possible() {
            return false;
        }
        let hit = self.merge_hit(p);
        if self.merge_run.is_none() && hit.is_none() {
            return false;
        }
        if self.merge_run.is_none() {
            self.merge_run = Some(MergeRun { machine: self.merge_machine(), hidden: false, aid: None });
        }
        let Some(run) = self.merge_run.as_mut() else { return false };
        if run.machine.in_flight() {
            return run.hidden;
        }
        let actions = run.machine.pointer(hit, Instant::now());
        self.merge_run_actions(actions);
        let Some(run) = self.merge_run.as_mut() else { return false };
        let hovering = run.machine.hovering().is_some();
        let was_hidden = run.hidden;
        // The aid has no window to get out of the way.
        run.hidden = hovering && hide;
        let hidden = run.hidden;
        if hidden && !was_hidden {
            self.window.set_visible(false);
            tracing::info!("tab merge: over another window's strip, this window hides");
        } else if !hidden && was_hidden {
            self.window.set_visible(true);
            self.drop_handoff("left the other window's strip");
        }
        if !hovering && !hidden && !self.merge_run.as_ref().is_some_and(|m| m.machine.in_flight()) {
            self.merge_run = None;
        }
        hidden
    }

    /// The button went up at the pointer's last place. Returns whether the tab was let go over
    /// another window's strip (offered to it: this window waits for the answer).
    pub(super) fn merge_release(&mut self) -> bool {
        let ready = self.handoff_out.as_ref().is_some_and(|h| h.marked_ready);
        let Some(run) = self.merge_run.as_mut() else { return false };
        let actions = run.machine.released(ready, Instant::now());
        self.merge_run_actions(actions);
        self.merge_run.as_ref().is_some_and(|m| m.machine.in_flight())
    }

    /// Looks at an offered tab: sends it once its record is complete, and says what became of
    /// it (the receiver's answer, or none in time). Returns whether a merge is still in flight.
    pub(super) fn merge_poll(&mut self) -> bool {
        let Some(run) = self.merge_run.as_mut() else { return false };
        if !run.machine.in_flight() {
            return false;
        }
        let now = Instant::now();
        let ready = self.handoff_out.as_ref().is_some_and(|h| h.marked_ready);
        let mut actions = run.machine.poll(ready, now);
        if let Some(h) = &self.handoff_out
            && let crate::handoff::Wait::Answered(ack) = h.out.poll(now)
        {
            tracing::info!(?ack, "tab merge: the other window answered");
            if let Some(run) = self.merge_run.as_mut() {
                actions.extend(run.machine.answered(ack.closes_source_tab()));
            }
        }
        self.merge_run_actions(actions);
        self.merge_run.is_some()
    }

    fn merge_run_actions(&mut self, actions: Vec<MergeAction>) {
        let from = std::process::id();
        for action in actions {
            match action {
                MergeAction::Hover(hit) => {
                    if self.handoff_out.is_none() {
                        // The tab's state is read now, so it is there when the button goes up.
                        let Some(view) = self.active_view() else { continue };
                        if self.start_handoff(view, false).is_none() {
                            tracing::info!("tab merge: no hand-off for this tab, it stays a window");
                            if let Some(run) = &mut self.merge_run {
                                let _ = run.machine.cancelled();
                            }
                            continue;
                        }
                    }
                    let title = self.tabs.active().map(|t| t.label()).unwrap_or_default();
                    self.send_merge(&hit, &Msg::Hover { from, at: hit.at, title });
                }
                MergeAction::HoverEnd(pid) => self.send_merge_to(pid, None, &Msg::HoverEnd { from }),
                MergeAction::Offer(hit) => {
                    let Some(path) = self.handoff_out.as_ref().map(|h| h.out.path.clone()) else {
                        if let Some(run) = &mut self.merge_run {
                            let _ = run.machine.answered(false);
                        }
                        continue;
                    };
                    let wait = Duration::from_millis(u64::from(self.config.tabs.drag_handoff_ack_ms));
                    if let Some(h) = &mut self.handoff_out {
                        h.out.ended(Instant::now(), wait);
                    }
                    tracing::info!(pid = hit.pid, at = ?hit.at, "tab merge: offering the tab");
                    self.send_merge(
                        &hit,
                        &Msg::Adopt { from, at: hit.at, record: path.display().to_string() },
                    );
                }
                MergeAction::CloseSource => {
                    tracing::info!("tab merge: the other window has the tab, closing it here");
                    let view = self.handoff_out.as_ref().map(|h| h.view);
                    self.drop_handoff("merged into another window");
                    self.merge_finished(true, view);
                }
                MergeAction::KeepSource => {
                    tracing::info!("tab merge: not taken, the tab stays here");
                    self.drop_handoff("merge not taken");
                    self.merge_finished(false, None);
                }
            }
        }
    }

    fn merge_finished(&mut self, closed: bool, view: Option<ViewId>) {
        let hidden = self.merge_run.take().is_some_and(|m| m.hidden);
        self.hold = None;
        if closed {
            if let Some(view) = view.or_else(|| self.active_view()) {
                self.close_handed_off_tab(view);
            }
            return;
        }
        if hidden {
            self.window.set_visible(true);
        }
        self.request_redraw();
    }

    fn send_merge(&self, hit: &reg::Hit, msg: &Msg) {
        self.send_merge_to(hit.pid, Some(hit.hub), msg);
    }

    /// Sends `msg` to window `pid`: its socket is the instance's when it is the hub (`hub`
    /// known from the registry), else its own. Without that knowledge both are tried.
    fn send_merge_to(&self, pid: u32, hub: Option<bool>, msg: &Msg) {
        let hub = hub.or_else(|| {
            let (_, windows) = self.window_registry.as_ref()?.others.as_ref()?;
            windows.iter().find(|w| w.pid == pid).map(|w| w.hub)
        });
        let socket = match hub {
            Some(true) => crate::instance::socket_path(&self.profile_dir),
            _ => crate::instance::window_socket(&self.profile_dir, pid),
        };
        let line = msg.encode();
        match socket {
            Ok(socket) => {
                if let Err(e) = crate::instance::send_window(&socket, &line) {
                    tracing::debug!(pid, "tab merge: telling the window failed: {e}");
                }
            }
            Err(e) => tracing::debug!(pid, "tab merge: no socket: {e}"),
        }
    }

    // ---- test aid ----

    /// `AXION_MERGE_AID=S` (extra windows only, throwaway profiles): S seconds after it
    /// started this window plays the part of a dragged tab's window without a pointer: it
    /// "hovers" over the strip of the first other window of the account for a moment, lets go
    /// there and, once that window has the tab, closes. Exercises the registry, the messages,
    /// the hand-off and the close end to end.
    pub(super) fn merge_aid(&mut self) {
        let Some((at, stage)) = self.merge_aid_at else { return };
        let now = Instant::now();
        // The pointer rests over the strip: it is reported again like a real one.
        if stage == 1
            && let Some(p) = self.merge_run.as_ref().and_then(|m| m.aid)
        {
            self.merge_pointer_aid(p);
        }
        if now < at {
            return;
        }
        match stage {
            0 => {
                let Some(r) = &self.window_registry else { return };
                let windows = reg::read_all(&r.dir, crate::instance::pid_alive);
                let me = std::process::id();
                let Some(target) = windows.iter().find(|w| w.pid != me && w.open && !w.zones.is_empty())
                else {
                    tracing::info!(?windows, "tab merge aid: no window to hover over yet");
                    self.merge_aid_at = Some((now + Duration::from_millis(1000), 0));
                    return;
                };
                // The middle of the target's first zone, on the screen.
                let z = target.zones[0];
                let p = (
                    target.origin.0 + ((z.x + z.w * 0.5) * target.scale) as i32,
                    target.origin.1 + ((z.y + z.h * 0.5) * target.scale) as i32,
                );
                tracing::info!(?p, pid = target.pid, "tab merge aid: hovering over the other window");
                // `AXION_MERGE_HOLD=MS`: how long the "pointer" stays over the strip (for a screenshot
                // of the other window while the gap is open).
                let hold =
                    std::env::var("AXION_MERGE_HOLD").ok().and_then(|v| v.parse().ok()).unwrap_or(1500);
                self.merge_aid_at = Some((now + Duration::from_millis(hold), 1));
                self.merge_run = None;
                if let Some(r) = self.window_registry.as_mut() {
                    r.others = None;
                }
                let hidden = self.merge_pointer_aid(p);
                tracing::info!(hidden, "tab merge aid: hovering");
                if let Some(run) = &mut self.merge_run {
                    run.aid = Some(p);
                }
            }
            1 => {
                self.merge_aid_at = Some((now + Duration::from_secs(3600), 2));
                let offered = self.merge_release();
                tracing::info!(offered, "tab merge aid: let go");
            }
            _ => {}
        }
    }

    /// Like [`Self::merge_pointer`], for the aid: the hit comes from the registry as for a
    /// real pointer, and the window is not hidden (it has no pointer to follow).
    fn merge_pointer_aid(&mut self, p: (i32, i32)) -> bool {
        self.merge_pointer(p, false)
    }
}

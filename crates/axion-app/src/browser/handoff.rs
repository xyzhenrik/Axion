//! The browser's side of "Open Tab in New Window" (see `crate::handoff`): writing the record of
//! the tab, starting the new window, waiting for its answer, adopting a record at startup, and
//! rebuilding the adopted tab's back/forward list.

use super::*;
use crate::handoff::{self, Ack, Record, Replay, Step, Wait};

/// How often the answer to a hand-off is looked for once the drag has ended.
const ANSWER_POLL: Duration = Duration::from_millis(100);
/// A restore step that has not finished in this long is taken as done (a page that never
/// reports the end of its load, a history navigation that did not load).
const STEP_STALL: Duration = Duration::from_secs(12);

/// A tab that is handed to a new window with its state: kept until the window answers.
pub(super) struct HandoffOut {
    pub(super) out: handoff::Outgoing,
    record: Record,
    pub(super) view: ViewId,
    /// The back/forward list and scroll position were read (they arrive a moment after the
    /// drag starts); the record is rewritten with each.
    history_read: bool,
    /// Where the new window goes (outer top-left, physical px).
    place: Option<(i32, i32)>,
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

impl Browser {
    /// Writes the record of the tab that is about to move to a new window and asks the engine
    /// for what it needs (history, scroll position). `None` when hand-off is off, the tab is
    /// private, or the record cannot be written (the new window then just opens the address).
    pub(super) fn start_handoff(&mut self, view: ViewId) -> Option<PathBuf> {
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
            history_read: !self.config.tabs.drag_handoff_history,
            place: None,
            scroll_read: false,
            cookies_read: !self.config.tabs.drag_handoff_cookies,
            state_deadline: Instant::now()
                + Duration::from_millis(u64::from(self.config.tabs.new_window_state_wait_ms)),
            marked_ready: false,
        });
        Some(path)
    }

    /// The place of a window opened beside this one (outer top-left, physical px): this
    /// window's, moved right and down by `tabs.new_window_offset`.
    pub(super) fn offset_place(&self) -> Option<(i32, i32)> {
        let origin = self.window.outer_position().ok()?;
        let d = (self.config.tabs.new_window_offset.max(0.0) * self.scale()).round() as i32;
        Some((origin.x + d, origin.y + d))
    }

    /// Opens tab `view` (of the private tabs or the normal ones) in a window of its own ("Open
    /// Tab in New Window"). It travels with its state (history, scroll position, cookies) by
    /// hand-off, a private tab into a private window, and closes here once the new window has
    /// it. Without hand-off the new window opens its address and the tab closes at once (a
    /// private tab stays: it never leaves without its state).
    pub(super) fn open_tab_in_new_window(&mut self, view: ViewId, private: bool) {
        if self.is_locked() {
            return;
        }
        crate::nwtrace::click();
        crate::nwtrace::mark("src.click");
        if private != self.private_mode {
            self.show_group(private);
        }
        let Some(tab) = find_tab(&self.tabs, &self.parked, view).cloned() else { return };
        // `window.in_process`: the window opens in this process and the tab moves into it
        // with its page (`windows.rs`).
        if self.windows_in_process() {
            tracing::info!(?view, "open tab in new window: moving it to a window of this process");
            self.request_window(super::windows::WindowRequest::AdoptTab { view, private });
            return;
        }
        if self.handoff_out.is_some() {
            // One hand-off at a time: the earlier one keeps its tab.
            self.drop_handoff("another tab is opened in a new window");
        }
        // The window opens a little right and down from this one, where the display server lets
        // a window be placed.
        let place = self.offset_place();
        if self.start_handoff(view).is_some() {
            if let Some(h) = &mut self.handoff_out {
                h.place = place;
            }
            // The new window starts at once (its process takes a while to come up); the back/
            // forward list, scroll position and cookies arrive meanwhile, and the record is
            // marked ready for it to take (`poll_handoff`).
            self.handoff_aid_at = Some(Instant::now());
            crate::nwtrace::mark("src.record_written");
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
        crate::nwtrace::mark("src.history_read");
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
        crate::nwtrace::mark("src.cookies_read");
        tracing::info!(?view, cookies = h.record.cookies.len(), "tab hand-off: cookies read");
        self.rewrite_handoff_record();
    }

    /// A page message may be the scroll position of the dragged tab; true when it was.
    pub(super) fn handoff_scroll(&mut self, view: ViewId, message: &str) -> bool {
        let Some(scroll) = handoff::parse_scroll_report(message) else { return false };
        if let Some(h) = self.handoff_out.as_mut().filter(|h| h.view == view) {
            h.record.scroll = scroll;
            h.scroll_read = true;
            crate::nwtrace::mark("src.scroll_read");
            tracing::info!(?view, ?scroll, "tab hand-off: scroll position read");
            self.rewrite_handoff_record();
        }
        true
    }

    /// Starts the new window that adopts the tab, and waits for its answer.
    fn start_handoff_window(&mut self) {
        let size = self.new_window_size();
        let Some(h) = &mut self.handoff_out else { return };
        let wait = Duration::from_millis(u64::from(self.config.tabs.drag_handoff_new_window_ack_ms));
        h.out.ended(Instant::now(), wait);
        let path = h.out.path.clone();
        let mut extra = vec![format!("--adopt-tab={}", path.display())];
        if h.record.private {
            extra.push("--private-window".to_owned());
        }
        let place = h.place;
        if let Some((x, y)) = place {
            extra.push(format!("--position={x},{y}"));
        }
        let mut args = self.new_window_args_for(&extra);
        if let Some((w, h)) = size {
            // It keeps this window's size.
            args.push(format!("--size={w:.0}x{h:.0}"));
        } else if place.is_none() && self.window.is_maximized() && self.window.fullscreen().is_none() {
            // A maximized window's new window is maximized too, where the desktop puts it.
            args.push("--maximized".to_owned());
        }
        crate::nwtrace::mark("src.spawn");
        let spawned = crate::instance::spawn_window(&args, None);
        crate::nwtrace::mark("src.spawned");
        match spawned {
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
        if let Some(at) = self.handoff_aid_at
            && Instant::now() >= at
        {
            self.handoff_aid_at = None;
            self.start_handoff_window();
        }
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
            crate::nwtrace::mark("src.ready_marked");
            if let Err(e) = handoff::mark_ready(&h.out.path) {
                tracing::warn!("tab hand-off: marking the record ready failed: {e}");
            }
        }
        let Some(h) = &self.handoff_out else { return };
        match h.out.poll(Instant::now()) {
            Wait::Pending => {}
            Wait::TimedOut => self.drop_handoff("no answer"),
            Wait::Answered(ack) => {
                let view = h.view;
                crate::nwtrace::mark("src.ack_read");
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
        let from_aid = self.handoff_aid_at;
        let from_state = self.handoff_out.as_ref().filter(|h| !h.marked_ready).map(|h| h.state_deadline);
        let from_reveal =
            self.reveal_pending.as_ref().map(|r| (Instant::now() + ANSWER_POLL).min(r.gate.deadline()));
        let from_out = self.handoff_out.as_ref().and_then(|h| h.out.next_check(Instant::now(), ANSWER_POLL));
        [from_replay, from_out, from_aid, from_state, from_reveal].into_iter().flatten().min()
    }

    pub(super) fn close_handed_off_tab(&mut self, view: ViewId) {
        let Some(index) = self.tabs.index_of(view) else {
            // A tab of a set that is not shown (handed over from the sidebar): it only closes.
            self.close_tab_in(self.private_mode, view);
            return;
        };
        if handoff::closes_with_last_tab(self.tabs.len(), self.parked.len(), self.private_window) {
            // Its window held nothing else: it goes with the tab.
            tracing::info!("tab hand-off: the window is empty, closing it");
            self.close_last_tab_quietly(index);
            self.quit_at = Some(Instant::now());
        } else {
            self.close_tab(index);
        }
    }

    // ---- receiving ----

    /// Takes the tab of the record at `path` (the window was started for it).
    pub(super) fn adopt_handoff(&mut self, path: &std::path::Path, replace_blank: bool) {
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
        let window = handoff::Window { account: &self.account_id, private_shown: self.private_mode };
        let verdict = handoff::admit(&record, &window);
        if let handoff::Verdict::Refuse(why) = verdict {
            tracing::info!(?why, "tab hand-off: not for this window");
            let _ = handoff::write_ack(path, Ack::Failed);
            return;
        }
        let index = usize::MAX;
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
            let gate = handoff::Reveal::new(Instant::now(), timeout, settle);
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
        crate::nwtrace::mark("adopt.create_view");
        let view = self.engine.create_view(&first, self.view_size(), record.private)?;
        crate::nwtrace::mark("adopt.view_created");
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
        crate::nwtrace::mark("adopt.wait_ready");
        if !handoff::wait_ready(path, wait, Duration::from_millis(10)) {
            tracing::warn!("tab hand-off: the record was not marked ready in time; taking it as it is");
        }
        crate::nwtrace::mark("adopt.record_ready");
        let toggled = self.private_window && !self.private_mode;
        if toggled {
            self.toggle_private_mode();
        }
        self.adopt_handoff(path, true);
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
        let view = pending.view;
        let has_picture = self.engine.frame(view).is_some();
        let loading = find_tab(&self.tabs, &self.parked, view).is_none_or(|t| t.loading)
            || self.replays.contains_key(&view);
        if has_picture {
            crate::nwtrace::mark_once("adopt.first_page_picture");
        }
        if !loading {
            crate::nwtrace::mark_once("adopt.loaded_and_replayed");
        }
        if !pending.gate.due(Instant::now(), has_picture, loading) {
            return;
        }
        let Some(pending) = self.reveal_pending.take() else { return };
        self.window.set_visible(true);
        crate::nwtrace::mark("adopt.reveal");
        self.revealed_trace = crate::nwtrace::enabled();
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
        crate::nwtrace::mark("adopt.replay_step");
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

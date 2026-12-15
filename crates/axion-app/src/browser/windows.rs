//! Several windows in one account process (steps 3-5 of "one process per account",
//! docs/macos/multi-window-plan.md; step 7 removed the old window-per-process path).
//!
//! The `App` loop (`main.rs`) holds every window of the process. A window asks for a new one
//! with a [`WindowRequest`] (it cannot make native windows itself: only the loop can), and the
//! loop opens it in the same iteration ([`Browser::open_requested`]): a winit window and
//! surface on the process's GPU device, a window built by `Browser::open` on the shared
//! process (its own UI trees, compositor and settings copy; no session restore, not the
//! driver). For "Open Tab in New Window" the tab then moves: its engine view changes owner
//! (`ViewOwners`), is resized to the new window's page area and scale and shown there, and the
//! `Tab` with the per-view state of the source window moves along ([`MovedTab`]); the source
//! lets go of it in the same step. The page is never reloaded: Chromium keeps the renderer,
//! the video position, form contents and scroll position. Page frames are textures on the
//! process's one device, so the new window's compositor draws the last frame at once (no copy;
//! dmabuf-imported and uploaded frames alike), stretched until Chromium sends one at the new
//! size.
//!
//! The new window opens with the moved page picture growing from where the page was into its
//! page area while its bars fade in ([`GrowIn`]); what the page waits on (dialogs, file
//! choosers, permission questions, clipboard reads) moves along. Every window publishes its
//! tabs for the others' searches ([`WindowRequest::ShowTab`] brings a chosen one to the
//! front), saves its own `window.toml` (its place, `window_slot`), and launches go to the
//! window used last.
//!
//! Closing a window closes its views; the process quits with its last window. When the driver
//! (the window that runs the process's work and drains the engine) closes, the next window
//! takes the role over with the session bookkeeping ([`Browser::close_window`]). Until the
//! session holds a window list (step 6), it is the driver's tabs.

use super::*;

/// What a window asked the loop to open.
pub(crate) enum WindowRequest {
    /// A window of its own: `urls` (the homepage without any), or a private window. `token`:
    /// the launcher's activation token when another app asked for it (it takes the focus with
    /// it); without one the window was opened by the user here and takes the focus too.
    /// `link`: it is the window links share while a window is fullscreen (see
    /// `process_windows::LinkWindow`).
    Open { urls: Vec<String>, private: bool, token: Option<String>, link: bool },
    /// A window of the last session comes back with its tabs, groups and place.
    Restore { session: Box<axion_store::SessionWindow> },
    /// "Open Tab in New Window": the tab of `view` moves into the new window.
    AdoptTab { view: ViewId, private: bool },
    /// Not a new window: the window that has the tab of `view` comes to the front and shows
    /// it (a search result for a tab of another window).
    ShowTab { view: ViewId },
}

impl WindowRequest {
    /// The view of a [`WindowRequest::ShowTab`].
    pub fn shows_tab(&self) -> Option<ViewId> {
        match self {
            WindowRequest::ShowTab { view } => Some(*view),
            _ => None,
        }
    }
}

/// A new window's size (logical px; `None`: the default), outer position (physical px; `None`:
/// the display server places it) and whether it opens maximized.
type NewWindowPlace = (Option<(f64, f64)>, Option<(i32, i32)>, bool);

/// A tab on its way from one window to another, with what the source window kept about its
/// view (moved by [`Browser::move_view_state`]).
pub(crate) struct MovedTab {
    tab: Tab,
    /// Where its page was on the screen (physical px), where the display server tells
    /// window positions (X11): the new window's picture grows from there.
    from_screen: Option<Rect>,
}

/// The new window's opening animation (`motion.window_grow`): the moved tab's page picture
/// grows from `from` (this window's logical px) into the page area while the bars fade in.
pub(crate) struct GrowIn {
    from: Rect,
    /// The first frame drawn with it (the animation's time starts there, so the first frame
    /// shows the picture exactly where it was).
    started: Option<Instant>,
}

/// A spring's offset (1 at the start, 0 at rest) is this small: the animation is done.
const GROW_SETTLED: f32 = 0.002;

impl GrowIn {
    /// The page picture's rectangle and the bars' opacity `elapsed` seconds in, `None` once
    /// both springs rest. `page` is the page area's rectangle.
    fn at(&self, motion: &axion_config::Motion, page: Rect, elapsed: f32) -> Option<(Rect, f32)> {
        let spring = |t: axion_config::SpringToken| axion_anim::Spring {
            duration: t.duration.max(0.01),
            bounce: t.bounce,
        };
        let (x, _) = spring(motion.window_grow).solve(1.0, 0.0, elapsed);
        let (c, _) = spring(motion.window_grow_chrome).solve(1.0, 0.0, elapsed);
        if x.abs() < GROW_SETTLED && c.abs() < GROW_SETTLED {
            return None;
        }
        let rect = Rect {
            origin: page.origin + (self.from.origin - page.origin) * x,
            size: page.size + (self.from.size - page.size) * x,
        };
        Some((rect, (1.0 - c).clamp(0.0, 1.0)))
    }
}

impl Browser {
    /// Whether this window runs the process's work (and drains the engine for every window).
    pub fn is_driver(&self) -> bool {
        self.drives_process()
    }

    /// Whether `id` is one of this window's native windows (its own, PiP, Document PiP).
    pub fn has_window(&self, id: winit::window::WindowId) -> bool {
        self.is_main_window(id) || self.is_pip_window(id) || self.is_doc_pip_window(id)
    }

    /// Whether this window's exit is the whole app's (Quit, an account switch, an update
    /// restart), not only the window's.
    pub fn quits_app(&self) -> bool {
        self.quit_app || self.relaunch.is_some()
    }

    pub fn set_relaunch(&mut self, relaunch: Relaunch) {
        self.relaunch = Some(relaunch);
    }

    /// The windows this window asked for since the last call.
    pub fn take_window_requests(&mut self) -> Vec<WindowRequest> {
        std::mem::take(&mut self.window_requests)
    }

    /// Asks the loop for a window in this process (see the module docs).
    pub(super) fn request_window(&mut self, request: WindowRequest) {
        crate::nwtrace::mark("inproc.requested");
        self.window_requests.push(request);
        // The loop opens it at the end of this iteration; wake it if it sleeps.
        if let Some(waker) = &self.session_waker {
            waker.wake();
        }
    }

    /// Opens tab `view` (of the private tabs or the normal ones) in a window of its own ("Open
    /// Tab in New Window"): the window opens in this process and the tab moves into it with its
    /// page (a private tab into a private window).
    pub(super) fn open_tab_in_new_window(&mut self, view: ViewId, private: bool) {
        if self.is_locked() {
            return;
        }
        crate::nwtrace::click();
        crate::nwtrace::mark("src.click");
        if private != self.private_mode {
            self.show_group(private);
        }
        if find_tab(&self.tabs, &self.parked, view).is_none() {
            return;
        }
        tracing::info!(?view, "open tab in new window: moving it to a window of this process");
        self.request_window(WindowRequest::AdoptTab { view, private });
    }

    /// The place of a window opened beside this one (outer top-left, physical px): this
    /// window's, moved right and down by `tabs.new_window_offset`.
    pub(super) fn offset_place(&self) -> Option<(i32, i32)> {
        let origin = self.window.outer_position().ok()?;
        let d = (self.config.tabs.new_window_offset.max(0.0) * self.scale()).round() as i32;
        Some((origin.x + d, origin.y + d))
    }

    /// Opens the window `source` asked for, in the process (called by the loop).
    pub fn open_requested(
        event_loop: &ActiveEventLoop,
        source: &mut Browser,
        request: WindowRequest,
    ) -> Result<Browser> {
        let started = Instant::now();
        crate::nwtrace::mark("inproc.open");
        let (urls, private, adopt, token, link, restore) = match request {
            WindowRequest::Open { urls, private, token, link } => (urls, private, None, token, link, None),
            WindowRequest::AdoptTab { view, private } => (Vec::new(), private, Some(view), None, false, None),
            WindowRequest::Restore { session } => (Vec::new(), false, None, None, false, Some(*session)),
            WindowRequest::ShowTab { .. } => anyhow::bail!("showing a tab opens no window"),
        };
        // An adopted tab must still be there (closed meanwhile: no window).
        if let Some(view) = adopt
            && find_tab(&source.tabs, &source.parked, view).is_none()
        {
            anyhow::bail!("the tab to move is gone");
        }
        // A window of the last session opens where it was (clamped to the monitors connected
        // now); any other cascades from the source on its monitor (where the display server
        // lets a client place windows: X11; on Wayland the compositor places it).
        let (size, place, maximized) = match restore.as_ref() {
            Some(session) => source.restored_window_place(event_loop, session),
            None => {
                let size = source.new_window_size();
                let place = source.offset_place().map(|p| source.clamp_to_monitor(p, size));
                let maximized = size.is_none()
                    && place.is_none()
                    && source.window.is_maximized()
                    && source.window.fullscreen().is_none();
                (size, place, maximized)
            }
        };
        let config = source.config.clone();
        let first_window =
            source.process.open_window(event_loop, &config, size, place, maximized, token.as_deref())?;
        let startup = process::Startup {
            accounts_file: true,
            config_file: true,
            keymap: load_keymap(&config),
            first_window,
        };
        // Test aid: `AXION_INPROC_CAPTURE=path.png` saves a screenshot of the window opened in
        // the process `AXION_INPROC_CAPTURE_AFTER_MS` (default 3000) after it opened.
        let capture = std::env::var_os("AXION_INPROC_CAPTURE").map(PathBuf::from);
        let capture_after = Duration::from_millis(
            std::env::var("AXION_INPROC_CAPTURE_AFTER_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(3000),
        );
        let options = Options {
            urls,
            overview: false,
            address: None,
            open: None,
            lead: None,
            capture,
            capture_after,
            size,
            position: place,
            maximized,
            account: None,
            new_window: false,
            private_window: private,
            onboarding: false,
            bench_resize: false,
            waker: source.session_waker.clone(),
            quit_after: None,
            in_process: true,
            // (A restored window takes its tabs below, as an adopting one does.)
            adopting: adopt.is_some() || restore.is_some(),
        };
        let mut browser = Browser::open(&source.process, startup, options)?;
        crate::nwtrace::mark("inproc.window_built");
        // Test aids: `AXION_INPROC_OPEN=a,b` runs `--open` steps in the new window
        // `AXION_INPROC_OPEN_AFTER_MS` (default 2000) after it opened; `AXION_INPROC_QUIT_AFTER_MS`
        // closes it like the user would.
        let env_ms = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok());
        if let Ok(steps) = std::env::var("AXION_INPROC_OPEN") {
            let after = Duration::from_millis(env_ms("AXION_INPROC_OPEN_AFTER_MS").unwrap_or(2000));
            browser.open_at = Some((Instant::now() + after, steps));
        }
        // `AXION_INPROC_FRONT=1`: the new window counts as the one used last (test windows
        // never get the focus), so launches go to it.
        if std::env::var_os("AXION_INPROC_FRONT").is_some() {
            source.process.views.set_front(browser.window_id());
        }
        if let Some(ms) = env_ms("AXION_INPROC_QUIT_AFTER_MS") {
            browser.quit_at = Some(Instant::now() + Duration::from_millis(ms));
        }
        if let Some(view) = adopt {
            let Some(moved) = source.detach_tab(view, &mut browser) else {
                // (Checked above; nothing in between closes tabs.)
                anyhow::bail!("the tab to move is gone");
            };
            let from_screen = moved.from_screen;
            browser.adopt_moved_tab(moved);
            browser.start_grow(from_screen, place);
            crate::nwtrace::mark("inproc.adopted");
            // `AXION_TRACE_NEWWINDOW`: the next present is the new window's first frame.
            browser.revealed_trace = crate::nwtrace::enabled();
        }
        let restored = restore.is_some();
        if let Some(session) = restore {
            browser.restore_window_session(session);
        }
        if link {
            // The links that came while it opened join it as tabs.
            for waited in source.process.windows.link_window_opened(browser.window_id()) {
                source.process.views.forward_launch(browser.window_id(), waited);
            }
        }
        // A restored window does not take the focus (the first window has it).
        if focus_allowed() && !restored {
            match token {
                // A launch's token came with the window (`with_activation_token`).
                Some(_) => {}
                // The user's action in `source`: on Wayland the focused source hands the new
                // window an activation token (it arrives as `ActivationTokenDone`); on X11 the
                // window manager is asked directly.
                None => {
                    source.ask_activation_for(browser.window_id());
                    browser.window.focus_window();
                }
            }
        }
        // A moved tab's window draws its first frame now, where the display server does not
        // pace windows (X11): waiting for the loop's next round would add a refresh of the
        // source's present. (Wayland windows draw on their first frame callback.)
        if adopt.is_some()
            && !browser.server_paced
            && let Err(e) = browser.redraw()
        {
            tracing::warn!("drawing the new window's first frame failed: {e:#}");
        }
        browser.request_redraw();
        source.request_redraw();
        tracing::info!(
            window = browser.window_id().0,
            adopted = ?adopt,
            ms = started.elapsed().as_secs_f32() * 1000.0,
            "opened a window in the process"
        );
        Ok(browser)
    }

    /// A window this window asked for could not be opened: links that waited for it (the
    /// link window) open here instead, as tabs (asking for a window again could fail again).
    pub fn window_open_failed(&mut self) {
        for waited in self.process.windows.link_window_failed() {
            for url in &waited.urls {
                if let Err(e) = self.open_tab(url, false) {
                    tracing::warn!(%url, "could not open a link that waited for its window: {e:#}");
                }
            }
        }
    }

    /// Where a window of the last session opens: its saved size and place, clamped to the
    /// monitors connected now (as the first window's `window.toml`), maximized if it was.
    /// Without a saved place it cascades from this window.
    fn restored_window_place(
        &self,
        event_loop: &ActiveEventLoop,
        session: &axion_store::SessionWindow,
    ) -> NewWindowPlace {
        let cascade = || {
            let size = self.new_window_size();
            (size, self.offset_place().map(|p| self.clamp_to_monitor(p, size)))
        };
        let Some(bounds) = session.bounds.filter(|_| self.config.window.restore_geometry) else {
            let (size, place) = cascade();
            return (size, place, false);
        };
        let mut saved = axion_config::WindowState::default();
        saved.width = f64::from(bounds.width);
        saved.height = f64::from(bounds.height);
        saved.x = bounds.x;
        saved.y = bounds.y;
        saved.maximized = bounds.maximized;
        match restored_placement(event_loop, &saved, &self.config.window) {
            Some(placement) => (Some(placement.size), placement.position, bounds.maximized),
            None => {
                let (size, place) = cascade();
                (size, place, bounds.maximized)
            }
        }
    }

    /// Takes the tabs and groups of a window of the last session (a window just opened for
    /// it, see [`WindowRequest::Restore`]); a window whose shown set has no tabs gets the
    /// homepage. Its part of the session goes to the driver at once.
    fn restore_window_session(&mut self, session: axion_store::SessionWindow) {
        let axion_store::SessionWindow { tabs, active, groups, folded, .. } = session;
        let count = tabs.len();
        let state = axion_store::SessionState {
            tabs,
            active,
            groups,
            meta: vec![folded.then(|| "1".to_owned()), None],
            windows: Vec::new(),
        };
        if !self.apply_session(state, true, false) {
            let home = self.config.general.effective_homepage().to_owned();
            if let Err(e) = self.open_tab(&home, true) {
                tracing::error!("opening a tab in the restored window failed: {e:#}");
            }
        }
        tracing::info!(window = self.window_id().0, tabs = count, "a window of the last session is back");
        self.publish_session_if_due(true);
    }

    /// The session's other windows (`windows`, read with this window's session): each opens
    /// as a window of its own with its tabs and place (`window.restore_windows`, windows in
    /// this process, tabs restored); otherwise their tabs (as the startup setting says) and
    /// their groups join this window, so nothing of them is lost.
    pub(super) fn restore_other_windows(
        &mut self,
        windows: Vec<axion_store::SessionWindow>,
        restore_tabs: bool,
    ) {
        if windows.is_empty() {
            return;
        }
        let as_windows = restore_tabs && self.config.window.restore_windows;
        tracing::info!(count = windows.len(), as_windows, "the last session had more windows");
        for session in windows {
            if as_windows && !session.tabs.is_empty() {
                self.request_window(WindowRequest::Restore { session: Box::new(session) });
                continue;
            }
            let axion_store::SessionWindow { tabs, active, groups, .. } = session;
            let state =
                axion_store::SessionState { tabs, active, groups, meta: Vec::new(), windows: Vec::new() };
            self.apply_session(state, restore_tabs, true);
        }
    }

    /// Asks the display server for an activation token for window `target` (it takes the focus
    /// with it once it arrives, see `take_activation`). Only where tokens exist (Wayland).
    fn ask_activation_for(&mut self, target: shared::WindowId) {
        #[cfg(target_os = "linux")]
        {
            use winit::platform::startup_notify::WindowExtStartupNotify as _;
            if !self.server_paced {
                return;
            }
            match self.window.request_activation_token() {
                Ok(serial) => self.activation_for.push((serial, target)),
                Err(e) => tracing::debug!("no activation token for the new window: {e}"),
            }
        }
        // Windows and macOS have no activation tokens: the new window is raised directly.
        #[cfg(not(target_os = "linux"))]
        let _ = target;
    }

    /// An activation token this window asked for arrived: the window it was for takes it.
    pub(super) fn activation_token_done(
        &mut self,
        serial: winit::event_loop::AsyncRequestSerial,
        token: winit::window::ActivationToken,
    ) {
        let Some(at) = self.activation_for.iter().position(|(s, _)| *s == serial) else { return };
        let (_, target) = self.activation_for.remove(at);
        self.process.views.give_activation(target, token.into_raw());
    }

    /// Raises this window with an activation token another window got for it.
    pub(super) fn take_activation(&mut self) {
        if let Some(token) = self.process.views.take_activation(self.window_id()) {
            crate::platform::activation::raise(&self.window, Some(&token), true);
        }
    }

    /// `position` (physical px) moved so that a window of `size` (logical px; the default
    /// size without) fits on this window's monitor.
    pub(super) fn clamp_to_monitor(&self, position: (i32, i32), size: Option<(f64, f64)>) -> (i32, i32) {
        let Some(monitor) = self.window.current_monitor() else { return position };
        let scale = monitor.scale_factor();
        let (w, h) = size.unwrap_or(DEFAULT_WINDOW_SIZE);
        let (w, h) = ((w * scale).round() as i32, (h * scale).round() as i32);
        let origin = monitor.position();
        let extent = monitor.size();
        let max_x = origin.x + (extent.width as i32 - w).max(0);
        let max_y = origin.y + (extent.height as i32 - h).max(0);
        (position.0.clamp(origin.x, max_x), position.1.clamp(origin.y, max_y))
    }

    /// Shows the tab of `view` if it is this window's, and brings the window to the front.
    /// Returns whether it was.
    pub fn show_tab(&mut self, view: ViewId) -> bool {
        if self.tabs.index_of(view).is_none() && self.parked.index_of(view).is_some() {
            // In the other group (private / normal): switch to it first.
            self.toggle_private_mode();
        }
        let Some(index) = self.tabs.index_of(view) else { return false };
        self.select_tab(index);
        if std::env::var_os("AXION_NO_FOCUS").is_none() {
            crate::platform::activation::raise(&self.window, None, true);
        }
        tracing::info!(?view, window = self.window_id().0, "showing a tab chosen in another window");
        self.request_redraw();
        true
    }

    /// This window's tabs for the other windows' searches (when they changed).
    pub(super) fn publish_open_tabs(&self) {
        let tabs = self
            .tabs
            .all()
            .iter()
            .chain(self.parked.all())
            .filter(|t| !t.url.is_empty())
            .map(|t| shared::ListedTab {
                view: t.view,
                title: t.label(),
                url: t.url.clone(),
                private: t.private,
            })
            .collect();
        self.process.views.publish_tabs(self.window_id(), tabs);
    }

    /// Takes the tab of `view` out of this window for `target` (it keeps its engine view, which
    /// changes owner in `adopt_moved_tab`): no close, no "reopen closed tab" entry. What this
    /// window kept about the view goes to `target` now. The window closes when it held nothing
    /// else (as a hand-off's source does).
    fn detach_tab(&mut self, view: ViewId, target: &mut Browser) -> Option<MovedTab> {
        let in_shown = self.tabs.index_of(view).is_some();
        let previous = self.tabs.active().map(|t| t.view);
        // Where its page is on the screen now (the new window's picture grows from there).
        let from_screen = self.window.inner_position().ok().map(|at| {
            let page = self.page_rect();
            let s = self.scale();
            Rect { origin: Vec2::new(at.x as f32, at.y as f32) + page.origin * s, size: page.size * s }
        });
        let set = if in_shown { &mut self.tabs } else { &mut self.parked };
        let index = set.index_of(view)?;
        let tab = set.take(index)?;
        // What shows this view here lets go of it (it is not hidden: it shows in `target`).
        if self.pip_view() == Some(view) {
            self.end_pip(view, None, false);
        }
        self.page_fullscreen_event(page_fullscreen::Event::Gone(view));
        if self.find.view() == Some(view) {
            self.close_find();
        }
        self.move_view_state(view, target);
        // A private tab's site icon is in no file: the target gets this window's copy.
        self.favicons.share_site(&tab.url, &mut target.favicons);
        // A sheet or prompt this window showed for it closes here (they show in `target`).
        self.dialogs_sync_sheet();
        self.sync_permission_prompt();
        self.tabs_changed = true;
        if in_shown {
            // (Counted as before the move: the moved tab was one of the shown ones.)
            if closes_with_last_tab(self.tabs.len() + 1, self.parked.len(), self.private_window) {
                tracing::info!("the window's last tab moved to a new window: closing it");
                self.quit_at = Some(Instant::now());
            } else if self.tabs.is_empty() && self.private_mode {
                self.toggle_private_mode();
            } else if self.tabs.is_empty() {
                let home = self.config.general.effective_homepage().to_owned();
                if let Err(e) = self.open_tab(&home, true) {
                    tracing::error!("opening a new tab failed: {e:#}");
                }
            } else if previous != self.tabs.active().map(|t| t.view) || previous == Some(view) {
                // (`previous` was the moved view: it must not be hidden on its way out.)
                let previous = previous.filter(|v| *v != view);
                self.on_active_changed(previous);
            }
        }
        Some(MovedTab { tab, from_screen })
    }

    /// Starts the opening animation of a window made for a moved tab: its page picture grows
    /// from where the page was on the screen (`from_screen`, physical px, with this window's
    /// outer position `placed`), else from `motion.scale_transition_from` of its place.
    fn start_grow(&mut self, from_screen: Option<Rect>, placed: Option<(i32, i32)>) {
        if self.config.preferences.accessibility.reduce_motion {
            return;
        }
        let page = self.page_rect();
        let s = self.scale().max(0.01);
        let from = match (from_screen, placed) {
            (Some(rect), Some((x, y))) => {
                Rect { origin: (rect.origin - Vec2::new(x as f32, y as f32)) / s, size: rect.size / s }
            }
            _ => {
                let k = self.config.motion.scale_transition_from.clamp(0.1, 1.0);
                let size = page.size * k;
                Rect { origin: page.origin + (page.size - size) / 2.0, size }
            }
        };
        tracing::debug!(?from, to = ?page, "the new window's page grows into place");
        self.grow_in = Some(GrowIn { from, started: None });
    }

    /// This frame's state of the opening animation (see [`GrowIn`]): the page picture's
    /// rectangle (logical px) and the bars' opacity; `None` when there is none (any more).
    pub(super) fn grow_frame(&mut self, now: Instant) -> Option<(Rect, f32)> {
        let page = self.page_rect();
        let grow = self.grow_in.as_mut()?;
        let started = *grow.started.get_or_insert(now);
        let elapsed = now.duration_since(started).as_secs_f32();
        let at = grow.at(&self.config.motion, page, elapsed);
        tracing::debug!(elapsed, ?at, "the new window's opening animation");
        if at.is_none() {
            self.grow_in = None;
        }
        at
    }

    /// The per-view state this window kept about `view`, handed to `target`.
    fn move_view_state(&mut self, view: ViewId, target: &mut Browser) {
        self.page_colors.move_view(view, &mut target.page_colors);
        self.page_ime.move_view(view, &mut target.page_ime);
        self.autofill.move_view(view, &mut target.autofill);
        self.reading.move_view(view, &mut target.reading);
        self.dialogs.move_view(view, &mut target.dialogs);
        self.permissions.move_view(view, &mut target.permissions);
        // Pages' clipboard reads are answered by view (any window can): the target takes
        // the ones in flight, so they still arrive when this window closes now.
        self.page_reads.move_all_to(&mut target.page_reads);
        // A login prompt of the vault for it closes here (it shows again on the next fill).
        self.passwords.borrow_mut().hide_prompt(Some(view), true);
        if let Some(url) = self.start_ui.engine_urls.remove(&view) {
            target.start_ui.engine_urls.insert(view, url);
        }
        if let Some(at) = self.renderer_reloads.remove(&view) {
            target.renderer_reloads.insert(view, at);
        }
        if let Some(pending) = self.playlist.pending.remove(&view) {
            target.playlist.pending.insert(view, pending);
        }
        if let Some(sniffed) = self.playlist.sniffed.remove(&view) {
            target.playlist.sniffed.insert(view, sniffed);
        }
        if let Some(tracked) = self.playlist.tracked.remove(&view) {
            target.playlist.tracked.insert(view, tracked);
        }
        if self.now_playing == Some(view) {
            self.now_playing = None;
        }
    }

    /// Takes a tab that moved from another window: its view becomes this window's, gets this
    /// window's page size and scale, and shows (the last frame at once, see the module docs).
    fn adopt_moved_tab(&mut self, moved: MovedTab) {
        let MovedTab { tab, .. } = moved;
        let view = tab.view;
        // Its events come here now, and it takes this window's frame rate and scheme.
        self.engine.adopt_view(view);
        if tab.private != self.private_mode {
            self.toggle_private_mode();
        }
        let previous = self.tabs.active().map(|t| t.view);
        self.tabs.insert_at(usize::MAX, tab, true);
        // Shows it: unhidden, resized to this window (`WasResized` + the screen info: scale
        // and size of this window's monitor), focused.
        self.on_active_changed(previous);
        // What its page waits on (a dialog, a permission) shows here now.
        self.dialogs_sync_sheet();
        self.sync_permission_prompt();
        self.engine.request_frame(view);
        self.tabs_changed = true;
        tracing::info!(?view, window = self.window_id().0, "a tab moved into this window with its page");
    }

    /// Closes this window of the process (others stay open): its views close, the settings it
    /// changed are written, and if it ran the process's work, `next` takes that over with the
    /// session's bookkeeping (`None`: the process is quitting). Nothing else of the process is
    /// saved here: that is the driver's job when the last window goes.
    pub fn close_window(mut self, next: Option<&mut Browser>) {
        let window = self.window_id();
        tracing::info!(window = window.0, tabs = self.tabs.len() + self.parked.len(), "closing a window");
        // Its place and size go to its own `window.toml` (read before it hides).
        self.track_window_state(true);
        self.window.set_visible(false);
        if self.config_dirty_since.is_some() {
            self.save_config_now();
        }
        self.playlist_flush_all();
        // The process quits (`next` is none): this window's tabs stay in the session the
        // driver writes last. Else the user closed this window: its tabs leave the session.
        let quitting = next.is_none();
        if quitting {
            self.publish_session_if_due(true);
        }
        self.process.windows.forget(window, quitting);
        if self.drives_process() {
            match next {
                Some(next) => self.hand_driver_to(next),
                None => self.process.views.set_driver(None),
            }
        }
        for view in self.process.views.views_of(window) {
            self.engine.close_view(view);
        }
        self.process.views.forget_window(window);
        self.process.views.free_slot(self.window_slot);
        if let Some(port) = &self.list_worker {
            port.close();
        }
        if let Some(port) = &self.suggest_worker {
            port.close();
        }
        // Dropping the window frees its surface, compositor and UI; `flush_for_exit` (the
        // process's quit work) is not this window's.
        self.exit_flushed = true;
        drop(self);
    }

    /// Hands the process's work to `next` (this window closes): the session's state (read,
    /// saved, the guard that keeps an unread session from being overwritten) and the work in
    /// flight go with it.
    fn hand_driver_to(&mut self, next: &mut Browser) {
        tracing::info!(
            from = self.window_id().0,
            to = next.window_id().0,
            "the process's work moves to another window"
        );
        next.saved_session = self.saved_session.take();
        next.session_checked = self.session_checked;
        next.session_guard =
            std::mem::replace(&mut self.session_guard, crate::session_guard::SessionGuard::Unread);
        next.session_fetch = self.session_fetch.take();
        next.session_retry_at = self.session_retry_at.take();
        next.session_rounds = self.session_rounds;
        next.session_dumped = self.session_dumped.take();
        next.download_notice = self.download_notice.take();
        next.lifecycle_checked = self.lifecycle_checked;
        self.process.views.set_driver(Some(next.window_id()));
        // Its preferences go to the engine again from there (the same values).
        next.site_prefs.forget_applied();
    }
}

/// Whether a window closes once its shown tab is moved away: it holds nothing else when the
/// other group is empty or it is a private window (whose only job is its private tabs).
fn closes_with_last_tab(shown_tabs: usize, other_group_tabs: usize, private_window: bool) -> bool {
    shown_tabs == 1 && (other_group_tabs == 0 || private_window)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_closes_with_its_last_tab() {
        assert!(closes_with_last_tab(1, 0, false));
        assert!(!closes_with_last_tab(1, 2, false));
        assert!(!closes_with_last_tab(2, 0, false));
        // A private window ignores its (unused) normal group.
        assert!(closes_with_last_tab(1, 1, true));
    }

    #[test]
    fn the_new_window_grows_from_the_tab_and_lands() {
        let motion = axion_config::Motion::default();
        let page = Rect::new(0.0, 50.0, 1000.0, 700.0);
        let from = Rect::new(-30.0, 20.0, 1200.0, 800.0);
        let grow = GrowIn { from, started: None };
        let (start, bars) = grow.at(&motion, page, 0.0).expect("running at the start");
        assert_eq!(start, from, "the first frame shows the picture where it was");
        assert_eq!(bars, 0.0, "the bars start hidden");
        let mut last_bars = bars;
        let mut last_dist = f32::MAX;
        for ms in (10..=200).step_by(10) {
            let Some((rect, bars)) = grow.at(&motion, page, ms as f32 / 1000.0) else { break };
            let dist = (rect.origin - page.origin).length() + (rect.size - page.size).length();
            assert!(dist <= last_dist + 1e-3, "no overshoot or jump back at {ms} ms");
            assert!(bars >= last_bars - 1e-6, "the bars only fade in");
            (last_dist, last_bars) = (dist, bars);
        }
        // About 0.22 s in the picture is nearly in place, and the animation ends.
        let (near, _) = grow.at(&motion, page, 0.22).unwrap_or((page, 1.0));
        assert!((near.size - page.size).length() < 0.1 * (from.size - page.size).length());
        assert!(grow.at(&motion, page, 2.0).is_none(), "done");
    }
}

//! A window's handle to the process's engine (`Browser::engine`).
//!
//! The process owns one `CefEngine` (one Chromium per account); every window holds a
//! [`WindowEngine`] that forwards each call to it, so the window's code calls `self.engine.*`
//! as it did when it owned the engine. It is the one place that knows which window a view
//! belongs to: the views it creates (and the popups their pages open) are registered for its
//! window in the process's [`ViewOwners`], and leave it when they are closed. Step 3 of
//! docs/macos/multi-window-plan.md routes the engine's events by that table and adds
//! `adopt_view` (a view moving to another window).
//!
//! Each call borrows the engine for that call only; nothing the engine does calls back into a
//! window, so the borrow never meets another.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use axion_engine::cef::CefEngine;
use axion_engine::{
    ClearData, ContentKind, ContentValue, ContextCommand, CookieData, DevToolsOptions, DialogAnswer,
    DialogId, DownloadAction, DownloadOptions, DropData, Engine, EngineError, EngineEvent, FindRequest,
    Frame, InputEvent, InternalPages, MediaViewOptions, Modifiers, NavHistory, PasteData, PdfOptions,
    PermissionAnswer, PermissionId, PermissionKind, ProxyLogin, ProxySetting, RequestPolicy, RestoreOptions,
    ScreenPick, SecurityInfo, ViewDisplay, ViewId, ViewSize,
};
use glam::Vec2;

use super::shared::{Shared, ViewOwners, WindowId};

pub(crate) struct WindowEngine {
    engine: Shared<CefEngine>,
    window: WindowId,
    owners: Rc<ViewOwners>,
    /// The page frame rate and colour scheme of this window's views (its monitor's refresh,
    /// its scheme): every view it owns gets them (`Engine::set_view_display`), so windows on
    /// monitors with different rates each get theirs instead of the last setter's.
    display: Cell<ViewDisplay>,
}

impl WindowEngine {
    pub(crate) fn new(engine: Shared<CefEngine>, window: WindowId, owners: Rc<ViewOwners>) -> Self {
        Self { engine, window, owners, display: Cell::new(ViewDisplay::default()) }
    }

    /// Whether this window sets the engine-wide values too (the driver, or a window of a
    /// process that has none yet): they are what views without a window (DevTools) and the
    /// profile's own UI follow.
    fn sets_engine_wide(&self) -> bool {
        self.owners.driver().is_none_or(|d| d == self.window)
    }

    /// The window's display values changed: every view it owns follows.
    fn set_display(&self, display: ViewDisplay) {
        if self.display.replace(display) == display {
            return;
        }
        for view in self.owners.views_of(self.window) {
            self.engine.borrow_mut().set_view_display(view, display);
        }
    }

    /// `view` (another window's until now) becomes this window's: its events come here, and
    /// it takes this window's frame rate and colour scheme.
    pub(crate) fn adopt_view(&self, view: ViewId) {
        self.owners.insert(view, self.window);
        self.engine.borrow_mut().set_view_display(view, self.display.get());
    }

    /// The window this handle belongs to.
    pub(crate) fn window(&self) -> WindowId {
        self.window
    }

    /// Whether this window owns `view`.
    #[allow(dead_code)] // used by tests and the routing's checks
    pub(crate) fn owns(&self, view: ViewId) -> bool {
        self.owners.owner(view) == Some(self.window)
    }

    // `CefEngine`'s own methods the window uses.

    pub(crate) fn counters(&self) -> axion_engine::cef::Counters {
        self.engine.borrow().counters()
    }

    pub(crate) fn frame_rate(&self) -> u32 {
        let engine = self.engine.borrow().frame_rate();
        self.display.get().frame_rate_or(engine)
    }

    pub(crate) fn is_accelerated(&self) -> bool {
        self.engine.borrow().is_accelerated()
    }

    pub(crate) fn frame_memory(&self) -> (usize, u64, usize) {
        self.engine.borrow().frame_memory()
    }

    pub(crate) fn shutdown(&mut self) {
        self.engine.borrow_mut().shutdown();
    }

    pub(crate) fn set_close_timeout(&mut self, timeout: Duration) {
        self.engine.borrow_mut().set_close_timeout(timeout);
    }

    fn registered(&self, view: ViewId) -> ViewId {
        self.adopt_view(view);
        view
    }
}

impl Engine for WindowEngine {
    fn create_view(&mut self, url: &str, size: ViewSize, private: bool) -> Result<ViewId, EngineError> {
        let view = self.engine.borrow_mut().create_view(url, size, private)?;
        Ok(self.registered(view))
    }
    fn close_view(&mut self, view: ViewId) {
        // (The view leaves the owners' table with its `Closed` event: `ViewOwners::route`.)
        self.engine.borrow_mut().close_view(view);
    }
    fn navigate(&mut self, view: ViewId, url: &str) {
        self.engine.borrow_mut().navigate(view, url);
    }
    fn go_back(&mut self, view: ViewId) {
        self.engine.borrow_mut().go_back(view);
    }
    fn go_forward(&mut self, view: ViewId) {
        self.engine.borrow_mut().go_forward(view);
    }
    fn reload(&mut self, view: ViewId, ignore_cache: bool) {
        self.engine.borrow_mut().reload(view, ignore_cache);
    }
    fn stop(&mut self, view: ViewId) {
        self.engine.borrow_mut().stop(view);
    }
    fn set_zoom_level(&mut self, view: ViewId, level: f64) {
        self.engine.borrow_mut().set_zoom_level(view, level);
    }
    fn request_cookies(&mut self, view: ViewId) {
        self.engine.borrow_mut().request_cookies(view);
    }
    fn set_cookies(&mut self, private: bool, cookies: &[CookieData]) {
        self.engine.borrow_mut().set_cookies(private, cookies);
    }
    fn resize(&mut self, view: ViewId, size: ViewSize) {
        self.engine.borrow_mut().resize(view, size);
    }
    fn set_hidden(&mut self, view: ViewId, hidden: bool) {
        self.engine.borrow_mut().set_hidden(view, hidden);
    }
    fn repaint(&mut self, view: ViewId) {
        self.engine.borrow_mut().repaint(view);
    }
    fn set_page_script(&mut self, script: Option<String>) {
        self.engine.borrow_mut().set_page_script(script);
    }
    fn set_internal_pages(&mut self, pages: Option<std::sync::Arc<dyn InternalPages>>) {
        self.engine.borrow_mut().set_internal_pages(pages);
    }
    fn run_script(&mut self, view: ViewId, script: &str, user_gesture: bool) {
        self.engine.borrow_mut().run_script(view, script, user_gesture);
    }
    fn exit_fullscreen(&mut self, view: ViewId) {
        self.engine.borrow_mut().exit_fullscreen(view);
    }
    fn set_color_scheme(&mut self, dark: bool) {
        self.set_display(ViewDisplay { dark: Some(dark), ..self.display.get() });
        if self.sets_engine_wide() {
            self.engine.borrow_mut().set_color_scheme(dark);
        }
    }
    fn set_force_dark(&mut self, enabled: bool) {
        self.engine.borrow_mut().set_force_dark(enabled);
    }
    fn set_force_dark_exempt(&mut self, view: ViewId, exempt: bool) {
        self.engine.borrow_mut().set_force_dark_exempt(view, exempt);
    }
    fn set_proxy(&mut self, private: bool, setting: ProxySetting, leak_protection: bool) {
        self.engine.borrow_mut().set_proxy(private, setting, leak_protection);
    }
    fn set_proxy_logins(&mut self, logins: Vec<ProxyLogin>) {
        self.engine.borrow_mut().set_proxy_logins(logins);
    }
    fn set_download_options(&mut self, options: DownloadOptions) {
        self.engine.borrow_mut().set_download_options(options);
    }
    fn download_action(&mut self, id: u32, action: DownloadAction) -> bool {
        self.engine.borrow_mut().download_action(id, action)
    }
    fn start_download(&mut self, view: ViewId, url: &str, directory: std::path::PathBuf) {
        self.engine.borrow_mut().start_download(view, url, directory);
    }
    fn clear_data(&mut self, what: &ClearData) {
        self.engine.borrow_mut().clear_data(what);
    }
    fn request_site_data(&mut self) {
        self.engine.borrow_mut().request_site_data();
    }
    fn set_audio_muted(&mut self, view: ViewId, muted: bool) {
        self.engine.borrow_mut().set_audio_muted(view, muted);
    }
    fn set_frozen(&mut self, view: ViewId, frozen: bool) {
        self.engine.borrow_mut().set_frozen(view, frozen);
    }
    fn process_marker(&self, view: ViewId) -> Option<String> {
        self.engine.borrow().process_marker(view)
    }
    fn discard(&mut self, view: ViewId) {
        self.engine.borrow_mut().discard(view);
    }
    fn restore(&mut self, view: ViewId) -> Result<(), EngineError> {
        self.engine.borrow_mut().restore(view)
    }
    fn is_discarded(&self, view: ViewId) -> bool {
        self.engine.borrow().is_discarded(view)
    }
    fn create_discarded_view(&mut self, url: &str, size: ViewSize, private: bool) -> ViewId {
        let view = self.engine.borrow_mut().create_discarded_view(url, size, private);
        self.registered(view)
    }
    fn set_restore_options(&mut self, options: RestoreOptions) {
        self.engine.borrow_mut().set_restore_options(options);
    }
    fn navigation_history(&self, view: ViewId) -> Option<NavHistory> {
        self.engine.borrow().navigation_history(view)
    }
    fn set_navigation_history(&mut self, view: ViewId, history: NavHistory) {
        self.engine.borrow_mut().set_navigation_history(view, history);
    }
    fn set_focus(&mut self, view: ViewId, focused: bool) {
        self.engine.borrow_mut().set_focus(view, focused);
    }
    fn set_page_accessibility(&mut self, view: ViewId, on: bool) -> bool {
        self.engine.borrow_mut().set_page_accessibility(view, on)
    }
    fn open_devtools(&mut self, view: ViewId, options: &DevToolsOptions) -> Result<(), EngineError> {
        self.engine.borrow_mut().open_devtools(view, options)
    }
    fn close_devtools(&mut self, view: ViewId) {
        self.engine.borrow_mut().close_devtools(view);
    }
    fn devtools_open(&self, view: ViewId) -> bool {
        self.engine.borrow().devtools_open(view)
    }
    fn inspect_element(&mut self, view: ViewId, x: i32, y: i32) -> Result<(), EngineError> {
        self.engine.borrow_mut().inspect_element(view, x, y)
    }
    fn send_input(&mut self, view: ViewId, event: &InputEvent) {
        self.engine.borrow_mut().send_input(view, event);
    }
    fn find(&mut self, view: ViewId, request: &FindRequest) {
        self.engine.borrow_mut().find(view, request);
    }
    fn stop_finding(&mut self, view: ViewId) {
        self.engine.borrow_mut().stop_finding(view);
    }
    fn drag_enter(&mut self, view: ViewId, data: &DropData, pos: Vec2, modifiers: Modifiers) {
        self.engine.borrow_mut().drag_enter(view, data, pos, modifiers);
    }
    fn drag_over(&mut self, view: ViewId, pos: Vec2, modifiers: Modifiers) {
        self.engine.borrow_mut().drag_over(view, pos, modifiers);
    }
    fn drag_leave(&mut self, view: ViewId) {
        self.engine.borrow_mut().drag_leave(view);
    }
    fn drag_drop(&mut self, view: ViewId, pos: Vec2, modifiers: Modifiers) {
        self.engine.borrow_mut().drag_drop(view, pos, modifiers);
    }
    fn has_system_clipboard(&self) -> bool {
        self.engine.borrow().has_system_clipboard()
    }
    fn paste(&mut self, view: ViewId, data: &PasteData) {
        self.engine.borrow_mut().paste(view, data);
    }
    fn clipboard_reply(&mut self, view: ViewId, id: &str, data: Option<&PasteData>) {
        self.engine.borrow_mut().clipboard_reply(view, id, data);
    }
    fn fetch_favicon(&mut self, view: ViewId, url: &str, max_size: u32) {
        self.engine.borrow_mut().fetch_favicon(view, url, max_size);
    }
    fn fetch_image(&mut self, view: ViewId, url: &str, max_px: u32) {
        self.engine.borrow_mut().fetch_image(view, url, max_px);
    }
    fn print_to_pdf(&mut self, view: ViewId, path: std::path::PathBuf, options: &PdfOptions) {
        self.engine.borrow_mut().print_to_pdf(view, path, options);
    }
    fn capture_screenshot(&mut self, view: ViewId, id: u32) {
        self.engine.borrow_mut().capture_screenshot(view, id);
    }
    fn devtools_call(&mut self, view: ViewId, method: &str, params: &str) -> u32 {
        self.engine.borrow_mut().devtools_call(view, method, params)
    }
    fn context_command(&mut self, view: ViewId, command: ContextCommand) {
        self.engine.borrow_mut().context_command(view, command);
    }
    fn set_media_view(&mut self, view: ViewId, options: Option<MediaViewOptions>) {
        self.engine.borrow_mut().set_media_view(view, options);
    }
    fn set_request_policy(&mut self, policy: Option<std::sync::Arc<dyn RequestPolicy>>) {
        self.engine.borrow_mut().set_request_policy(policy);
    }
    fn answer_permission(&mut self, view: ViewId, id: PermissionId, answer: PermissionAnswer) {
        self.engine.borrow_mut().answer_permission(view, id, answer);
    }
    fn set_site_permission(
        &mut self,
        origin: &str,
        kind: PermissionKind,
        allow: Option<bool>,
        private: bool,
    ) {
        self.engine.borrow_mut().set_site_permission(origin, kind, allow, private);
    }
    fn set_permission_default(&mut self, kind: PermissionKind, blocked: bool) {
        self.engine.borrow_mut().set_permission_default(kind, blocked);
    }
    fn set_content_setting(
        &mut self,
        origin: Option<&str>,
        kind: ContentKind,
        value: ContentValue,
        private: bool,
    ) {
        self.engine.borrow_mut().set_content_setting(origin, kind, value, private);
    }
    fn set_preference(&mut self, name: &str, json: &str) -> bool {
        self.engine.borrow_mut().set_preference(name, json)
    }
    fn add_dictionary_word(&mut self, word: &str) {
        self.engine.borrow_mut().add_dictionary_word(word);
    }
    fn replace_misspelling(&mut self, view: ViewId, word: &str) {
        self.engine.borrow_mut().replace_misspelling(view, word);
    }
    fn stop_capture(&mut self, view: ViewId, kinds: &[PermissionKind]) {
        self.engine.borrow_mut().stop_capture(view, kinds);
    }
    fn answer_dialog(&mut self, view: ViewId, id: DialogId, answer: DialogAnswer) {
        self.engine.borrow_mut().answer_dialog(view, id, answer);
    }
    fn security_info(&self, view: ViewId) -> Option<SecurityInfo> {
        self.engine.borrow().security_info(view)
    }
    fn set_privacy_headers(&mut self, dnt: bool, gpc: bool) {
        self.engine.borrow_mut().set_privacy_headers(dnt, gpc);
    }
    fn screen_share_has_picker(&self) -> bool {
        self.engine.borrow().screen_share_has_picker()
    }
    fn set_screen_picker(&mut self, on: bool) {
        self.engine.borrow_mut().set_screen_picker(on);
    }
    fn answer_screen_pick(&mut self, view: ViewId, token: u64, pick: Option<ScreenPick>) {
        self.engine.borrow_mut().answer_screen_pick(view, token, pick);
    }
    fn request_frame(&mut self, view: ViewId) {
        self.engine.borrow_mut().request_frame(view);
    }
    fn set_frame_rate(&mut self, fps: u32) {
        self.set_display(ViewDisplay { frame_rate: fps, ..self.display.get() });
        if self.sets_engine_wide() {
            self.engine.borrow_mut().set_frame_rate(fps);
        }
    }
    fn set_view_display(&mut self, view: ViewId, display: ViewDisplay) {
        self.engine.borrow_mut().set_view_display(view, display);
    }
    fn frame(&self, view: ViewId) -> Option<Frame> {
        self.engine.borrow().frame(view)
    }
    /// The events of this window's views (and, for the driver, the profile's own events).
    /// The driver (or a window of a process without one) drains the engine and sorts what came
    /// into every window's queue (`ViewOwners::route`); the other windows take what was sorted
    /// for them. The `App` pumps the driver first in each loop iteration.
    fn pump(&mut self) -> Vec<EngineEvent> {
        if self.owners.driver().is_none_or(|d| d == self.window) {
            let events = self.engine.borrow_mut().pump();
            self.owners.route(events, self.window);
        }
        self.owners.take_events(self.window)
    }
    fn next_pump(&self) -> Option<Instant> {
        self.engine.borrow().next_pump()
    }
}

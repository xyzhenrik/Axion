//! Touchpad gestures on the browser's side: where they come from, what they do to the page, and
//! how the page looks while they do it. The decisions are in [`crate::gestures`].
//!
//! - **Swipe through history.** A two-finger swipe is horizontal scrolling that reaches the
//!   window as wheel events with a touch phase; a three-finger swipe comes from the compositor
//!   (Wayland, [`crate::platform::gestures`]). Either way the page slides along with the
//!   fingers, a round arrow shows what the swipe will do, and on release the swipe goes through
//!   (the keymap's `back` or `forward` action runs, the page slides out and the new one slides
//!   in) or springs back. A page that scrolls sideways itself keeps the gesture.
//! - **Pinch zoom.** The fingers' scale becomes the page's zoom level, applied once per frame
//!   and remembered for the site when the fingers lift, like the zoom shortcuts do.
//! - **Ctrl and the wheel** zoom in steps, as in other browsers, but the page gets the event
//!   first and zooms itself when it used it (`ctrlwheel.js`; charts and maps do).
//!
//! Capture aids (`--open=`): `swipe:back:0.6` holds a swipe 60 % of the page's width to the
//! right, `swipe:forward:0.4` to the left, `swipe-end` lets go, `swipe:back:0.6:release` does
//! both; `pinch:1.5` zooms like fingers spreading to 1.5 times the distance; `wheel-ctrl:X:Y:3` scrolls
//! three steps with Ctrl at X,Y; `wheel-x:40:20`
//! feeds 20 frames of touchpad scrolling by 40 px sideways through the wheel path (page script
//! verdict included).

use std::time::{Duration, Instant};

use axion_anim::{Animated, Motion, Spring};
use axion_compositor::{Content, Icon, IconDraw, IconWeight, Layer, Quad, Rect};
use axion_config::{GestureAction, SpringToken};
use axion_engine::{Engine as _, ViewId};
use glam::Vec2;
use winit::event::TouchPhase;

use super::{Browser, LINE_SCROLL};
use crate::gestures::{
    Context, CtrlVerdict, CtrlWheel, Ended, Feed, Pending, Pinch, Range, Swipe, Way, ZoomStep,
};
use crate::platform::gestures::{Event, Gestures};
use crate::zoom::{self, SiteZoom};

/// A swipe that went through and waits for the new page.
struct Committed {
    view: ViewId,
    /// The address the tab had; another one means the navigation arrived.
    url: String,
    at: Instant,
    way: Way,
    /// The slide out has arrived and the page is gone.
    arrived: Option<Instant>,
}

pub(super) struct Touch {
    epoch: Instant,
    wayland: Option<Gestures>,
    tried: bool,
    swipe: Swipe,
    swipe_view: Option<ViewId>,
    /// A swipe made by the capture aid: no quiet end.
    held: bool,
    /// Where the page is drawn (logical px, positive: to the right).
    offset: Animated<f32>,
    /// How much of the arrow shows (0..1).
    arrow: Animated<f32>,
    /// Which way the arrow points while it is shown.
    arrow_way: Way,
    committed: Option<Committed>,
    /// Fingers of the compositor's swipe that runs, if any.
    compositor_swipe: Option<u32>,
    /// How far that swipe moved up (negative) or down.
    vertical: f32,
    pinch: Pinch,
    pinch_view: Option<ViewId>,
    /// The level to apply with the next frame.
    pinch_level: Option<f64>,
    /// What the Ctrl+wheel has not reached a step with yet.
    ctrl_wheel: f32,
    /// Ctrl+wheel events (and pinch steps) the page has not said whether it used.
    ctrl: CtrlWheel<ViewId>,
    /// The pinch level already given to the page, waiting for its answer.
    pinch_sent: Option<f64>,
    /// A pinch ended: its level is remembered for the site once the page answered.
    pinch_remember: Option<ViewId>,
    /// Capture aid: where the scripted Ctrl+wheel goes (page coordinates).
    wheel_aid_ctrl: Option<Vec2>,
    /// Capture aid: touchpad scrolling that is fed one event per frame (movement, left, sent).
    wheel_aid: Option<(Vec2, u32, u32)>,
}

impl Touch {
    pub(super) fn new() -> Self {
        Self {
            epoch: Instant::now(),
            wayland: None,
            tried: false,
            swipe: Swipe::default(),
            swipe_view: None,
            held: false,
            offset: Animated::new(0.0).with_precision(0.05),
            arrow: Animated::new(0.0).with_precision(0.002),
            arrow_way: Way::Right,
            committed: None,
            compositor_swipe: None,
            vertical: 0.0,
            pinch: Pinch::default(),
            pinch_view: None,
            pinch_level: None,
            ctrl_wheel: 0.0,
            ctrl: CtrlWheel::default(),
            pinch_sent: None,
            pinch_remember: None,
            wheel_aid_ctrl: None,
            wheel_aid: None,
        }
    }

    fn now(&self) -> f32 {
        self.epoch.elapsed().as_secs_f32()
    }
}

fn motion(token: SpringToken) -> Motion {
    Motion::spring(token.duration, token.bounce)
}

impl Browser {
    // ---- inputs ----

    /// The Wayland gesture connection, made once the window is shown (and retried while the
    /// compositor may not be ready): pinches and N-finger swipes.
    pub(super) fn touch_pump(&mut self) {
        if self.touch.wayland.is_none() && !self.touch.tried {
            self.touch.tried = true;
            self.touch.wayland = Gestures::connect(&self.window);
        }
        let events = self.touch.wayland.as_mut().map(Gestures::poll).unwrap_or_default();
        for event in events {
            self.idle_redraw_at = None;
            self.touch_event(event);
        }
    }

    fn touch_event(&mut self, event: Event) {
        match event {
            Event::PinchBegin { fingers } => self.pinch_begin(fingers),
            Event::PinchUpdate { scale, .. } => self.pinch_scale(scale),
            Event::PinchEnd { cancelled } => self.pinch_end(cancelled),
            Event::SwipeBegin { fingers } => {
                // Two fingers come as scrolling (never here); three or more as the compositor's
                // swipe. The ones the setting names swipe through history, all of them may
                // run the table's actions for up and down.
                if fingers >= 3 {
                    let navigates =
                        self.config.input.swipe_navigation && fingers == self.config.input.swipe_fingers;
                    self.touch.compositor_swipe = Some(fingers);
                    self.touch.vertical = 0.0;
                    self.swipe_begin_compositor(navigates);
                }
            }
            Event::SwipeUpdate { delta } => {
                if self.touch.compositor_swipe.is_some() {
                    self.compositor_swipe_move(delta);
                }
            }
            Event::SwipeEnd { cancelled } => {
                if self.touch.compositor_swipe.is_some() {
                    self.swipe_finish(cancelled);
                    self.touch.compositor_swipe = None;
                }
            }
        }
    }

    /// A wheel event over the page. Returns whether a gesture used it (the page then gets
    /// nothing): the swipe through history, or Ctrl and the wheel zooming.
    pub(super) fn touch_wheel(&mut self, delta: Vec2, pixel: bool, phase: TouchPhase) -> bool {
        if phase == TouchPhase::Ended {
            // The fingers lifted: a swipe is over (a wheel without phases ends by going quiet).
            self.swipe_finish(false);
            return false;
        }
        if self.modifiers.ctrl {
            return self.ctrl_wheel_zoom(delta);
        }
        let input = &self.config.input;
        if !input.swipe_navigation
            || input.swipe_fingers != 2
            || !pixel
            || self.touch.compositor_swipe.is_some()
        {
            return false;
        }
        let Some(view) = self.active_view() else { return false };
        if self.touch.committed.is_some() {
            // The old page is on its way out: no scrolling underneath it.
            return true;
        }
        if self.touch.swipe_view.is_some_and(|v| v != view) {
            self.touch.swipe.reset();
        }
        let Some(cx) = self.swipe_context() else { return false };
        let now = self.touch.now();
        if phase == TouchPhase::Started {
            self.swipe_finish(false);
            self.touch.swipe.begin(now);
        }
        self.touch.swipe_view = Some(view);
        if !self.touch.swipe.is_active() && self.start_swipe_is_free() {
            // Pages without Axion's script (its own pages) never answer: the wait starts free.
            self.touch.swipe.begin(now);
            self.touch.swipe.verdict(true);
        }
        let feed = self.touch.swipe.feed(now, delta, &cx);
        self.swipe_follow(&cx);
        feed == Feed::Swallow
    }

    /// Whether the page shown never answers a swipe question (the script does not run there).
    fn start_swipe_is_free(&self) -> bool {
        self.tabs.active().is_some_and(|t| t.url.starts_with("axion://") || t.url.starts_with("view-source:"))
    }

    /// The page's answer to "may a swipe go this way".
    pub(super) fn touch_verdict(&mut self, view: ViewId, free: bool) {
        if self.touch.swipe_view == Some(view) {
            self.touch.swipe.verdict(free);
            if let Some(cx) = self.swipe_context() {
                let now = self.touch.now();
                self.touch.swipe.tick(now, &cx);
                self.swipe_follow(&cx);
            }
        }
    }

    fn swipe_context(&self) -> Option<Context> {
        let tab = self.tabs.active()?;
        let page = self.page_rect();
        let table = &self.config.input.gestures;
        let goes = |action: GestureAction| match action {
            GestureAction::Back => tab.can_go_back,
            GestureAction::Forward => tab.can_go_forward,
            GestureAction::None | GestureAction::Zoom => false,
            GestureAction::TabOverview | GestureAction::PreviousTab | GestureAction::NextTab => true,
        };
        Some(Context::from_config(
            &self.config.input,
            page.size.x,
            goes(table.swipe_right),
            goes(table.swipe_left),
        ))
    }

    /// Takes the swipe's state into the page's offset and the arrow.
    fn swipe_follow(&mut self, cx: &Context) {
        if !self.touch.swipe.is_tracking() {
            return;
        }
        let offset = self.touch.swipe.offset(cx);
        self.touch.offset.set(offset);
        let lean = self.touch.swipe.leaning(cx);
        if let Some(way) = lean {
            self.touch.arrow_way = way;
        }
        let target = if lean.is_some() { 1.0 } else { 0.0 };
        let token = self.config.motion.swipe_indicator;
        self.touch.arrow.animate_to(target, motion(token));
        self.request_redraw();
    }

    // ---- the compositor's swipe (three or more fingers) ----

    fn swipe_begin_compositor(&mut self, navigates: bool) {
        if !navigates || self.touch.committed.is_some() {
            return;
        }
        let Some(view) = self.active_view() else { return };
        self.touch.swipe_view = Some(view);
        let now = self.touch.now();
        self.touch.swipe.begin(now);
        // No page question: the compositor took these fingers from the page.
        self.touch.swipe.verdict(true);
    }

    fn compositor_swipe_move(&mut self, delta: Vec2) {
        self.touch.vertical += delta.y;
        let Some(cx) = self.swipe_context() else { return };
        if self.touch.swipe.is_active() {
            let now = self.touch.now();
            self.touch.swipe.feed(now, delta, &cx);
            self.swipe_follow(&cx);
        }
    }

    /// The fingers left, or the stream went quiet: the swipe goes through or springs back.
    fn swipe_finish(&mut self, cancelled: bool) {
        let vertical = std::mem::take(&mut self.touch.vertical);
        let now = self.touch.now();
        let Some(cx) = self.swipe_context() else {
            self.touch.swipe.reset();
            return;
        };
        let ended = if cancelled {
            self.touch.swipe.reset();
            Some(Ended::Cancel { velocity: 0.0 })
        } else {
            self.touch.swipe.end(now, &cx)
        };
        self.touch.held = false;
        match ended {
            Some(Ended::Commit(way)) => self.swipe_commit(way, &cx),
            Some(Ended::Cancel { velocity }) => self.swipe_cancel(velocity),
            None => {}
        }
        // A vertical three-finger swipe (and no sideways one): its table entry.
        if !cancelled && ended.is_none() && vertical.abs() >= cx.min_travel * 4.0 {
            let table = &self.config.input.gestures;
            let action = if vertical < 0.0 { table.swipe_up } else { table.swipe_down };
            if let Some(action) = action.action() {
                self.run(action);
            }
        }
    }

    fn swipe_commit(&mut self, way: Way, cx: &Context) {
        let table = &self.config.input.gestures;
        let action = match way {
            Way::Right => table.swipe_right,
            Way::Left => table.swipe_left,
        };
        let Some(tab) = self.tabs.active() else { return };
        let (view, url) = (tab.view, tab.url.clone());
        let navigates = matches!(action, GestureAction::Back | GestureAction::Forward);
        if let Some(command) = action.action() {
            self.run(command);
        }
        let token = self.config.motion.swipe_commit;
        if navigates {
            // The old page leaves; the new one slides in when it arrives (`touch_tick`).
            let target = way.sign() * cx.width;
            self.touch.offset.animate_to(target, motion(token));
            self.touch.committed = Some(Committed { view, url, at: Instant::now(), way, arrived: None });
        } else {
            // Another action (a tab, the overview): the page returns, the action ran.
            let token = self.config.motion.swipe_cancel;
            self.touch.offset.animate_to(0.0, motion(token));
            self.touch.arrow.animate_to(0.0, motion(self.config.motion.swipe_indicator));
        }
        self.request_redraw();
    }

    fn swipe_cancel(&mut self, velocity: f32) {
        let token = self.config.motion.swipe_cancel;
        let from = self.touch.offset.value();
        self.touch.offset.set(from);
        self.touch.offset.animate_to(0.0, motion(token));
        self.touch.offset.fling(velocity, Spring::new(token.duration, token.bounce));
        self.touch.arrow.animate_to(0.0, motion(self.config.motion.swipe_indicator));
        self.request_redraw();
    }

    // ---- pinch zoom ----

    fn zoom_range(&self) -> Range {
        Range {
            min: zoom::level_of_percent(self.config.zoom.min_percent),
            max: zoom::level_of_percent(self.config.zoom.max_percent),
        }
    }

    /// The web page a pinch over the window zooms, if the pointer is over one.
    fn pinch_target(&self) -> Option<(ViewId, f64)> {
        let input = &self.config.input;
        if !input.pinch_zoom || input.gestures.pinch != GestureAction::Zoom {
            return None;
        }
        // The native views (start page, settings, overview ...) are not scaled by page zoom.
        if self.start_shown() || self.overview.is_open() || self.is_locked() || self.settings.is_open() {
            return None;
        }
        let page = self.page_rect();
        let over = self.pointer.is_none_or(|p| page.contains(p) && !self.ui.covers(p));
        let tab = self.tabs.active()?;
        over.then_some((tab.view, tab.zoom))
    }

    fn pinch_begin(&mut self, fingers: u32) {
        if fingers < 2 {
            return;
        }
        if let Some((view, level)) = self.pinch_target() {
            self.touch.pinch.begin(level);
            self.touch.pinch_view = Some(view);
            self.touch.pinch_level = None;
            self.touch.pinch_sent = None;
        }
    }

    fn pinch_scale(&mut self, scale: f64) {
        let range = self.zoom_range();
        let sensitivity = f64::from(self.config.input.pinch_sensitivity);
        if let Some(level) = self.touch.pinch.set_scale(scale, sensitivity, range) {
            self.touch.pinch_level = Some(level);
            self.request_redraw();
        }
    }

    /// An increment of scale, as macOS and iOS (winit) report pinches.
    pub(super) fn touch_pinch_delta(&mut self, delta: f64, phase: TouchPhase) {
        match phase {
            TouchPhase::Started => self.pinch_begin(2),
            TouchPhase::Moved => {
                let range = self.zoom_range();
                let sensitivity = f64::from(self.config.input.pinch_sensitivity);
                if let Some(level) = self.touch.pinch.add_delta(delta, sensitivity, range) {
                    self.touch.pinch_level = Some(level);
                    self.request_redraw();
                }
            }
            TouchPhase::Ended | TouchPhase::Cancelled => self.pinch_end(phase == TouchPhase::Cancelled),
        }
    }

    /// Applies the pending level (the frame does it once per frame, a lift at once). Like a wheel
    /// with Ctrl, a pinch reaches the page first (it may be a map that zooms itself): the level
    /// is applied when the page did not use it.
    fn pinch_apply(&mut self) {
        let (Some(view), Some(level)) = (self.touch.pinch_view, self.touch.pinch_level.take()) else {
            return;
        };
        let current = self.tabs.active().filter(|t| t.view == view).map(|t| t.zoom);
        let Some(current) = current.filter(|c| (c - level).abs() > 1e-4) else { return };
        if !self.page_answers_ctrl_wheel() {
            self.set_tab_zoom(view, level);
            return;
        }
        if self.touch.pinch_sent.is_some_and(|sent| (sent - level).abs() < 1e-4) {
            return;
        }
        self.touch.pinch_sent = Some(level);
        // Positive zooms in, as the wheel does.
        let dy = ((level - current) * 100.0) as f32;
        let dy = if dy.abs() < 1.0 { dy.signum() } else { dy.round() };
        let now = self.touch.now();
        self.touch.ctrl.push(now, view, ZoomStep::Level(level), dy);
        let pos = self.pointer.map_or(self.page_rect().size / 2.0, |p| p - self.page_rect().origin);
        let mut modifiers = crate::input::engine_modifiers(self.modifiers);
        modifiers.ctrl = true;
        self.engine
            .send_input(view, &axion_engine::InputEvent::Wheel { pos, delta: Vec2::new(0.0, dy), modifiers });
    }

    fn pinch_end(&mut self, cancelled: bool) {
        if !self.touch.pinch.is_active() {
            return;
        }
        self.pinch_apply();
        self.touch.pinch.end();
        let Some(view) = self.touch.pinch_view.take() else { return };
        if cancelled {
            return;
        }
        // Remembered by the frame, once the page answered for the last step.
        self.touch.pinch_remember = Some(view);
        self.request_redraw();
    }

    /// Remembers the pinched level for the site (the page said nothing more is coming).
    fn pinch_remember(&mut self) {
        if self.touch.ctrl.is_waiting() {
            return;
        }
        let Some(view) = self.touch.pinch_remember.take() else { return };
        if let Some(tab) = self.tabs.active().filter(|t| t.view == view) {
            let (level, url, persist) = (tab.zoom, tab.url.clone(), !tab.private);
            self.site_zoom.borrow_mut().set(self.store.as_ref(), &self.config, &url, level, persist);
        }
    }

    // ---- Ctrl and the wheel ----

    /// Whether the page shown runs `ctrlwheel.js` and so answers whether it used a Ctrl+wheel
    /// event (not its own pages, the PDF viewer or extension pages), and the setting is on.
    fn page_answers_ctrl_wheel(&self) -> bool {
        if !self.config.input.ctrl_wheel_page_first {
            return false;
        }
        self.tabs.active().is_some_and(|t| {
            let path = t.url.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase();
            (path.starts_with("http://") || path.starts_with("https://") || path.starts_with("file://"))
                && !path.ends_with(".pdf")
        })
    }

    /// Returns whether the wheel was used up here (zoomed the page at once). Otherwise the
    /// caller gives the event to the page, and the zoom follows when the page did not use it.
    fn ctrl_wheel_zoom(&mut self, delta: Vec2) -> bool {
        if !self.config.input.ctrl_scroll_zoom || self.start_shown() || self.overview.is_open() {
            return false;
        }
        let Some(view) = self.active_view() else { return false };
        if !self.page_answers_ctrl_wheel() {
            self.ctrl_wheel_apply(view, delta.y);
            return true;
        }
        if delta.y != 0.0 {
            let now = self.touch.now();
            self.touch.ctrl.push(now, view, ZoomStep::Wheel(delta.y), delta.y.round());
            self.request_redraw();
        }
        false
    }

    /// Zooms the page by a wheel movement: whole steps, the rest waits for the next event.
    fn ctrl_wheel_apply(&mut self, view: ViewId, dy: f32) {
        self.touch.ctrl_wheel += dy;
        let steps = (self.touch.ctrl_wheel / LINE_SCROLL).trunc();
        if steps == 0.0 {
            return;
        }
        self.touch.ctrl_wheel -= steps * LINE_SCROLL;
        let Some(tab) = self.tabs.active().filter(|t| t.view == view) else { return };
        let (url, persist) = (tab.url.clone(), !tab.private);
        let mut level = tab.zoom;
        for _ in 0..steps.abs() as u32 {
            level = SiteZoom::stepped(&self.config, level, if steps > 0.0 { 1 } else { -1 });
        }
        self.site_zoom.borrow_mut().set(self.store.as_ref(), &self.config, &url, level, persist);
        self.set_tab_zoom(view, level);
    }

    fn ctrl_zoom_apply(&mut self, pending: Pending<ViewId>) {
        match pending.step {
            ZoomStep::Wheel(dy) => self.ctrl_wheel_apply(pending.view, dy),
            ZoomStep::Level(level) => {
                let differs = self
                    .tabs
                    .active()
                    .filter(|t| t.view == pending.view)
                    .is_some_and(|t| (t.zoom - level).abs() > 1e-4);
                if differs {
                    self.set_tab_zoom(pending.view, level);
                }
            }
        }
    }

    /// The page's answer for its oldest Ctrl+wheel event: it used it (a chart zoomed), or the
    /// page zooms.
    pub(super) fn touch_ctrl_verdict(&mut self, view: ViewId, verdict: CtrlVerdict<'_>) {
        // The page measures in css px: its zoom scales what was sent (physical px).
        let zoom = self.tabs.active().filter(|t| t.view == view).map_or(0.0, |t| t.zoom);
        let dy = verdict.dy * 1.2_f64.powf(zoom) as f32;
        for pending in self.touch.ctrl.verdict(view, verdict.frame, verdict.seq, verdict.used, dy) {
            self.ctrl_zoom_apply(pending);
        }
        self.pinch_remember();
    }

    // ---- every frame ----

    /// Advances the swipe's slide and the arrow, ends quiet streams, brings a committed swipe's
    /// new page in, applies the pinch. Returns nothing: it asks for frames itself.
    pub(super) fn touch_tick(&mut self, dt: f32) {
        self.wheel_aid_tick();
        self.pinch_apply();
        let timeout = self.config.input.ctrl_wheel_verdict_timeout_ms as f32 / 1000.0;
        let now = self.touch.now();
        for pending in self.touch.ctrl.expire(now, timeout) {
            self.ctrl_zoom_apply(pending);
        }
        self.pinch_remember();
        if self.touch.ctrl.is_waiting() || self.touch.pinch_remember.is_some() {
            self.request_redraw();
        }
        let now = self.touch.now();
        if self.touch.swipe_view.is_some_and(|v| Some(v) != self.active_view()) {
            // Another tab came forward: the swipe was for the old one.
            self.touch.swipe.reset();
            self.touch.swipe_view = None;
            self.touch.committed = None;
            self.touch.offset.set(0.0);
            self.touch.arrow.set(0.0);
        }
        if let Some(cx) = self.swipe_context()
            && self.touch.swipe.is_active()
        {
            self.touch.swipe.tick(now, &cx);
            self.swipe_follow(&cx);
            if !self.touch.held
                && self.touch.compositor_swipe.is_none()
                && self.touch.swipe.is_quiet(now, &cx)
            {
                // Wheels and X11 send no end: the stream went quiet.
                self.swipe_finish(false);
            }
        }
        let moving = self.touch.offset.step(dt) | self.touch.arrow.step(dt);
        self.reveal_committed();
        if moving
            || self.touch.swipe.is_active()
            || self.touch.committed.is_some()
            || self.touch.wheel_aid.is_some()
        {
            self.request_redraw();
        }
    }

    /// The old page is gone; when the navigation arrived (or took too long) the new one slides
    /// in from the side it was dragged from.
    fn reveal_committed(&mut self) {
        let Some((view, url, at, way, arrived)) =
            self.touch.committed.as_ref().map(|c| (c.view, c.url.clone(), c.at, c.way, c.arrived))
        else {
            return;
        };
        let arrived = match arrived {
            None if !self.touch.offset.is_animating() => {
                let now = Instant::now();
                if let Some(c) = &mut self.touch.committed {
                    c.arrived = Some(now);
                }
                Some(now)
            }
            other => other,
        };
        let input = &self.config.input;
        let tab = self.tabs.active().filter(|t| t.view == view);
        let changed = tab.is_none_or(|t| t.url != url);
        let delay = Duration::from_millis(u64::from(input.swipe_reveal_delay_ms));
        let timeout = Duration::from_millis(u64::from(input.swipe_reveal_timeout_ms));
        let out = arrived.is_some_and(|at| changed && at.elapsed() >= delay) || at.elapsed() >= timeout;
        if !(out || tab.is_none()) {
            return;
        }
        self.touch.committed = None;
        // In from the side it left, a fifth of the way away.
        let width = self.page_rect().size.x;
        self.touch.offset.set(-way.sign() * width * 0.2);
        let token = self.config.motion.swipe_commit;
        self.touch.offset.animate_to(0.0, motion(token));
        self.touch.arrow.set(0.0);
        self.request_redraw();
    }

    // ---- drawing ----

    /// Slides the page layers pushed since `from` by the swipe's offset: they move into one
    /// clipped layer over the ground (where the arrow shows), with a shadow along the page's
    /// edge. Nothing happens while the page rests.
    pub(super) fn touch_slide<'a>(
        &self,
        layers: &mut Vec<Layer<'a>>,
        from: usize,
        page_px: Rect,
        radius: f32,
        scale: f32,
    ) {
        let x = self.touch.offset.value();
        let committed = self.touch.committed.is_some();
        if (x == 0.0 && !committed) || from > layers.len() {
            return;
        }
        let shift = Vec2::new(x * scale, 0.0);
        let theme = self.ui.theme();
        let mut moved = Content { clip: Some(page_px), ..Default::default() };
        let mut images = Vec::new();
        for layer in layers.drain(from..) {
            if let Layer::Image(mut image) = layer {
                image.rect.origin += shift;
                images.push(image);
            }
        }
        // The shadow lies along the page's moving edge, on the side of the ground.
        let page_rect = Rect { origin: page_px.origin + shift, size: page_px.size };
        moved.quads.push(Quad::card_shadow(page_rect, radius, 0.0, 28.0 * scale, [0.0, 0.0, 0.0, 0.22]));
        moved.images = images;
        let ground = theme.color(axion_ui::Paint::Ground);
        let mut backdrop = Content { clip: Some(page_px), ..Default::default() };
        backdrop.quads.push(Quad::fill(page_px, radius, ground));
        self.arrow_draw(&mut backdrop, page_px, x, scale);
        layers.push(Layer::Content(backdrop));
        layers.push(Layer::Content(moved));
    }

    /// The round arrow in the strip the page left free.
    fn arrow_draw(&self, content: &mut Content<'_>, page_px: Rect, x: f32, scale: f32) {
        let strength = self.touch.arrow.value().clamp(0.0, 1.0);
        let way = self.touch.arrow_way;
        let size = self.config.input.swipe_indicator_size * scale;
        let strip = x.abs() * scale;
        // The arrow is centred in the strip, grows with it and stays whole at its fullest.
        let grow = (strip / (size * 1.6)).clamp(0.0, 1.0) * strength;
        if grow <= 0.01 {
            return;
        }
        let theme = self.ui.theme();
        let coming = self.touch.swipe.is_tracking()
            && self
                .swipe_context()
                .is_some_and(|cx| self.touch.swipe.would_commit(self.touch.now(), &cx).is_some());
        let (cx, cy) = match way {
            Way::Right => {
                (page_px.origin.x + (strip / 2.0).min(size * 1.2 + strip * 0.1).max(size * 0.5), 0.0)
            }
            Way::Left => (
                page_px.origin.x + page_px.size.x
                    - (strip / 2.0).min(size * 1.2 + strip * 0.1).max(size * 0.5),
                0.0,
            ),
        };
        let cy = cy + page_px.origin.y + page_px.size.y / 2.0;
        let d = size * (0.55 + 0.45 * grow);
        let disc = Rect { origin: Vec2::new(cx - d / 2.0, cy - d / 2.0), size: Vec2::splat(d) };
        let mut fill = if coming {
            theme.color(axion_ui::Paint::Accent)
        } else {
            theme.color(axion_ui::Paint::Secondary)
        };
        fill[3] *= if coming { grow } else { 0.22 * grow };
        content.quads.push(Quad::fill(disc, d / 2.0, fill));
        let glyph = d * 0.5;
        let mut ink =
            if coming { theme.color(axion_ui::Paint::OnAccent) } else { theme.color(axion_ui::Paint::Label) };
        ink[3] *= grow;
        content.icons.push(IconDraw {
            icon: match way {
                Way::Right => Icon::ChevronLeft,
                Way::Left => Icon::ChevronRight,
            },
            weight: IconWeight::Bold,
            rect: Rect { origin: Vec2::new(cx - glyph / 2.0, cy - glyph / 2.0), size: Vec2::splat(glyph) },
            color: ink,
            rotation: 0.0,
        });
    }

    // ---- capture aids ----

    /// One event of the scripted touchpad scroll, through the path a window event takes: the
    /// swipe may use it, else the page gets it.
    fn wheel_aid_tick(&mut self) {
        let Some((delta, left, sent)) = self.touch.wheel_aid else { return };
        if left == 0 {
            self.touch.wheel_aid = None;
            return;
        }
        self.touch.wheel_aid = Some((delta, left - 1, sent + 1));
        if let Some(pos) = self.touch.wheel_aid_ctrl {
            // Ctrl and the wheel, as with the hand on the key.
            let was = std::mem::replace(&mut self.modifiers.ctrl, true);
            let used = self.touch_wheel(delta, false, TouchPhase::Moved);
            if !used && let Some(view) = self.active_view() {
                let modifiers = crate::input::engine_modifiers(self.modifiers);
                self.engine.send_input(view, &axion_engine::InputEvent::Wheel { pos, delta, modifiers });
            }
            self.modifiers.ctrl = was;
            if left == 1 {
                self.touch.wheel_aid_ctrl = None;
            }
            return;
        }
        let phase = if sent == 0 { TouchPhase::Started } else { TouchPhase::Moved };
        if self.touch_wheel(delta, true, phase) {
            return;
        }
        if let Some(view) = self.active_view() {
            let pos = self.page_rect().size / 2.0;
            let modifiers = crate::input::engine_modifiers(self.modifiers);
            self.engine.send_input(view, &axion_engine::InputEvent::Wheel { pos, delta, modifiers });
        }
    }

    /// `--open=swipe:…`, `swipe-end`, `pinch:…`. Returns whether `what` was one of them.
    pub(super) fn touch_aid(&mut self, what: &str) -> bool {
        if what == "swipe-end" {
            self.swipe_finish(false);
            return true;
        }
        // "wheel-x:DX:STEPS": STEPS frames of touchpad scrolling by DX px sideways; the end is
        // the stream going quiet. Reaches the page like real wheel events.
        // "wheel-ctrl:X:Y:STEPS": STEPS frames of Ctrl and the wheel (zooming in) at X,Y in the page.
        if let Some(spec) = what.strip_prefix("wheel-ctrl:") {
            let mut parts = spec.split(':');
            let mut next = |default: f32| parts.next().and_then(|s| s.parse().ok()).unwrap_or(default);
            let (x, y, steps) = (next(100.0), next(100.0), next(3.0) as u32);
            self.touch.wheel_aid_ctrl = Some(Vec2::new(x, y));
            self.touch.wheel_aid = Some((Vec2::new(0.0, LINE_SCROLL), steps, 0));
            self.request_redraw();
            return true;
        }
        if let Some(spec) = what.strip_prefix("wheel-x:") {
            let mut parts = spec.split(':');
            let dx: f32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(30.0);
            let steps: u32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(20);
            self.touch.wheel_aid = Some((Vec2::new(dx, 0.0), steps, 0));
            self.request_redraw();
            return true;
        }
        if let Some(spec) = what.strip_prefix("swipe:") {
            let mut parts = spec.split(':');
            let way = match parts.next() {
                Some("back" | "right") => Way::Right,
                Some("forward" | "left") => Way::Left,
                _ => return false,
            };
            let share: f32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.5);
            let release = parts.next() == Some("release");
            self.synthetic_swipe(way, share, release);
            return true;
        }
        if let Some(scale) = what.strip_prefix("pinch:") {
            let scale: f64 = scale.parse().unwrap_or(1.5);
            self.pinch_begin(2);
            self.pinch_scale(scale);
            self.pinch_end(false);
            return true;
        }
        false
    }

    /// Feeds a swipe of `share` of the page's width through the same path the fingers take
    /// (the page's verdict is "free"), and holds it unless `release`. A released one is fed in
    /// the past, so it is at rest when let go: only the distance decides.
    fn synthetic_swipe(&mut self, way: Way, share: f32, release: bool) {
        let Some(view) = self.active_view() else { return };
        let Some(cx) = self.swipe_context() else { return };
        let base = self.touch.now() - if release { 1.0 } else { 0.0 };
        self.touch.swipe_view = Some(view);
        self.touch.swipe.begin(base);
        self.touch.swipe.verdict(true);
        let x = way.sign() * share * cx.width / cx.gain;
        // In a few movements, as fingers make them.
        for i in 1..=4 {
            self.touch.swipe.feed(base + 0.01 * i as f32, Vec2::new(x / 4.0, 0.0), &cx);
        }
        self.touch.held = !release;
        self.swipe_follow(&cx);
        if release {
            self.swipe_finish(false);
        }
    }
}

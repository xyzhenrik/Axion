//! Touchpad gestures as state machines (no I/O, no clock of their own: callers pass seconds).
//!
//! - [`Swipe`]: a sideways swipe through history. It sees the horizontal movement of two-finger
//!   scrolling (or of a compositor's N-finger swipe), decides whether it is a swipe at all, waits
//!   for the page to say it does not scroll sideways itself, follows the fingers with an offset
//!   for the page, and on release says whether the swipe goes through (past the threshold, or
//!   fast enough) or springs back.
//! - [`Pinch`]: a pinch zoom. It turns the fingers' scale into a Chromium zoom level within
//!   the zoom limits.
//!
//! The browser draws and navigates ([`crate::browser::gestures`]); this file only decides.

use axion_anim::{RubberBand, VelocityTracker};
use axion_config::Input;
use glam::Vec2;

/// Console messages starting with this come from `swipe.js`: the page's verdict on a sideways
/// swipe ("1": free for a swipe, "0": the page scrolls or keeps the gesture).
pub const MARKER: &str = "\u{1}axion:swipe:";

const SCRIPT: &str = include_str!("swipe.js");

/// The script injected into every frame; it reports at most every `gap_ms`.
pub fn page_script(gap_ms: u32) -> String {
    SCRIPT.replace("__AXION_GAP__", &gap_ms.max(1).to_string())
}

/// What the page's message says: `Some(true)` when a swipe is free to go.
pub fn parse_verdict(message: &str) -> Option<bool> {
    match message.strip_prefix(MARKER)? {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

/// Where a swipe goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// The page was dragged right (fingers moving right).
    Right,
    Left,
}

impl Way {
    pub fn of(x: f32) -> Self {
        if x >= 0.0 { Self::Right } else { Self::Left }
    }

    pub fn sign(self) -> f32 {
        match self {
            Self::Right => 1.0,
            Self::Left => -1.0,
        }
    }
}

/// What the swipe knows about the page and the settings. Passed with every call so a change
/// (the history grew, the window resized, the setting changed) applies at once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Context {
    /// Dragging right goes somewhere (there is a page to go back to).
    pub right: bool,
    pub left: bool,
    /// The page's width (px; the same unit as the movement).
    pub width: f32,
    pub threshold: f32,
    pub velocity: f32,
    pub gain: f32,
    pub min_travel: f32,
    pub resistance: f32,
    pub idle: f32,
    pub verdict_timeout: f32,
}

impl Context {
    pub fn from_config(input: &Input, width: f32, right: bool, left: bool) -> Self {
        Self {
            right,
            left,
            width,
            threshold: input.swipe_threshold.clamp(0.02, 0.95),
            velocity: input.swipe_velocity.max(1.0),
            gain: input.swipe_gain.max(0.05),
            min_travel: input.swipe_min_travel.max(1.0),
            resistance: input.swipe_resistance.clamp(0.0, 1.0),
            idle: input.swipe_idle_ms as f32 / 1000.0,
            verdict_timeout: input.swipe_verdict_timeout_ms as f32 / 1000.0,
        }
    }

    fn goes(&self, way: Way) -> bool {
        match way {
            Way::Right => self.right,
            Way::Left => self.left,
        }
    }
}

/// What the caller does with the movement it just fed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feed {
    /// The page gets it (scrolling): not (yet, or not at all) a swipe.
    Pass,
    /// The swipe has it: the page gets nothing.
    Swallow,
}

/// How a swipe ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ended {
    /// It goes through: navigate, the page slides out the way it was dragged.
    Commit(Way),
    /// Let go too early: the page springs back. `velocity` is where it was going (px/s).
    Cancel { velocity: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    /// No stream of movement.
    Idle,
    /// A stream began; the first movement decides whether it is sideways.
    Deciding,
    /// Sideways; waiting for the page's verdict (movement still scrolls the page).
    Waiting { since: f32 },
    /// The swipe follows the fingers.
    Tracking,
    /// Not ours: vertical, or the page scrolls sideways itself.
    Passing,
}

#[derive(Clone, Debug)]
pub struct Swipe {
    stage: Stage,
    /// Total movement of the stream (the fingers' px, before gain).
    total: Vec2,
    /// The page said it does not scroll in the swipe's direction (`None`: not yet).
    free: Option<bool>,
    last_event: f32,
    tracker: VelocityTracker,
}

impl Default for Swipe {
    fn default() -> Self {
        Self {
            stage: Stage::Idle,
            total: Vec2::ZERO,
            free: None,
            last_event: 0.0,
            tracker: VelocityTracker::default(),
        }
    }
}

impl Swipe {
    /// Whether the swipe holds the stream (the page does not scroll).
    pub fn is_tracking(&self) -> bool {
        self.stage == Stage::Tracking
    }

    /// Whether a stream of movement is going on at all.
    pub fn is_active(&self) -> bool {
        self.stage != Stage::Idle
    }

    /// Starts a stream (a touchpad scroll's first event, a gesture's begin). Whatever was
    /// going on ends without a result: callers end streams with [`Swipe::end`] first.
    pub fn begin(&mut self, now: f32) {
        self.stage = Stage::Deciding;
        self.total = Vec2::ZERO;
        self.free = None;
        self.last_event = now;
        self.tracker.clear();
    }

    /// The page's answer to "may a swipe go this way": it does not scroll that way itself.
    pub fn verdict(&mut self, free: bool) {
        if self.is_active() && self.stage != Stage::Tracking {
            self.free = Some(free);
        }
    }

    /// Movement of the fingers (`delta`: right and down are positive). Starts a stream if none
    /// runs or the last one went quiet (X11 and wheels have no phases).
    pub fn feed(&mut self, now: f32, delta: Vec2, cx: &Context) -> Feed {
        if self.stage == Stage::Idle || (self.stage != Stage::Tracking && now - self.last_event > cx.idle) {
            self.begin(now);
        }
        self.last_event = now;
        self.total += delta;
        if self.stage == Stage::Deciding && self.total.length() >= cx.min_travel {
            // Mostly sideways: a swipe. Anything else is the page's scrolling for this stream.
            self.stage =
                if self.total.x.abs() >= self.total.y.abs() * 2.0 && self.total.x.abs() >= cx.min_travel {
                    Stage::Waiting { since: now }
                } else {
                    Stage::Passing
                };
        }
        self.settle_waiting(now, cx);
        if self.stage == Stage::Tracking {
            self.tracker.push(now, Vec2::new(self.total.x * cx.gain, 0.0));
            Feed::Swallow
        } else {
            Feed::Pass
        }
    }

    /// Advances the wait for the page's verdict (also called when no movement arrives).
    pub fn tick(&mut self, now: f32, cx: &Context) {
        self.settle_waiting(now, cx);
    }

    fn settle_waiting(&mut self, now: f32, cx: &Context) {
        let Stage::Waiting { since } = self.stage else { return };
        match self.free {
            Some(true) => self.start_tracking(now, cx),
            Some(false) => self.stage = Stage::Passing,
            // A page that never answers (Axion's script does not run there) does not scroll.
            None if now - since >= cx.verdict_timeout => self.start_tracking(now, cx),
            None => {}
        }
    }

    fn start_tracking(&mut self, now: f32, cx: &Context) {
        self.stage = Stage::Tracking;
        // From where the fingers are: the movement made while waiting counts.
        self.tracker.push(now, Vec2::new(self.total.x * cx.gain, 0.0));
    }

    /// Whether a stream without phases has gone quiet (call from the frame).
    pub fn is_quiet(&self, now: f32, cx: &Context) -> bool {
        self.is_active() && now - self.last_event > cx.idle
    }

    /// Where the page is drawn (px, positive: to the right), stretched where there is nowhere to
    /// go, and the progress (0..1) towards going through.
    pub fn offset(&self, cx: &Context) -> f32 {
        if self.stage != Stage::Tracking {
            return 0.0;
        }
        let raw = (self.total.x * cx.gain).clamp(-cx.width, cx.width);
        if raw == 0.0 || cx.goes(Way::of(raw)) {
            raw
        } else {
            RubberBand { constant: cx.resistance }.apply(raw, cx.width)
        }
    }

    /// The way the swipe leans (the direction of the page's offset), if it goes anywhere.
    pub fn leaning(&self, cx: &Context) -> Option<Way> {
        let offset = self.offset(cx);
        (self.stage == Stage::Tracking && offset != 0.0 && cx.goes(Way::of(offset))).then(|| Way::of(offset))
    }

    /// Whether the fingers' current movement would take the swipe through if let go now.
    pub fn would_commit(&self, now: f32, cx: &Context) -> Option<Way> {
        let way = self.leaning(cx)?;
        let offset = self.offset(cx).abs();
        // Speed in the swipe's direction (px/s).
        let speed = self.tracker.velocity(now).x * way.sign();
        let far = offset >= cx.width * cx.threshold;
        let fast = speed >= cx.velocity && offset >= cx.min_travel;
        // Past the threshold, but pulled back hard: a cancel.
        let pulled_back = speed <= -cx.velocity;
        ((far && !pulled_back) || fast).then_some(way)
    }

    /// The fingers left (or the stream went quiet). `None` when nothing was swiped.
    pub fn end(&mut self, now: f32, cx: &Context) -> Option<Ended> {
        let result = if self.stage == Stage::Tracking {
            Some(match self.would_commit(now, cx) {
                Some(way) => Ended::Commit(way),
                None => Ended::Cancel { velocity: self.tracker.velocity(now).x },
            })
        } else {
            None
        };
        self.stage = Stage::Idle;
        self.total = Vec2::ZERO;
        self.free = None;
        self.tracker.clear();
        result
    }

    /// Drops the stream without a result (the tab changed, a gesture was cancelled).
    pub fn reset(&mut self) {
        self.stage = Stage::Idle;
        self.total = Vec2::ZERO;
        self.free = None;
        self.tracker.clear();
    }
}

/// A pinch zoom in progress.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pinch {
    active: bool,
    /// The zoom level when the fingers touched.
    start: f64,
    /// The fingers' scale since then (1: unchanged).
    scale: f64,
}

/// A zoom range (Chromium levels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub min: f64,
    pub max: f64,
}

/// The zoom level of a pinch that began at `start` and has scaled the fingers' distance by
/// `scale`. Chromium's levels are powers of 1.2, so with a `sensitivity` of 1 the page grows
/// exactly as much as the fingers spread; larger values exaggerate it.
pub fn level_for_scale(start: f64, scale: f64, sensitivity: f64, range: Range) -> f64 {
    if !scale.is_finite() || scale <= 0.0 {
        return start.clamp(range.min, range.max);
    }
    let levels = scale.ln() / 1.2_f64.ln() * sensitivity.max(0.0);
    (start + levels).clamp(range.min, range.max)
}

impl Pinch {
    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn begin(&mut self, level: f64) {
        *self = Self { active: true, start: level, scale: 1.0 };
    }

    /// The fingers' scale since the start (absolute, as Wayland reports it). Returns the level.
    pub fn set_scale(&mut self, scale: f64, sensitivity: f64, range: Range) -> Option<f64> {
        if !self.active {
            return None;
        }
        self.scale = if scale.is_finite() && scale > 0.0 { scale } else { self.scale };
        Some(level_for_scale(self.start, self.scale, sensitivity, range))
    }

    /// A change of scale (macOS and winit report the pinch as increments: the scale grows by
    /// `delta`, 0.1 for 10 %).
    pub fn add_delta(&mut self, delta: f64, sensitivity: f64, range: Range) -> Option<f64> {
        if !self.active || !delta.is_finite() {
            return None;
        }
        let scale = (self.scale * (1.0 + delta)).max(1e-3);
        self.set_scale(scale, sensitivity, range)
    }

    pub fn end(&mut self) {
        *self = Self::default();
    }

    /// The scale of the pinch now.
    #[cfg(test)]
    pub fn scale(&self) -> f64 {
        self.scale
    }
}

// ---- Ctrl and the wheel: the page first ----

/// Console messages starting with this come from `ctrlwheel.js`: whether the page used a wheel
/// event with Ctrl held (`<frame>:<sequence>:<1 used | 0 free>:<deltaY>`).
pub const CTRL_MARKER: &str = "\u{1}axion:ctrlwheel:";

const CTRL_SCRIPT: &str = include_str!("ctrlwheel.js");

/// The script that tells which Ctrl+wheel events the page used.
pub fn ctrl_page_script() -> &'static str {
    CTRL_SCRIPT
}

/// What the page said about a Ctrl+wheel event.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CtrlVerdict<'a> {
    /// The frame it came from.
    pub frame: &'a str,
    /// The event's number in that frame.
    pub seq: u64,
    /// The page consumed the event (a chart zoomed itself).
    pub used: bool,
    /// The event's vertical movement as the page saw it (css px; the sum of the events
    /// Chromium merged into it).
    pub dy: f32,
}

/// What the page's message says.
pub fn parse_ctrl_verdict(message: &str) -> Option<CtrlVerdict<'_>> {
    let rest = message.strip_prefix(CTRL_MARKER)?;
    let mut parts = rest.split(':');
    let frame = parts.next()?;
    let seq = parts.next()?.parse().ok()?;
    let used = match parts.next()? {
        "1" => true,
        "0" => false,
        _ => return None,
    };
    let dy = parts.next()?.parse().ok()?;
    parts.next().is_none().then_some(CtrlVerdict { frame, seq, used, dy })
}

/// What a Ctrl+wheel event does to the page's zoom unless the page uses it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ZoomStep {
    /// A wheel movement (the browser turns it into zoom steps).
    Wheel(f32),
    /// A pinch: the level the fingers reached.
    Level(f64),
}

/// A wheel event Axion gave the page and has not heard back about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pending<V> {
    pub view: V,
    pub step: ZoomStep,
    /// The movement the page was given (its size tells merged events apart).
    dy: f32,
    at: f32,
}

/// The events waiting for the page's answer, oldest first. The page answers in the order it got
/// them, so an answer belongs to the oldest one of its view; one that does not come in time zooms
/// anyway (pages without the script, or events Chromium merged).
#[derive(Debug)]
pub struct CtrlWheel<V> {
    queue: std::collections::VecDeque<Pending<V>>,
    /// The last event number heard of each frame: older ones are stale.
    seen: std::collections::HashMap<String, u64>,
}

impl<V> Default for CtrlWheel<V> {
    fn default() -> Self {
        Self { queue: Default::default(), seen: Default::default() }
    }
}

impl<V: Copy + PartialEq> CtrlWheel<V> {
    /// An event went to the page at `now` (seconds).
    pub fn push(&mut self, now: f32, view: V, step: ZoomStep, dy: f32) {
        self.queue.push_back(Pending { view, step, dy: dy.abs().max(1.0), at: now });
    }

    pub fn is_waiting(&self) -> bool {
        !self.queue.is_empty()
    }

    /// The page answered for the oldest events of `view`. Chromium merges the events of one
    /// frame, so an answer whose movement (`dy`, in the unit the events were sent in) is larger
    /// than the oldest event's covers the next ones too. Returns what to zoom: nothing when the
    /// page used the events (or the answer is stale or there was nothing to answer).
    pub fn verdict(&mut self, view: V, frame: &str, seq: u64, used: bool, dy: f32) -> Vec<Pending<V>> {
        if self.seen.get(frame).is_some_and(|&last| seq <= last) {
            return Vec::new();
        }
        if self.seen.len() > 64 {
            self.seen.clear();
        }
        self.seen.insert(frame.to_owned(), seq);
        let mut covered = Vec::new();
        let mut sum = 0.0;
        while let Some(at) = self.queue.iter().position(|p| p.view == view) {
            // Another event belongs to this answer when the movement covers half of it.
            if !covered.is_empty() && sum + self.queue[at].dy / 2.0 > dy.abs() {
                break;
            }
            let Some(pending) = self.queue.remove(at) else { break };
            sum += pending.dy;
            covered.push(pending);
        }
        if used { Vec::new() } else { covered }
    }

    /// The events no answer came for within `timeout` seconds: Axion zooms for them.
    pub fn expire(&mut self, now: f32, timeout: f32) -> Vec<Pending<V>> {
        let mut out = Vec::new();
        while self.queue.front().is_some_and(|p| now - p.at >= timeout) {
            out.extend(self.queue.pop_front());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cx() -> Context {
        Context {
            right: true,
            left: true,
            width: 1000.0,
            threshold: 0.3,
            velocity: 900.0,
            gain: 1.0,
            min_travel: 14.0,
            resistance: 0.35,
            idle: 0.14,
            verdict_timeout: 0.12,
        }
    }

    /// Feeds `steps` equal movements a frame apart and returns the time after them.
    fn drag(swipe: &mut Swipe, cx: &Context, from: f32, steps: u32, dx: f32, dy: f32) -> f32 {
        let mut t = from;
        for _ in 0..steps {
            t += 0.016;
            swipe.feed(t, Vec2::new(dx, dy), cx);
        }
        t
    }

    #[test]
    fn ctrl_verdicts_parse() {
        let v = parse_ctrl_verdict("\u{1}axion:ctrlwheel:a1b:7:1:-200").unwrap();
        assert_eq!((v.frame, v.seq, v.used, v.dy), ("a1b", 7, true, -200.0));
        let v = parse_ctrl_verdict("\u{1}axion:ctrlwheel:a1b:8:0:100").unwrap();
        assert_eq!((v.frame, v.seq, v.used, v.dy), ("a1b", 8, false, 100.0));
        assert_eq!(parse_ctrl_verdict("\u{1}axion:ctrlwheel:a1b:x:0:1"), None);
        assert_eq!(parse_ctrl_verdict("\u{1}axion:ctrlwheel:a1b:1:2:1"), None);
        assert_eq!(parse_ctrl_verdict("\u{1}axion:ctrlwheel:a1b:1:0"), None, "no movement");
        assert_eq!(parse_ctrl_verdict("\u{1}axion:ctrlwheel:a1b:1:0:1:9"), None);
        assert_eq!(parse_ctrl_verdict("\u{1}axion:swipe:1"), None);
        assert!(ctrl_page_script().contains("axion:ctrlwheel:"));
    }

    #[test]
    fn a_free_wheel_zooms_and_a_used_one_does_not() {
        let mut w = CtrlWheel::<u32>::default();
        w.push(0.0, 1, ZoomStep::Wheel(100.0), 100.0);
        w.push(0.0, 1, ZoomStep::Wheel(200.0), 200.0);
        assert!(w.verdict(1, "f", 1, true, 100.0).is_empty(), "the chart used the first event");
        let second = w.verdict(1, "f", 2, false, 200.0);
        assert_eq!(second.iter().map(|p| p.step).collect::<Vec<_>>(), [ZoomStep::Wheel(200.0)]);
        assert!(!w.is_waiting());
    }

    #[test]
    fn answers_keep_the_events_order() {
        let mut w = CtrlWheel::<u32>::default();
        for d in [1.0, 2.0, 3.0] {
            w.push(0.0, 1, ZoomStep::Wheel(d * 100.0), 100.0);
        }
        let got: Vec<_> = (1..=3).flat_map(|i| w.verdict(1, "f", i, false, -100.0)).map(|p| p.step).collect();
        assert_eq!(got, [ZoomStep::Wheel(100.0), ZoomStep::Wheel(200.0), ZoomStep::Wheel(300.0)]);
    }

    #[test]
    fn a_merged_event_answers_for_all_it_merged() {
        let mut w = CtrlWheel::<u32>::default();
        for _ in 0..3 {
            w.push(0.0, 1, ZoomStep::Wheel(100.0), 100.0);
        }
        // Chromium gave the page one event of 100 and one of 200.
        assert_eq!(w.verdict(1, "f", 1, true, 100.0).len(), 0);
        assert!(w.is_waiting(), "two are still covered by the next answer");
        assert_eq!(w.verdict(1, "f", 2, false, 200.0).len(), 2, "the merged one counts twice");
        assert!(!w.is_waiting());
        // A free merged event zooms for each event it holds.
        w.push(1.0, 1, ZoomStep::Wheel(100.0), 100.0);
        w.push(1.0, 1, ZoomStep::Wheel(100.0), 100.0);
        assert_eq!(w.verdict(1, "f", 3, false, 200.0).len(), 2);
    }

    #[test]
    fn page_zoom_scales_the_pages_movement_a_little() {
        let mut w = CtrlWheel::<u32>::default();
        w.push(0.0, 1, ZoomStep::Wheel(100.0), 100.0);
        w.push(0.0, 1, ZoomStep::Wheel(100.0), 100.0);
        // The caller scales the page's movement to the sent unit: 91 for 100 is one event.
        assert_eq!(w.verdict(1, "f", 1, false, 91.0).len(), 1);
        assert!(w.is_waiting());
    }

    #[test]
    fn stale_and_foreign_answers_do_nothing() {
        let mut w = CtrlWheel::<u32>::default();
        w.push(0.0, 1, ZoomStep::Wheel(1.0), 100.0);
        assert!(w.verdict(2, "g", 1, false, 100.0).is_empty(), "another view's answer");
        assert!(w.is_waiting());
        assert_eq!(w.verdict(1, "f", 5, false, 100.0).len(), 1);
        w.push(0.1, 1, ZoomStep::Wheel(1.0), 100.0);
        assert!(w.verdict(1, "f", 5, false, 100.0).is_empty(), "a repeated number is stale");
        assert!(w.verdict(1, "f", 4, false, 100.0).is_empty());
        assert!(w.is_waiting());
        // Another frame counts on its own.
        assert_eq!(w.verdict(1, "other", 1, false, 100.0).len(), 1);
    }

    #[test]
    fn a_silent_page_zooms_after_the_timeout() {
        let mut w = CtrlWheel::<u32>::default();
        w.push(0.0, 1, ZoomStep::Wheel(1.0), 100.0);
        w.push(0.02, 1, ZoomStep::Level(0.5), 10.0);
        assert!(w.expire(0.01, 0.03).is_empty());
        let first = w.expire(0.031, 0.03);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].step, ZoomStep::Wheel(1.0));
        let rest = w.expire(0.1, 0.03);
        assert_eq!(rest[0].step, ZoomStep::Level(0.5));
        assert!(!w.is_waiting());
        // An answer that comes after the timeout has nothing to answer.
        assert!(w.verdict(1, "f", 1, false, 100.0).is_empty());
    }

    #[test]
    fn the_pages_verdict_parses() {
        assert_eq!(parse_verdict("\u{1}axion:swipe:1"), Some(true));
        assert_eq!(parse_verdict("\u{1}axion:swipe:0"), Some(false));
        assert_eq!(parse_verdict("\u{1}axion:swipe:x"), None);
        assert_eq!(parse_verdict("\u{1}axion:select:{}"), None);
        let script = page_script(60);
        assert!(script.contains("var GAP = 60;") && !script.contains("__AXION"));
    }

    #[test]
    fn a_vertical_stream_is_the_pages() {
        let (mut s, cx) = (Swipe::default(), cx());
        let t = drag(&mut s, &cx, 0.0, 10, 1.0, 30.0);
        assert!(!s.is_tracking());
        assert_eq!(s.feed(t + 0.016, Vec2::new(40.0, 0.0), &cx), Feed::Pass, "no turning into a swipe");
        assert_eq!(s.end(t + 0.02, &cx), None);
    }

    #[test]
    fn a_swipe_waits_for_the_verdict_then_follows() {
        let (mut s, cx) = (Swipe::default(), cx());
        // Sideways, but the page has not answered: the movement still scrolls the page.
        assert_eq!(s.feed(0.0, Vec2::new(20.0, 1.0), &cx), Feed::Pass);
        assert!(!s.is_tracking());
        s.verdict(true);
        assert_eq!(s.feed(0.016, Vec2::new(10.0, 0.0), &cx), Feed::Swallow);
        // What was moved while waiting counts.
        assert!((s.offset(&cx) - 30.0).abs() < 1e-3);
    }

    #[test]
    fn a_page_that_scrolls_sideways_keeps_the_stream() {
        let (mut s, cx) = (Swipe::default(), cx());
        s.feed(0.0, Vec2::new(30.0, 0.0), &cx);
        s.verdict(false);
        for i in 1..30 {
            assert_eq!(s.feed(i as f32 * 0.016, Vec2::new(40.0, 0.0), &cx), Feed::Pass);
        }
        assert_eq!(s.end(0.6, &cx), None, "nothing to go through");
    }

    #[test]
    fn no_answer_in_time_starts_the_swipe() {
        let (mut s, cx) = (Swipe::default(), cx());
        assert_eq!(s.feed(0.0, Vec2::new(30.0, 0.0), &cx), Feed::Pass);
        assert_eq!(s.feed(0.05, Vec2::new(10.0, 0.0), &cx), Feed::Pass);
        assert_eq!(s.feed(0.13, Vec2::new(10.0, 0.0), &cx), Feed::Swallow);
        assert!((s.offset(&cx) - 50.0).abs() < 1e-3);
    }

    #[test]
    fn a_late_verdict_does_not_stop_a_swipe_that_began() {
        let (mut s, cx) = (Swipe::default(), cx());
        s.feed(0.0, Vec2::new(30.0, 0.0), &cx);
        s.feed(0.13, Vec2::new(10.0, 0.0), &cx);
        assert!(s.is_tracking());
        s.verdict(false);
        assert!(s.is_tracking());
    }

    #[test]
    fn far_enough_goes_through() {
        let (mut s, cx) = (Swipe::default(), cx());
        s.feed(0.0, Vec2::new(20.0, 0.0), &cx);
        s.verdict(true);
        // 0.2 s for 350 px: slow, but past 30 % of 1000.
        let t = drag(&mut s, &cx, 0.0, 12, 28.0, 0.0);
        assert!(s.offset(&cx) > 300.0);
        // The fingers rest, then lift.
        assert_eq!(s.end(t + 0.3, &cx), Some(Ended::Commit(Way::Right)));
        assert!(!s.is_active());
    }

    #[test]
    fn short_and_slow_springs_back() {
        let (mut s, cx) = (Swipe::default(), cx());
        s.feed(0.0, Vec2::new(20.0, 0.0), &cx);
        s.verdict(true);
        let t = drag(&mut s, &cx, 0.0, 10, 5.0, 0.0);
        assert!(matches!(s.end(t + 0.3, &cx), Some(Ended::Cancel { .. })));
    }

    #[test]
    fn a_flick_goes_through_when_short() {
        let (mut s, cx) = (Swipe::default(), cx());
        s.feed(0.0, Vec2::new(-20.0, 0.0), &cx);
        s.verdict(true);
        // 150 px in 40 ms: 3750 px/s to the left.
        let t = drag(&mut s, &cx, 0.0, 3, -40.0, 0.0);
        assert!(s.offset(&cx).abs() < cx.width * cx.threshold);
        assert_eq!(s.end(t + 0.005, &cx), Some(Ended::Commit(Way::Left)));
    }

    #[test]
    fn pulling_back_at_the_end_cancels() {
        let (mut s, cx) = (Swipe::default(), cx());
        s.feed(0.0, Vec2::new(20.0, 0.0), &cx);
        s.verdict(true);
        let t = drag(&mut s, &cx, 0.0, 10, 40.0, 0.0);
        assert!(s.offset(&cx) > 300.0);
        // Back towards the start, fast, but still past the threshold when let go.
        let t = drag(&mut s, &cx, t, 5, -20.0, 0.0);
        assert!(s.offset(&cx) > 300.0);
        assert!(matches!(s.end(t, &cx), Some(Ended::Cancel { velocity }) if velocity < 0.0));
    }

    #[test]
    fn a_flick_the_other_way_than_the_offset_does_not_commit() {
        let (mut s, cx) = (Swipe::default(), cx());
        s.feed(0.0, Vec2::new(20.0, 0.0), &cx);
        s.verdict(true);
        let t = drag(&mut s, &cx, 0.0, 3, 6.0, 0.0);
        let t = drag(&mut s, &cx, t, 3, -9.0, 0.0);
        assert!(matches!(s.end(t, &cx), Some(Ended::Cancel { .. })));
    }

    #[test]
    fn no_history_stretches_and_never_commits() {
        let (mut s, mut cx) = (Swipe::default(), cx());
        cx.right = false;
        s.feed(0.0, Vec2::new(20.0, 0.0), &cx);
        s.verdict(true);
        let t = drag(&mut s, &cx, 0.0, 30, 60.0, 0.0);
        let offset = s.offset(&cx);
        assert!(offset > 0.0 && offset < 400.0, "stretched, not following: {offset}");
        assert_eq!(s.leaning(&cx), None);
        assert!(matches!(s.end(t, &cx), Some(Ended::Cancel { .. })));
    }

    #[test]
    fn the_offset_never_leaves_the_window() {
        let (mut s, cx) = (Swipe::default(), cx());
        s.feed(0.0, Vec2::new(20.0, 0.0), &cx);
        s.verdict(true);
        drag(&mut s, &cx, 0.0, 100, 90.0, 0.0);
        assert_eq!(s.offset(&cx), 1000.0);
    }

    #[test]
    fn a_quiet_stream_is_over_and_the_next_one_starts_new() {
        let (mut s, cx) = (Swipe::default(), cx());
        s.feed(0.0, Vec2::new(20.0, 0.0), &cx);
        s.verdict(true);
        s.feed(0.016, Vec2::new(20.0, 0.0), &cx);
        assert!(s.is_tracking());
        assert!(!s.is_quiet(0.1, &cx));
        assert!(s.is_quiet(0.2, &cx));
        assert!(s.end(0.2, &cx).is_some());
        // A later movement is a new stream: undecided again.
        assert_eq!(s.feed(1.0, Vec2::new(-30.0, 0.0), &cx), Feed::Pass);
        assert!(!s.is_tracking());
    }

    #[test]
    fn gain_scales_the_page_but_not_the_decision() {
        let (mut s, mut cx) = (Swipe::default(), cx());
        cx.gain = 2.0;
        s.feed(0.0, Vec2::new(20.0, 0.0), &cx);
        s.verdict(true);
        s.feed(0.016, Vec2::new(10.0, 0.0), &cx);
        assert!((s.offset(&cx) - 60.0).abs() < 1e-3);
    }

    #[test]
    fn pinch_scales_the_level_within_the_limits() {
        let range = Range { min: -3.0, max: 3.0 };
        let mut p = Pinch::default();
        assert_eq!(p.set_scale(2.0, 1.0, range), None, "not begun");
        p.begin(0.0);
        // Twice as far apart: ln 2 / ln 1.2 = 3.8 levels, but 3 is the limit.
        assert_eq!(p.set_scale(2.0, 1.0, range), Some(3.0));
        let level = p.set_scale(1.2, 1.0, range).unwrap();
        assert!((level - 1.0).abs() < 1e-9);
        // Back to where the fingers began: where the zoom began.
        assert!((p.set_scale(1.0, 1.0, range).unwrap()).abs() < 1e-9);
        // Sensitivity stretches it; bad scales change nothing.
        assert!((p.set_scale(1.2, 2.0, range).unwrap() - 2.0).abs() < 1e-9);
        assert!((p.set_scale(f64::NAN, 1.0, range).unwrap() - 1.0).abs() < 1e-9);
        p.end();
        assert!(!p.is_active());
    }

    #[test]
    fn pinch_increments_multiply_and_start_from_the_level() {
        let range = Range { min: -3.0, max: 3.0 };
        let mut p = Pinch::default();
        p.begin(1.0);
        p.add_delta(0.1, 1.0, range);
        let level = p.add_delta(0.1, 1.0, range).unwrap();
        assert!((p.scale() - 1.21).abs() < 1e-9);
        assert!((level - (1.0 + 1.21_f64.ln() / 1.2_f64.ln())).abs() < 1e-9);
        // Shrinking past the minimum stays at the minimum.
        for _ in 0..200 {
            p.add_delta(-0.2, 1.0, range);
        }
        assert_eq!(p.add_delta(-0.2, 1.0, range), Some(-3.0));
    }
}

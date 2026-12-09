//! The "drip" from the design ("Drip — button to popover"): a glass shape grows out of the
//! button that opened it to its final rectangle, and shrinks back into it when it closes. Its
//! content follows the glass (axion-ui maps it onto the glass's visual frame and fades it with
//! the glass's growth), so there is no separate content animation to fall out of step.
//!
//! The motion is the kit's own (`axion-liquid`, `Scene::morph_from` / `shrink_into`): each edge
//! of the shape is a value on a *launched* spring (`Animated::launch_to`), full speed on the
//! first frame and an exponential landing, never an overshoot. Opening uses `motion.emerge`
//! (`Spring::EMERGE`: 95 % there after 0.21 s, settled by 0.45 s), closing `motion.recede`
//! (`Spring::RECEDE`, quicker); the last frame of a close is exactly the origin's frame. A
//! spring from rest would lag for 50 ms and leave a growing menu squeezed into a blob, which
//! is what the old per-edge springs and their overshoot clamps worked around.
//!
//! Flat mode (`glass.style = "flat"`) and Reduce Motion have no drops: the shape is simply at
//! its target frame and appears with a short fade and a slight scale on a critically damped
//! spring (`fade()`), and leaves the same way. Callers read the same `frame()`, `growth()` and
//! `phase()`; `fade()` is the opacity they apply and `fades()` says the drop is off (no
//! bridges, no proxy).

use axion_compositor::Rect as Frame;
use axion_config::{Config, LaunchSpec, SpringSpec};
use axion_liquid::{Animated, Spring as Launched};
use axion_physics::Spring;
use glam::Vec2;

/// An edge counts as arrived within this many logical px of its target …
const SETTLED_PX: f32 = 0.4;
/// … and slower than this (logical px per second): a launched landing is still creeping
/// towards its target at a few px/s when it is within a fraction of a pixel of it.
const SETTLED_SPEED: f32 = 20.0;
/// Fade mode: the card counts as gone / shown at this fade.
const FADE_SETTLED: f32 = 0.004;
/// A shape this close (logical px) to inside its origin counts as drained into it.
const INSIDE_TOLERANCE_PX: f32 = 0.5;
/// Frames longer than this (window hidden, debugger) are clamped.
const MAX_FRAME: f32 = 0.1;

/// Edge indices: left, top, right, bottom.
const LEFT: usize = 0;
const TOP: usize = 1;
const RIGHT: usize = 2;
const BOTTOM: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Closed,
    Opening,
    Open,
    Closing,
}

pub struct Drip {
    /// Left, top, right, bottom (logical px).
    edges: [Animated; 4],
    /// Where it came from (and returns to).
    anchor: Frame,
    target: Frame,
    phase: Phase,
    /// Fade mode (flat or Reduce Motion, see the module docs): no drip, a fade instead.
    flat: bool,
    fade: Animated,
    /// The spring a retarget glides on (the launched one, or the fade's in fade mode).
    glide: Launched,
    /// Fade mode: the share of its size the card appears at (`motion.fade_scale_from`).
    fade_scale: f32,
    /// Opening: the first steps are limited to `step_max` seconds each (see `Motion::open_step_max_ms`).
    guard_frames: u32,
    step_max: f32,
}

/// A spring from the config, at the configured speed (Reduce Motion: quick, no overshoot; flat
/// mode: never bouncing).
pub fn spring(config: &Config, spec: SpringSpec) -> Spring {
    let motion = &config.motion;
    if config.glass.reduce_motion {
        Spring::new(0.2 * motion.speed, 1.0)
    } else {
        Spring::new(spec.response * motion.speed, config.glass.damping(spec.damping))
    }
}

/// The kit's spring of a launched preset, at the configured speed.
fn launched(config: &Config, spec: LaunchSpec) -> Launched {
    Launched::new(spec.duration * config.motion.speed, spec.bounce)
}

/// The short, critically damped fade of Reduce Motion and flat mode (`motion.reduce_response`).
fn fade_spring(config: &Config) -> Launched {
    Launched::new(config.motion.reduce_response * config.motion.speed, 0.0)
}

fn edges_of(frame: Frame) -> [f32; 4] {
    let max = frame.origin + frame.size;
    [frame.origin.x, frame.origin.y, max.x, max.y]
}

/// Whether a launched edge has arrived.
fn arrived(edge: &Animated) -> bool {
    (edge.value - edge.target).abs() < SETTLED_PX && edge.velocity.abs() < SETTLED_SPEED
}

impl Default for Drip {
    fn default() -> Self {
        Self::new()
    }
}

impl Drip {
    pub fn new() -> Self {
        Self {
            edges: std::array::from_fn(|_| Animated::new(0.0, Launched::SNAPPY)),
            anchor: Frame::default(),
            target: Frame::default(),
            phase: Phase::Closed,
            flat: false,
            fade: Animated::new(0.0, Launched::SMOOTH),
            glide: Launched::EMERGE,
            fade_scale: 1.0,
            guard_frames: 0,
            step_max: f32::INFINITY,
        }
    }

    /// The time building the surface took must not count as animation time: its first steps
    /// are short however long the frames were.
    fn arm_guard(&mut self, config: &Config) {
        let max = config.motion.open_step_max_ms;
        self.guard_frames = if max > 0.0 { config.motion.open_guard_frames } else { 0 };
        self.step_max = (max / 1000.0).max(0.0);
    }

    /// Fade mode: the card is at its target at once and fades in or out.
    fn start_fade(&mut self, config: &Config, to: f32) {
        self.fade.animate_to(to, fade_spring(config));
    }

    /// Whether the drop is off (flat mode, Reduce Motion): the card only fades, so nothing
    /// joins it to its origin.
    pub fn fades(&self) -> bool {
        self.flat
    }

    /// 1 in liquid mode; in fade mode how far the card has faded in (0-1): the opacity of the
    /// shape and its content.
    pub fn fade(&self) -> f32 {
        if self.flat { self.fade.value.clamp(0.0, 1.0) } else { 1.0 }
    }

    /// Sends every edge to `frame`: launched on `spring` (a surface a tap sends somewhere), or
    /// retargeted keeping its velocity (`launch` 0: the list grew, the window was resized).
    fn send_to(&mut self, frame: Frame, spring: Launched, launch: f32) {
        for (edge, value) in self.edges.iter_mut().zip(edges_of(frame)) {
            if launch > 0.0 {
                edge.launch_to(value, spring, launch);
            } else {
                edge.animate_to(value, spring);
            }
        }
    }

    /// Starts growing from `anchor` to `target` (logical px).
    pub fn open(&mut self, config: &Config, anchor: Frame, target: Frame) {
        self.open_from(config, anchor, anchor, target);
    }

    /// Starts growing from `start` (a shape inside `anchor`) to `target`; it shrinks back into
    /// `anchor` when it closes.
    pub fn open_from(&mut self, config: &Config, anchor: Frame, start: Frame, target: Frame) {
        self.flat = config.glass.is_flat() || config.glass.reduce_motion;
        self.arm_guard(config);
        if self.phase == Phase::Closed {
            // Fade mode: it starts where it ends, and only fades.
            let from = if self.flat { target } else { start };
            for (edge, value) in self.edges.iter_mut().zip(edges_of(from)) {
                edge.snap(value);
            }
            self.fade.snap(0.0);
        }
        self.begin_opening(config, anchor, target);
    }

    fn begin_opening(&mut self, config: &Config, anchor: Frame, target: Frame) {
        self.anchor = anchor;
        self.target = target;
        if self.flat {
            self.glide = fade_spring(config);
            self.start_fade(config, 1.0);
            self.send_to(target, self.glide, 0.0);
        } else {
            let spec = config.motion.emerge;
            self.glide = launched(config, spec);
            self.send_to(target, self.glide, spec.launch);
        }
        self.fade_scale = config.motion.fade_scale_from.clamp(0.0, 1.0);
        self.phase = Phase::Opening;
    }

    /// Opens from a point at the top edge's middle of `target` (a context menu: top edge fixed,
    /// it grows down and out) when closed; else like [`Drip::show`].
    pub fn show_from_top(&mut self, config: &Config, anchor: Frame, target: Frame) {
        if self.phase == Phase::Closed {
            let start = Frame { origin: Vec2::new(target.center().x, target.origin.y), size: Vec2::ZERO };
            self.open_from(config, anchor, start, target);
        } else {
            self.show(config, anchor, target);
        }
    }

    /// Moves the target (the list grew while typing, the window was resized) without
    /// restarting: the glass glides to its new size instead of jumping or growing again.
    pub fn retarget(&mut self, target: Frame) {
        if self.phase == Phase::Opening || self.phase == Phase::Open {
            self.target = target;
            self.send_to(target, self.glide, 0.0);
        }
    }

    /// Opens if closed or closing (growing out of `anchor`), else glides to `target`.
    pub fn show(&mut self, config: &Config, anchor: Frame, target: Frame) {
        match self.phase {
            Phase::Open | Phase::Opening => self.retarget(target),
            // Reopened while shrinking back: turn around from where it is, no new start.
            Phase::Closing => {
                self.flat = config.glass.is_flat() || config.glass.reduce_motion;
                self.begin_opening(config, anchor, target);
            }
            Phase::Closed => self.open(config, anchor, target),
        }
    }

    /// Shrinks back into `anchor` instead of where it came from.
    pub fn close_into(&mut self, config: &Config, anchor: Frame) {
        self.anchor = anchor;
        self.close(config);
    }

    /// Shrinks back into the anchor and lands exactly on its frame.
    pub fn close(&mut self, config: &Config) {
        if self.phase == Phase::Closed {
            return;
        }
        self.flat = config.glass.is_flat() || config.glass.reduce_motion;
        if self.flat {
            self.start_fade(config, 0.0);
        } else {
            let spec = config.motion.recede;
            self.send_to(self.anchor, launched(config, spec), spec.launch);
        }
        self.phase = Phase::Closing;
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Whether the shape lies wholly inside the origin's glass (it is drained into it).
    fn inside_anchor(&self) -> bool {
        let e = edges_of(self.anchor);
        let now = edges_of(self.raw_frame());
        now[LEFT] >= e[LEFT] - INSIDE_TOLERANCE_PX
            && now[TOP] >= e[TOP] - INSIDE_TOLERANCE_PX
            && now[RIGHT] <= e[RIGHT] + INSIDE_TOLERANCE_PX
            && now[BOTTOM] <= e[BOTTOM] + INSIDE_TOLERANCE_PX
    }

    pub fn step(&mut self, dt: f32) -> Phase {
        if self.phase == Phase::Closed {
            return self.phase;
        }
        let dt = if self.guard_frames > 0 && dt > 0.0 {
            // Only frames that advance count (the opening call steps by 0).
            self.guard_frames -= 1;
            tracing::trace!(dt, limited = dt.min(self.step_max), "popover opening: guarded step");
            dt.min(self.step_max)
        } else {
            dt
        };
        let dt = dt.clamp(0.0, MAX_FRAME);
        for edge in &mut self.edges {
            edge.step(dt);
        }
        let landed = self.edges.iter().all(arrived);
        if self.flat {
            self.fade.step(dt);
            let faded_in = (self.fade.value - 1.0).abs() < FADE_SETTLED;
            self.phase = match self.phase {
                Phase::Opening if landed && faded_in => Phase::Open,
                Phase::Closing if self.fade.value <= FADE_SETTLED => Phase::Closed,
                phase => phase,
            };
            return self.phase;
        }
        self.phase = match self.phase {
            Phase::Opening if landed => Phase::Open,
            Phase::Closing if landed || self.inside_anchor() => Phase::Closed,
            phase => phase,
        };
        self.phase
    }

    /// The edges as a rectangle (never inside out, should an edge pass another).
    fn raw_frame(&self) -> Frame {
        let e = |i: usize| self.edges[i].value;
        let lo = Vec2::new(e(LEFT).min(e(RIGHT)), e(TOP).min(e(BOTTOM)));
        let hi = Vec2::new(e(LEFT).max(e(RIGHT)), e(TOP).max(e(BOTTOM)));
        Frame { origin: lo, size: (hi - lo).max(Vec2::ONE) }
    }

    /// The glass's current rectangle.
    pub fn frame(&self) -> Frame {
        let frame = self.raw_frame();
        if !self.flat {
            return frame;
        }
        // Fade mode: a slight scale about the centre as it fades.
        let k = self.fade_scale + (1.0 - self.fade_scale) * self.fade.value.clamp(0.0, 1.0);
        Frame { origin: frame.center() - frame.size * k / 2.0, size: frame.size * k }
    }

    /// How far it has grown towards its target (0 at the anchor, 1 there; by the smaller axis).
    pub fn growth(&self) -> f32 {
        if self.flat {
            return if self.phase == Phase::Closed { 0.0 } else { self.fade() };
        }
        let travel = (self.target.size - self.anchor.size).abs().max(Vec2::ONE);
        let grown = ((self.frame().size - self.anchor.size).max(Vec2::ZERO) / travel).min_element();
        match self.phase {
            Phase::Closed => 0.0,
            _ => grown.clamp(0.0, 1.0),
        }
    }

    /// How far it has grown along the axis it travels furthest on (0 at the anchor, 1 at the
    /// target): unlike [`Drip::growth`] it is not held at 0 by an axis that doesn't grow (a
    /// menu as wide as, or narrower than, the row it flows out of).
    pub fn progress(&self) -> f32 {
        if self.phase == Phase::Closed {
            return 0.0;
        }
        if self.flat {
            return self.fade();
        }
        let travel = (self.target.size - self.anchor.size).abs();
        let axis = if travel.y >= travel.x { 1 } else { 0 };
        let grown = (self.frame().size[axis] - self.anchor.size[axis]) / travel[axis].max(1.0);
        grown.abs().clamp(0.0, 1.0)
    }

    /// Where it flows out of (and back into).
    pub fn anchor(&self) -> Frame {
        self.anchor
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How far (0-1, by height) the drip has grown after steps of `dts` seconds.
    fn grown_after(config: &Config, dts: &[f32]) -> f32 {
        let mut drip = Drip::new();
        let anchor = Frame::new(100.0, 10.0, 34.0, 34.0);
        let target = Frame::new(60.0, 70.0, 280.0, 300.0);
        drip.open(config, anchor, target);
        // The opening call steps by 0, as `Popover::open` does.
        drip.step(0.0);
        for &dt in dts {
            drip.step(dt);
        }
        (drip.frame().size.y - anchor.size.y) / (target.size.y - anchor.size.y)
    }

    #[test]
    fn a_slow_first_frame_does_not_make_the_glass_leap_ahead() {
        let config = Config::default();
        // The frame after the click took 100 ms (content built, glyphs shaped): it counts as one
        // short step, not as 100 ms of the spring.
        let hitch = grown_after(&config, &[0.1]);
        let smooth = grown_after(&config, &[0.02]);
        assert!((hitch - smooth).abs() < 1e-6, "hitch {hitch} vs one short frame {smooth}");
        assert!(hitch < 0.3, "the first frame shows a drop, not the final glass: {hitch}");
        // Without the guard the same frame leaps far ahead (the bug).
        let mut off = Config::default();
        off.motion.open_step_max_ms = 0.0;
        assert!(grown_after(&off, &[0.1]) > 0.6);
        // The guard only covers the first frames: later ones are as long as they are.
        let frames = config.motion.open_guard_frames as usize;
        let mut dts = vec![0.016; frames];
        dts.push(0.1);
        assert!(grown_after(&config, &dts) > grown_after(&config, &vec![0.016; frames + 1]));
    }

    #[test]
    fn a_surface_leaves_at_full_speed() {
        // Launched: a fifth of the way on the first 60 Hz frame (a spring from rest: 3 %).
        let mut config = Config::default();
        config.motion.open_step_max_ms = 0.0;
        assert!(grown_after(&config, &[1.0 / 60.0]) > 0.2);
    }

    #[test]
    fn flat_mode_fades_in_over_the_same_guarded_steps() {
        let mut config = Config::default();
        config.glass.style = axion_config::GlassStyle::Flat;
        let mut drip = Drip::new();
        drip.open(&config, Frame::new(0.0, 0.0, 30.0, 30.0), Frame::new(50.0, 50.0, 200.0, 200.0));
        drip.step(0.0);
        drip.step(0.1);
        assert!(drip.fade() < 0.5, "a slow first frame does not show the flat card at once: {}", drip.fade());
    }

    #[test]
    fn opens_and_closes() {
        let config = Config::default();
        let mut drip = Drip::new();
        let anchor = Frame::new(100.0, 10.0, 34.0, 34.0);
        let target = Frame::new(60.0, 70.0, 280.0, 300.0);
        drip.open(&config, anchor, target);
        assert_eq!(drip.frame().size, anchor.size);
        for _ in 0..240 {
            drip.step(1.0 / 120.0);
        }
        assert_eq!(drip.phase(), Phase::Open);
        assert!((drip.frame().size - target.size).length() < 1.0);
        drip.close(&config);
        for _ in 0..240 {
            drip.step(1.0 / 120.0);
        }
        assert_eq!(drip.phase(), Phase::Closed);
    }

    #[test]
    fn closing_shrinks_into_the_anchor_without_ever_swelling() {
        let config = Config::default();
        let mut drip = Drip::new();
        // The page menu button in the bar, the menu below it.
        let anchor = Frame::new(300.0, 10.0, 34.0, 34.0);
        let target = Frame::new(100.0, 56.0, 280.0, 300.0);
        drip.open(&config, anchor, target);
        for _ in 0..360 {
            drip.step(1.0 / 120.0);
        }
        drip.close(&config);
        let mut last = drip.frame();
        let (mut frames, mut widest) = (0, 0.0_f32);
        while drip.step(1.0 / 120.0) != Phase::Closed {
            last = drip.frame();
            widest = widest.max(last.size.x);
            frames += 1;
            assert!(frames < 600, "never settles");
        }
        assert!(widest <= target.size.x + 0.01, "never swells while closing: {widest}");
        // Quick but not instant, and the last frame is the button itself.
        assert!(frames > 8 && frames < 120, "{frames}");
        assert!(
            (drip.frame().center() - anchor.center()).length() < 1.0 || last.size.x <= anchor.size.x + 1.0
        );
        assert!(anchor.contains(last.center()));
    }

    #[test]
    fn no_edge_ever_passes_its_target() {
        // The launched landing is exponential: no overshoot, whatever happens mid-flight.
        let config = Config::default();
        let anchor = Frame::new(100.0, 10.0, 34.0, 34.0);
        let target = Frame::new(60.0, 60.0, 300.0, 400.0);
        let mut drip = Drip::new();
        drip.open(&config, anchor, target);
        let (to, from) = (edges_of(target), edges_of(anchor));
        for _ in 0..480 {
            drip.step(1.0 / 240.0);
            let now = edges_of(drip.frame());
            for i in 0..4 {
                let dir = (to[i] - from[i]).signum();
                assert!((now[i] - to[i]) * dir <= 1e-3, "edge {i} at {} past {}", now[i], to[i]);
            }
        }
    }

    fn flat_config() -> Config {
        let mut config = Config::default();
        config.glass.style = axion_config::GlassStyle::Flat;
        config
    }

    #[test]
    fn flat_mode_appears_in_place_with_a_fade_and_no_overshoot() {
        let config = flat_config();
        let mut drip = Drip::new();
        let anchor = Frame::new(100.0, 10.0, 34.0, 34.0);
        let target = Frame::new(60.0, 70.0, 280.0, 300.0);
        drip.open(&config, anchor, target);
        // At the target (not the anchor) from the first frame, only a touch smaller, invisible.
        let first = drip.frame();
        assert!((first.center() - target.center()).length() < 0.5);
        assert!(first.size.x > target.size.x * 0.9 && first.size.x < target.size.x);
        assert_eq!(drip.fade(), 0.0);
        let mut last = 0.0;
        for _ in 0..240 {
            drip.step(1.0 / 120.0);
            assert!(drip.fade() >= last - 1e-5 && drip.fade() <= 1.0, "fade {}", drip.fade());
            last = drip.fade();
            // The shape never leaves its target's neighbourhood: no drip.
            let width = drip.frame().size.x;
            assert!(width <= target.size.x + 0.01 && width >= target.size.x * 0.95);
        }
        assert_eq!(drip.phase(), Phase::Open);
        assert!((drip.frame().size - target.size).length() < 0.1);
        assert!((drip.growth() - 1.0).abs() < 1e-3);
        drip.close(&config);
        assert_eq!(drip.phase(), Phase::Closing);
        for _ in 0..240 {
            drip.step(1.0 / 120.0);
        }
        assert_eq!(drip.phase(), Phase::Closed);
        assert_eq!(drip.growth(), 0.0);
    }

    #[test]
    fn liquid_mode_never_fades_the_shape() {
        let config = Config::default();
        let mut drip = Drip::new();
        drip.open(&config, Frame::new(0.0, 0.0, 30.0, 30.0), Frame::new(0.0, 40.0, 200.0, 200.0));
        assert_eq!(drip.fade(), 1.0);
    }

    #[test]
    fn flat_springs_are_never_underdamped() {
        let flat = flat_config();
        for spec in [flat.motion.snappy, flat.motion.liquid, flat.motion.fling] {
            assert!(spring(&flat, spec).damping_ratio >= 1.0);
        }
        let liquid = Config::default();
        assert_eq!(spring(&liquid, liquid.motion.liquid).damping_ratio, liquid.motion.liquid.damping);
    }

    #[test]
    fn the_presets_are_the_kits_launched_springs() {
        // `axion_liquid::Spring::EMERGE` / `RECEDE`, so a change to the kit's feel is one place.
        let m = Config::default().motion;
        assert_eq!(
            (m.emerge.duration, m.emerge.bounce),
            (Launched::EMERGE.duration, Launched::EMERGE.bounce)
        );
        assert_eq!(
            (m.recede.duration, m.recede.bounce),
            (Launched::RECEDE.duration, Launched::RECEDE.bounce)
        );
        assert_eq!((m.emerge.launch, m.recede.launch), (1.0, 1.0));
    }
}

#[cfg(test)]
mod motion_tests;

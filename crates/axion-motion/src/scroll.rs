//! `ScrollPhysics`: one axis of UIScrollView-style scrolling, as a pure stepper.
//!
//! - **Dragging** follows the finger 1:1 inside the bounds; beyond them the *displayed* offset is
//!   the bound plus Apple's rubber band of the finger's overscroll ([`rubber_band_with`]), so
//!   reversing the finger retraces the same path.
//! - **Momentum** decays exponentially, `rate` per millisecond ([`DECELERATION_NORMAL`]); distance
//!   and velocity are exact in `dt` ([`decay_distance`]), and the rest point is [`project`].
//!   Hitting a bound turns the remaining velocity into a critically damped spring out and back.
//! - **Targets** ([`ScrollTarget`], `scrollTargetBehavior`): on release the projected rest point
//!   is snapped (paging: at most one page from where the drag began; view-aligned: nearest
//!   stop) and the offset springs there carrying the release velocity.
//! - **Interruption** never drops velocity: [`ScrollPhysics::scroll_to`] retargets the running
//!   spring/momentum with the current velocity, and [`ScrollPhysics::begin_drag`] returns it so a
//!   catch-and-throw can continue from it.
//! - **Reduce Motion** ([`MotionPolicy`]): no glide and no bounce; a release lands on its final
//!   (clamped, snapped) offset at once.
//!
//! Offsets are scroll-offset coordinates: `min..=max` is the legal range, `viewport` the size of
//! the visible window along the axis (the rubber band's `d`). The caller flips finger deltas.

use crate::fluid::{
    DECELERATION_NORMAL, RUBBER_BAND_C, decay_distance, project, rubber_band_inverse, rubber_band_slope,
    rubber_band_with,
};
use crate::spring::Spring;
use crate::transaction::MotionPolicy;

/// How `.viewAligned` limits a single gesture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ViewAlignedLimit {
    /// Any number of views (`.never`).
    Never,
    /// At most one view from where the gesture began (`.always`).
    #[default]
    OneView,
}

/// `scrollTargetBehavior`.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum ScrollTarget {
    /// Free scrolling.
    #[default]
    None,
    /// `.paging`: stops at multiples of `page`, at most one page per gesture.
    Paging { page: f32 },
    /// `.viewAligned`: stops at the given (ascending) offsets.
    ViewAligned { stops: Vec<f32>, limit: ViewAlignedLimit },
}

impl ScrollTarget {
    /// `count` equally sized views of `extent` with `spacing` between them; the first one
    /// aligns at offset 0 (`inset` shifts every stop, e.g. a leading content margin).
    pub fn uniform_views(count: usize, extent: f32, spacing: f32, inset: f32) -> Self {
        let stops = (0..count).map(|i| i as f32 * (extent + spacing) - inset).collect();
        Self::ViewAligned { stops, limit: ViewAlignedLimit::OneView }
    }

    /// The offset a release settles on. `start` is the offset when the drag began,
    /// `projected` where the momentum would end; the result is inside `min..=max`.
    pub fn resolve(&self, start: f32, projected: f32, min: f32, max: f32) -> f32 {
        let hi = max.max(min);
        let clamp = |x: f32| x.clamp(min, hi);
        match self {
            Self::None => clamp(projected),
            Self::Paging { page } if *page > 0.0 => {
                let from = (start / page).round();
                let to = (projected / page).round().clamp(from - 1.0, from + 1.0);
                clamp(to * page)
            }
            Self::Paging { .. } => clamp(projected),
            Self::ViewAligned { stops, limit } => {
                let nearest = |x: f32| {
                    stops
                        .iter()
                        .enumerate()
                        .min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs()))
                        .map(|(i, _)| i)
                };
                let Some(mut i) = nearest(projected) else { return clamp(projected) };
                if *limit == ViewAlignedLimit::OneView
                    && let Some(i0) = nearest(start)
                {
                    i = i.clamp(i0.saturating_sub(1), (i0 + 1).min(stops.len() - 1));
                }
                clamp(stops[i])
            }
        }
    }
}

/// Tunables (all reconstructed from UIKit; see `docs/physics.md`).
#[derive(Clone, Debug, PartialEq)]
pub struct ScrollConfig {
    /// Fraction of velocity kept per millisecond.
    pub deceleration_rate: f32,
    pub rubber_band_c: f32,
    /// Overscroll allowed (false: clamp hard at the bounds).
    pub bounces: bool,
    /// Spring-back from overscroll and out of a momentum bound hit (never bounces further).
    pub bounce_spring: Spring,
    /// Spring that settles on a snap target or a `scroll_to`.
    pub settle_spring: Spring,
    /// Below this speed (units/s) momentum ends.
    pub stop_velocity: f32,
    /// Below this distance a spring counts as arrived.
    pub rest_distance: f32,
    pub target: ScrollTarget,
}

impl Default for ScrollConfig {
    fn default() -> Self {
        Self {
            deceleration_rate: DECELERATION_NORMAL,
            rubber_band_c: RUBBER_BAND_C,
            bounces: true,
            bounce_spring: Spring::new(0.45, 0.0),
            settle_spring: Spring::new(0.4, 0.0),
            stop_velocity: 0.5,
            rest_distance: 0.01,
            target: ScrollTarget::None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Idle,
    /// `raw` is the unconstrained finger position, `start` the offset when the drag began.
    Dragging {
        raw: f32,
        start: f32,
    },
    Momentum,
    Spring {
        target: f32,
        spring: Spring,
    },
}

#[derive(Clone, Debug)]
pub struct ScrollPhysics {
    pub config: ScrollConfig,
    pub policy: MotionPolicy,
    offset: f32,
    velocity: f32,
    min: f32,
    max: f32,
    viewport: f32,
    state: State,
}

impl ScrollPhysics {
    pub fn new(config: ScrollConfig) -> Self {
        Self {
            config,
            policy: MotionPolicy::default(),
            offset: 0.0,
            velocity: 0.0,
            min: 0.0,
            max: 0.0,
            viewport: 1.0,
            state: State::Idle,
        }
    }

    /// Legal offsets `min..=max` for a window of `viewport` units (content shorter than the
    /// window: `max == min`).
    pub fn set_bounds(&mut self, min: f32, max: f32, viewport: f32) {
        self.min = min;
        self.max = max.max(min);
        self.viewport = viewport.max(1.0);
    }

    pub fn offset(&self) -> f32 {
        self.offset
    }

    /// Current speed in offset units per second (what an interruption inherits).
    pub fn velocity(&self) -> f32 {
        self.velocity
    }

    pub fn is_dragging(&self) -> bool {
        matches!(self.state, State::Dragging { .. })
    }

    /// Momentum or a spring is running.
    pub fn is_animating(&self) -> bool {
        matches!(self.state, State::Momentum | State::Spring { .. })
    }

    /// Signed distance outside `min..=max` (0 inside).
    pub fn overscroll(&self) -> f32 {
        if self.offset < self.min {
            self.offset - self.min
        } else if self.offset > self.max {
            self.offset - self.max
        } else {
            0.0
        }
    }

    /// Jumps to `offset` (clamped) and stops.
    pub fn set_offset(&mut self, offset: f32) {
        self.offset = offset.clamp(self.min, self.max);
        self.velocity = 0.0;
        self.state = State::Idle;
    }

    fn display(&self, raw: f32) -> f32 {
        let over = if raw < self.min {
            raw - self.min
        } else if raw > self.max {
            raw - self.max
        } else {
            return raw;
        };
        if !self.config.bounces {
            return raw - over;
        }
        let bound = if over < 0.0 { self.min } else { self.max };
        bound + rubber_band_with(over, self.viewport, self.config.rubber_band_c)
    }

    fn raw_of(&self, offset: f32) -> f32 {
        let over = self.overscroll_of(offset);
        if over == 0.0 {
            return offset;
        }
        let bound = if over < 0.0 { self.min } else { self.max };
        bound + rubber_band_inverse(over, self.viewport, self.config.rubber_band_c)
    }

    fn overscroll_of(&self, offset: f32) -> f32 {
        if offset < self.min {
            offset - self.min
        } else if offset > self.max {
            offset - self.max
        } else {
            0.0
        }
    }

    /// The finger lands. Motion stops where it is; returns the velocity it had, so a caller may
    /// let a catch-without-move resume it (UIKit itself stops dead).
    pub fn begin_drag(&mut self) -> f32 {
        let carried = self.velocity;
        self.state = State::Dragging { raw: self.raw_of(self.offset), start: self.offset };
        carried
    }

    /// The finger moved the content by `delta` offset units.
    pub fn drag_by(&mut self, delta: f32) {
        let State::Dragging { raw, start } = self.state else { return };
        let raw = raw + delta;
        self.state = State::Dragging { raw, start };
        self.offset = self.display(raw);
    }

    /// The finger lifts at `velocity` (offset units/s, from a [`crate::VelocityTracker`]).
    pub fn end_drag(&mut self, velocity: f32) {
        let start = match self.state {
            State::Dragging { start, .. } => start,
            _ => self.offset,
        };
        let cfg = &self.config;
        let over = self.overscroll();

        if self.policy.reduce_motion {
            let projected = self.offset + project(velocity, cfg.deceleration_rate);
            let to = if over != 0.0 {
                self.offset - over
            } else {
                cfg.target.resolve(start, projected, self.min, self.max)
            };
            self.set_offset(to);
            return;
        }
        if over != 0.0 {
            // Back to the bound with the display speed (finger speed through the band's slope).
            let raw_over = rubber_band_inverse(over, self.viewport, cfg.rubber_band_c);
            self.velocity = velocity * rubber_band_slope(raw_over, self.viewport, cfg.rubber_band_c);
            self.state = State::Spring { target: self.offset - over, spring: cfg.bounce_spring.critical() };
            return;
        }
        self.velocity = velocity;
        if cfg.target != ScrollTarget::None {
            let projected = self.offset + project(velocity, cfg.deceleration_rate);
            let to = cfg.target.resolve(start, projected, self.min, self.max);
            self.state = State::Spring { target: to, spring: cfg.settle_spring };
        } else if velocity.abs() > cfg.stop_velocity {
            self.state = State::Momentum;
        } else {
            self.velocity = 0.0;
            self.state = State::Idle;
        }
    }

    /// Animates to `target` (clamped) with `spring`, from the current offset **and velocity**
    /// (an interruption redirects the motion instead of restarting it). Reduce Motion jumps.
    pub fn scroll_to(&mut self, target: f32, spring: Spring) {
        let target = target.clamp(self.min, self.max);
        if self.policy.reduce_motion {
            self.set_offset(target);
            return;
        }
        self.state = State::Spring { target, spring };
    }

    /// Advances by `dt` seconds (exact at any step). Returns `true` while something moves.
    pub fn step(&mut self, dt: f32) -> bool {
        let dt = if dt.is_finite() { dt.max(0.0) * self.policy.speed.max(0.0) } else { 0.0 };
        match self.state {
            State::Idle | State::Dragging { .. } => return false,
            State::Momentum => self.step_momentum(dt),
            State::Spring { target, spring } => self.step_spring(target, spring, dt),
        }
        self.is_animating()
    }

    fn step_momentum(&mut self, dt: f32) {
        let cfg = &self.config;
        let (r, v0) = (cfg.deceleration_rate, self.velocity);
        let new = self.offset + decay_distance(v0, r, dt);
        let bound = if new > self.max {
            Some(self.max)
        } else if new < self.min {
            Some(self.min)
        } else {
            None
        };
        let Some(bound) = bound else {
            self.offset = new;
            self.velocity = v0 * r.powf(dt * 1000.0);
            if self.velocity.abs() < cfg.stop_velocity {
                self.velocity = 0.0;
                self.state = State::Idle;
            }
            return;
        };
        if !cfg.bounces {
            self.set_offset(bound);
            return;
        }
        // Time to the bound: decay_distance(v0, r, t) = need  =>  r^n = 1 - need·1000(1-r)/(v0 r).
        let need = bound - self.offset;
        let ratio = need * 1000.0 * (1.0 - r) / (v0 * r);
        let n = if ratio < 1.0 { (1.0 - ratio).ln() / r.ln() } else { dt * 1000.0 };
        let t_hit = (n / 1000.0).clamp(0.0, dt);
        let spring = cfg.bounce_spring.critical();
        self.offset = bound;
        self.velocity = v0 * r.powf(t_hit * 1000.0);
        self.state = State::Spring { target: bound, spring };
        self.step_spring(bound, spring, dt - t_hit);
    }

    fn step_spring(&mut self, target: f32, spring: Spring, dt: f32) {
        let (x, v) = spring.solve(self.offset - target, self.velocity, dt);
        self.offset = target + x;
        self.velocity = v;
        let cfg = &self.config;
        if x.abs() < cfg.rest_distance && v.abs() < cfg.stop_velocity {
            self.offset = target;
            self.velocity = 0.0;
            self.state = State::Idle;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 240.0;

    fn scroller(min: f32, max: f32, viewport: f32) -> ScrollPhysics {
        let mut s = ScrollPhysics::new(ScrollConfig::default());
        s.set_bounds(min, max, viewport);
        s
    }

    fn run(s: &mut ScrollPhysics, seconds: f32) {
        for _ in 0..(seconds / DT).round() as u32 {
            s.step(DT);
        }
    }

    #[test]
    fn dragging_is_one_to_one_inside_and_rubber_banded_outside() {
        let mut s = scroller(0.0, 1000.0, 500.0);
        s.begin_drag();
        s.drag_by(300.0);
        assert_eq!(s.offset(), 300.0);
        s.drag_by(-300.0);
        s.drag_by(-100.0);
        let want = -(100.0 * 500.0 * 0.55 / (500.0 + 0.55 * 100.0));
        assert!((s.offset() - want).abs() < 1e-3, "{} vs {want}", s.offset());
        assert!((s.overscroll() - want).abs() < 1e-3);
        // Reversing the finger retraces the same path.
        s.drag_by(60.0);
        let want = -(40.0 * 500.0 * 0.55 / (500.0 + 0.55 * 40.0));
        assert!((s.offset() - want).abs() < 1e-3);
        s.drag_by(40.0);
        assert!(s.offset().abs() < 1e-4);
        // The far end resists the same way.
        s.drag_by(1000.0);
        s.drag_by(200.0);
        let want = 1000.0 + 200.0 * 500.0 * 0.55 / (500.0 + 0.55 * 200.0);
        assert!((s.offset() - want).abs() < 1e-2, "{}", s.offset());
    }

    #[test]
    fn momentum_comes_to_rest_at_the_projection() {
        let mut s = scroller(-1e6, 1e6, 500.0);
        s.begin_drag();
        s.end_drag(2000.0);
        assert!(s.is_animating());
        // One second in: closed form distance and velocity.
        run(&mut s, 1.0);
        let r = DECELERATION_NORMAL;
        assert!((s.offset() - decay_distance(2000.0, r, 1.0)).abs() < 0.5, "{}", s.offset());
        assert!((s.velocity() - 2000.0 * r.powf(1000.0)).abs() < 1.0);
        run(&mut s, 12.0);
        assert!(!s.is_animating());
        assert!((s.offset() - project(2000.0, r)).abs() < 1.0, "{}", s.offset());
        assert_eq!(s.velocity(), 0.0);
    }

    #[test]
    fn momentum_is_independent_of_the_step_size() {
        let end = |dt: f32| {
            let mut s = scroller(-1e6, 1e6, 500.0);
            s.begin_drag();
            s.end_drag(-1500.0);
            for _ in 0..(2.0 / dt).round() as u32 {
                s.step(dt);
            }
            s.offset()
        };
        assert!((end(1.0 / 30.0) - end(1.0 / 480.0)).abs() < 0.5);
    }

    #[test]
    fn slow_release_does_not_glide() {
        let mut s = scroller(0.0, 1000.0, 500.0);
        s.begin_drag();
        s.drag_by(10.0);
        s.end_drag(0.2);
        assert!(!s.is_animating());
        assert_eq!(s.velocity(), 0.0);
        assert!(!s.step(DT));
    }

    #[test]
    fn momentum_into_the_bound_overshoots_by_the_spring_peak_and_returns() {
        let mut s = scroller(0.0, 1000.0, 500.0);
        s.set_offset(900.0);
        s.begin_drag();
        s.end_drag(3000.0);
        // Hit speed from the closed form: v_hit = v0 - need·1000(1-r)/r.
        let r = DECELERATION_NORMAL;
        let v_hit = 3000.0 - 100.0 * 1000.0 * (1.0 - r) / r;
        let omega = s.config.bounce_spring.critical().angular_frequency();
        let peak = v_hit / (omega * std::f32::consts::E);
        let mut max_over = 0.0_f32;
        for _ in 0..(3.0 / DT).round() as u32 {
            s.step(DT);
            max_over = max_over.max(s.overscroll());
        }
        assert!((max_over - peak).abs() < 0.02 * peak + 0.05, "peak {max_over} vs {peak}");
        assert!(!s.is_animating());
        assert_eq!(s.offset(), 1000.0);
    }

    #[test]
    fn non_bouncing_scroller_clamps() {
        let mut s = scroller(0.0, 1000.0, 500.0);
        s.config.bounces = false;
        s.set_offset(900.0);
        s.begin_drag();
        s.drag_by(500.0);
        assert_eq!(s.offset(), 1000.0);
        s.end_drag(4000.0);
        run(&mut s, 1.0);
        assert_eq!(s.offset(), 1000.0);
        assert!(!s.is_animating());
    }

    #[test]
    fn release_in_overscroll_springs_back_without_crossing() {
        let mut s = scroller(0.0, 1000.0, 500.0);
        s.begin_drag();
        s.drag_by(-300.0);
        let start = s.offset();
        assert!(start < -50.0);
        s.end_drag(0.0);
        let mut last = start;
        for _ in 0..(2.0 / DT).round() as u32 {
            s.step(DT);
            assert!(s.offset() <= 1e-4, "never crosses the bound: {}", s.offset());
            assert!(s.offset() >= last - 1e-4, "monotone return");
            last = s.offset();
        }
        assert_eq!(s.offset(), 0.0);
        assert!(!s.is_animating());
    }

    #[test]
    fn paging_moves_at_most_one_page_and_follows_the_drag_past_half() {
        let page = 400.0;
        let mut s = scroller(0.0, 1600.0, 400.0);
        s.config.target = ScrollTarget::Paging { page };
        // Hard fling forward: one page only.
        s.begin_drag();
        s.drag_by(60.0);
        s.end_drag(6000.0);
        run(&mut s, 3.0);
        assert_eq!(s.offset(), page);
        // Slow drag past the middle (not at rest in the first place): next page.
        s.begin_drag();
        s.drag_by(250.0);
        s.end_drag(0.0);
        run(&mut s, 3.0);
        assert_eq!(s.offset(), 2.0 * page);
        // Short drag: back to where it was.
        s.begin_drag();
        s.drag_by(120.0);
        s.end_drag(0.0);
        run(&mut s, 3.0);
        assert_eq!(s.offset(), 2.0 * page);
        // Fling backwards.
        s.begin_drag();
        s.drag_by(-30.0);
        s.end_drag(-9000.0);
        run(&mut s, 3.0);
        assert_eq!(s.offset(), page);
        // The last page is clamped to the bound.
        let mut s = scroller(0.0, 1000.0, 400.0);
        s.config.target = ScrollTarget::Paging { page };
        s.set_offset(800.0);
        s.begin_drag();
        s.end_drag(5000.0);
        run(&mut s, 3.0);
        assert_eq!(s.offset(), 1000.0);
    }

    #[test]
    fn view_aligned_snaps_to_the_nearest_view_and_can_be_unlimited() {
        let target = ScrollTarget::uniform_views(10, 100.0, 20.0, 0.0);
        let ScrollTarget::ViewAligned { stops, .. } = &target else { panic!() };
        assert_eq!(stops[3], 360.0);
        // Projected 5 views away, limited to one.
        assert_eq!(target.resolve(0.0, 600.0, 0.0, 1000.0), 120.0);
        assert_eq!(target.resolve(0.0, 70.0, 0.0, 1000.0), 120.0, "nearest of 0 / 120 is 120");
        assert_eq!(target.resolve(0.0, 50.0, 0.0, 1000.0), 0.0);
        let free = ScrollTarget::ViewAligned { stops: stops.clone(), limit: ViewAlignedLimit::Never };
        assert_eq!(free.resolve(0.0, 600.0, 0.0, 1000.0), 600.0);
        assert_eq!(free.resolve(0.0, 5000.0, 0.0, 1000.0), 1000.0, "clamped into the bounds");
        assert_eq!(
            ScrollTarget::ViewAligned { stops: vec![], limit: ViewAlignedLimit::Never }
                .resolve(0.0, 3.0, 0.0, 9.0),
            3.0
        );
    }

    #[test]
    fn snapping_carries_the_release_velocity() {
        let mut s = scroller(0.0, 1600.0, 400.0);
        s.config.target = ScrollTarget::Paging { page: 400.0 };
        s.begin_drag();
        s.drag_by(100.0);
        s.end_drag(2500.0);
        assert_eq!(s.velocity(), 2500.0);
        // First step follows the exact spring solution from (x0 = -300, v0 = 2500).
        s.step(0.01);
        let (x, v) = s.config.settle_spring.solve(100.0 - 400.0, 2500.0, 0.01);
        assert!((s.offset() - (400.0 + x)).abs() < 1e-3);
        assert!((s.velocity() - v).abs() < 1e-2);
    }

    #[test]
    fn interruption_keeps_position_and_velocity() {
        let mut s = scroller(-1e6, 1e6, 500.0);
        s.begin_drag();
        s.end_drag(3000.0);
        run(&mut s, 0.3);
        let (offset, velocity) = (s.offset(), s.velocity());
        assert!(velocity > 1000.0);
        // Retarget: nothing jumps.
        s.scroll_to(5000.0, Spring::SMOOTH);
        assert_eq!(s.offset(), offset);
        assert_eq!(s.velocity(), velocity);
        s.step(DT);
        let (x, v) = Spring::SMOOTH.solve(offset - 5000.0, velocity, DT);
        assert!((s.offset() - (5000.0 + x)).abs() < 1e-3);
        assert!((s.velocity() - v).abs() < 1e-2);
        run(&mut s, 3.0);
        assert_eq!(s.offset(), 5000.0);
        // A catch reports what it stopped.
        let mut s = scroller(-1e6, 1e6, 500.0);
        s.begin_drag();
        s.end_drag(3000.0);
        run(&mut s, 0.1);
        let v = s.velocity();
        let before = s.offset();
        assert_eq!(s.begin_drag(), v);
        assert!(s.is_dragging());
        assert_eq!(s.offset(), before);
        assert!(!s.step(DT), "a held scroller does not move");
    }

    #[test]
    fn catching_an_overscrolled_scroller_continues_from_the_displayed_offset() {
        let mut s = scroller(0.0, 1000.0, 500.0);
        s.begin_drag();
        s.drag_by(-200.0);
        s.end_drag(0.0);
        run(&mut s, 0.1);
        let shown = s.offset();
        assert!(shown < 0.0);
        s.begin_drag();
        s.drag_by(0.0);
        assert!((s.offset() - shown).abs() < 1e-2, "{} vs {shown}", s.offset());
    }

    #[test]
    fn reduce_motion_lands_immediately() {
        let mut s = scroller(0.0, 1000.0, 400.0);
        s.policy.reduce_motion = true;
        s.begin_drag();
        s.drag_by(100.0);
        s.end_drag(3000.0);
        assert!(!s.is_animating());
        assert_eq!(s.offset(), 100.0 + project(3000.0, DECELERATION_NORMAL).min(900.0));
        // Overscroll snaps back at once, paging snaps at once.
        s.begin_drag();
        s.drag_by(5000.0);
        s.end_drag(0.0);
        assert_eq!(s.offset(), 1000.0);
        s.config.target = ScrollTarget::Paging { page: 400.0 };
        s.set_offset(0.0);
        s.begin_drag();
        s.drag_by(300.0);
        s.end_drag(0.0);
        assert_eq!(s.offset(), 400.0);
        s.scroll_to(800.0, Spring::SMOOTH);
        assert_eq!(s.offset(), 800.0);
        assert!(!s.is_animating());
    }

    #[test]
    fn policy_speed_scales_time() {
        let mut a = scroller(-1e6, 1e6, 500.0);
        let mut b = scroller(-1e6, 1e6, 500.0);
        b.policy.speed = 2.0;
        for s in [&mut a, &mut b] {
            s.begin_drag();
            s.end_drag(1000.0);
        }
        run(&mut a, 1.0);
        run(&mut b, 0.5);
        assert!((a.offset() - b.offset()).abs() < 0.5);
    }
}

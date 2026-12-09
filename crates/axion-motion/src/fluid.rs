//! Fluid-interface helpers (WWDC18 "Designing Fluid Interfaces"): velocity tracking, UIKit's
//! rubber band, deceleration projection. The canonical implementations; `axion-physics`
//! re-exports them.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use glam::Vec2;

/// Estimates pointer velocity from recent samples, for flings on release.
///
/// Timestamps are seconds (`push_at`, deterministic and testable) or `Instant`s (`push`, which
/// measures from the first instant it saw).
#[derive(Clone, Debug)]
pub struct VelocityTracker {
    samples: VecDeque<(f32, Vec2)>,
    window: f32,
    origin: Option<Instant>,
}

impl Default for VelocityTracker {
    fn default() -> Self {
        Self::new(Duration::from_millis(80))
    }
}

impl VelocityTracker {
    /// `window`: only samples this recent contribute (older ones are dropped, at least two stay).
    pub fn new(window: Duration) -> Self {
        Self { samples: VecDeque::new(), window: window.as_secs_f32(), origin: None }
    }

    /// Adds a sample taken at wall-clock `time`.
    pub fn push(&mut self, time: Instant, position: Vec2) {
        let origin = *self.origin.get_or_insert(time);
        self.push_at(time.saturating_duration_since(origin).as_secs_f32(), position);
    }

    /// Adds a sample taken `seconds` after an arbitrary fixed origin.
    pub fn push_at(&mut self, seconds: f32, position: Vec2) {
        self.samples.push_back((seconds, position));
        while let Some(&(t, _)) = self.samples.front() {
            if seconds - t > self.window && self.samples.len() > 2 {
                self.samples.pop_front();
            } else {
                break;
            }
        }
    }

    pub fn clear(&mut self) {
        self.samples.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// Velocity in units per second; zero if there aren't enough samples.
    pub fn velocity(&self) -> Vec2 {
        match (self.samples.front(), self.samples.back()) {
            (Some(&(t0, p0)), Some(&(t1, p1))) => {
                let dt = t1 - t0;
                if dt > 1e-4 { (p1 - p0) / dt } else { Vec2::ZERO }
            }
            _ => Vec2::ZERO,
        }
    }
}

/// UIScrollView's rubber-band constant `c`.
pub const RUBBER_BAND_C: f32 = 0.55;

/// UIScrollView's rubber band: `f(x, d, c) = (1 - 1 / (x·c/d + 1)) · d`, with `x` the overscroll
/// distance, `d` the view's dimension along the axis (`range`) and `c` 0.55. Approaches `range`
/// asymptotically, slope `c` at the boundary.
pub fn rubber_band_with(offset: f32, range: f32, c: f32) -> f32 {
    if range <= 0.0 || c <= 0.0 {
        return 0.0;
    }
    let x = offset.abs();
    ((1.0 - 1.0 / (x * c / range + 1.0)) * range).copysign(offset)
}

/// [`rubber_band_with`] at Apple's constant 0.55.
pub fn rubber_band(offset: f32, range: f32) -> f32 {
    rubber_band_with(offset, range, RUBBER_BAND_C)
}

/// Slope `d/dx` of the rubber band at overscroll `x` (`c / (x·c/d + 1)²`): how fast the display
/// moves per unit of finger travel.
pub fn rubber_band_slope(offset: f32, range: f32, c: f32) -> f32 {
    if range <= 0.0 || c <= 0.0 {
        return 0.0;
    }
    let u = offset.abs() * c / range + 1.0;
    c / (u * u)
}

/// Inverse of [`rubber_band_with`]: the finger travel that displays `shown` (`|shown| < range`).
pub fn rubber_band_inverse(shown: f32, range: f32, c: f32) -> f32 {
    if range <= 0.0 || c <= 0.0 {
        return 0.0;
    }
    let s = shown.abs().min(range * 0.999_999);
    (range * s / (range - s) / c).copysign(shown)
}

/// How much glass stretches when pulled `distance` away from its rest position: the Apple
/// rubber band over the element's `range` (its size), scaled so the asymptote is `max`.
/// `stretch = max · f(distance, range, c) / range`; 0 at rest, `max` only at infinity.
pub fn drag_stretch(distance: f32, max: f32, range: f32, c: f32) -> f32 {
    if max <= 0.0 || range <= 0.0 {
        return 0.0;
    }
    max * rubber_band_with(distance.max(0.0), range, c) / range
}

/// `UIScrollView.DecelerationRate.normal`.
pub const DECELERATION_NORMAL: f32 = 0.998;
/// `UIScrollView.DecelerationRate.fast`.
pub const DECELERATION_FAST: f32 = 0.99;

/// Where a fling released with `velocity` (units/s) comes to rest, relative to its start:
/// `v/1000 · rate / (1 - rate)` (WWDC18 "Designing Fluid Interfaces" `project`).
pub fn project(velocity: f32, rate: f32) -> f32 {
    if rate >= 1.0 { 0.0 } else { velocity / 1000.0 * rate / (1.0 - rate) }
}

/// Distance travelled `seconds` after release with `rate` per millisecond; tends to
/// [`project`] as `seconds` grows. `v0/1000 · rate (1 - rate^n) / (1 - rate)` with `n = 1000 s`.
pub fn decay_distance(velocity: f32, rate: f32, seconds: f32) -> f32 {
    if rate >= 1.0 {
        return velocity * seconds;
    }
    let n = (seconds * 1000.0).max(0.0);
    velocity / 1000.0 * rate * (1.0 - rate.powf(n)) / (1.0 - rate)
}

/// Rubber-banding applied to a 2D offset along its own direction.
pub fn rubber_band_vec(offset: Vec2, limit: f32) -> Vec2 {
    let len = offset.length();
    if len < 1e-6 { Vec2::ZERO } else { offset / len * rubber_band(len, limit) }
}

/// Exponential decay of a fling velocity. `rate` is the fraction kept per millisecond,
/// like `UIScrollView.decelerationRate` (0.998 normal, 0.99 fast).
pub fn decay(velocity: Vec2, dt: f32, rate: f32) -> Vec2 {
    velocity * rate.powf(dt * 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_stretch_is_monotonic_saturating_and_capped() {
        let (max, range, c) = (0.08, 40.0, RUBBER_BAND_C);
        assert_eq!(drag_stretch(0.0, max, range, c), 0.0);
        let mut last = 0.0;
        let mut last_gain = f32::MAX;
        for i in 1..=200 {
            let v = drag_stretch(i as f32 * 5.0, max, range, c);
            assert!(v >= last && v <= max, "{v}");
            let gain = v - last;
            assert!(gain <= last_gain + 1e-6, "resistance grows: gain {gain}");
            last_gain = gain;
            last = v;
        }
        assert!((drag_stretch(1e7, max, range, c) - max).abs() < 1e-4);
        assert!((drag_stretch(range, max, range, c) / max - 0.354_838_7).abs() < 1e-5);
        assert_eq!(drag_stretch(50.0, 0.0, range, c), 0.0);
        assert_eq!(drag_stretch(-3.0, max, range, c), 0.0);
    }

    #[test]
    fn rubber_band_matches_apples_values() {
        assert!((rubber_band(100.0, 100.0) - 35.483_87).abs() < 1e-3);
        assert!((rubber_band(200.0, 100.0) - 52.380_95).abs() < 1e-3);
        let (x, d, c) = (37.0_f32, 120.0_f32, 0.55_f32);
        assert!((rubber_band(x, d) - x * d * c / (d + c * x)).abs() < 1e-3);
        assert!((rubber_band(0.01, 100.0) / 0.01 - 0.55).abs() < 1e-3);
        assert!((rubber_band_with(100.0, 100.0, 1.0) - 50.0).abs() < 1e-4);
        assert_eq!(rubber_band(0.0, 100.0), 0.0);
        assert_eq!(rubber_band(10.0, 0.0), 0.0);
    }

    #[test]
    fn rubber_band_is_bounded_and_monotonic() {
        let limit = 100.0;
        let mut last = 0.0;
        for i in 1..1000 {
            let v = rubber_band(i as f32, limit);
            assert!(v > last && v < limit);
            last = v;
        }
        assert_eq!(rubber_band(-50.0, limit), -rubber_band(50.0, limit));
    }

    #[test]
    fn slope_and_inverse_are_consistent_with_the_band() {
        let (d, c) = (300.0, RUBBER_BAND_C);
        assert!((rubber_band_slope(0.0, d, c) - c).abs() < 1e-6, "slope c at the boundary");
        for x in [1.0_f32, 20.0, 150.0, 900.0] {
            let h = 1e-2;
            let numeric = (rubber_band_with(x + h, d, c) - rubber_band_with(x - h, d, c)) / (2.0 * h);
            assert!((numeric - rubber_band_slope(x, d, c)).abs() < 2e-3, "x={x}");
            let back = rubber_band_inverse(rubber_band_with(x, d, c), d, c);
            assert!((back - x).abs() / x < 1e-3, "x={x}: {back}");
        }
        assert_eq!(rubber_band_inverse(0.0, d, c), 0.0);
        assert!(rubber_band_inverse(-50.0, d, c) < 0.0);
    }

    #[test]
    fn projection_matches_uikit_deceleration() {
        assert!((project(1000.0, DECELERATION_NORMAL) - 499.0).abs() < 0.5);
        assert!((project(1000.0, DECELERATION_FAST) - 99.0).abs() < 0.01);
        assert_eq!(project(1000.0, 1.0), 0.0);
    }

    #[test]
    fn decay_distance_converges_to_the_projection() {
        let v = 2400.0;
        for rate in [DECELERATION_NORMAL, DECELERATION_FAST] {
            assert!((decay_distance(v, rate, 60.0) - project(v, rate)).abs() < 1e-2);
            assert_eq!(decay_distance(v, rate, 0.0), 0.0);
        }
        let r = 0.998_f32;
        let want = v / 1000.0 * r * (1.0 - r.powi(1000)) / (1.0 - r);
        assert!((decay_distance(v, r, 1.0) - want).abs() < 0.5);
        let d = decay(Vec2::new(v, 0.0), 1.0, r);
        assert!((d.x - v * r.powi(1000)).abs() < 1.0);
    }

    #[test]
    fn velocity_tracker_measures_constant_motion() {
        let mut t = VelocityTracker::default();
        let start = Instant::now();
        for i in 0..10 {
            t.push(start + Duration::from_millis(i * 10), Vec2::new(i as f32 * 10.0, 0.0));
        }
        let v = t.velocity();
        assert!((v.x - 1000.0).abs() < 1.0, "{v}");
    }

    #[test]
    fn velocity_tracker_forgets_old_samples() {
        let mut t = VelocityTracker::default();
        assert_eq!(t.velocity(), Vec2::ZERO);
        for i in 0..10 {
            t.push_at(i as f32 * 0.01, Vec2::new(i as f32, 0.0));
        }
        for i in 1..=10 {
            t.push_at(0.1 + i as f32 * 0.01, Vec2::new(9.0 + i as f32 * 20.0, 0.0));
        }
        assert!((t.velocity().x - 2000.0).abs() < 100.0, "{}", t.velocity());
        t.clear();
        assert!(t.is_empty());
    }
}

//! Drag helpers: release velocity and rubber banding.

use glam::Vec2;

/// Samples this recent (seconds) make up the release velocity.
pub const DEFAULT_VELOCITY_WINDOW: f32 = 0.08;
/// Enough for the window at 1000 Hz pointers; older samples are overwritten.
const CAPACITY: usize = 96;

/// Estimates pointer velocity from recent samples, without allocating.
#[derive(Clone, Debug)]
pub struct VelocityTracker {
    /// Ring of `(seconds, position)`.
    samples: [(f32, Vec2); CAPACITY],
    next: usize,
    len: usize,
    window: f32,
}

impl Default for VelocityTracker {
    fn default() -> Self {
        Self::new(DEFAULT_VELOCITY_WINDOW)
    }
}

impl VelocityTracker {
    pub fn new(window: f32) -> Self {
        Self { samples: [(0.0, Vec2::ZERO); CAPACITY], next: 0, len: 0, window }
    }

    /// Adds a sample taken `seconds` after an arbitrary fixed origin.
    pub fn push(&mut self, seconds: f32, position: Vec2) {
        self.samples[self.next] = (seconds, position);
        self.next = (self.next + 1) % CAPACITY;
        self.len = (self.len + 1).min(CAPACITY);
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    /// Units per second at time `now`; zero if the pointer has rested for longer than the
    /// window or there are not two samples to compare.
    pub fn velocity(&self, now: f32) -> Vec2 {
        // Newest first.
        let mut recent = (1..=self.len).map(|i| self.samples[(self.next + CAPACITY - i) % CAPACITY]);
        let Some((t1, p1)) = recent.next() else { return Vec2::ZERO };
        if now - t1 > self.window {
            return Vec2::ZERO;
        }
        // The oldest sample inside the window; a sparse pointer falls back to the previous one.
        let mut first = None;
        for (t, p) in recent {
            if first.is_some() && t1 - t > self.window {
                break;
            }
            first = Some((t, p));
        }
        match first {
            Some((t0, p0)) if t1 - t0 > 1e-4 => (p1 - p0) / (t1 - t0),
            _ => Vec2::ZERO,
        }
    }
}

/// Resistance past an edge: `shown = x·c·d / (d + c·x)` for overscroll `x`, view size `d` and
/// constant `c`. It starts with slope `c` and never reaches `d`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RubberBand {
    pub constant: f32,
}

impl Default for RubberBand {
    fn default() -> Self {
        Self { constant: 0.55 }
    }
}

impl RubberBand {
    /// What to display for an overscroll of `offset` (signed) in a view of size `range`.
    pub fn apply(self, offset: f32, range: f32) -> f32 {
        if range <= 0.0 || self.constant <= 0.0 {
            return 0.0;
        }
        offset * self.constant * range / (range + self.constant * offset.abs())
    }

    /// Display movement per unit of pointer movement at overscroll `offset` (scales a release
    /// velocity into the displayed one).
    pub fn slope(self, offset: f32, range: f32) -> f32 {
        if range <= 0.0 || self.constant <= 0.0 {
            return 0.0;
        }
        let u = 1.0 + self.constant * offset.abs() / range;
        self.constant / (u * u)
    }

    /// The overscroll that displays as `shown` (catching a view while it springs back).
    pub fn inverse(self, shown: f32, range: f32) -> f32 {
        if range <= 0.0 || self.constant <= 0.0 {
            return 0.0;
        }
        let s = shown.abs().min(range * 0.999_999);
        (range * s / (range - s) / self.constant).copysign(shown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn velocity_of_steady_motion() {
        let mut t = VelocityTracker::default();
        assert_eq!(t.velocity(0.0), Vec2::ZERO);
        // More samples than the ring holds.
        for i in 0..500 {
            t.push(i as f32 * 0.001, Vec2::new(i as f32, 0.0));
        }
        let v = t.velocity(0.5);
        assert!((v.x - 1000.0).abs() < 1.0, "{v}");
        t.clear();
        assert_eq!(t.velocity(0.5), Vec2::ZERO);
    }

    #[test]
    fn only_recent_samples_count() {
        let mut t = VelocityTracker::default();
        for i in 0..20 {
            let x = if i < 10 { i as f32 } else { 9.0 + (i - 9) as f32 * 20.0 };
            t.push(i as f32 * 0.01, Vec2::new(x, 0.0));
        }
        assert!((t.velocity(0.19).x - 2000.0).abs() < 1.0, "{}", t.velocity(0.19));
        assert_eq!(t.velocity(0.5), Vec2::ZERO, "held still before release");
    }

    #[test]
    fn rubber_band_values_slope_and_inverse() {
        let band = RubberBand::default();
        assert!((band.apply(100.0, 100.0) - 35.483_87).abs() < 1e-3);
        assert_eq!(band.apply(-100.0, 100.0), -band.apply(100.0, 100.0));
        assert_eq!(band.apply(10.0, 0.0), 0.0);
        assert!((RubberBand { constant: 1.0 }.apply(100.0, 100.0) - 50.0).abs() < 1e-4);
        for x in [1.0_f32, 20.0, 150.0, 900.0] {
            let shown = band.apply(x, 300.0);
            assert!(shown < 300.0);
            assert!((band.inverse(shown, 300.0) - x).abs() / x < 1e-3);
            let numeric = (band.apply(x + 0.01, 300.0) - band.apply(x - 0.01, 300.0)) / 0.02;
            assert!((numeric - band.slope(x, 300.0)).abs() < 2e-3);
        }
    }
}

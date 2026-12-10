//! The one spring model: `Spring { duration, bounce }` with unit mass.
//!
//! `stiffness = (2π / duration)²`, `damping = 4π (1 - bounce) / duration` for `bounce >= 0` and
//! `4π / (duration (1 + bounce))` below, so `bounce = 0` is critically damped.

use std::f32::consts::TAU;

/// Bounce is solved within this range, where a spring still settles.
const BOUNCE_LIMIT: f32 = 0.95;
/// Shortest duration that is solved; anything quicker behaves like this.
const MIN_DURATION: f32 = 1e-3;
/// Damping ratios this close to 1 use the critical solution (the others divide by ~0 there).
const CRITICAL_BAND: f32 = 1e-4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    /// Perceptual duration in seconds: the period of the undamped oscillation.
    pub duration: f32,
    /// 0 = critically damped, positive bounces, negative is over-damped.
    pub bounce: f32,
}

/// The solution over one time step as a linear map of offset and velocity:
/// `x' = xx·x + xv·v`, `v' = vx·x + vv·v`. One propagator serves every component of a vector.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Propagator {
    pub xx: f32,
    pub xv: f32,
    pub vx: f32,
    pub vv: f32,
}

impl Spring {
    pub const fn new(duration: f32, bounce: f32) -> Self {
        Self { duration, bounce }
    }

    /// From a response (the duration) and a damping fraction (1 = critical).
    pub fn response_damping(response: f32, damping_fraction: f32) -> Self {
        let bounce =
            if damping_fraction <= 1.0 { 1.0 - damping_fraction } else { 1.0 / damping_fraction - 1.0 };
        Self::new(response, bounce)
    }

    /// The damping fraction ζ.
    pub fn damping_ratio(self) -> f32 {
        let bounce = self.bounce.clamp(-BOUNCE_LIMIT, BOUNCE_LIMIT);
        if bounce >= 0.0 { 1.0 - bounce } else { 1.0 / (1.0 + bounce) }
    }

    /// Undamped angular frequency ω0 = 2π / duration.
    pub fn angular_frequency(self) -> f32 {
        TAU / self.duration.max(MIN_DURATION)
    }

    pub fn stiffness(self) -> f32 {
        let w = self.angular_frequency();
        w * w
    }

    pub fn damping(self) -> f32 {
        2.0 * self.damping_ratio() * self.angular_frequency()
    }

    /// The closed-form solution `t` seconds ahead.
    #[inline]
    pub fn propagator(self, t: f32) -> Propagator {
        let w0 = self.angular_frequency();
        let zeta = self.damping_ratio();
        if (zeta - 1.0).abs() < CRITICAL_BAND {
            let e = (-w0 * t).exp();
            Propagator { xx: e * (1.0 + w0 * t), xv: e * t, vx: -e * w0 * w0 * t, vv: e * (1.0 - w0 * t) }
        } else if zeta < 1.0 {
            let a = zeta * w0;
            let wd = w0 * (1.0 - zeta * zeta).sqrt();
            let (s, c) = (wd * t).sin_cos();
            let e = (-a * t).exp();
            let s_wd = s / wd;
            Propagator {
                xx: e * (c + a * s_wd),
                xv: e * s_wd,
                vx: -e * w0 * w0 * s_wd,
                vv: e * (c - a * s_wd),
            }
        } else {
            let q = (zeta * zeta - 1.0).sqrt();
            let (r1, r2) = (-w0 * (zeta - q), -w0 * (zeta + q));
            let (e1, e2) = ((r1 * t).exp(), (r2 * t).exp());
            let k = 1.0 / (r2 - r1);
            Propagator {
                xx: (r2 * e1 - r1 * e2) * k,
                xv: (e2 - e1) * k,
                vx: r1 * r2 * (e1 - e2) * k,
                vv: (r2 * e2 - r1 * e1) * k,
            }
        }
    }

    /// Advances offset `x` (from the target) and velocity `v` by `t` seconds.
    pub fn solve(self, x: f32, v: f32, t: f32) -> (f32, f32) {
        let p = self.propagator(t);
        (p.xx * x + p.xv * v, p.vx * x + p.vv * v)
    }

    /// The velocity that makes a spring resting on its target swing out to exactly `peak` and
    /// back (a click bounce: scale 1 → 1.04 → 1 is `peak = 0.04`).
    pub fn velocity_for_peak(self, peak: f32) -> f32 {
        let w0 = self.angular_frequency();
        let zeta = self.damping_ratio();
        // Time at which the velocity of an impulse response first crosses zero.
        let t = if (zeta - 1.0).abs() < CRITICAL_BAND {
            1.0 / w0
        } else if zeta < 1.0 {
            let wd = w0 * (1.0 - zeta * zeta).sqrt();
            wd.atan2(zeta * w0) / wd
        } else {
            let q = (zeta * zeta - 1.0).sqrt();
            let (r1, r2) = (-w0 * (zeta - q), -w0 * (zeta + q));
            (r2 / r1).ln() / (r1 - r2)
        };
        peak / self.propagator(t).xv
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A value matches a table entry within 0.1 %, or within half of its last printed digit.
    fn matches(got: f32, table: f32, half_digit: f32) -> bool {
        (got - table).abs() <= (table * 1e-3).max(half_digit)
    }

    #[test]
    fn stiffness_and_damping_reproduce_the_design_table() {
        // (spring, stiffness, damping, half of the damping's last printed digit)
        let rows = [
            (Spring::new(0.5, 0.0), 157.9, 25.13, 0.005),
            (Spring::new(0.5, 0.15), 157.9, 21.36, 0.005),
            (Spring::new(0.5, 0.3), 157.9, 17.59, 0.005),
            (Spring::response_damping(0.55, 1.0), 130.5, 22.85, 0.005),
            (Spring::response_damping(0.5, 0.825), 157.9, 20.7, 0.05),
            (Spring::new(0.30, 0.25), 438.65, 31.42, 0.005),
        ];
        for (s, k, c, half) in rows {
            assert!(matches(s.stiffness(), k, 0.05), "{s:?}: stiffness {} != {k}", s.stiffness());
            assert!(matches(s.damping(), c, half), "{s:?}: damping {} != {c}", s.damping());
        }
    }

    #[test]
    fn negative_bounce_is_over_damped() {
        let s = Spring::new(0.4, -0.5);
        let want = 4.0 * std::f32::consts::PI / (0.4 * 0.5);
        assert!((s.damping() - want).abs() / want < 1e-5);
        assert!((Spring::response_damping(0.4, 2.0).damping_ratio() - 2.0).abs() < 1e-5);
    }

    /// Textbook x(t) of x'' = -k x - c x'.
    fn analytic(s: Spring, x0: f64, v0: f64, t: f64) -> f64 {
        let w = std::f64::consts::TAU / f64::from(s.duration);
        let z = f64::from(s.damping_ratio());
        let e = (-z * w * t).exp();
        if (z - 1.0).abs() < 1e-6 {
            e * (x0 + (v0 + w * x0) * t)
        } else if z < 1.0 {
            let wd = w * (1.0 - z * z).sqrt();
            e * (x0 * (wd * t).cos() + (v0 + z * w * x0) / wd * (wd * t).sin())
        } else {
            let r = w * (z * z - 1.0).sqrt();
            e * (x0 * (r * t).cosh() + (v0 + z * w * x0) / r * (r * t).sinh())
        }
    }

    #[test]
    fn solve_matches_the_textbook_in_every_regime() {
        for bounce in [0.0, 0.15, 0.3, 0.8, -0.5] {
            let s = Spring::new(0.4, bounce);
            for (x0, v0) in [(1.0_f32, 0.0_f32), (1.0, 3.0), (-2.0, 5.0)] {
                for t in [0.008_f32, 0.1, 0.3, 0.8] {
                    let (x, v) = s.solve(x0, v0, t);
                    let at = |t| analytic(s, f64::from(x0), f64::from(v0), t);
                    let t = f64::from(t);
                    assert!((f64::from(x) - at(t)).abs() < 2e-4, "{s:?} t={t}: x {x}");
                    let slope = (at(t + 1e-5) - at(t - 1e-5)) / 2e-5;
                    assert!((f64::from(v) - slope).abs() < 5e-3, "{s:?} t={t}: v {v} != {slope}");
                }
            }
        }
    }

    #[test]
    fn velocity_for_peak_swings_out_exactly_that_far() {
        for bounce in [0.35, 0.0, -0.4] {
            let s = Spring::new(0.30, bounce);
            let v = s.velocity_for_peak(0.04);
            let peak = (0..4000).map(|i| s.solve(0.0, v, i as f32 * 2.5e-4).0).fold(0.0, f32::max);
            assert!((peak - 0.04).abs() < 1e-5, "bounce {bounce}: {peak}");
        }
    }
}

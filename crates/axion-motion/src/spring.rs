//! `Spring(duration:bounce:)`: the one spring model, solved analytically.
//!
//! Behavioural spec: SwiftUI's `Spring` and OpenSwiftUI's `FluidSpringAnimation` (MIT), re-derived
//! here in closed form. With unit mass `stiffness = (2π / duration)²` and
//! `damping = 4π (1 - bounce) / duration`, so `duration` is the period of the undamped
//! oscillation (SwiftUI's `response`) and `bounce` maps to the damping fraction
//! `1 - bounce` (`1 / (1 + bounce)` for negative, over-damped bounce).

use std::f32::consts::TAU;

/// OpenSwiftUI caps the fluid spring's stiffness; shorter durations behave like the cap.
pub const MAX_STIFFNESS: f32 = 45_000.0;

/// Bounce is solved within this range, where a spring still settles.
const BOUNCE_LIMIT: f32 = 0.95;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    /// Perceptual duration in seconds (the undamped period; SwiftUI's `response`).
    pub duration: f32,
    /// 0 = critically damped, positive bounces, negative is over-damped.
    pub bounce: f32,
}

impl Spring {
    /// `.smooth`: no overshoot.
    pub const SMOOTH: Self = Self::new(0.5, 0.0);
    /// `.snappy`: small overshoot.
    pub const SNAPPY: Self = Self::new(0.5, 0.15);
    /// `.bouncy`: visible overshoot.
    pub const BOUNCY: Self = Self::new(0.5, 0.3);
    /// `.interactiveSpring`: response 0.15, damping fraction 0.86.
    pub const INTERACTIVE: Self = Self::new(0.15, 0.14);
    /// A surface opening out of its button (launch 1: pure exponential, 72 ms constant).
    pub const EMERGE: Self = Self::new(0.45, 0.0);
    /// A surface closing back into its button (48 ms constant).
    pub const RECEDE: Self = Self::new(0.3, 0.0);
    /// A knob dropping from its lens back to solid once the finger lifts.
    pub const KNOB_SETTLE: Self = Self::new(0.18, 0.0);

    pub const fn new(duration: f32, bounce: f32) -> Self {
        Self { duration, bounce }
    }

    /// `.spring(response:dampingFraction:)`.
    pub const fn response_damping(response: f32, damping_fraction: f32) -> Self {
        let bounce =
            if damping_fraction <= 1.0 { 1.0 - damping_fraction } else { 1.0 / damping_fraction - 1.0 };
        Self { duration: response, bounce }
    }

    /// `.interpolatingSpring(mass:stiffness:damping:)`: `duration = 2π sqrt(m/k)`,
    /// damping fraction `c / (2 sqrt(m k))`.
    pub fn mass_stiffness_damping(mass: f32, stiffness: f32, damping: f32) -> Self {
        let response = TAU * (mass / stiffness).sqrt();
        Self::response_damping(response, damping / (2.0 * (mass * stiffness).sqrt()))
    }

    /// SwiftUI's `response`.
    pub fn response(self) -> f32 {
        self.duration
    }

    /// The damping fraction ζ (bounce clamped to the solvable range).
    pub fn damping_ratio(self) -> f32 {
        let bounce = self.bounce.clamp(-BOUNCE_LIMIT, BOUNCE_LIMIT);
        if bounce >= 0.0 { 1.0 - bounce } else { 1.0 / (1.0 + bounce) }
    }

    /// Undamped angular frequency ω0 = 2π / duration.
    pub fn angular_frequency(self) -> f32 {
        TAU / self.duration.max(1e-3)
    }

    /// Stiffness for unit mass, ω0².
    pub fn stiffness(self) -> f32 {
        let w = self.angular_frequency();
        w * w
    }

    /// Damping coefficient for unit mass, 2 ζ ω0.
    pub fn damping(self) -> f32 {
        2.0 * self.damping_ratio() * self.angular_frequency()
    }

    /// The critically damped version (never bounces), keeping the duration.
    pub fn critical(self) -> Self {
        Self::new(self.duration, self.bounce.min(0.0))
    }

    /// The critically damped version used for Reduce Motion: a little quicker.
    pub fn without_bounce(self) -> Self {
        Self::new(self.duration * 0.8, self.bounce.min(0.0))
    }

    /// This spring with the fluid stiffness cap applied (very short durations stop getting
    /// stiffer past [`MAX_STIFFNESS`]).
    pub fn fluid(self) -> Self {
        let floor = TAU / MAX_STIFFNESS.sqrt();
        Self::new(self.duration.max(floor), self.bounce)
    }

    /// Advances offset `x0` (from the target) and velocity `v0` by `t` seconds.
    pub fn solve(self, x0: f32, v0: f32, t: f32) -> (f32, f32) {
        let w0 = self.angular_frequency();
        let zeta = self.damping_ratio();
        if (zeta - 1.0).abs() < 1e-4 {
            let e = (-w0 * t).exp();
            let b = v0 + w0 * x0;
            (e * (x0 + b * t), e * (v0 - w0 * b * t))
        } else if zeta < 1.0 {
            let a = zeta * w0;
            let wd = w0 * (1.0 - zeta * zeta).sqrt();
            let (s, c) = (wd * t).sin_cos();
            let e = (-a * t).exp();
            let b = (v0 + a * x0) / wd;
            (e * (x0 * c + b * s), e * (v0 * c - (x0 * wd + a * b) * s))
        } else {
            let q = (zeta * zeta - 1.0).sqrt();
            let (r1, r2) = (-w0 * (zeta - q), -w0 * (zeta + q));
            let c2 = (v0 - r1 * x0) / (r2 - r1);
            let c1 = x0 - c2;
            let (e1, e2) = ((r1 * t).exp(), (r2 * t).exp());
            (c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
        }
    }

    /// The solution as a linear map: `x(t) = xx·x0 + xv·v0`, `v(t) = vx·x0 + vv·v0`, returned as
    /// `(xx, xv, vx, vv)`. Lets vector values step without a scalar solve per component.
    pub fn propagator(self, t: f32) -> (f32, f32, f32, f32) {
        let (xx, vx) = self.solve(1.0, 0.0, t);
        let (xv, vv) = self.solve(0.0, 1.0, t);
        (xx, xv, vx, vv)
    }

    /// Seconds until a unit displacement from rest has settled to within 0.1 % with no swing
    /// left (what a completion at "removed" waits for).
    pub fn settling_duration(self) -> f32 {
        const EPS: f32 = 1e-3;
        const DT: f32 = 1.0 / 240.0;
        let w = self.angular_frequency();
        let mut t = 0.0;
        while t < 60.0 {
            t += DT;
            let (x, v) = self.solve(1.0, 0.0, t);
            if x.abs() <= EPS && v.abs() / w <= EPS {
                return t;
            }
        }
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_apples() {
        assert_eq!(Spring::SMOOTH, Spring::new(0.5, 0.0));
        assert_eq!(Spring::SNAPPY.bounce, 0.15);
        assert_eq!(Spring::BOUNCY.bounce, 0.3);
        assert!((Spring::INTERACTIVE.damping_ratio() - 0.86).abs() < 1e-6);
        assert_eq!(Spring::response_damping(0.15, 0.86).response(), 0.15);
        assert!((Spring::response_damping(0.55, 0.825).damping_ratio() - 0.825).abs() < 1e-6);
    }

    #[test]
    fn stiffness_and_damping_follow_the_duration_bounce_model() {
        let s = Spring::new(0.5, 0.3);
        let w = TAU / 0.5;
        assert!((s.stiffness() - w * w).abs() < 1e-2, "(2π/duration)²");
        assert!((s.damping() - 4.0 * std::f32::consts::PI * 0.7 / 0.5).abs() < 1e-3);
        let c = Spring::SMOOTH;
        assert!((c.damping() - 2.0 * c.stiffness().sqrt()).abs() < 1e-3, "critical: c = 2 sqrt(k)");
    }

    #[test]
    fn response_damping_round_trips_including_over_damped() {
        for z in [0.3_f32, 0.7, 1.0, 1.5, 2.0, 4.0] {
            let s = Spring::response_damping(0.4, z);
            assert!((s.damping_ratio() - z).abs() < 1e-5, "{z}: {}", s.damping_ratio());
        }
    }

    #[test]
    fn interpolating_spring_maps_mass_stiffness_damping() {
        // m=1, k=100, c=20: critical (c = 2 sqrt(100)), period 2π/10.
        let s = Spring::mass_stiffness_damping(1.0, 100.0, 20.0);
        assert!((s.response() - TAU / 10.0).abs() < 1e-5);
        assert!((s.damping_ratio() - 1.0).abs() < 1e-5);
        assert!((s.stiffness() - 100.0).abs() < 1e-2);
        assert!((s.damping() - 20.0).abs() < 1e-2);
    }

    /// Textbook x(t) of x'' = -k x - c x'.
    fn analytic(s: Spring, x0: f64, v0: f64, t: f64) -> f64 {
        let w = std::f64::consts::TAU / s.duration as f64;
        let z = s.damping_ratio() as f64;
        let e = (-z * w * t).exp();
        if (z - 1.0).abs() < 1e-9 {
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
    fn solve_matches_the_textbook_for_every_regime() {
        for s in [Spring::SMOOTH, Spring::SNAPPY, Spring::BOUNCY, Spring::INTERACTIVE, Spring::new(0.4, -0.5)]
        {
            for (x0, v0) in [(1.0_f32, 0.0_f32), (1.0, 3.0), (-2.0, 5.0)] {
                for t in [0.01_f32, 0.1, 0.3, 0.8] {
                    let (x, _) = s.solve(x0, v0, t);
                    let want = analytic(s, x0 as f64, v0 as f64, t as f64);
                    assert!((x as f64 - want).abs() < 2e-3, "{s:?} t={t}: {x} vs {want}");
                }
            }
        }
    }

    #[test]
    fn velocity_is_the_derivative_of_position() {
        for s in [Spring::BOUNCY, Spring::new(0.4, -0.5), Spring::SMOOTH] {
            let (x1, v1) = s.solve(1.0, -2.0, 0.07);
            let (x2, _) = s.solve(1.0, -2.0, 0.07 + 1e-3);
            assert!(((x2 - x1) / 1e-3 - v1).abs() < 2e-2, "{s:?}");
        }
    }

    #[test]
    fn smooth_half_second_golden() {
        // Critically damped, duration 0.5, from offset 1: x = (1 + ωt) e^{-ωt}.
        let w = TAU / 0.5;
        for t in [0.1_f32, 0.25, 0.5] {
            let (x, _) = Spring::SMOOTH.solve(1.0, 0.0, t);
            assert!((x - (1.0 + w * t) * (-w * t).exp()).abs() < 1e-5);
        }
    }

    #[test]
    fn propagator_agrees_with_solve() {
        let s = Spring::SNAPPY;
        let (xx, xv, vx, vv) = s.propagator(0.13);
        let (x, v) = s.solve(2.0, -1.5, 0.13);
        assert!((xx * 2.0 + xv * -1.5 - x).abs() < 1e-5);
        assert!((vx * 2.0 + vv * -1.5 - v).abs() < 1e-4);
    }

    #[test]
    fn fluid_caps_stiffness_at_45000() {
        let tiny = Spring::new(0.001, 0.0).fluid();
        assert!((tiny.stiffness() - MAX_STIFFNESS).abs() < 1.0, "{}", tiny.stiffness());
        assert_eq!(Spring::SNAPPY.fluid(), Spring::SNAPPY);
    }

    #[test]
    fn settling_duration_orders_by_bounce_and_duration() {
        let smooth = Spring::SMOOTH.settling_duration();
        assert!(smooth > 0.5 && smooth < 1.5, "{smooth}");
        assert!(Spring::SNAPPY.settling_duration() > 0.5);
        assert!(Spring::new(0.25, 0.0).settling_duration() < smooth);
    }

    #[test]
    fn out_of_range_bounce_still_settles() {
        for bounce in [1.0_f32, 3.0, -1.0, -3.0] {
            let s = Spring::new(0.2, bounce);
            assert!(s.settling_duration() < 60.0, "bounce {bounce}");
        }
    }
}

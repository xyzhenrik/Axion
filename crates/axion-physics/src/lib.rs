//! Physical motion primitives for Axion's UI.
//!
//! Every animation in the browser is driven by these types instead of fixed-duration easing
//! curves, so motion can be interrupted and redirected at any time (grab a sliding panel
//! mid-flight and it simply follows the pointer from its current velocity).

use std::f32::consts::TAU;

use axion_motion::Spring as MotionSpring;
pub use axion_motion::VectorArithmetic as Animatable;
use axion_motion::VectorArithmetic;

/// Spring parameters, expressed like SwiftUI/UIKit springs (see `docs/physics.md`).
///
/// A view of [`axion_motion::Spring`] (the one spring model) in `response` / `damping_ratio`
/// terms: `response` is the period (seconds) of the undamped oscillation, `damping_ratio` of 1.0
/// is critically damped (no overshoot), below 1.0 bounces. With unit mass
/// `stiffness = (2π / response)²`, `damping = 4π · damping_ratio / response`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub response: f32,
    pub damping_ratio: f32,
}

impl Spring {
    /// `Spring.interactiveSpring`: response 0.15, dampingFraction 0.86.
    pub const INTERACTIVE: Spring = Spring::new(0.15, 0.86);
    /// `.snappy`: `Spring(duration: 0.5, bounce: 0.15)`.
    pub const SNAPPY: Spring = Spring::from_duration_bounce(0.5, 0.15);
    /// `.bouncy`: `Spring(duration: 0.5, bounce: 0.3)`.
    pub const BOUNCY: Spring = Spring::from_duration_bounce(0.5, 0.3);
    /// `.smooth`: `Spring(duration: 0.5, bounce: 0)`, critically damped.
    pub const SMOOTH: Spring = Spring::from_duration_bounce(0.5, 0.0);

    /// Quick and critically damped: appear/disappear and small moves without any overshoot
    /// (the flat, glass-free mode). Not an Apple preset.
    pub const CRISP: Spring = Spring::new(0.2, 1.0);

    pub const fn new(response: f32, damping_ratio: f32) -> Self {
        Self { response, damping_ratio }
    }

    /// SwiftUI's `Spring(duration:bounce:)`: `response = duration`; `damping_ratio = 1 - bounce`
    /// for `bounce >= 0` and `1 / (1 + bounce)` for negative bounce (over-damped).
    pub const fn from_duration_bounce(duration: f32, bounce: f32) -> Self {
        let damping_ratio = if bounce >= 0.0 { 1.0 - bounce } else { 1.0 / (1.0 + bounce) };
        Self { response: duration, damping_ratio }
    }

    /// The same spring, but never under-damped: it settles without overshoot.
    pub fn critical(self) -> Self {
        Self { damping_ratio: self.damping_ratio.max(1.0), ..self }
    }

    /// The same spring in the motion crate's `(duration, bounce)` terms.
    pub fn to_motion(self) -> MotionSpring {
        MotionSpring::response_damping(self.response, self.damping_ratio.max(0.0))
    }

    /// Undamped angular frequency ω = 2π / response.
    pub fn angular_frequency(&self) -> f32 {
        TAU / self.response.max(1e-3)
    }

    /// Spring stiffness for unit mass: ω² = (2π / response)².
    pub fn stiffness(&self) -> f32 {
        let w = self.angular_frequency();
        w * w
    }

    /// Damping coefficient for unit mass: 2ζω = 4π ζ / response.
    pub fn damping(&self) -> f32 {
        2.0 * self.damping_ratio * self.angular_frequency()
    }

    /// Exact solution of the damped oscillator after `t` seconds, as the coefficients
    /// `(x_x, x_v, v_x, v_v)` with `x(t) = x_x·x0 + x_v·v0`, `v(t) = v_x·x0 + v_v·v0`, where
    /// `x0` is the offset from the target and `v0` the starting velocity.
    pub fn propagator(&self, t: f32) -> (f32, f32, f32, f32) {
        self.to_motion().propagator(t)
    }
}

impl From<Spring> for MotionSpring {
    fn from(s: Spring) -> Self {
        s.to_motion()
    }
}

/// A value moving towards a target under a spring (the motion crate's analytic stepper).
#[derive(Clone, Copy, Debug)]
pub struct Animated<T> {
    pub value: T,
    pub velocity: T,
    pub target: T,
    pub spring: Spring,
}

impl<T: VectorArithmetic> Animated<T> {
    /// Frames longer than this (window hidden, debugger) are clamped to avoid explosions.
    const MAX_FRAME: f32 = 0.1;

    pub fn new(value: T, spring: Spring) -> Self {
        Self { value, velocity: T::zero(), target: value, spring }
    }

    /// Jump to `value` with no motion.
    pub fn snap(&mut self, value: T) {
        self.value = value;
        self.target = value;
        self.velocity = T::zero();
    }

    /// Advances by `dt` with the exact solution of the spring (no integration error, stable
    /// for any step). Velocity carries over when the target or spring changes.
    pub fn step(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, Self::MAX_FRAME);
        if dt <= 0.0 {
            return;
        }
        let (xx, xv, vx, vv) = self.spring.propagator(dt);
        let x0 = self.value.sub(self.target);
        let v0 = self.velocity;
        self.value = self.target.add(x0.scale(xx)).add(v0.scale(xv));
        self.velocity = x0.scale(vx).add(v0.scale(vv));
    }

    pub fn is_settled(&self, epsilon: f32) -> bool {
        self.target.sub(self.value).magnitude() < epsilon && self.velocity.magnitude() < epsilon
    }
}

// The canonical implementations live in `axion-motion` (gestures); re-exported for existing users.
pub use axion_motion::{
    DECELERATION_FAST, DECELERATION_NORMAL, RUBBER_BAND_C, VelocityTracker, decay, drag_stretch, project,
    rubber_band, rubber_band_vec, rubber_band_with,
};

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;

    #[test]
    fn spring_parametrisation_is_apples() {
        let s = Spring::new(0.5, 0.8);
        let w = TAU / 0.5;
        assert!((s.stiffness() - w * w).abs() < 1e-3, "(2π/response)²");
        assert!((s.damping() - 4.0 * std::f32::consts::PI * 0.8 / 0.5).abs() < 1e-3, "4πζ/response");
        assert_eq!(Spring::SMOOTH, Spring::new(0.5, 1.0));
        assert!((Spring::SNAPPY.damping_ratio - 0.85).abs() < 1e-6);
        assert!((Spring::BOUNCY.damping_ratio - 0.7).abs() < 1e-6);
        assert_eq!(Spring::INTERACTIVE, Spring::new(0.15, 0.86));
        assert!((Spring::from_duration_bounce(0.5, -0.5).damping_ratio - 2.0).abs() < 1e-6);
        // Critically damped: c = 2·sqrt(k).
        let c = Spring::SMOOTH;
        assert!((c.damping() - 2.0 * c.stiffness().sqrt()).abs() < 1e-3);
    }

    /// Analytic x(t) of x'' = -k x - c x' from offset x0 and velocity v0, textbook formulas.
    fn analytic(s: Spring, x0: f64, v0: f64, t: f64) -> f64 {
        let w = std::f64::consts::TAU / s.response as f64;
        let z = s.damping_ratio as f64;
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
    fn integrator_matches_the_analytic_solution() {
        let springs =
            [Spring::SMOOTH, Spring::SNAPPY, Spring::BOUNCY, Spring::INTERACTIVE, Spring::new(0.4, 1.6)];
        for spring in springs {
            for (x0, v0) in [(1.0_f32, 0.0_f32), (1.0, 3.0), (-2.0, 5.0)] {
                let mut a = Animated::new(x0, spring);
                a.target = 0.0;
                a.velocity = v0;
                let mut t = 0.0_f64;
                for _ in 0..90 {
                    a.step(1.0 / 60.0);
                    t += 1.0 / 60.0;
                    let want = analytic(spring, x0 as f64, v0 as f64, t);
                    assert!(
                        (a.value as f64 - want).abs() < 2e-3,
                        "{spring:?} t={t:.3}: {} vs {want}",
                        a.value
                    );
                }
            }
        }
    }

    #[test]
    fn smooth_spring_settles_in_about_a_response() {
        // Critically damped, response 0.5: 1 - (1 + ωt)e^{-ωt} at t = 0.5.
        let mut a = Animated::new(0.0_f32, Spring::SMOOTH);
        a.target = 1.0;
        for _ in 0..30 {
            a.step(1.0 / 60.0);
        }
        let w = TAU / 0.5;
        let want = 1.0 - (1.0 + w * 0.5) * (-w * 0.5).exp();
        assert!((a.value - want).abs() < 1e-3 && a.value > 0.8, "{}", a.value);
    }

    #[test]
    fn spring_converges_to_target() {
        let mut a = Animated::new(0.0_f32, Spring::BOUNCY);
        a.target = 100.0;
        for _ in 0..300 {
            a.step(1.0 / 60.0);
        }
        assert!(a.is_settled(0.01), "value {} velocity {}", a.value, a.velocity);
    }

    #[test]
    fn critically_damped_spring_does_not_overshoot() {
        let mut a = Animated::new(0.0_f32, Spring::SMOOTH);
        a.target = 1.0;
        for _ in 0..240 {
            a.step(1.0 / 120.0);
            assert!(a.value <= 1.0 + 1e-4, "overshot to {}", a.value);
        }
    }

    #[test]
    fn critical_preset_never_bounces_whatever_the_spring_was() {
        assert_eq!(Spring::BOUNCY.critical().damping_ratio, 1.0);
        assert_eq!(Spring::new(0.4, 1.3).critical().damping_ratio, 1.3, "over-damped stays");
        assert_eq!(Spring::BOUNCY.critical().response, Spring::BOUNCY.response);
        for spring in [Spring::CRISP, Spring::SNAPPY.critical(), Spring::INTERACTIVE.critical()] {
            let mut a = Animated::new(0.0_f32, spring);
            a.target = 1.0;
            for _ in 0..240 {
                a.step(1.0 / 120.0);
                assert!(a.value <= 1.0 + 1e-4, "overshot to {}", a.value);
            }
        }
    }

    #[test]
    fn huge_frame_does_not_explode() {
        let mut a = Animated::new(Vec2::ZERO, Spring::INTERACTIVE);
        a.target = Vec2::splat(50.0);
        a.step(10.0);
        assert!(a.value.is_finite());
        assert!(a.value.length() < 200.0);
    }

    /// The UI's springs and the kit's (`axion_liquid::Spring`) are one model: the same
    /// duration and bounce give the same motion, so a kit preset can be used anywhere.
    #[test]
    fn springs_agree_with_the_kits() {
        for (duration, bounce) in [(0.5, 0.0), (0.5, 0.15), (0.5, 0.3), (0.25, 0.0), (0.3, 0.1), (0.4, -0.4)]
        {
            let ours = Spring::from_duration_bounce(duration, bounce);
            let kit = axion_liquid::Spring::new(duration, bounce);
            for t in [0.01_f32, 0.05, 0.2, 0.6] {
                let (xx, xv, vx, vv) = ours.propagator(t);
                let (x0, v0) = (1.0_f32, 2.0_f32);
                let (kx, kv) = kit.solve(x0, v0, t);
                assert!((xx * x0 + xv * v0 - kx).abs() < 2e-3, "{duration}/{bounce} at {t}: x");
                assert!((vx * x0 + vv * v0 - kv).abs() < 2e-2, "{duration}/{bounce} at {t}: v");
            }
        }
    }
}

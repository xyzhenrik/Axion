//! [`Animated`]: a value moving towards a target, interruptible without losing its velocity.

use crate::{Animatable, Motion, Spring};

/// A spring has arrived when offset and velocity (per radian of the spring) are within this.
pub const DEFAULT_PRECISION: f32 = 1e-3;

#[derive(Clone, Copy, Debug)]
pub struct Animated<T> {
    value: T,
    velocity: T,
    target: T,
    /// Where a linear run started.
    from: T,
    elapsed: f32,
    motion: Motion,
    precision: f32,
    active: bool,
}

impl<T: Animatable> Animated<T> {
    /// At rest on `value`.
    pub fn new(value: T) -> Self {
        Self {
            value,
            velocity: T::ZERO,
            target: value,
            from: value,
            elapsed: 0.0,
            motion: Motion::Instant,
            precision: DEFAULT_PRECISION,
            active: false,
        }
    }

    /// Sets the settle tolerance in the value's units (pixel values can use a coarser one).
    pub fn with_precision(mut self, precision: f32) -> Self {
        self.precision = precision;
        self
    }

    pub fn value(&self) -> T {
        self.value
    }

    pub fn target(&self) -> T {
        self.target
    }

    /// Units per second.
    pub fn velocity(&self) -> T {
        self.velocity
    }

    pub fn is_animating(&self) -> bool {
        self.active
    }

    /// Jumps to `value` and stops.
    pub fn set(&mut self, value: T) {
        self.value = value;
        self.target = value;
        self.velocity = T::ZERO;
        self.active = false;
    }

    /// Heads for `target`. Safe to call on every rebuild: the same target and motion change
    /// nothing. A retarget starts from the current value and a spring keeps the velocity.
    pub fn animate_to(&mut self, target: T, motion: Motion) {
        if target == self.target && (motion == self.motion || !self.active) {
            return;
        }
        if motion == Motion::Instant {
            self.set(target);
            return;
        }
        self.target = target;
        self.motion = motion;
        self.from = self.value;
        self.elapsed = 0.0;
        self.active = self.value != target || self.velocity != T::ZERO;
    }

    /// Hands over a gesture's velocity (a fling on release, or a click bounce through
    /// [`Spring::velocity_for_peak`]) and lets `spring` bring the value to its target.
    pub fn fling(&mut self, velocity: T, spring: Spring) {
        self.velocity = velocity;
        self.motion = Motion::Spring(spring);
        self.active = true;
    }

    /// Advances by `dt` seconds (exact at any step size). Returns `true` while still moving.
    pub fn step(&mut self, dt: f32) -> bool {
        if !self.active {
            return false;
        }
        // `max` also turns NaN into 0.
        let dt = dt.max(0.0);
        match self.motion {
            Motion::Spring(spring) => {
                let p = spring.propagator(dt);
                let x = self.value.sub(self.target);
                let v = self.velocity;
                let x1 = x.scale(p.xx).add(v.scale(p.xv));
                let v1 = x.scale(p.vx).add(v.scale(p.vv));
                if x1.max_abs() <= self.precision
                    && v1.max_abs() <= self.precision * spring.angular_frequency()
                {
                    self.set(self.target);
                } else {
                    self.value = self.target.add(x1);
                    self.velocity = v1;
                }
            }
            Motion::Linear { duration } => {
                self.elapsed += dt;
                if self.elapsed >= duration {
                    self.set(self.target);
                } else {
                    let span = self.target.sub(self.from);
                    self.value = self.from.add(span.scale(self.elapsed / duration));
                    self.velocity = span.scale(1.0 / duration);
                }
            }
            Motion::Instant => self.set(self.target),
        }
        self.active
    }
}

#[cfg(test)]
mod tests {
    use glam::Vec2;

    use super::*;
    use crate::{Color, Rect};

    const DT: f32 = 1.0 / 120.0;

    fn run<T: Animatable>(a: &mut Animated<T>, seconds: f32) {
        for _ in 0..(seconds / DT).round() as u32 {
            a.step(DT);
        }
    }

    #[test]
    fn bounce_zero_never_overshoots() {
        for duration in [0.05, 0.2, 0.38, 0.5, 1.5] {
            for dt in [1.0 / 480.0, DT, 1.0 / 30.0, 0.2] {
                let mut a = Animated::new(0.0_f32);
                a.animate_to(100.0, Motion::spring(duration, 0.0));
                let mut last = 0.0;
                let mut steps = 0;
                while a.step(dt) {
                    let x = a.value();
                    assert!(x >= last && x <= 100.0, "d={duration} dt={dt}: {last} -> {x}");
                    last = x;
                    steps += 1;
                    assert!(steps < 10_000, "never settled");
                }
                assert_eq!(a.value(), 100.0);
            }
        }
    }

    #[test]
    fn bouncy_springs_overshoot_and_then_settle() {
        let mut a = Animated::new(0.0_f32);
        a.animate_to(1.0, Motion::spring(0.5, 0.3));
        let mut peak = 0.0_f32;
        while a.step(DT) {
            peak = peak.max(a.value());
        }
        assert!(peak > 1.02, "{peak}");
        assert_eq!((a.value(), a.velocity()), (1.0, 0.0));
    }

    #[test]
    fn retargeting_mid_flight_keeps_value_and_velocity() {
        let spring = Spring::new(0.4, 0.1);
        let mut a = Animated::new(0.0_f32);
        a.animate_to(100.0, Motion::Spring(spring));
        run(&mut a, 0.1);
        let (x, v) = (a.value(), a.velocity());
        assert!(v > 100.0);
        let softer = Spring::new(0.6, 0.0);
        a.animate_to(-50.0, Motion::Spring(softer));
        assert_eq!((a.value(), a.velocity()), (x, v));
        a.step(DT);
        let (x1, v1) = softer.solve(x + 50.0, v, DT);
        assert!((a.value() - (x1 - 50.0)).abs() < 1e-4);
        assert!((a.velocity() - v1).abs() < 1e-3);
        assert!(a.value() > x, "momentum carries on before turning round");
    }

    #[test]
    fn repeating_the_same_target_does_not_restart() {
        let motion = Motion::linear(0.12);
        let mut a = Animated::new(0.0_f32);
        for _ in 0..8 {
            a.animate_to(1.0, motion);
            a.step(0.01);
        }
        assert!((a.value() - 0.08 / 0.12).abs() < 1e-4, "{}", a.value());
        run(&mut a, 0.1);
        assert!(!a.is_animating());
        a.animate_to(1.0, Motion::spring(0.5, 0.0));
        assert!(!a.is_animating());
    }

    #[test]
    fn linear_fades_reverse_from_the_current_value() {
        let mut a = Animated::new(0.0_f32);
        a.animate_to(1.0, Motion::linear(0.1));
        a.step(0.05);
        a.animate_to(0.0, Motion::linear(0.2));
        a.step(0.1);
        assert!((a.value() - 0.25).abs() < 1e-4, "{}", a.value());
    }

    #[test]
    fn instant_motion_and_bad_time_steps() {
        let mut a = Animated::new(1.0_f32);
        a.animate_to(2.0, Motion::Instant);
        assert_eq!((a.value(), a.is_animating()), (2.0, false));
        a.animate_to(3.0, Motion::spring(0.3, 0.0));
        a.step(-1.0);
        a.step(f32::NAN);
        assert_eq!(a.value(), 2.0);
        a.step(1e6);
        assert_eq!((a.value(), a.is_animating()), (3.0, false));
    }

    #[test]
    fn fling_bounces_out_and_returns() {
        let spring = Spring::new(0.30, 0.35);
        let mut a = Animated::new(1.0_f32).with_precision(1e-4);
        a.fling(spring.velocity_for_peak(0.04), spring);
        let mut peak = 1.0_f32;
        while a.step(1.0 / 1000.0) {
            peak = peak.max(a.value());
        }
        assert!((peak - 1.04).abs() < 1e-3, "{peak}");
        assert_eq!(a.value(), 1.0);
    }

    #[test]
    fn vectors_rects_and_colours_settle_on_the_target() {
        let motion = Motion::spring(0.35, 0.12);
        let mut v = Animated::new(Vec2::ZERO);
        let mut r = Animated::new(Rect::new(0.0, 0.0, 36.0, 36.0));
        let mut c = Animated::new(Color::from_srgb([0.0, 0.0, 0.0, 0.1]));
        let blue = Color::from_srgb([0.0, 0.53, 1.0, 1.0]);
        v.animate_to(Vec2::new(10.0, -4.0), motion);
        r.animate_to(Rect::new(5.0, 40.0, 220.0, 300.0), motion);
        c.animate_to(blue, motion);
        run(&mut v, 3.0);
        run(&mut r, 3.0);
        run(&mut c, 3.0);
        assert_eq!(v.value(), Vec2::new(10.0, -4.0));
        assert_eq!(r.value(), Rect::new(5.0, 40.0, 220.0, 300.0));
        assert_eq!(c.value(), blue);
        assert!(!v.is_animating() && !r.is_animating() && !c.is_animating());
    }

    /// Run with `cargo test --release -p axion-anim` (timing means nothing without optimisation).
    #[test]
    #[cfg_attr(debug_assertions, ignore = "benchmark: release builds only")]
    fn bench_ten_thousand_spring_steps() {
        use std::hint::black_box;
        use std::io::Write;
        use std::time::{Duration, Instant};

        let mut springs: Vec<Animated<f32>> = (0..10_000)
            .map(|i| {
                let mut a = Animated::new(0.0);
                let duration = 0.2 + (i % 7) as f32 * 0.05;
                let bounce = (i % 4) as f32 * 0.1;
                a.animate_to(1000.0, Motion::spring(duration, bounce));
                a
            })
            .collect();
        let mut best = Duration::MAX;
        for _ in 0..20 {
            let start = Instant::now();
            for a in &mut springs {
                a.step(black_box(1.0 / 2000.0));
            }
            best = best.min(start.elapsed());
            black_box(&springs);
        }
        assert!(springs.iter().all(Animated::is_animating), "every step did real work");
        // Shown with `--nocapture`.
        let _ = writeln!(std::io::stdout(), "10 000 spring steps: {best:?}");
        assert!(best < Duration::from_micros(200), "{best:?}");
    }
}

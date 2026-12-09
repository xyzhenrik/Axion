//! `Animated<T>`: a value that animates towards a target, interruptibly.
//!
//! Behavioural spec: OpenSwiftUI's `Animation.shouldMerge` / `AnimationContext` (MIT), re-derived
//! analytically. A retarget never resets: the new run starts from the *current* value and the
//! *current* velocity. A spring is state-based, so moving only its target keeps both exactly;
//! an easing curve restarts from the current value (SwiftUI does the same). When a spring
//! replaces a spring mid-flight, response and damping blend with a smoothstep over
//! `Transaction::blend_duration`, so interactive to smooth hand-offs do not jerk.

use crate::Animation;
use crate::animation::{Base, Plan};
use crate::spring::Spring;
use crate::transaction::{Completion, CompletionCriteria, MotionPolicy, Transaction};
use crate::vector::VectorArithmetic;

/// Frames longer than this are not split further when repeating legs.
const MAX_LEGS_PER_STEP: u32 = 64;
/// Absolute rest tolerance (units), relaxed to a few float steps at large values.
const REST_EPSILON: f32 = 1e-3;
const REST_ULPS: f32 = 16.0;

#[derive(Clone, Copy, Debug)]
struct Blend {
    from: Spring,
    duration: f32,
    t: f32,
}

#[derive(Clone, Debug)]
struct Run<T> {
    plan: Plan,
    /// Value when the run started (a non-reversing repeat jumps back here).
    origin: T,
    /// Value at the start of the current leg, and where the leg is heading.
    from: T,
    goal: T,
    leg: u32,
    /// Effective seconds (after `speed`) into the current leg.
    elapsed: f32,
    delay_left: f32,
    blend: Option<Blend>,
    logical_fired: bool,
}

impl<T> Run<T> {
    fn spring(&self) -> Option<Spring> {
        match self.plan.base {
            Base::Spring { spring, .. } => Some(spring),
            Base::Curve { .. } => None,
        }
    }

    /// The spring the run is using right now, with an active blend applied.
    fn effective_spring(&self) -> Option<Spring> {
        let spring = self.spring()?;
        Some(match self.blend {
            Some(b) => blended(b, spring),
            None => spring,
        })
    }

    fn is_last_leg(&self) -> bool {
        self.plan.repeat.is_none_or(|r| r.count.is_some_and(|c| self.leg + 1 >= c))
    }
}

fn blended(b: Blend, to: Spring) -> Spring {
    let u = (b.t / b.duration.max(1e-6)).clamp(0.0, 1.0);
    let s = u * u * (3.0 - 2.0 * u);
    let lerp = |a: f32, z: f32| a + (z - a) * s;
    Spring::response_damping(
        lerp(b.from.response(), to.response()),
        lerp(b.from.damping_ratio(), to.damping_ratio()),
    )
}

#[derive(Clone, Debug)]
pub struct Animated<T: VectorArithmetic> {
    value: T,
    velocity: T,
    target: T,
    run: Option<Run<T>>,
    pending: Vec<Completion>,
    done: Vec<u64>,
}

impl<T: VectorArithmetic> Animated<T> {
    /// A value at rest.
    pub fn new(value: T) -> Self {
        Self { value, velocity: T::zero(), target: value, run: None, pending: Vec::new(), done: Vec::new() }
    }

    pub fn value(&self) -> T {
        self.value
    }

    pub fn velocity(&self) -> T {
        self.velocity
    }

    pub fn target(&self) -> T {
        self.target
    }

    /// `true` while a run is in progress (the frame scheduler keeps ticking).
    pub fn is_animating(&self) -> bool {
        self.run.is_some()
    }

    pub fn is_settled(&self) -> bool {
        self.run.is_none() && self.value == self.target
    }

    /// Completion ids that fired since the last call.
    pub fn take_completed(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.done)
    }

    /// Jumps to `value`, ending any run.
    pub fn snap(&mut self, value: T) {
        self.fire_all();
        self.run = None;
        self.value = value;
        self.target = value;
        self.velocity = T::zero();
    }

    /// The write path: moves to `target`, animating iff the transaction carries an animation.
    pub fn set(&mut self, target: T, tx: &Transaction) {
        self.set_with(target, tx, &MotionPolicy::default());
    }

    /// [`set`](Self::set) through a [`MotionPolicy`] (Reduce Motion, speed).
    pub fn set_with(&mut self, target: T, tx: &Transaction, policy: &MotionPolicy) {
        let animation = tx.animation.as_ref().and_then(|a| policy.resolve(a, tx));
        let at_rest = self.value == target && self.velocity == T::zero();
        // Already heading there, or already there: nothing restarts.
        if (self.run.is_some() && target == self.target) || (self.run.is_none() && at_rest) {
            if let Some(c) = tx.completion {
                if self.run.is_some() {
                    self.pending.push(c);
                } else {
                    self.done.push(c.id);
                }
            }
            return;
        }
        let Some(animation) = animation else {
            self.snap(target);
            if let Some(c) = tx.completion {
                self.done.push(c.id);
            }
            return;
        };
        self.start(target, &animation, tx);
    }

    /// A gesture ends: animates to `target` with `animation`, keeping the velocity measured by
    /// [`follow`](Self::follow) (springs carry it; curves ignore it).
    pub fn release(&mut self, target: T, animation: &Animation) {
        self.set(target, &Transaction::animated(animation.clone()));
    }

    /// Direct tracking while a gesture drives the value: lands on `value` and measures the
    /// velocity from the step.
    pub fn follow(&mut self, value: T, dt: f32) {
        self.fire_all();
        self.run = None;
        if dt > 1e-6 {
            self.velocity = value.sub(self.value).scale(1.0 / dt);
        }
        self.value = value;
        self.target = value;
    }

    fn start(&mut self, target: T, animation: &Animation, tx: &Transaction) {
        let plan = animation.plan();
        let previous = self.run.as_ref().and_then(Run::effective_spring);
        self.fire_all();

        let blend = match (previous, plan.base) {
            (Some(from), Base::Spring { spring, .. }) if tx.blend_duration > 0.0 && from != spring => {
                Some(Blend { from, duration: tx.blend_duration, t: 0.0 })
            }
            _ => None,
        };
        match plan.base {
            Base::Spring { spring, launch: Some(launch) } => {
                // A value already moving that way faster keeps its speed; otherwise it leaves
                // at `launch x w0 x distance` so a reversal answers at once.
                let speed =
                    target.sub(self.value).scale(spring.angular_frequency() * plan.speed * launch.max(0.0));
                let faster = self.velocity.dot(speed) > 0.0 && self.velocity.mag2() > speed.mag2();
                if !faster {
                    self.velocity = speed;
                }
            }
            Base::Spring { .. } => {}
            Base::Curve { .. } => self.velocity = T::zero(),
        }
        if let Some(c) = tx.completion {
            self.pending.push(c);
        }
        self.target = target;
        self.run = Some(Run {
            plan,
            origin: self.value,
            from: self.value,
            goal: target,
            leg: 0,
            elapsed: 0.0,
            delay_left: plan.delay,
            blend,
            logical_fired: false,
        });
    }

    fn fire_all(&mut self) {
        self.done.extend(self.pending.drain(..).map(|c| c.id));
    }

    fn fire(&mut self, criteria: CompletionCriteria) {
        let (fire, keep): (Vec<_>, Vec<_>) = self.pending.drain(..).partition(|c| c.criteria == criteria);
        self.pending = keep;
        self.done.extend(fire.into_iter().map(|c| c.id));
    }

    /// Advances by `dt` seconds (exact for springs at any step). Returns `true` while moving.
    pub fn step(&mut self, dt: f32) -> bool {
        let Some(mut run) = self.run.take() else { return false };
        let mut dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        if run.delay_left > 0.0 {
            let c = dt.min(run.delay_left);
            run.delay_left -= c;
            dt -= c;
        }
        let mut eff = dt * run.plan.speed;
        for _ in 0..MAX_LEGS_PER_STEP {
            let (done, leftover) = self.advance_leg(&mut run, eff);
            if !done {
                self.run = Some(run);
                return true;
            }
            let more = run.plan.repeat.is_some_and(|r| r.count.is_none_or(|c| run.leg + 1 < c));
            if !more {
                self.value = self.target;
                self.velocity = T::zero();
                self.fire_all();
                return false;
            }
            // Next leg: back where it came from, or a jump to the origin.
            let autoreverses = run.plan.repeat.is_some_and(|r| r.autoreverses);
            run.leg += 1;
            if autoreverses {
                run.from = run.goal;
                run.goal = if run.leg % 2 == 1 { run.origin } else { self.target };
            } else {
                run.from = run.origin;
                run.goal = self.target;
            }
            self.value = run.from;
            self.velocity = T::zero();
            run.elapsed = 0.0;
            eff = leftover;
        }
        self.run = Some(run);
        true
    }

    /// Advances the current leg; returns whether it finished and the effective time left over.
    fn advance_leg(&mut self, run: &mut Run<T>, eff: f32) -> (bool, f32) {
        match run.plan.base {
            Base::Curve { curve, duration } => {
                let duration = duration.max(1e-4);
                run.elapsed += eff;
                let u = (run.elapsed / duration).min(1.0);
                self.value = run.from.lerp(run.goal, curve.eval(u));
                self.velocity = run.goal.sub(run.from).scale(curve.derivative(u) / duration * run.plan.speed);
                let finished = run.elapsed >= duration;
                if finished && run.is_last_leg() && !run.logical_fired {
                    run.logical_fired = true;
                    self.fire(CompletionCriteria::Logical);
                }
                (finished, (run.elapsed - duration).max(0.0))
            }
            Base::Spring { spring, .. } => {
                let used = match run.blend.as_mut() {
                    Some(b) => {
                        b.t += eff;
                        let s = blended(*b, spring);
                        if b.t >= b.duration {
                            run.blend = None;
                        }
                        s
                    }
                    None => spring,
                };
                let sp = used.fluid();
                let (xx, xv, vx, vv) = sp.propagator(eff);
                let off = self.value.sub(run.goal);
                let new_off = off.scale(xx).add(self.velocity.scale(xv));
                let new_vel = off.scale(vx).add(self.velocity.scale(vv));
                if !(new_off.is_finite() && new_vel.is_finite()) {
                    // A NaN or infinite spring, step or target lands at once.
                    if !run.goal.is_finite() {
                        run.goal = if self.value.is_finite() { self.value } else { T::zero() };
                        self.target = run.goal;
                    }
                    self.value = run.goal;
                    self.velocity = T::zero();
                    return (true, 0.0);
                }
                self.value = run.goal.add(new_off);
                self.velocity = new_vel;
                run.elapsed += eff;
                if run.elapsed >= spring.duration && run.is_last_leg() && !run.logical_fired {
                    run.logical_fired = true;
                    self.fire(CompletionCriteria::Logical);
                }
                let limit = REST_EPSILON.max(REST_ULPS * f32::EPSILON * run.goal.magnitude());
                let swing = self.velocity.magnitude() / sp.angular_frequency();
                (new_off.magnitude() <= limit && swing <= limit, 0.0)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use glam::Vec2;

    use super::*;
    use crate::vector::{Color, Rect};

    fn run(a: &mut Animated<f32>, seconds: f32, fps: f32) {
        for _ in 0..(seconds * fps).round() as usize {
            a.step(1.0 / fps);
        }
    }

    fn go(a: &mut Animated<f32>, target: f32, animation: Animation) {
        a.set(target, &Transaction::animated(animation));
    }

    #[test]
    fn smooth_matches_the_critical_closed_form() {
        let mut a = Animated::new(0.0);
        go(&mut a, 1.0, Animation::smooth());
        let w = TAU / 0.5;
        for frame in 1..=60 {
            a.step(1.0 / 120.0);
            let t = frame as f32 / 120.0;
            let want = 1.0 - (1.0 + w * t) * (-w * t).exp();
            assert!((a.value() - want).abs() < 1e-4, "frame {frame}: {} vs {want}", a.value());
        }
    }

    #[test]
    fn spring_is_frame_rate_independent_and_settles() {
        let (mut a, mut b) = (Animated::new(0.0), Animated::new(0.0));
        go(&mut a, 1.0, Animation::bouncy());
        go(&mut b, 1.0, Animation::bouncy());
        run(&mut a, 0.3, 60.0);
        run(&mut b, 0.3, 240.0);
        assert!((a.value() - b.value()).abs() < 1e-4);
        run(&mut a, 3.0, 120.0);
        assert!(a.is_settled() && a.value() == 1.0 && a.velocity() == 0.0);
    }

    #[test]
    fn presets_overshoot_as_documented() {
        let peak = |anim: Animation| {
            let mut a = Animated::new(0.0);
            go(&mut a, 1.0, anim);
            (0..240)
                .map(|_| {
                    a.step(1.0 / 120.0);
                    a.value()
                })
                .fold(0.0, f32::max)
        };
        assert!(peak(Animation::smooth()) <= 1.0 + 1e-4);
        assert!(peak(Animation::snappy()) > 1.0);
        assert!(peak(Animation::bouncy()) > peak(Animation::snappy()));
        // Bouncy 0.3 first overshoot: exp(-pi z / sqrt(1 - z^2)) with z = 0.7 is 0.0460.
        assert!((peak(Animation::bouncy()) - 1.046).abs() < 3e-3, "{}", peak(Animation::bouncy()));
    }

    #[test]
    fn retarget_keeps_value_and_velocity() {
        let mut a = Animated::new(0.0);
        go(&mut a, 1.0, Animation::bouncy());
        run(&mut a, 0.1, 120.0);
        let (v, vel) = (a.value(), a.velocity());
        assert!(vel > 0.0);
        go(&mut a, 3.0, Animation::bouncy());
        assert_eq!((a.value(), a.velocity()), (v, vel), "the retarget itself changes nothing");
        // And the next frame moves by exactly value + velocity * dt (to first order).
        let dt = 1e-3;
        a.step(dt);
        assert!((a.value() - (v + vel * dt)).abs() < 2e-3 * vel.abs().max(1.0) * dt * 100.0);
        assert!(a.velocity() > vel * 0.9, "pulled towards the farther target, no velocity reset");
    }

    #[test]
    fn retarget_to_a_different_spring_is_continuous() {
        let mut a = Animated::new(0.0);
        go(&mut a, 1.0, Animation::interactive_spring());
        run(&mut a, 0.08, 120.0);
        let (v, vel) = (a.value(), a.velocity());
        go(&mut a, 1.0, Animation::smooth().delay(0.0)); // same target: no restart
        assert_eq!((a.value(), a.velocity()), (v, vel));
        go(&mut a, 0.0, Animation::smooth());
        assert_eq!((a.value(), a.velocity()), (v, vel));
        a.step(1.0 / 240.0);
        assert!((a.value() - v - vel / 240.0).abs() < 0.2 * (vel / 240.0).abs() + 1e-3);
    }

    #[test]
    fn response_blend_is_a_smoothstep_between_the_springs() {
        let mut a = Animated::new(0.0);
        go(&mut a, 1.0, Animation::interactive_spring());
        run(&mut a, 0.05, 120.0);
        let (v, vel) = (a.value(), a.velocity());
        let tx = Transaction::animated(Animation::smooth()).blend(0.2);
        a.set(0.5, &tx);
        a.step(0.1);
        // Halfway through the blend smoothstep(0.5) = 0.5: the average spring.
        let (r0, r1) = (Spring::INTERACTIVE.response(), Spring::SMOOTH.response());
        let (z0, z1) = (Spring::INTERACTIVE.damping_ratio(), Spring::SMOOTH.damping_ratio());
        let mid = Spring::response_damping((r0 + r1) / 2.0, (z0 + z1) / 2.0);
        let (x, xv) = mid.solve(v - 0.5, vel, 0.1);
        assert!((a.value() - (0.5 + x)).abs() < 1e-4, "{} vs {}", a.value(), 0.5 + x);
        assert!((a.velocity() - xv).abs() < 1e-2);

        // Without a blend the new spring applies at once, so the trajectory differs.
        let mut b = Animated::new(0.0);
        go(&mut b, 1.0, Animation::interactive_spring());
        run(&mut b, 0.05, 120.0);
        go(&mut b, 0.5, Animation::smooth());
        b.step(0.1);
        assert!((a.value() - b.value()).abs() > 1e-3);
    }

    #[test]
    fn reversing_mid_flight_never_jumps() {
        let mut a = Animated::new(0.0);
        go(&mut a, 1.0, Animation::smooth());
        let mut last = a.value();
        for frame in 0..120 {
            if frame == 20 {
                go(&mut a, 0.0, Animation::smooth());
            }
            a.step(1.0 / 120.0);
            assert!((a.value() - last).abs() < 0.05, "jump at frame {frame}");
            last = a.value();
        }
        run(&mut a, 3.0, 120.0);
        assert_eq!(a.value(), 0.0);
    }

    #[test]
    fn linear_curve_moves_at_constant_speed_and_retargets_from_the_value() {
        let mut a = Animated::new(0.0);
        go(&mut a, 10.0, Animation::linear(1.0));
        a.step(0.5);
        assert!((a.value() - 5.0).abs() < 1e-4 && (a.velocity() - 10.0).abs() < 1e-2);
        go(&mut a, 0.0, Animation::linear(1.0));
        assert_eq!(a.value(), 5.0);
        a.step(0.5);
        assert!((a.value() - 2.5).abs() < 1e-4, "restarts as a fresh curve from the current value");
        a.step(0.6);
        assert_eq!(a.value(), 0.0);
        assert!(!a.is_animating());
    }

    #[test]
    fn eased_curves_follow_their_unit_curve() {
        for (anim, curve) in [
            (Animation::ease_in(1.0), crate::UnitCurve::EASE_IN),
            (Animation::ease_out(1.0), crate::UnitCurve::EASE_OUT),
            (Animation::ease_in_out(1.0), crate::UnitCurve::EASE_IN_OUT),
        ] {
            let mut a = Animated::new(0.0);
            go(&mut a, 1.0, anim);
            for i in 1..=10 {
                a.step(0.1);
                assert!((a.value() - curve.eval(i as f32 / 10.0)).abs() < 1e-4);
            }
            assert!(a.is_settled());
        }
    }

    #[test]
    fn delay_holds_then_plays() {
        let mut a = Animated::new(0.0);
        go(&mut a, 1.0, Animation::linear(1.0).delay(0.5));
        a.step(0.4);
        assert_eq!(a.value(), 0.0);
        a.step(0.6); // 0.1 s delay left, then 0.5 s of motion
        assert!((a.value() - 0.5).abs() < 1e-4, "{}", a.value());
    }

    #[test]
    fn speed_scales_time() {
        let mut a = Animated::new(0.0);
        go(&mut a, 1.0, Animation::linear(1.0).speed(2.0));
        a.step(0.25);
        assert!((a.value() - 0.5).abs() < 1e-4);
        a.step(0.25);
        assert!(a.is_settled());
        // A spring at speed 2 equals the normal spring at twice the time.
        let (mut s, mut n) = (Animated::new(0.0), Animated::new(0.0));
        go(&mut s, 1.0, Animation::smooth().speed(2.0));
        go(&mut n, 1.0, Animation::smooth());
        s.step(0.1);
        n.step(0.2);
        assert!((s.value() - n.value()).abs() < 1e-4);
    }

    #[test]
    fn autoreversing_repeat_goes_there_and_back_and_lands_on_the_target() {
        let mut a = Animated::new(0.0);
        go(&mut a, 1.0, Animation::linear(1.0).repeat_count(3, true));
        a.step(0.5);
        assert!((a.value() - 0.5).abs() < 1e-4);
        a.step(1.0); // 1.5 s: halfway back
        assert!((a.value() - 0.5).abs() < 1e-4 && a.velocity() < 0.0, "{} {}", a.value(), a.velocity());
        a.step(1.0); // 2.5 s: leg 3 heading out again
        assert!((a.value() - 0.5).abs() < 1e-4 && a.velocity() > 0.0);
        a.step(0.6);
        assert_eq!(a.value(), 1.0);
        assert!(a.is_settled());
    }

    #[test]
    fn repeat_forever_wraps_without_drift() {
        let mut a = Animated::new(0.0);
        go(&mut a, 1.0, Animation::linear(1.0).repeat_forever(false));
        for _ in 0..325 {
            a.step(0.01);
        }
        assert!((a.value() - 0.25).abs() < 1e-3, "{}", a.value());
        assert!(a.is_animating());
        a.step(7.0); // a huge frame still lands on the curve
        assert!(a.value().is_finite() && a.is_animating());
    }

    #[test]
    fn launched_spring_is_a_pure_exponential() {
        let mut a = Animated::new(0.0);
        go(&mut a, 1.0, Animation::launched(Spring::EMERGE, 1.0));
        let w0 = Spring::EMERGE.angular_frequency();
        for frame in 1..=30 {
            a.step(1.0 / 120.0);
            let want = 1.0 - (-w0 * frame as f32 / 120.0).exp();
            assert!((a.value() - want).abs() < 1e-4, "frame {frame}: {} vs {want}", a.value());
        }
    }

    #[test]
    fn launch_keeps_a_faster_flick_and_reverses_at_once() {
        let mut a = Animated::new(0.0);
        a.velocity = 500.0;
        go(&mut a, 10.0, Animation::launched(Spring::EMERGE, 1.0));
        assert_eq!(a.velocity(), 500.0);
        let mut b = Animated::new(50.0);
        b.velocity = 300.0;
        go(&mut b, 0.0, Animation::launched(Spring::RECEDE, 1.0));
        assert!(b.velocity() < 0.0);
    }

    #[test]
    fn nothing_animates_without_an_animation() {
        let mut a = Animated::new(0.0);
        a.set(5.0, &Transaction::default());
        assert!(a.is_settled() && a.value() == 5.0);
        assert!(!a.step(0.1));
    }

    #[test]
    fn reduce_motion_and_disabled_transactions_land_instantly() {
        let policy = MotionPolicy { reduce_motion: true, speed: 1.0 };
        let mut a = Animated::new(0.0);
        a.set_with(1.0, &Transaction::animated(Animation::bouncy()), &policy);
        assert!(a.is_settled() && a.value() == 1.0 && !a.is_animating());
        let mut b = Animated::new(0.0);
        b.set(1.0, &Transaction { disables_animations: true, ..Transaction::animated(Animation::bouncy()) });
        assert!(b.is_settled() && b.value() == 1.0);
        // Reduce Motion also ends a run already in flight.
        let mut c = Animated::new(0.0);
        go(&mut c, 1.0, Animation::bouncy());
        c.step(0.05);
        c.set_with(2.0, &Transaction::animated(Animation::bouncy()), &policy);
        assert!(c.is_settled() && c.value() == 2.0 && c.velocity() == 0.0);
    }

    #[test]
    fn follow_measures_velocity_and_release_carries_it() {
        let mut a = Animated::new(0.0);
        for i in 1..=10 {
            a.follow(i as f32 * 0.1, 0.01); // 10 units/s
        }
        assert!((a.velocity() - 10.0).abs() < 1e-2, "{}", a.velocity());
        a.release(1.0, &Animation::smooth());
        a.step(0.01);
        assert!(a.value() > 1.05, "continues in the direction of the fling: {}", a.value());
        // Releasing at the very spot still flings (no early return for an equal target).
        let mut b = Animated::new(0.0);
        for i in 1..=10 {
            b.follow(i as f32 * 0.1, 0.01);
        }
        b.release(1.0, &Animation::bouncy());
        assert!(b.is_animating());
    }

    #[test]
    fn same_target_does_not_restart() {
        let mut a = Animated::new(0.0);
        go(&mut a, 1.0, Animation::smooth());
        a.step(0.1);
        let v = a.value();
        go(&mut a, 1.0, Animation::snappy());
        assert_eq!(a.value(), v);
        a.step(0.0);
        assert_eq!(a.value(), v);
    }

    #[test]
    fn completions_fire_logically_then_removed_and_on_interrupt() {
        let mut a = Animated::new(0.0);
        let tx = Transaction::animated(Animation::smooth()).on_complete(CompletionCriteria::Logical, 1);
        a.set(1.0, &tx);
        let tx2 = Transaction {
            completion: Some(Completion { criteria: CompletionCriteria::Removed, id: 2 }),
            ..tx
        };
        // Same target while running: queued behind the current run.
        a.set(1.0, &tx2);
        a.step(0.3);
        assert!(a.take_completed().is_empty());
        a.step(0.25); // past the 0.5 s duration
        assert_eq!(a.take_completed(), vec![1]);
        run(&mut a, 3.0, 120.0);
        assert_eq!(a.take_completed(), vec![2]);

        let mut b = Animated::new(0.0);
        b.set(1.0, &Transaction::animated(Animation::smooth()).on_complete(CompletionCriteria::Removed, 7));
        b.step(0.1);
        b.set(0.0, &Transaction::animated(Animation::smooth()));
        assert_eq!(b.take_completed(), vec![7], "an interrupted run completes");
    }

    #[test]
    fn non_finite_input_lands_instead_of_animating_forever() {
        let mut a = Animated::new(5.0);
        go(&mut a, f32::NAN, Animation::snappy());
        a.step(1.0 / 120.0);
        assert!(!a.is_animating());
        assert_eq!(a.value(), 5.0);
        go(&mut a, 9.0, Animation::spring(f32::NAN, f32::NAN));
        a.step(1.0 / 120.0);
        assert!(a.value().is_finite());
        a.step(f32::NAN);
    }

    #[test]
    fn huge_frames_do_not_explode() {
        let mut a = Animated::new(Vec2::ZERO);
        a.set(Vec2::splat(50.0), &Transaction::animated(Animation::interactive_spring()));
        a.step(10.0);
        assert!(a.value().is_finite() && a.value().length() < 200.0);
    }

    #[test]
    fn vectors_rects_and_colours_animate() {
        let mut v = Animated::new(Vec2::ZERO);
        v.set(Vec2::new(3.0, 4.0), &Transaction::animated(Animation::linear(1.0)));
        v.step(0.5);
        assert!((v.value() - Vec2::new(1.5, 2.0)).length() < 1e-4);
        assert!((v.velocity().length() - 5.0).abs() < 1e-2);

        let mut r = Animated::new(Rect::new(0.0, 0.0, 10.0, 10.0));
        r.set(Rect::new(10.0, 20.0, 30.0, 40.0), &Transaction::animated(Animation::linear(1.0)));
        r.step(0.5);
        assert_eq!(r.value(), Rect::new(5.0, 10.0, 20.0, 25.0));
        for _ in 0..400 {
            r.step(1.0 / 120.0);
        }
        assert_eq!(r.value(), Rect::new(10.0, 20.0, 30.0, 40.0));

        let (black, white) = (Color::from_srgb([0.0, 0.0, 0.0, 1.0]), Color::from_srgb([1.0, 1.0, 1.0, 1.0]));
        let mut c = Animated::new(black);
        c.set(white, &Transaction::animated(Animation::smooth()));
        for _ in 0..30 {
            c.step(1.0 / 120.0);
        }
        let l = c.value().l;
        assert!(l > 0.0 && l < 1.0 && c.value().alpha == 1.0);
    }
}

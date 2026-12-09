//! `PhaseAnimator`: steps a value through a list of phases, each entered with its own
//! [`Animation`] (SwiftUI `PhaseAnimator(_:content:animation:)`).
//!
//! As in SwiftUI the animation closure receives the phase being entered. Two modes:
//! [`PhaseAnimator::start_cycling`] loops through the phases forever; [`PhaseAnimator::trigger`]
//! plays one pass (phase 1, 2, ... then back to phase 0) and stops. A phase begins when the
//! previous one has settled (springs: logically at rest). Reduce Motion: no phase runs, the
//! animator rests on its first phase.

use crate::animated::Animated;
use crate::animation::Animation;
use crate::transaction::{MotionPolicy, Transaction};
use crate::vector::VectorArithmetic;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Idle,
    Cycling,
    /// Transitions still to make in this pass.
    Pass(usize),
}

type AnimationFor<P> = Box<dyn Fn(&P) -> Option<Animation>>;

pub struct PhaseAnimator<P, T: VectorArithmetic> {
    phases: Vec<P>,
    value_for: Box<dyn Fn(&P) -> T>,
    animation_for: AnimationFor<P>,
    index: usize,
    animated: Animated<T>,
    mode: Mode,
    policy: MotionPolicy,
}

impl<P, T: VectorArithmetic> PhaseAnimator<P, T> {
    /// `first` is the resting phase; `value_for` maps a phase to the animated value;
    /// `animation_for` gives the animation used to *enter* a phase (`None`: jump).
    pub fn new(
        first: P,
        rest: impl IntoIterator<Item = P>,
        value_for: impl Fn(&P) -> T + 'static,
        animation_for: impl Fn(&P) -> Option<Animation> + 'static,
    ) -> Self {
        let mut phases = vec![first];
        phases.extend(rest);
        let mut animated = Animated::new(value_for(&phases[0]));
        animated.snap(value_for(&phases[0]));
        Self {
            phases,
            value_for: Box::new(value_for),
            animation_for: Box::new(animation_for),
            index: 0,
            animated,
            mode: Mode::Idle,
            policy: MotionPolicy::default(),
        }
    }

    pub fn set_policy(&mut self, policy: MotionPolicy) {
        self.policy = policy;
    }

    pub fn phase(&self) -> &P {
        &self.phases[self.index]
    }

    pub fn index(&self) -> usize {
        self.index
    }

    pub fn value(&self) -> T {
        self.animated.value()
    }

    pub fn is_running(&self) -> bool {
        self.mode != Mode::Idle || self.animated.is_animating()
    }

    /// Loops through the phases until [`stop`](Self::stop).
    pub fn start_cycling(&mut self) {
        if !self.policy.reduce_motion && self.phases.len() > 1 {
            self.mode = Mode::Cycling;
        }
    }

    /// One pass from the current phase round to phase 0 (a `trigger` change in SwiftUI).
    pub fn trigger(&mut self) {
        if !self.policy.reduce_motion && self.phases.len() > 1 {
            self.mode = Mode::Pass(self.phases.len());
        }
    }

    /// Stops after the phase in flight.
    pub fn stop(&mut self) {
        self.mode = Mode::Idle;
    }

    /// Advances by `dt`; begins the next phase once the current one is done. Returns `true`
    /// while anything runs.
    pub fn step(&mut self, dt: f32) -> bool {
        if self.policy.reduce_motion && self.is_running() {
            self.mode = Mode::Idle;
            self.index = 0;
            let rest = (self.value_for)(&self.phases[0]);
            self.animated.snap(rest);
            return false;
        }
        self.animated.step(dt);
        if !self.animated.is_animating() {
            let next = match self.mode {
                Mode::Idle => None,
                Mode::Cycling => Some((self.index + 1) % self.phases.len()),
                Mode::Pass(0) => None,
                Mode::Pass(left) => {
                    self.mode = if left == 1 { Mode::Idle } else { Mode::Pass(left - 1) };
                    Some((self.index + 1) % self.phases.len())
                }
            };
            if let Some(next) = next {
                self.enter(next);
            }
        }
        self.is_running()
    }

    fn enter(&mut self, index: usize) {
        self.index = index;
        let target = (self.value_for)(&self.phases[index]);
        match (self.animation_for)(&self.phases[index]) {
            Some(animation) => {
                self.animated.set_with(target, &Transaction::animated(animation), &self.policy)
            }
            None => self.animated.snap(target),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 120.0;

    fn scale_animator() -> PhaseAnimator<u8, f32> {
        // Phases 0, 1, 2 mapped to 1.0, 1.5, 0.8; entering 2 jumps.
        PhaseAnimator::new(
            0_u8,
            [1, 2],
            |p| [1.0, 1.5, 0.8][*p as usize],
            |p| (*p != 2).then(|| Animation::linear(0.5)),
        )
    }

    fn run_until_idle(a: &mut PhaseAnimator<u8, f32>, log: &mut Vec<usize>, limit: usize) {
        for _ in 0..limit {
            let running = a.step(DT);
            if log.last() != Some(&a.index()) {
                log.push(a.index());
            }
            if !running {
                return;
            }
        }
    }

    #[test]
    fn rests_on_the_first_phase_until_started() {
        let mut a = scale_animator();
        assert_eq!((a.value(), *a.phase(), a.is_running()), (1.0, 0, false));
        assert!(!a.step(DT));
        assert_eq!(a.value(), 1.0);
    }

    #[test]
    fn a_trigger_plays_one_pass_and_returns_to_phase_zero() {
        let mut a = scale_animator();
        a.trigger();
        assert!(a.is_running());
        let mut log = vec![0];
        run_until_idle(&mut a, &mut log, 2000);
        assert_eq!(log, vec![0, 1, 2, 0], "1, 2 (jump), then back to 0");
        assert!(!a.is_running());
        assert!((a.value() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn each_phase_uses_its_own_animation_and_waits_for_the_previous() {
        let mut a = scale_animator();
        a.trigger();
        // First step enters phase 1: a linear 0.5 s move 1.0 -> 1.5.
        a.step(DT);
        assert_eq!(a.index(), 1);
        for _ in 0..30 {
            a.step(DT);
        }
        // 0.25 s later (31 steps incl. the first) the linear ramp is about halfway.
        let t = 30.0 * DT;
        assert!((a.value() - (1.0 + 0.5 * t / 0.5)).abs() < 0.02, "{}", a.value());
        assert_eq!(a.index(), 1, "still in phase 1");
        for _ in 0..40 {
            a.step(DT);
        }
        assert_ne!(a.index(), 1, "phase 1 finished after 0.5 s");
    }

    #[test]
    fn cycling_loops_until_stopped() {
        let mut a = scale_animator();
        a.start_cycling();
        let mut log = vec![0];
        for _ in 0..1500 {
            a.step(DT);
            if log.last() != Some(&a.index()) {
                log.push(a.index());
            }
        }
        assert!(log.len() > 6 && log.windows(2).all(|w| w[1] == (w[0] + 1) % 3), "{log:?}");
        a.stop();
        for _ in 0..200 {
            a.step(DT);
        }
        assert!(!a.is_running());
    }

    #[test]
    fn reduce_motion_rests_on_the_first_phase() {
        let mut a = scale_animator();
        a.set_policy(MotionPolicy { reduce_motion: true, speed: 1.0 });
        a.trigger();
        assert!(!a.is_running());
        a.start_cycling();
        assert!(!a.step(DT) && a.value() == 1.0 && a.index() == 0);
        // Switching it on mid-run stops at the rest phase.
        let mut b = scale_animator();
        b.start_cycling();
        for _ in 0..20 {
            b.step(DT);
        }
        b.set_policy(MotionPolicy { reduce_motion: true, speed: 1.0 });
        assert!(!b.step(DT));
        assert_eq!((b.index(), b.value()), (0, 1.0));
    }

    #[test]
    fn spring_phases_settle_before_the_next_begins() {
        let mut a: PhaseAnimator<bool, f32> =
            PhaseAnimator::new(false, [true], |p| if *p { 1.0 } else { 0.0 }, |_| Some(Animation::snappy()));
        a.trigger();
        let mut went_up = false;
        let mut steps = 0;
        while a.step(DT) && steps < 3000 {
            went_up |= *a.phase();
            steps += 1;
        }
        assert!(went_up && steps < 3000);
        assert!(a.value().abs() < 1e-3, "back at rest: {}", a.value());
    }
}

//! Keyframes (SwiftUI `KeyframeAnimator`): per-property tracks of timed segments evaluated at any
//! time (pure functions of `t`, so scrubbing and replay are free) plus a small player.
//!
//! Segments: [`Keyframe::Linear`] (optionally eased), [`Keyframe::Cubic`] (Hermite; velocities
//! default to a Catmull-Rom tangent through the neighbours, zero at the ends), [`Keyframe::Spring`]
//! (a spring from the segment's start state, cut off at `duration`), [`Keyframe::Move`] (jump).
//! A segment starts from where the previous one ended, in value and velocity.

use crate::curve::UnitCurve;
use crate::spring::Spring;
use crate::transaction::MotionPolicy;
use crate::vector::VectorArithmetic;

#[derive(Clone, Debug, PartialEq)]
pub enum Keyframe<T> {
    /// `LinearKeyframe(to, duration, timingCurve)`.
    Linear { to: T, duration: f32, curve: UnitCurve },
    /// `CubicKeyframe(to, duration, startVelocity, endVelocity)`.
    Cubic { to: T, duration: f32, start_velocity: Option<T>, end_velocity: Option<T> },
    /// `SpringKeyframe(to, duration, spring, initialVelocity)`; `None` continues the previous
    /// velocity.
    Spring { to: T, duration: f32, spring: Spring, initial_velocity: Option<T> },
    /// `MoveKeyframe(to)`: jumps, zero duration.
    Move { to: T },
}

impl<T: VectorArithmetic> Keyframe<T> {
    pub fn linear(to: T, duration: f32) -> Self {
        Self::Linear { to, duration, curve: UnitCurve::Linear }
    }
    pub fn eased(to: T, duration: f32, curve: UnitCurve) -> Self {
        Self::Linear { to, duration, curve }
    }
    pub fn cubic(to: T, duration: f32) -> Self {
        Self::Cubic { to, duration, start_velocity: None, end_velocity: None }
    }
    pub fn spring(to: T, duration: f32, spring: Spring) -> Self {
        Self::Spring { to, duration, spring, initial_velocity: None }
    }
    pub fn jump(to: T) -> Self {
        Self::Move { to }
    }

    pub fn to(&self) -> T {
        match self {
            Self::Linear { to, .. }
            | Self::Cubic { to, .. }
            | Self::Spring { to, .. }
            | Self::Move { to } => *to,
        }
    }

    pub fn duration(&self) -> f32 {
        match self {
            Self::Linear { duration, .. } | Self::Cubic { duration, .. } | Self::Spring { duration, .. } => {
                duration.max(0.0)
            }
            Self::Move { .. } => 0.0,
        }
    }
}

/// A segment with its resolved start/end state.
#[derive(Clone, Debug)]
struct Knot<T> {
    t0: f32,
    duration: f32,
    from: T,
    /// Velocity at the segment start (cubic/spring) and end (cubic tangent).
    v_from: T,
    v_to: T,
}

/// One property over time.
#[derive(Clone, Debug)]
pub struct KeyframeTrack<T: VectorArithmetic> {
    start: T,
    frames: Vec<Keyframe<T>>,
    knots: Vec<Knot<T>>,
    end: (T, T),
}

impl<T: VectorArithmetic> KeyframeTrack<T> {
    pub fn new(start: T) -> Self {
        Self { start, frames: Vec::new(), knots: Vec::new(), end: (start, T::zero()) }
    }

    pub fn with(mut self, frame: Keyframe<T>) -> Self {
        self.push(frame);
        self
    }

    pub fn push(&mut self, frame: Keyframe<T>) {
        self.frames.push(frame);
        self.resolve();
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// Total length in seconds.
    pub fn duration(&self) -> f32 {
        self.knots.last().map_or(0.0, |k| k.t0 + k.duration)
    }

    /// Value after the last segment.
    pub fn final_value(&self) -> T {
        self.end.0
    }

    pub fn start_value(&self) -> T {
        self.start
    }

    /// Value at `t` seconds (clamped to the track).
    pub fn value(&self, t: f32) -> T {
        self.sample(t).0
    }

    /// Velocity (units per second) at `t`.
    pub fn velocity(&self, t: f32) -> T {
        self.sample(t).1
    }

    /// `(value, velocity)` at `t`.
    pub fn sample(&self, t: f32) -> (T, T) {
        if self.knots.is_empty() {
            return (self.start, T::zero());
        }
        if t <= 0.0 {
            return self.eval(0, 0.0);
        }
        if t >= self.duration() {
            return self.end;
        }
        let i = self.knots.partition_point(|k| k.t0 <= t).saturating_sub(1);
        self.eval(i, t - self.knots[i].t0)
    }

    fn resolve(&mut self) {
        self.knots.clear();
        let (mut t0, mut value, mut vel) = (0.0_f32, self.start, T::zero());
        for (i, frame) in self.frames.iter().enumerate() {
            let duration = frame.duration();
            let next = self.frames.get(i + 1);
            let v_from = match frame {
                Keyframe::Cubic { start_velocity: Some(v), .. }
                | Keyframe::Spring { initial_velocity: Some(v), .. } => *v,
                Keyframe::Cubic { .. } | Keyframe::Spring { .. } => vel,
                _ => T::zero(),
            };
            let v_to = match frame {
                Keyframe::Cubic { end_velocity: Some(v), .. } => *v,
                Keyframe::Cubic { .. } => match next {
                    Some(n) if !matches!(n, Keyframe::Move { .. }) && duration + n.duration() > 1e-6 => {
                        n.to().sub(value).scale(1.0 / (duration + n.duration()))
                    }
                    _ => T::zero(),
                },
                _ => T::zero(),
            };
            let knot = Knot { t0, duration, from: value, v_from, v_to };
            self.knots.push(knot);
            (value, vel) = self.eval(self.knots.len() - 1, duration);
            t0 += duration;
        }
        self.end = (value, vel);
    }

    fn eval(&self, i: usize, s: f32) -> (T, T) {
        let (k, frame) = (&self.knots[i], &self.frames[i]);
        let to = frame.to();
        if matches!(frame, Keyframe::Move { .. }) || k.duration <= 1e-9 {
            return (to, T::zero());
        }
        let u = (s / k.duration).clamp(0.0, 1.0);
        match frame {
            Keyframe::Linear { curve, .. } => {
                let delta = to.sub(k.from);
                (k.from.add(delta.scale(curve.eval(u))), delta.scale(curve.derivative(u) / k.duration))
            }
            Keyframe::Cubic { .. } => {
                // Cubic Hermite with tangents scaled to the unit interval.
                let (m0, m1) = (k.v_from.scale(k.duration), k.v_to.scale(k.duration));
                let (u2, u3) = (u * u, u * u * u);
                let (h00, h10, h01, h11) =
                    (2.0 * u3 - 3.0 * u2 + 1.0, u3 - 2.0 * u2 + u, -2.0 * u3 + 3.0 * u2, u3 - u2);
                let (d00, d10, d01, d11) =
                    (6.0 * u2 - 6.0 * u, 3.0 * u2 - 4.0 * u + 1.0, -6.0 * u2 + 6.0 * u, 3.0 * u2 - 2.0 * u);
                let value = k.from.scale(h00).add(m0.scale(h10)).add(to.scale(h01)).add(m1.scale(h11));
                let slope = k.from.scale(d00).add(m0.scale(d10)).add(to.scale(d01)).add(m1.scale(d11));
                (value, slope.scale(1.0 / k.duration))
            }
            Keyframe::Spring { spring, .. } => {
                let (xx, xv, vx, vv) = spring.propagator(s.clamp(0.0, k.duration));
                let x0 = k.from.sub(to);
                (to.add(x0.scale(xx)).add(k.v_from.scale(xv)), x0.scale(vx).add(k.v_from.scale(vv)))
            }
            Keyframe::Move { .. } => (to, T::zero()),
        }
    }
}

/// Several tracks played together (the `KeyframeTrack(\.scale)` list of a `KeyframeAnimator`);
/// all tracks of one `Keyframes` share a value type (use one `Keyframes` per type).
#[derive(Clone, Debug, Default)]
pub struct Keyframes<T: VectorArithmetic> {
    tracks: Vec<KeyframeTrack<T>>,
}

impl<T: VectorArithmetic> Keyframes<T> {
    pub fn new() -> Self {
        Self { tracks: Vec::new() }
    }

    pub fn with_track(mut self, track: KeyframeTrack<T>) -> Self {
        self.tracks.push(track);
        self
    }

    pub fn tracks(&self) -> &[KeyframeTrack<T>] {
        &self.tracks
    }

    /// Length of the longest track; shorter tracks hold their last value.
    pub fn duration(&self) -> f32 {
        self.tracks.iter().map(KeyframeTrack::duration).fold(0.0, f32::max)
    }

    pub fn values(&self, t: f32) -> Vec<T> {
        self.tracks.iter().map(|k| k.value(t)).collect()
    }

    pub fn start_values(&self) -> Vec<T> {
        self.tracks.iter().map(KeyframeTrack::start_value).collect()
    }

    pub fn final_values(&self) -> Vec<T> {
        self.tracks.iter().map(KeyframeTrack::final_value).collect()
    }
}

/// Plays [`Keyframes`] against a clock.
#[derive(Clone, Debug)]
pub struct KeyframePlayer<T: VectorArithmetic> {
    keyframes: Keyframes<T>,
    elapsed: f32,
    playing: bool,
    repeats: bool,
    policy: MotionPolicy,
}

impl<T: VectorArithmetic> KeyframePlayer<T> {
    pub fn new(keyframes: Keyframes<T>) -> Self {
        Self { keyframes, elapsed: 0.0, playing: false, repeats: false, policy: MotionPolicy::default() }
    }

    /// `repeating: true` loops until stopped (`KeyframeAnimator(repeating:)`).
    pub fn repeating(mut self, repeats: bool) -> Self {
        self.repeats = repeats;
        self
    }

    /// Starts from the beginning. Reduce Motion: a one-shot jumps to its final values, a
    /// repeating (decorative) one stays still at its first frame.
    pub fn play(&mut self, policy: &MotionPolicy) {
        self.policy = *policy;
        self.elapsed = 0.0;
        if policy.reduce_motion {
            self.playing = false;
            if !self.repeats {
                self.elapsed = self.keyframes.duration();
            }
        } else {
            self.playing = self.keyframes.duration() > 0.0;
        }
    }

    pub fn stop(&mut self) {
        self.playing = false;
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn elapsed(&self) -> f32 {
        self.elapsed
    }

    /// Advances by `dt` (scaled by the policy's speed). Returns `true` while playing.
    pub fn step(&mut self, dt: f32) -> bool {
        if !self.playing {
            return false;
        }
        let total = self.keyframes.duration();
        self.elapsed += dt.max(0.0) * self.policy.speed.max(0.0);
        if self.elapsed >= total {
            if self.repeats {
                self.elapsed %= total;
            } else {
                self.elapsed = total;
                self.playing = false;
            }
        }
        self.playing
    }

    pub fn values(&self) -> Vec<T> {
        self.keyframes.values(self.elapsed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn linear_segments_interpolate_and_chain() {
        let track =
            KeyframeTrack::new(0.0_f32).with(Keyframe::linear(10.0, 1.0)).with(Keyframe::linear(4.0, 2.0));
        assert_eq!(track.duration(), 3.0);
        assert!(near(track.value(0.0), 0.0));
        assert!(near(track.value(0.5), 5.0));
        assert!(near(track.value(1.0), 10.0));
        assert!(near(track.value(2.0), 7.0));
        assert!(near(track.value(3.0), 4.0));
        assert!(near(track.value(99.0), 4.0) && near(track.value(-1.0), 0.0));
        assert!(near(track.velocity(0.5), 10.0));
        assert!(near(track.velocity(2.0), -3.0));
        assert_eq!(track.final_value(), 4.0);
    }

    #[test]
    fn eased_linear_follows_the_curve() {
        let c = UnitCurve::EASE_IN;
        let track = KeyframeTrack::new(0.0_f32).with(Keyframe::eased(2.0, 4.0, c));
        assert!(near(track.value(1.0), 2.0 * c.eval(0.25)));
        assert!(track.value(1.0) < 0.5, "ease-in starts slow");
    }

    #[test]
    fn move_jumps() {
        let track = KeyframeTrack::new(0.0_f32)
            .with(Keyframe::linear(1.0, 1.0))
            .with(Keyframe::jump(5.0))
            .with(Keyframe::linear(6.0, 1.0));
        assert!(near(track.value(0.999), 0.999));
        assert!(near(track.value(1.0), 5.0), "the jump lands exactly at its time");
        assert!(near(track.value(1.5), 5.5));
        assert!(near(track.velocity(1.0), 1.0), "velocity of the segment after the jump");
        let first = KeyframeTrack::new(0.0_f32).with(Keyframe::jump(3.0));
        assert!(near(first.value(0.0), 3.0), "a leading move applies at t = 0");
    }

    #[test]
    fn cubic_with_explicit_velocities_is_hermite() {
        let track = KeyframeTrack::new(0.0_f32).with(Keyframe::Cubic {
            to: 1.0,
            duration: 2.0,
            start_velocity: Some(0.0),
            end_velocity: Some(0.0),
        });
        // Smoothstep: 3u² - 2u³.
        for u in [0.1_f32, 0.25, 0.5, 0.8] {
            assert!(near(track.value(2.0 * u), 3.0 * u * u - 2.0 * u * u * u), "u={u}");
        }
        assert!(near(track.velocity(1.0), 1.5 / 2.0), "peak slope 1.5 per unit u, over 2 s");
        // Non-zero tangents: x(t) = t on [0,1] when both velocities are 1.
        let line = KeyframeTrack::new(0.0_f32).with(Keyframe::Cubic {
            to: 1.0,
            duration: 1.0,
            start_velocity: Some(1.0),
            end_velocity: Some(1.0),
        });
        for t in [0.2_f32, 0.6, 0.9] {
            assert!(near(line.value(t), t) && near(line.velocity(t), 1.0));
        }
    }

    #[test]
    fn default_cubic_tangents_are_catmull_rom_and_continuous() {
        let track = KeyframeTrack::new(0.0_f32)
            .with(Keyframe::cubic(1.0, 1.0))
            .with(Keyframe::cubic(3.0, 1.0))
            .with(Keyframe::cubic(2.0, 1.0));
        // Through the knots.
        assert!(near(track.value(1.0), 1.0) && near(track.value(2.0), 3.0) && near(track.value(3.0), 2.0));
        // Tangent at a knot: (next - previous) / (t_next - t_previous).
        assert!(near(track.velocity(1.0), 1.5));
        assert!(near(track.velocity(2.0), 0.5));
        assert!(near(track.velocity(0.0), 0.0) && near(track.velocity(3.0), 0.0), "zero at the ends");
        // Velocity is continuous across a knot.
        assert!((track.velocity(2.0 - 1e-3) - track.velocity(2.0 + 1e-3)).abs() < 5e-2);
    }

    #[test]
    fn spring_segment_matches_the_closed_form_and_continues_velocity() {
        let spring = Spring::new(0.5, 0.3);
        let track = KeyframeTrack::new(0.0_f32)
            .with(Keyframe::linear(2.0, 1.0))
            .with(Keyframe::spring(0.0, 1.5, spring));
        // The linear segment ends at speed 2, the spring starts with it from x0 = 2.
        for s in [0.1_f32, 0.4, 1.0] {
            let (x, v) = spring.solve(2.0, 2.0, s);
            assert!(near(track.value(1.0 + s), x), "s={s}");
            assert!((track.velocity(1.0 + s) - v).abs() < 1e-3);
        }
        // Explicit initial velocity overrides the hand-over.
        let kicked = KeyframeTrack::new(0.0_f32).with(Keyframe::Spring {
            to: 1.0,
            duration: 1.0,
            spring,
            initial_velocity: Some(5.0),
        });
        let (x, _) = spring.solve(-1.0, 5.0, 0.3);
        assert!(near(kicked.value(0.3), 1.0 + x));
    }

    #[test]
    fn a_cut_off_spring_hands_its_state_to_the_next_segment() {
        let spring = Spring::new(1.0, 0.0);
        let track = KeyframeTrack::new(0.0_f32)
            .with(Keyframe::spring(1.0, 0.25, spring))
            .with(Keyframe::linear(1.0, 1.0));
        let (x, _) = spring.solve(-1.0, 0.0, 0.25);
        let at_cut = 1.0 + x;
        assert!(at_cut < 0.9, "not settled yet: {at_cut}");
        assert!(near(track.value(0.25), at_cut));
        assert!(near(track.value(0.75), at_cut + (1.0 - at_cut) * 0.5));
    }

    #[test]
    fn vector_tracks_and_multi_track_durations() {
        let pos = KeyframeTrack::new(Vec2::ZERO).with(Keyframe::linear(Vec2::new(4.0, -2.0), 2.0));
        assert_eq!(pos.value(1.0), Vec2::new(2.0, -1.0));
        let both = Keyframes::new()
            .with_track(KeyframeTrack::new(0.0_f32).with(Keyframe::linear(1.0, 1.0)))
            .with_track(KeyframeTrack::new(5.0_f32).with(Keyframe::linear(9.0, 4.0)));
        assert_eq!(both.duration(), 4.0);
        assert_eq!(both.values(2.0), vec![1.0, 7.0], "the short track holds its end value");
        assert_eq!(both.start_values(), vec![0.0, 5.0]);
        assert_eq!(both.final_values(), vec![1.0, 9.0]);
        assert_eq!(both.tracks().len(), 2);
        assert!(KeyframeTrack::new(2.0_f32).is_empty());
        assert_eq!(KeyframeTrack::new(2.0_f32).value(1.0), 2.0);
    }

    #[test]
    fn player_runs_once_loops_and_honours_reduce_motion() {
        let kf = Keyframes::new().with_track(KeyframeTrack::new(0.0_f32).with(Keyframe::linear(1.0, 1.0)));
        let mut p = KeyframePlayer::new(kf.clone());
        p.play(&MotionPolicy::default());
        assert!(p.step(0.25));
        assert!(near(p.values()[0], 0.25));
        assert!(!p.step(1.0), "finished");
        assert_eq!(p.values(), vec![1.0]);
        assert!(!p.step(1.0));

        let mut looping = KeyframePlayer::new(kf.clone()).repeating(true);
        looping.play(&MotionPolicy::default());
        looping.step(1.25);
        assert!(looping.is_playing() && near(looping.values()[0], 0.25));

        let mut fast = KeyframePlayer::new(kf.clone());
        fast.play(&MotionPolicy { reduce_motion: false, speed: 2.0 });
        fast.step(0.25);
        assert!(near(fast.values()[0], 0.5));

        let reduced = MotionPolicy { reduce_motion: true, speed: 1.0 };
        let mut once = KeyframePlayer::new(kf.clone());
        once.play(&reduced);
        assert!(!once.is_playing() && once.values() == vec![1.0], "one-shot lands on its end");
        let mut deco = KeyframePlayer::new(kf).repeating(true);
        deco.play(&reduced);
        assert!(!deco.is_playing() && deco.values() == vec![0.0], "decoration stays still");
        deco.stop();
    }
}

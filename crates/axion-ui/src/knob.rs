//! The knob of a switch or slider, on the liquid kit's lens. At rest an opaque white pill; while
//! held it lifts into a clear glass lens (`Scene::pointer_down`), stretches with the drag's
//! velocity and glows where it is pressed, and on release drops back into the solid knob on
//! `Spring::KNOB_SETTLE` (`Scene::pointer_up`). The knob's travel (rubber band past the ends,
//! release velocity) is ours; everything the glass does is the kit's.

use std::time::Instant;

use axion_compositor::axion_liquid::{Glass, GlassId, Rect, Scene, Vec2};
use axion_motion::{Animated, DECELERATION_FAST, Transaction, project, rubber_band};

/// How far (in units of the travel) the knob can be pulled past an end.
const OVERPULL: f32 = 0.18;
/// A pointer that has not moved for this long (s) before release hands no velocity on.
const MIN_SAMPLE_DT: f32 = 0.002;
const STALE_VELOCITY: f32 = 0.08;
/// Pointer movement (logical px) that turns a press into a drag.
const DRAG_SLOP: f32 = 3.0;
/// Velocity smoothing of the release velocity.
const VELOCITY_SMOOTHING: f32 = 0.35;
/// Size of the lens in the knob's own scene (points). Only its shape matters for the kit's
/// physics; the UI paints the lens at the control's real size.
const LENS: f32 = 24.0;
/// The span the release velocity is handed over across: `Animated::follow` measures a velocity
/// from a step of this length (s). Only the ratio matters.
const HANDOFF_DT: f32 = 1.0 / 60.0;

/// Gives `pos` the velocity `v` (units per second) at its current value: the spring that follows
/// leaves the release point at the pointer's speed.
fn hand_velocity(pos: &mut Animated<f32>, v: f32) {
    let value = pos.value();
    pos.snap(value - v * HANDOFF_DT);
    pos.follow(value, HANDOFF_DT);
}

pub(crate) struct Knob {
    /// Position along the travel: 0 at the start, 1 at the end (beyond while over-pulled).
    pub pos: Animated<f32>,
    /// What `pos` travels on (`motion.switch` through the motion policy).
    tx: Transaction,
    /// The knob's lens: one liquid glass in a scene of its own, which owns the lift, the
    /// press glow and the stretch.
    scene: Scene,
    lens: GlassId,
    drag: Option<Drag>,
    /// Smoothed speed along the travel (units per second): the velocity handed to `pos` on release.
    speed: f32,
    /// How far the pointer is beyond the travel's ends (units of the travel, unbanded; 0 inside
    /// it): the glass is pulled by that much, and stretches with it on the drag curve.
    pub over: f32,
    /// Where the knob would come to rest if flung with the release velocity (travel units),
    /// set by `release`: `position + project(velocity, fast deceleration)`.
    pub projected: f32,
    /// A slider's knob follows its value exactly (the pointer drags it); otherwise (a click on
    /// the track) it springs to the value.
    pub follow: bool,
}

struct Drag {
    start_x: f32,
    start_pos: f32,
    last: (f32, Instant),
    moved: bool,
}

impl Knob {
    pub fn new(pos: f32, tx: Transaction, reduce_motion: bool) -> Self {
        let mut scene = Scene::new();
        scene.appearance.reduce_motion = reduce_motion;
        let lens = scene.add(Glass::new(Rect::new(0.0, 0.0, LENS, LENS)).lens());
        Self {
            pos: Animated::new(pos),
            tx,
            scene,
            lens,
            drag: None,
            speed: 0.0,
            over: 0.0,
            projected: pos,
            follow: false,
        }
    }

    /// Retunes the animation and Reduce Motion (the settings can change while a knob lives).
    pub fn configure(&mut self, tx: Transaction, reduce_motion: bool) {
        self.tx = tx;
        self.scene.appearance.reduce_motion = reduce_motion;
    }

    /// Springs to `target` (travel units), keeping the velocity it has.
    pub fn go(&mut self, target: f32) {
        self.pos.set(target, &self.tx);
    }

    /// Pointer down at `x` (logical px): the knob lifts into the lens.
    pub fn press(&mut self, x: f32) {
        let at = Vec2::new(x, 0.0);
        self.scene.place(self.lens, Rect::centered(at, Vec2::splat(LENS)));
        self.scene.pointer_down(at);
        self.drag =
            Some(Drag { start_x: x, start_pos: self.pos.value(), last: (x, Instant::now()), moved: false });
    }

    /// Pointer at `x`; `travel` is the knob's full travel in logical px.
    pub fn drag_to(&mut self, x: f32, travel: f32) {
        let Some(drag) = &mut self.drag else { return };
        if (x - drag.start_x).abs() > DRAG_SLOP {
            drag.moved = true;
        }
        if !drag.moved {
            return;
        }
        let travel = travel.max(1.0);
        let raw = drag.start_pos + (x - drag.start_x) / travel;
        self.over = if raw < 0.0 { -raw } else { (raw - 1.0).max(0.0) };
        let pos = if raw < 0.0 {
            rubber_band(raw, OVERPULL)
        } else if raw > 1.0 {
            1.0 + rubber_band(raw - 1.0, OVERPULL)
        } else {
            raw
        };
        let now = Instant::now();
        let dt = now.duration_since(drag.last.1).as_secs_f32();
        // Events closer than this are batched input, not motion: they carry no usable speed.
        if dt >= MIN_SAMPLE_DT {
            let v = (x - drag.last.0) / travel / dt;
            self.speed += (v - self.speed) * VELOCITY_SMOOTHING;
            drag.last = (x, now);
        }
        // The lens follows the banded knob, so it stretches with the speed the knob really has.
        let lens_x = drag.start_x + (pos - drag.start_pos) * travel;
        self.scene.pointer_move(Vec2::new(lens_x, 0.0));
        self.pos.snap(pos);
    }

    /// Pointer up. Returns whether it was a drag (then the knob's side decides), not a tap.
    pub fn release(&mut self, target: f32) -> bool {
        let drag = self.drag.take();
        let moved = drag.as_ref().is_some_and(|d| d.moved);
        // Velocity handoff: the spring starts with the pointer's release velocity (as
        // UIKit/SwiftUI springs do), unless the pointer had stopped before letting go.
        let fresh = drag.as_ref().is_some_and(|d| d.last.1.elapsed().as_secs_f32() < STALE_VELOCITY);
        let v = if moved && fresh { self.speed } else { 0.0 };
        self.follow = false;
        hand_velocity(&mut self.pos, v);
        self.projected = self.pos.value() + project(v, DECELERATION_FAST);
        self.scene.pointer_up();
        self.go(target);
        moved
    }

    /// Goes to `target` without a press (the value was set from outside).
    pub fn set(&mut self, target: f32) {
        if self.drag.is_none() {
            self.go(target);
        }
    }

    pub fn step(&mut self, dt: f32) {
        self.pos.step(dt);
        if self.drag.is_none() {
            self.speed *= 1.0 - VELOCITY_SMOOTHING;
            self.over *= 1.0 - VELOCITY_SMOOTHING;
        }
        self.scene.update(dt);
    }

    /// How far the lens has lifted out of the knob (0 solid knob, 1 clear glass).
    pub fn lens(&self) -> f32 {
        self.scene.lift_of(self.lens)
    }

    /// How much the lens is stretched along its travel by the drag's velocity (the kit's own
    /// jelly: 0.1 = 10 % longer).
    pub fn stretch(&self) -> f32 {
        self.scene.stretch_of(self.lens).max(0.0)
    }

    /// The press glow of the lens (0-1).
    pub fn glow(&self) -> f32 {
        self.scene.touch_intensity()
    }

    /// The pointer is still down on it.
    pub fn is_held(&self) -> bool {
        self.drag.is_some()
    }

    /// Nothing left to animate.
    pub fn is_settled(&self) -> bool {
        self.drag.is_none()
            && self.lens() < 0.002
            && self.glow() < 0.002
            && self.stretch() < 0.002
            && self.pos.is_settled()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use axion_motion::Animation;

    fn spring() -> Transaction {
        Transaction::animated(Animation::spring(0.3, 0.2))
    }

    fn knob() -> Knob {
        Knob::new(0.0, spring(), false)
    }

    #[test]
    fn tap_lifts_then_drops_back_at_the_other_end() {
        let mut k = knob();
        k.press(10.0);
        for _ in 0..10 {
            k.step(1.0 / 120.0);
        }
        assert!(k.lens() > 0.15, "the lens appears while held: {}", k.lens());
        assert!(k.glow() > 0.1, "and glows where it is pressed");
        assert!(!k.release(1.0), "a tap, not a drag");
        for _ in 0..360 {
            k.step(1.0 / 120.0);
        }
        assert!((k.pos.value() - 1.0).abs() < 0.01 && k.lens() < 0.01 && k.is_settled());
    }

    #[test]
    fn drag_follows_and_rubber_bands() {
        let mut k = knob();
        k.press(0.0);
        k.drag_to(10.0, 20.0);
        assert!((k.pos.value() - 0.5).abs() < 1e-4);
        k.drag_to(200.0, 20.0);
        assert!(k.pos.value() > 1.0 && k.pos.value() < 1.0 + OVERPULL, "{}", k.pos.value());
        k.drag_to(-200.0, 20.0);
        assert!(k.pos.value() < 0.0 && k.pos.value() > -OVERPULL);
        assert!(k.release(0.0), "a drag");
    }

    #[test]
    fn a_fast_drag_stretches_the_lens() {
        let mut k = knob();
        k.press(0.0);
        for i in 1..=20 {
            k.drag_to(i as f32 * 20.0, 600.0);
            k.step(1.0 / 120.0);
        }
        assert!(k.stretch() > 0.02, "the kit's jelly: {}", k.stretch());
    }

    #[test]
    fn release_hands_the_pointer_velocity_to_the_spring() {
        let mut k = knob();
        k.press(0.0);
        for i in 1..=6 {
            k.drag_to(i as f32 * 2.0, 40.0);
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        let speed = k.speed;
        assert!(speed > 0.5, "moving right: {speed}");
        assert!(k.release(1.0));
        assert!(
            (k.pos.velocity() - speed).abs() < 1e-3 * speed.max(1.0),
            "spring starts with the release velocity"
        );
        assert!(k.projected > k.pos.value(), "a rightward fling projects further right");
    }

    #[test]
    fn reduce_motion_never_lifts_the_lens() {
        let mut k = Knob::new(0.0, spring(), true);
        k.press(0.0);
        for _ in 0..60 {
            k.step(1.0 / 120.0);
        }
        assert!(k.lens() < 1e-3, "no decorative lift under Reduce Motion: {}", k.lens());
    }

    #[test]
    fn default_switch_spring_settles_quickly() {
        let spec = axion_config::Config::default().motion.switch;
        let mut k = Knob::new(
            0.0,
            Transaction::animated(Animation::spring_response(spec.response, spec.damping)),
            false,
        );
        k.press(0.0);
        k.release(1.0);
        let mut t = 0.0;
        let mut peak: f32 = 0.0;
        let mut visible = None;
        while !k.is_settled() && t < 2.0 {
            k.step(1.0 / 240.0);
            peak = peak.max(k.pos.value());
            if (k.pos.value() - 1.0).abs() > 0.02 {
                visible = None;
            } else if visible.is_none() {
                visible = Some(t);
            }
            t += 1.0 / 240.0;
        }
        assert!(visible.is_some_and(|v| v < 0.2), "visually settled at {visible:?}");
        assert!(t < 0.4, "fully settled after {t} s");
        assert!(peak < 1.08, "overshoot {peak}");
    }
}

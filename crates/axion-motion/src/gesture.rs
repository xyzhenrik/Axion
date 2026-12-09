//! `DragGesture`: SwiftUI's drag as a pure state machine (feed it pointer events, read
//! [`DragReport`]s). No views, no timers.
//!
//! Semantics follow SwiftUI: nothing is reported until the pointer has moved
//! `minimum_distance` (10 pt) from the press; from then on `translation` is measured from the
//! press location (the minimum distance is *not* subtracted). `predicted_end_translation` is the
//! translation plus where the release velocity would coast to ([`project`], UIKit deceleration).

use glam::Vec2;

use crate::fluid::{DECELERATION_NORMAL, VelocityTracker, project};

/// SwiftUI's default `DragGesture(minimumDistance:)`.
pub const DEFAULT_MINIMUM_DISTANCE: f32 = 10.0;

/// `DragGesture.Value` (without the derived translation fields, see [`DragReport`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragValue {
    pub start_location: Vec2,
    pub location: Vec2,
    /// Seconds (the caller's clock) of this event.
    pub time: f32,
    /// Points per second, smoothed over the tracker window.
    pub velocity: Vec2,
}

impl DragValue {
    pub fn translation(&self) -> Vec2 {
        self.location - self.start_location
    }
}

/// What `onChanged` / `onEnded` receive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragReport {
    pub value: DragValue,
    pub translation: Vec2,
    /// SwiftUI's `predictedEndTranslation`: translation plus the coast of the release velocity.
    pub predicted_end_translation: Vec2,
    pub predicted_end_location: Vec2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragPhase {
    /// No pointer down.
    Idle,
    /// Pressed, still inside the minimum distance (a tap so far).
    Possible,
    /// Past the minimum distance: `onChanged` fires.
    Changed,
}

/// Axis restriction for the minimum-distance test and the reported values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DragAxis {
    #[default]
    Both,
    Horizontal,
    Vertical,
}

impl DragAxis {
    fn mask(self, v: Vec2) -> Vec2 {
        match self {
            Self::Both => v,
            Self::Horizontal => Vec2::new(v.x, 0.0),
            Self::Vertical => Vec2::new(0.0, v.y),
        }
    }
}

#[derive(Clone, Debug)]
pub struct DragGesture {
    pub minimum_distance: f32,
    /// Per-millisecond rate used for the predicted end ([`DECELERATION_NORMAL`]).
    pub deceleration_rate: f32,
    pub axis: DragAxis,
    phase: DragPhase,
    start: Vec2,
    location: Vec2,
    tracker: VelocityTracker,
}

impl Default for DragGesture {
    fn default() -> Self {
        Self::new(DEFAULT_MINIMUM_DISTANCE)
    }
}

impl DragGesture {
    pub fn new(minimum_distance: f32) -> Self {
        Self {
            minimum_distance,
            deceleration_rate: DECELERATION_NORMAL,
            axis: DragAxis::Both,
            phase: DragPhase::Idle,
            start: Vec2::ZERO,
            location: Vec2::ZERO,
            tracker: VelocityTracker::default(),
        }
    }

    pub fn with_axis(mut self, axis: DragAxis) -> Self {
        self.axis = axis;
        self
    }

    pub fn phase(&self) -> DragPhase {
        self.phase
    }

    pub fn is_active(&self) -> bool {
        self.phase == DragPhase::Changed
    }

    /// Pointer down at `location`, `time` seconds.
    pub fn press(&mut self, location: Vec2, time: f32) {
        self.phase = DragPhase::Possible;
        self.start = location;
        self.location = location;
        self.tracker.clear();
        self.tracker.push_at(time, location);
    }

    /// Pointer moved. Returns the report once the gesture is recognised (and on every move
    /// after that), `None` while it is still a tap or idle.
    pub fn moved(&mut self, location: Vec2, time: f32) -> Option<DragReport> {
        if self.phase == DragPhase::Idle {
            return None;
        }
        self.location = location;
        self.tracker.push_at(time, location);
        if self.phase == DragPhase::Possible {
            if self.axis.mask(location - self.start).length() < self.minimum_distance {
                return None;
            }
            self.phase = DragPhase::Changed;
        }
        Some(self.report(time))
    }

    /// Pointer up. `Some` (SwiftUI's `onEnded`) only if the gesture was recognised; a release
    /// inside the minimum distance is a tap and ends silently.
    pub fn release(&mut self, location: Vec2, time: f32) -> Option<DragReport> {
        if self.phase == DragPhase::Idle {
            return None;
        }
        self.location = location;
        self.tracker.push_at(time, location);
        let report = (self.phase == DragPhase::Changed).then(|| self.report(time));
        self.reset();
        report
    }

    /// The system took the pointer away (`onEnded` does not fire).
    pub fn cancel(&mut self) {
        self.reset();
    }

    fn reset(&mut self) {
        self.phase = DragPhase::Idle;
        self.tracker.clear();
    }

    fn report(&self, time: f32) -> DragReport {
        let velocity = self.axis.mask(self.tracker.velocity());
        let translation = self.axis.mask(self.location - self.start);
        let coast = Vec2::new(
            project(velocity.x, self.deceleration_rate),
            project(velocity.y, self.deceleration_rate),
        );
        DragReport {
            value: DragValue {
                start_location: self.start,
                location: self.start + translation,
                time,
                velocity,
            },
            translation,
            predicted_end_translation: translation + coast,
            predicted_end_location: self.start + translation + coast,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drag_right(g: &mut DragGesture, speed: f32, steps: u32) -> Option<DragReport> {
        g.press(Vec2::new(100.0, 50.0), 0.0);
        let mut last = None;
        for i in 1..=steps {
            let t = i as f32 * 0.01;
            last = g.moved(Vec2::new(100.0 + speed * t, 50.0), t).or(last);
        }
        last
    }

    #[test]
    fn nothing_is_reported_inside_the_minimum_distance() {
        let mut g = DragGesture::default();
        g.press(Vec2::ZERO, 0.0);
        assert_eq!(g.phase(), DragPhase::Possible);
        assert!(g.moved(Vec2::new(6.0, 6.0), 0.01).is_none(), "8.5 pt < 10");
        let r = g.moved(Vec2::new(9.0, 6.0), 0.02).expect("10.8 pt");
        assert_eq!(g.phase(), DragPhase::Changed);
        assert_eq!(r.translation, Vec2::new(9.0, 6.0), "the minimum distance is not subtracted");
        assert_eq!(r.value.translation(), r.translation);
        assert!(g.moved(Vec2::ZERO, 0.03).is_some(), "once recognised it stays");
    }

    #[test]
    fn a_tap_ends_without_on_ended() {
        let mut g = DragGesture::default();
        g.press(Vec2::new(5.0, 5.0), 0.0);
        assert!(g.release(Vec2::new(6.0, 5.0), 0.05).is_none());
        assert_eq!(g.phase(), DragPhase::Idle);
        assert!(g.moved(Vec2::ONE, 0.1).is_none(), "idle ignores moves");
    }

    #[test]
    fn predicted_end_is_translation_plus_projection() {
        let mut g = DragGesture::default();
        let r = drag_right(&mut g, 1000.0, 10).expect("recognised");
        assert!((r.value.velocity.x - 1000.0).abs() < 5.0);
        let coast = project(r.value.velocity.x, DECELERATION_NORMAL);
        assert!((coast - 499.0).abs() < 3.0);
        assert!((r.predicted_end_translation.x - (r.translation.x + coast)).abs() < 1e-3);
        assert!((r.predicted_end_location.x - (100.0 + r.predicted_end_translation.x)).abs() < 1e-3);
        assert!(r.predicted_end_translation.y.abs() < 1e-3);
        let end = g.release(Vec2::new(200.0, 50.0), 0.11).expect("onEnded");
        assert!(end.predicted_end_translation.x > end.translation.x);
        assert_eq!(g.phase(), DragPhase::Idle);
    }

    #[test]
    fn faster_drags_predict_further_and_a_stop_predicts_nothing() {
        let mut g = DragGesture::default();
        let slow = drag_right(&mut g, 300.0, 10).unwrap();
        let fast = drag_right(&mut g, 3000.0, 10).unwrap();
        let coast = |r: DragReport| r.predicted_end_translation.x - r.translation.x;
        assert!(coast(fast) > 5.0 * coast(slow));
        // Rest for 100 ms before the release: velocity ~ 0, so the prediction is the translation.
        drag_right(&mut g, 1000.0, 10);
        let p = Vec2::new(200.0, 50.0);
        for i in 1..=12 {
            g.moved(p, 0.1 + i as f32 * 0.01);
        }
        let end = g.release(p, 0.23).unwrap();
        assert!(end.value.velocity.length() < 1.0);
        assert!((end.predicted_end_translation - end.translation).length() < 1.0);
    }

    #[test]
    fn axis_lock_masks_distance_and_values() {
        let mut g = DragGesture::default().with_axis(DragAxis::Vertical);
        g.press(Vec2::ZERO, 0.0);
        assert!(g.moved(Vec2::new(50.0, 4.0), 0.01).is_none(), "horizontal travel does not count");
        let r = g.moved(Vec2::new(50.0, 14.0), 0.02).unwrap();
        assert_eq!(r.translation, Vec2::new(0.0, 14.0));
        assert_eq!(r.value.velocity.x, 0.0);
    }

    #[test]
    fn cancel_ends_without_a_report() {
        let mut g = DragGesture::default();
        drag_right(&mut g, 1000.0, 5);
        assert!(g.is_active());
        g.cancel();
        assert!(!g.is_active());
        assert!(g.release(Vec2::ZERO, 1.0).is_none());
    }
}

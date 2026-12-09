//! `Timeline`: SwiftUI's `TimelineView` schedule as a pure clock. Feed it frame deltas; it says
//! when the content must be re-evaluated and when it next needs to be (so an idle window can
//! sleep instead of redrawing at 120 Hz).

use crate::transaction::MotionPolicy;

/// `TimelineSchedule`.
#[derive(Clone, Debug, PartialEq)]
pub enum Schedule {
    /// `.animation`: every frame.
    Animation,
    /// `.periodic(from:by:)`: every `interval` seconds (a clock ticking each second).
    Periodic { interval: f32 },
    /// `.explicit(_)`: at these times (seconds, ascending).
    Explicit(Vec<f32>),
}

/// One timeline update (`TimelineView.Context.date` as a duration since the start).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tick {
    pub elapsed: f32,
    /// Time since the previous update (0 for the first).
    pub delta: f32,
}

#[derive(Clone, Debug)]
pub struct Timeline {
    schedule: Schedule,
    elapsed: f32,
    last_tick: Option<f32>,
    paused: bool,
    policy: MotionPolicy,
}

impl Timeline {
    pub fn new(schedule: Schedule) -> Self {
        Self { schedule, elapsed: 0.0, last_tick: None, paused: false, policy: MotionPolicy::default() }
    }

    /// `.animation(paused:)`.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Reduce Motion freezes the `.animation` schedule after its first update (periodic and
    /// explicit schedules carry information, not motion, and keep running). `speed` scales time.
    pub fn set_policy(&mut self, policy: MotionPolicy) {
        self.policy = policy;
    }

    pub fn elapsed(&self) -> f32 {
        self.elapsed
    }

    /// Restarts at zero; the next [`advance`](Self::advance) emits the initial update again.
    pub fn restart(&mut self) {
        self.elapsed = 0.0;
        self.last_tick = None;
    }

    fn frozen(&self) -> bool {
        self.paused || (self.policy.reduce_motion && self.schedule == Schedule::Animation)
    }

    /// Advances the clock by `dt`; `Some` when an update is due now (several missed updates
    /// coalesce into one). The very first call always emits the update at the start.
    pub fn advance(&mut self, dt: f32) -> Option<Tick> {
        if self.last_tick.is_none() {
            return Some(self.emit());
        }
        if self.paused {
            return None;
        }
        self.elapsed += dt.max(0.0) * self.policy.speed.max(0.0);
        if self.frozen() {
            return None;
        }
        let last = self.last_tick.unwrap_or(0.0);
        let due = match &self.schedule {
            Schedule::Animation => dt > 0.0,
            Schedule::Periodic { interval } => *interval > 0.0 && self.elapsed >= last + interval,
            Schedule::Explicit(times) => times.iter().any(|&t| t > last && t <= self.elapsed),
        };
        due.then(|| self.emit())
    }

    fn emit(&mut self) -> Tick {
        let delta = self.last_tick.map_or(0.0, |l| self.elapsed - l);
        let at = match &self.schedule {
            // Periodic updates land on the grid so a late frame does not shift the clock.
            Schedule::Periodic { interval } if self.last_tick.is_some() && *interval > 0.0 => {
                (self.elapsed / interval).floor() * interval
            }
            _ => self.elapsed,
        };
        self.last_tick = Some(at);
        Tick { elapsed: at, delta }
    }

    /// Seconds (of timeline time, divide by the policy speed for wall time) until the next
    /// update is due; `Some(0.0)` means every frame, `None` that nothing is scheduled.
    pub fn next_due(&self) -> Option<f32> {
        let last = self.last_tick?;
        if self.frozen() {
            return None;
        }
        match &self.schedule {
            Schedule::Animation => Some(0.0),
            Schedule::Periodic { interval } if *interval > 0.0 => {
                Some((last + interval - self.elapsed).max(0.0))
            }
            Schedule::Periodic { .. } => None,
            Schedule::Explicit(times) => {
                times.iter().find(|&&t| t > last).map(|&t| (t - self.elapsed).max(0.0))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animation_schedule_ticks_every_frame_with_the_delta() {
        let mut t = Timeline::new(Schedule::Animation);
        assert_eq!(t.advance(0.0), Some(Tick { elapsed: 0.0, delta: 0.0 }), "initial update");
        let tick = t.advance(0.016).unwrap();
        assert!((tick.elapsed - 0.016).abs() < 1e-6 && (tick.delta - 0.016).abs() < 1e-6);
        assert_eq!(t.next_due(), Some(0.0));
        assert!(t.advance(0.0).is_none(), "no time passed, nothing to redraw");
    }

    #[test]
    fn periodic_schedule_waits_and_stays_on_the_grid() {
        let mut t = Timeline::new(Schedule::Periodic { interval: 1.0 });
        assert!(t.advance(0.0).is_some());
        assert_eq!(t.next_due(), Some(1.0));
        assert!(t.advance(0.4).is_none());
        assert!((t.next_due().unwrap() - 0.6).abs() < 1e-5);
        assert!(t.advance(0.5).is_none());
        let tick = t.advance(0.2).expect("1.1 s elapsed");
        assert_eq!(tick.elapsed, 1.0, "snapped to the grid");
        assert!((tick.delta - 1.1).abs() < 1e-5);
        // A long stall coalesces into one update.
        let tick = t.advance(5.0).unwrap();
        assert_eq!(tick.elapsed, 6.0);
        assert!(t.advance(0.1).is_none());
    }

    #[test]
    fn explicit_schedule_fires_at_its_times() {
        let mut t = Timeline::new(Schedule::Explicit(vec![0.5, 2.0]));
        assert!(t.advance(0.0).is_some());
        assert_eq!(t.next_due(), Some(0.5));
        assert!(t.advance(0.4).is_none());
        assert!(t.advance(0.2).is_some());
        assert!((t.next_due().unwrap() - 1.4).abs() < 1e-5);
        assert!(t.advance(1.0).is_none());
        assert!(t.advance(0.5).is_some());
        assert_eq!(t.next_due(), None, "schedule exhausted");
    }

    #[test]
    fn pause_reduce_motion_and_speed() {
        let mut t = Timeline::new(Schedule::Animation);
        t.advance(0.0);
        t.set_paused(true);
        assert!(t.advance(1.0).is_none() && t.elapsed() == 0.0);
        t.set_paused(false);
        t.set_policy(MotionPolicy { reduce_motion: true, speed: 1.0 });
        assert!(t.advance(0.1).is_none() && t.next_due().is_none(), "frozen under Reduce Motion");
        // Clocks keep ticking under Reduce Motion.
        let mut clock = Timeline::new(Schedule::Periodic { interval: 1.0 });
        clock.set_policy(MotionPolicy { reduce_motion: true, speed: 1.0 });
        clock.advance(0.0);
        assert!(clock.advance(1.0).is_some());
        // Speed scales time.
        let mut fast = Timeline::new(Schedule::Periodic { interval: 1.0 });
        fast.set_policy(MotionPolicy { reduce_motion: false, speed: 2.0 });
        fast.advance(0.0);
        assert!(fast.advance(0.5).is_some());
        fast.restart();
        assert_eq!(fast.elapsed(), 0.0);
        assert!(fast.advance(0.0).is_some(), "restart emits the initial update again");
    }
}

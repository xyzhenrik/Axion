//! The frame rate pages render at and the display's frame interval, from the monitor the
//! window is on.
//!
//! On Wayland the window only learns its monitor once the compositor shows it (the surface
//! "enters" an output after the first frame), so at start the monitor is unknown and the
//! fallback rate applies. It is looked at again every `CHECK_INTERVAL`: before, the rate was
//! only updated on a resize, so a window on a 240 Hz monitor rendered pages at 60 until the
//! first resize (fullscreen, say) and then suddenly at 240.
//!
//! Also here: when the event loop asks for the next frame ([`wake_plan`]).

use std::time::{Duration, Instant};

/// Refresh rate assumed while the window's monitor is unknown.
pub const FALLBACK_HZ: u32 = 60;
/// How often the window's monitor's refresh rate is looked at again.
const CHECK_INTERVAL: Duration = Duration::from_secs(1);

/// Frames per second pages render at: `configured` (`tabs.max_frame_rate`) if set, else the
/// monitor's refresh rate (`monitor_mhz`, millihertz), at most `cap`
/// (`tabs.max_frame_rate_cap`, 0: no cap).
pub fn page_frame_rate(configured: u32, cap: u32, monitor_mhz: Option<u32>) -> u32 {
    if configured > 0 {
        return configured;
    }
    let display = display_hz(monitor_mhz);
    if cap > 0 { display.min(cap) } else { display }
}

/// One refresh of the monitor (`monitor_mhz` millihertz, or `FALLBACK_HZ`).
pub fn display_interval(monitor_mhz: Option<u32>) -> Duration {
    let hz = monitor_mhz.filter(|m| *m > 0).map_or(f64::from(FALLBACK_HZ), |m| f64::from(m) / 1000.0);
    Duration::from_secs_f64(1.0 / hz.max(1.0))
}

fn display_hz(monitor_mhz: Option<u32>) -> u32 {
    monitor_mhz.filter(|m| *m > 0).map_or(FALLBACK_HZ, |m| m.div_ceil(1000)).max(1)
}

/// Notices when the window's monitor's refresh rate differs from the one the frame rates were
/// set for (the window was shown, moved to another monitor, the mode changed).
#[derive(Debug, Default)]
pub struct RefreshWatch {
    applied: Option<u32>,
    next_check: Option<Instant>,
}

impl RefreshWatch {
    /// The frame rates were just set for `monitor_mhz`.
    pub fn applied(&mut self, monitor_mhz: Option<u32>, now: Instant) {
        self.applied = monitor_mhz;
        self.next_check = Some(now + CHECK_INTERVAL);
    }

    /// Whether the refresh rate should be looked at again.
    pub fn due(&self, now: Instant) -> bool {
        self.next_check.is_none_or(|at| now >= at)
    }

    /// The monitor's refresh rate is `monitor_mhz` now: whether the frame rates should be set
    /// again. A monitor that can't be told (`None`, e.g. between two outputs) changes nothing.
    pub fn changed(&mut self, monitor_mhz: Option<u32>, now: Instant) -> bool {
        self.next_check = Some(now + CHECK_INTERVAL);
        monitor_mhz.is_some() && monitor_mhz != self.applied
    }
}

/// What the event loop does before it sleeps (see `App::about_to_wait`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WakePlan {
    /// Ask for a frame now (the compositor's frame callback paces it on Wayland).
    pub redraw: bool,
    /// Sleep until then at the latest (`None`: don't sleep).
    pub until: Option<Instant>,
}

/// After a frame that was skipped as unchanged the next one is due at `redraw_at` (one display
/// refresh later: nothing was presented, so nothing waits for the display); otherwise a frame
/// is asked for now. Chromium's next work (`engine_at`) wakes the loop in any case, so a page
/// frame that arrives meanwhile is shown at once (the browser clears `redraw_at` then).
pub fn wake_plan(now: Instant, redraw_at: Option<Instant>, engine_at: Option<Instant>) -> WakePlan {
    match redraw_at.filter(|at| *at > now) {
        Some(at) => WakePlan { redraw: false, until: Some(engine_at.map_or(at, |e| e.min(at))) },
        None => WakePlan { redraw: true, until: engine_at },
    }
}

/// With several windows in one event loop: when a window's next frame may be drawn so that
/// getting its swapchain image does not wait for the display (which would hold up every other
/// window of the loop): `share` of a display `refresh` after its last presented frame got its
/// image (`last_frame`; with Fifo the display frees one at its refresh, so this keeps the
/// window in phase with its own display and the next wait is the rest of the refresh at most).
/// `None`: at once (one window, a window its display server paces with frame callbacks
/// (Wayland), nothing presented yet, or `share` 0).
pub fn shared_loop_due(
    last_frame: Option<Instant>,
    refresh: Duration,
    share: f32,
    several_windows: bool,
    server_paced: bool,
) -> Option<Instant> {
    if !several_windows || server_paced || share <= 0.0 {
        return None;
    }
    last_frame.map(|at| at + refresh.mul_f32(share.min(1.0)))
}

/// How long after a skipped frame the next one is due: one display `refresh`, or `slow` once
/// `skipped` frames in a row (more than `after`) were unchanged, or `deep` once more than
/// `deep_after` further ones were. A `slow` or `deep` shorter than the step before it (0
/// included) never speeds anything up.
pub fn idle_wait(
    refresh: Duration,
    skipped: u32,
    after: u32,
    slow: Duration,
    deep_after: u32,
    deep: Duration,
) -> Duration {
    let wait = if skipped > after { refresh.max(slow) } else { refresh };
    if skipped > after.saturating_add(deep_after) { wait.max(deep) } else { wait }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_idle_window_checks_less_often() {
        let refresh = Duration::from_millis(4);
        let slow = Duration::from_millis(50);
        let off = Duration::ZERO;
        assert_eq!(idle_wait(refresh, 1, 30, slow, 40, off), refresh);
        assert_eq!(idle_wait(refresh, 30, 30, slow, 40, off), refresh);
        assert_eq!(idle_wait(refresh, 31, 30, slow, 40, off), slow);
        assert_eq!(idle_wait(refresh, 31, 30, off, 40, off), refresh, "0: off");
    }

    #[test]
    fn a_long_idle_window_checks_least_often() {
        let refresh = Duration::from_millis(4);
        let slow = Duration::from_millis(50);
        let deep = Duration::from_millis(250);
        assert_eq!(idle_wait(refresh, 70, 30, slow, 40, deep), slow);
        assert_eq!(idle_wait(refresh, 71, 30, slow, 40, deep), deep);
        assert_eq!(idle_wait(refresh, 500, 30, slow, 40, Duration::ZERO), slow, "0: off");
    }

    #[test]
    fn a_skipped_frame_sleeps_until_the_next_refresh_or_chromium() {
        let t = Instant::now();
        let refresh = Duration::from_millis(4);
        let plan = wake_plan(t, Some(t + refresh), Some(t + Duration::from_millis(30)));
        assert_eq!(plan, WakePlan { redraw: false, until: Some(t + refresh) });
        // Chromium wants to run sooner: it wakes the loop first.
        let plan = wake_plan(t, Some(t + refresh), Some(t + Duration::from_millis(1)));
        assert_eq!(plan.until, Some(t + Duration::from_millis(1)));
        assert!(!plan.redraw);
    }

    #[test]
    fn a_due_or_cleared_redraw_asks_for_a_frame() {
        let t = Instant::now();
        let engine = Some(t + Duration::from_millis(30));
        // Its time has come: re-armed, never left waiting.
        assert_eq!(wake_plan(t, Some(t), engine), WakePlan { redraw: true, until: engine });
        assert!(wake_plan(t + Duration::from_millis(5), Some(t), engine).redraw);
        // Input, a page frame or a page event cleared it.
        assert_eq!(wake_plan(t, None, engine), WakePlan { redraw: true, until: engine });
        assert_eq!(wake_plan(t, None, None), WakePlan { redraw: true, until: None });
    }

    #[test]
    fn several_windows_pace_their_own_frames() {
        let t = Instant::now();
        let refresh = Duration::from_millis(16);
        // One window: Fifo's wait paces it as always.
        assert_eq!(shared_loop_due(Some(t), refresh, 0.9, false, false), None);
        // Several: the next frame is due most of a refresh after the last one began.
        assert_eq!(shared_loop_due(Some(t), refresh, 0.9, true, false), Some(t + refresh.mul_f32(0.9)));
        // Wayland's frame callbacks pace it already; nothing presented yet; off.
        assert_eq!(shared_loop_due(Some(t), refresh, 0.9, true, true), None);
        assert_eq!(shared_loop_due(None, refresh, 0.9, true, false), None);
        assert_eq!(shared_loop_due(Some(t), refresh, 0.0, true, false), None);
        // A window on a faster monitor is due sooner.
        let fast = Duration::from_millis(7);
        assert!(
            shared_loop_due(Some(t), fast, 0.9, true, false)
                < shared_loop_due(Some(t), refresh, 0.9, true, false)
        );
    }

    #[test]
    fn the_configured_rate_wins() {
        assert_eq!(page_frame_rate(30, 120, Some(240_000)), 30);
        assert_eq!(page_frame_rate(240, 120, Some(60_000)), 240);
    }

    #[test]
    fn the_display_rate_is_capped() {
        assert_eq!(page_frame_rate(0, 120, Some(240_000)), 120);
        assert_eq!(page_frame_rate(0, 120, Some(143_998)), 120);
        assert_eq!(page_frame_rate(0, 120, Some(59_940)), 60);
        assert_eq!(page_frame_rate(0, 0, Some(239_960)), 240, "0: no cap");
    }

    #[test]
    fn an_unknown_monitor_uses_the_fallback() {
        assert_eq!(page_frame_rate(0, 120, None), FALLBACK_HZ);
        assert_eq!(page_frame_rate(0, 120, Some(0)), FALLBACK_HZ);
        assert_eq!(display_interval(None), Duration::from_secs_f64(1.0 / 60.0));
        assert_eq!(display_interval(Some(240_000)), Duration::from_secs_f64(1.0 / 240.0));
    }

    #[test]
    fn a_monitor_known_later_is_noticed_once() {
        let t = Instant::now();
        let mut watch = RefreshWatch::default();
        assert!(watch.due(t));
        // Start: the window isn't shown yet, so its monitor is unknown.
        watch.applied(None, t);
        assert!(!watch.due(t + Duration::from_millis(500)));
        let later = t + CHECK_INTERVAL;
        assert!(watch.due(later));
        assert!(!watch.changed(None, later), "still unknown");
        // It was shown on a 240 Hz monitor.
        let shown = later + CHECK_INTERVAL;
        assert!(watch.changed(Some(240_000), shown));
        watch.applied(Some(240_000), shown);
        assert!(!watch.changed(Some(240_000), shown + CHECK_INTERVAL));
        // Between two outputs for a moment: nothing changes.
        assert!(!watch.changed(None, shown + CHECK_INTERVAL * 2));
        // Moved to the 60 Hz one.
        assert!(watch.changed(Some(60_000), shown + CHECK_INTERVAL * 3));
    }
}

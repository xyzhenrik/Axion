//! `AXION_TRACE_NEWWINDOW=1`: timing of "Open Tab in New Window", from the click in the source
//! window to the first frame the new window presents with the tab's page.
//!
//! Each stage is one log line `newwindow-trace pid=… stage=… t_ms=…`, where `t_ms` counts from
//! the click (`CLOCK_REALTIME`, so the source and the new window's process share a timebase:
//! the source passes the click time to the window it starts in `AXION_TRACE_T0`, nanoseconds).
//! A process started without a click (a first window) counts from its own `main`.
//! Off (the default) every call is a cheap check of a cached flag.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

/// Turns the trace on.
const ENV: &str = "AXION_TRACE_NEWWINDOW";
/// The click time a new window's process counts from (`CLOCK_REALTIME` ns).
pub const T0_ENV: &str = "AXION_TRACE_T0";
/// Test aid: the process clicks "Open Tab in New Window" for its shown tab this many
/// milliseconds after its start (from the pump, so it works with a minimized window too).
const CLICK_ENV: &str = "AXION_TRACE_NEWWINDOW_CLICK_MS";

static T0: AtomicU64 = AtomicU64::new(0);
static ONCE: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);

pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os(ENV).is_some_and(|v| v != "0"))
}

/// Now on the shared clock (ns since the epoch).
pub fn now_ns() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX))
}

/// At `main`'s first line (`entered`): a new window counts from the click its source passed
/// on, any other process from its own start.
pub fn init(entered: u64) {
    if !enabled() {
        return;
    }
    let t0 = std::env::var(T0_ENV).ok().and_then(|v| v.parse().ok()).unwrap_or(entered);
    T0.store(t0, Ordering::Relaxed);
}

fn click_slot() -> &'static Mutex<Option<std::time::Instant>> {
    static AT: OnceLock<Mutex<Option<std::time::Instant>>> = OnceLock::new();
    AT.get_or_init(|| {
        let at = enabled()
            .then(|| std::env::var(CLICK_ENV).ok()?.parse::<u64>().ok())
            .flatten()
            .filter(|_| std::env::var_os(T0_ENV).is_none())
            .map(|ms| std::time::Instant::now() + std::time::Duration::from_millis(ms));
        Mutex::new(at)
    })
}

/// When the test click is due (see `CLICK_ENV`), for the loop's wakeup.
pub fn click_at() -> Option<std::time::Instant> {
    if !enabled() {
        return None;
    }
    click_slot().lock().ok().and_then(|at| *at)
}

/// True once, when the test click is due.
pub fn click_due() -> bool {
    if !enabled() {
        return false;
    }
    click_slot().lock().is_ok_and(|mut at| at.take_if(|t| std::time::Instant::now() >= *t).is_some())
}

/// The click: later stages of this process, and the window it starts, count from here.
pub fn click() {
    if enabled() {
        T0.store(now_ns(), Ordering::Relaxed);
        if let Ok(mut once) = ONCE.lock() {
            *once = None;
        }
    }
}

/// The click time to pass to a window process started now (`None` while the trace is off).
pub fn child_t0() -> Option<String> {
    enabled().then(|| T0.load(Ordering::Relaxed).to_string())
}

/// Logs `stage` at the time `at_ns` (taken earlier, e.g. before logging was set up).
pub fn mark_at(stage: &str, at_ns: u64) {
    if !enabled() {
        return;
    }
    let t0 = T0.load(Ordering::Relaxed);
    let ms = (at_ns as f64 - t0 as f64) / 1e6;
    tracing::info!("newwindow-trace pid={} stage={stage} t_ms={ms:.1}", std::process::id());
}

/// Logs `stage` now.
pub fn mark(stage: &str) {
    if enabled() {
        mark_at(stage, now_ns());
    }
}

/// Logs `stage` now, the first time only (per click).
pub fn mark_once(stage: &'static str) {
    if !enabled() {
        return;
    }
    let first = ONCE.lock().is_ok_and(|mut once| once.get_or_insert_with(HashSet::new).insert(stage));
    if first {
        mark(stage);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_moves_forward() {
        let a = now_ns();
        let b = now_ns();
        assert!(a > 0 && b >= a);
    }
}

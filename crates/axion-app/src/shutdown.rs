//! Bounded shutdown: quitting must never leave a window-less process hanging around.
//!
//! Everything of Axion's own (settings, session, window state, shields, downloads) is written
//! first, in `Browser::quit`, which then calls [`Guard::flushed`]. Shutting Chromium down
//! can take long (or hang: a renderer that does not answer, a GPU process stuck in a driver
//! call), so a watchdog thread, armed before the browser quits, ends the process
//! `window.shutdown_timeout_ms` after the close request, but never before the flush is done,
//! unless the flush itself hangs: then at the latest [`HARD_LIMIT`] after the request.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use crate::accounts::Relaunch;

static CLOSE_REQUESTED: OnceLock<Instant> = OnceLock::new();
/// The longest a quit may take even when writing Axion's own data hangs: past it the process
/// ends anyway. A process that never ends keeps the profile, and every later start fails.
const HARD_LIMIT: Duration = Duration::from_secs(20);

/// The close request came (window close button, quit action, last window closed): the clock of
/// every stage mark starts here. Only the first call counts.
pub fn requested() {
    if CLOSE_REQUESTED.set(Instant::now()).is_ok() {
        tracing::info!("shutdown: close requested");
    }
}

/// Time since the close request (zero before one).
pub fn since_request() -> Duration {
    CLOSE_REQUESTED.get().map_or(Duration::ZERO, Instant::elapsed)
}

/// Logs the end of a shutdown `stage`, with the time since the close request.
pub fn mark(stage: &str) {
    tracing::info!(at_ms = since_request().as_millis() as u64, "shutdown: {stage}");
}

/// Shared between the watchdog and the browser being dropped.
#[derive(Clone, Default)]
pub struct Guard {
    flushed: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
}

impl Guard {
    /// Our own data is on disk: the watchdog may end the process now.
    pub fn flushed(&self) {
        self.flushed.store(true, Ordering::SeqCst);
    }

    /// Shutdown finished by itself: the watchdog stands down.
    pub fn finished(&self) {
        self.done.store(true, Ordering::SeqCst);
    }
}

/// When the watchdog ends the process even before Axion's own data is written: never before the
/// configured limit, at least [`HARD_LIMIT`] after the close request.
fn hard_limit(limit: Duration) -> Duration {
    limit.max(HARD_LIMIT)
}

/// Starts the watchdog. `limit` (counted from the close request) zero: never force the exit. A pending `relaunch` is started
/// by the watchdog if the exit is forced, so switching accounts still works.
pub fn arm(limit: Duration, relaunch: Option<Relaunch>) -> Guard {
    let guard = Guard::default();
    if limit.is_zero() {
        return guard;
    }
    let (flushed, done) = (Arc::clone(&guard.flushed), Arc::clone(&guard.done));
    let started = CLOSE_REQUESTED.get().copied().unwrap_or_else(Instant::now);
    let spawned = std::thread::Builder::new().name("axion-shutdown-watch".into()).spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(5));
            if done.load(Ordering::SeqCst) {
                return;
            }
            let flushed = flushed.load(Ordering::SeqCst);
            if started.elapsed() >= limit && flushed {
                break;
            }
            if started.elapsed() >= hard_limit(limit) {
                tracing::error!(
                    waited_ms = started.elapsed().as_millis() as u64,
                    flushed,
                    "shutdown hangs; ending the process (data not yet written may be lost)"
                );
                break;
            }
        }
        tracing::warn!(
            waited_ms = started.elapsed().as_millis() as u64,
            "shutdown took longer than the limit (window.shutdown_timeout_ms); ending the process"
        );
        if let Some(relaunch) = relaunch
            && let Err(e) = relaunch.spawn()
        {
            tracing::error!("restarting Axion failed: {e:#}");
        }
        // Chromium's helper processes end by themselves once the browser process is gone. No
        // exit handlers: the main thread may be inside Chromium's shutdown.
        // A deliberate end, not a crash.
        crate::logging::clean_exit();
        axion_engine::cef::exit_now(0);
    });
    if let Err(e) = spawned {
        tracing::warn!("shutdown watchdog unavailable: {e}");
    }
    guard
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hanging_flush_still_ends_the_process() {
        assert_eq!(hard_limit(Duration::from_millis(330)), HARD_LIMIT);
        assert_eq!(hard_limit(Duration::from_secs(60)), Duration::from_secs(60), "a longer limit is kept");
    }
}

//! The session write guard: the account's saved session (tabs, groups, fold flags) is only
//! ever written once it was READ successfully in this process, so a read that failed (a busy
//! or locked database, a damaged row, another schema) can never be followed by a write of the
//! new, smaller state over what is stored.
//!
//! This file is the pure part: the state machine, the retrying read and the backoff. The
//! browser (`Browser::restore_session`, `session_tick`, `save_session_if_due`) wires it up.

use std::time::Duration;

use axion_i18n::tr;
use axion_store::{SessionState, Store};

/// What the process knows about the stored session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionGuard {
    /// Not read yet (the start has not got to it): nothing may be written.
    Unread,
    /// Read, and it held a session (its tabs and groups are restored).
    Restored,
    /// Read fine, and there was nothing (a fresh profile).
    Empty,
    /// Every read so far failed (`attempts` of them, the start's retries counted singly):
    /// nothing may be written, and the reads go on in the background.
    ReadFailed { attempts: u32 },
}

impl SessionGuard {
    /// Whether the session may be written.
    pub fn may_save(self) -> bool {
        matches!(self, Self::Restored | Self::Empty)
    }

    /// Whether reading is still to be (re)tried.
    pub fn needs_read(self) -> bool {
        !self.may_save()
    }

    /// A read worked. `empty`: it found no tabs and no groups.
    pub fn read_ok(&mut self, empty: bool) {
        *self = if empty { Self::Empty } else { Self::Restored };
    }

    /// `attempts` more reads failed. Once the session was read, a failing later read
    /// (nobody makes one) changes nothing.
    pub fn read_failed(&mut self, attempts: u32) {
        *self = match *self {
            Self::Unread => Self::ReadFailed { attempts },
            Self::ReadFailed { attempts: before } => {
                Self::ReadFailed { attempts: before.saturating_add(attempts) }
            }
            ok => ok,
        };
    }

    pub fn failed_attempts(self) -> u32 {
        match self {
            Self::ReadFailed { attempts } => attempts,
            _ => 0,
        }
    }

    /// The line the Task Manager and about:diagnostics show; `None` when nothing is wrong.
    pub fn status_line(self) -> Option<String> {
        match self {
            Self::Restored | Self::Empty => None,
            Self::Unread | Self::ReadFailed { .. } => {
                Some(tr("Session: not restored yet (database busy), saving paused").to_owned())
            }
        }
    }
}

/// The result of reading the stored session.
#[derive(Debug)]
pub enum SessionRead {
    /// Read fine (possibly empty: see [`SessionState::is_empty`]).
    Ok(SessionState),
    /// Every attempt failed; `attempts` of them were made; `error` is the last one's text.
    Failed { attempts: u32, error: String },
}

/// Reads the session, trying again up to `retries` times (`1 + retries` attempts) with `pause`
/// before the first retry and double that before each next one. `sleep` is injectable for tests.
pub fn read_with_retries(
    mut read: impl FnMut() -> Result<SessionState, axion_store::StoreError>,
    retries: u32,
    pause: Duration,
    mut sleep: impl FnMut(Duration),
) -> SessionRead {
    let mut wait = pause;
    let mut attempts = 0;
    loop {
        attempts += 1;
        match read() {
            Ok(state) => return SessionRead::Ok(state),
            Err(e) => {
                // The error text names the database, never an address.
                tracing::warn!(attempt = attempts, "reading the saved session failed: {e}");
                if attempts > retries {
                    return SessionRead::Failed { attempts, error: e.to_string() };
                }
                sleep(wait);
                wait = wait.saturating_mul(2);
            }
        }
    }
}

/// [`read_with_retries`] on a store, sleeping for real.
pub fn read_session(store: &Store, meta_keys: &[&str], retries: u32, pause: Duration) -> SessionRead {
    read_with_retries(|| store.read_session_state(meta_keys), retries, pause, std::thread::sleep)
}

/// The wait before background attempt number `attempts` (0-based): `base` doubling, up to `max`.
pub fn retry_delay(attempts: u32, base: Duration, max: Duration) -> Duration {
    base.saturating_mul(1u32.checked_shl(attempts.min(20)).unwrap_or(u32::MAX)).min(max)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axion_store::{SessionTab, StoreError};

    #[test]
    fn only_a_successful_read_lifts_the_guard() {
        let mut g = SessionGuard::Unread;
        assert!(!g.may_save() && g.needs_read());
        g.read_failed(5);
        assert_eq!(g, SessionGuard::ReadFailed { attempts: 5 });
        assert!(!g.may_save());
        g.read_failed(1);
        assert_eq!(g.failed_attempts(), 6);
        assert!(g.status_line().is_some());
        g.read_ok(false);
        assert_eq!(g, SessionGuard::Restored);
        assert!(g.may_save() && !g.needs_read());
        assert_eq!(g.status_line(), None);
        // A read that was fine stays fine.
        g.read_failed(1);
        assert_eq!(g, SessionGuard::Restored);
    }

    #[test]
    fn a_fresh_profile_is_a_successful_empty_read() {
        let mut g = SessionGuard::Unread;
        g.read_ok(true);
        assert_eq!(g, SessionGuard::Empty);
        assert!(g.may_save());
    }

    fn busy() -> StoreError {
        StoreError::Sql(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_BUSY),
            None,
        ))
    }

    #[test]
    fn the_read_retries_with_a_doubling_pause_and_then_reports_failure() {
        let mut calls = 0;
        let mut pauses = Vec::new();
        let r = read_with_retries(
            || {
                calls += 1;
                Err(busy())
            },
            3,
            Duration::from_millis(150),
            |d| pauses.push(d.as_millis()),
        );
        assert!(matches!(r, SessionRead::Failed { attempts: 4, .. }));
        assert_eq!(calls, 4);
        assert_eq!(pauses, [150, 300, 600]);
    }

    #[test]
    fn a_retry_that_works_gives_the_session() {
        let mut calls = 0;
        let r = read_with_retries(
            || {
                calls += 1;
                if calls < 3 {
                    Err(busy())
                } else {
                    Ok(SessionState {
                        tabs: vec![SessionTab {
                            url: "https://a.example/".into(),
                            title: String::new(),
                            last_viewed: 0,
                            group: None,
                            pinned: false,
                            set_active: true,
                            history: None,
                        }],
                        ..SessionState::default()
                    })
                }
            },
            4,
            Duration::ZERO,
            |_| {},
        );
        let SessionRead::Ok(state) = r else { panic!("the third attempt works") };
        assert_eq!(state.tabs.len(), 1);
        assert_eq!(calls, 3);
    }

    #[test]
    fn the_background_delay_doubles_up_to_the_cap() {
        let d = |n| retry_delay(n, Duration::from_millis(150), Duration::from_secs(30)).as_millis();
        assert_eq!([d(0), d(1), d(2), d(3)], [150, 300, 600, 1200]);
        assert_eq!(d(8), 30_000);
        assert_eq!(d(500), 30_000);
    }

    /// The browser-level path on a real locked file: the read reports Failed (so the guard
    /// stays on and `may_save` is false), and when the lock goes the same call reads it all.
    #[test]
    fn a_busy_database_gives_failed_and_later_ok() {
        let dir = std::env::temp_dir().join(format!("axion-guard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("axion.sqlite");
        {
            let s = Store::open(&path).unwrap();
            let tab = SessionTab {
                url: "https://a.example/".into(),
                title: "A".into(),
                last_viewed: 1,
                group: None,
                pinned: false,
                set_active: true,
                history: None,
            };
            s.save_session_state(&[tab], 0, &[], &[("k", Some("1"))]).unwrap();
        }
        let blocker = rusqlite::Connection::open(&path).unwrap();
        blocker
            .execute_batch(
                "PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE; SELECT COUNT(*) FROM session_tabs;",
            )
            .unwrap();
        let mut guard = SessionGuard::Unread;
        let attempt = |guard: &mut SessionGuard| {
            let store = Store::open_with_busy_timeout(&path, Duration::from_millis(10))?;
            Ok::<_, StoreError>(match read_session(&store, &["k"], 1, Duration::from_millis(1)) {
                SessionRead::Ok(s) => {
                    guard.read_ok(s.is_empty());
                    Some(s)
                }
                SessionRead::Failed { attempts, .. } => {
                    guard.read_failed(attempts);
                    None
                }
            })
        };
        match attempt(&mut guard) {
            Ok(Some(_)) => panic!("the locked database must not read"),
            Ok(None) => {}
            Err(_) => guard.read_failed(1), // opening failed already
        }
        assert!(!guard.may_save(), "{guard:?}");
        blocker.execute_batch("ROLLBACK; PRAGMA locking_mode = NORMAL;").unwrap();
        drop(blocker);
        let state = attempt(&mut guard).unwrap().unwrap();
        assert!(guard.may_save());
        assert_eq!(state.tabs.len(), 1);
        assert_eq!(state.meta, [Some("1".to_owned())]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

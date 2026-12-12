//! The window's side of sharing logins with the account's other windows (`crate::cookie_sync`).

use std::time::{Duration, Instant};

use axion_engine::{CookieData, Engine as _};

use super::Browser;
use crate::cookie_sync::{CookieSync, Outgoing, Sender};

/// The sync and the thread that sends its batches.
pub(super) struct WindowSync {
    sync: CookieSync,
    sender: Sender,
}

impl WindowSync {
    /// The first window is the hub, a further one (`--new-window`) a member. `None` for a
    /// private window (it never shares), or without a socket to receive batches on.
    pub(super) fn new(member: bool, private_window: bool, listening: bool, interval_ms: u32) -> Option<Self> {
        if private_window || !listening {
            return None;
        }
        let pid = std::process::id();
        let interval = interval(interval_ms);
        let sync = if member { CookieSync::member(pid, interval) } else { CookieSync::hub(pid, interval) };
        Some(Self { sync, sender: Sender::start()? })
    }
}

fn interval(ms: u32) -> Duration {
    Duration::from_millis(u64::from(ms.max(100)))
}

impl Browser {
    /// Takes the batches other windows sent, reads the store when due and sends what changed.
    /// Called every pump.
    pub(super) fn pump_window_sync(&mut self) {
        if !self.config.general.window_cookie_sync {
            return;
        }
        let Some(ws) = &mut self.window_sync else { return };
        ws.sync.set_interval(interval(self.config.general.window_cookie_sync_ms));
        let arrived = self.launches.as_ref().map(crate::instance::Inbox::drain_sync).unwrap_or_default();
        let mut out = Vec::new();
        for text in arrived {
            let (apply, pass_on) = ws.sync.receive(&text);
            // Batch by batch, in order: a later batch may set what an earlier one removed.
            if !apply.is_empty() {
                tracing::debug!(
                    set = apply.set.len(),
                    removed = apply.remove.len(),
                    "cookies from another window"
                );
                self.engine.remove_cookies(false, &apply.remove);
                self.engine.set_cookies(false, &apply.set);
            }
            out.extend(pass_on);
        }
        let (read, hello) = ws.sync.poll(Instant::now(), crate::instance::pid_alive);
        out.extend(hello);
        if read {
            self.engine.request_profile_cookies();
        }
        self.send_window_sync(out);
    }

    /// The engine read the account's cookies (asked for by `pump_window_sync`).
    pub(super) fn window_sync_read(&mut self, cookies: Vec<CookieData>) {
        let Some(ws) = &mut self.window_sync else { return };
        let out = ws.sync.read(cookies);
        self.send_window_sync(out);
    }

    fn send_window_sync(&self, out: Vec<Outgoing>) {
        let Some(ws) = &self.window_sync else { return };
        for batch in out {
            let (socket, text) = match batch {
                Outgoing::Hub(text) => (crate::instance::socket_path(&self.profile_dir), text),
                Outgoing::Member(pid, text) => (crate::instance::window_socket(&self.profile_dir, pid), text),
            };
            match socket {
                Ok(socket) => ws.sender.send(socket, text),
                Err(e) => tracing::debug!("no socket for a cookie batch: {e}"),
            }
        }
    }
}

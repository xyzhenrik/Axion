//! The window's side of sharing logins with the account's other windows (`crate::cookie_sync`).

use std::time::{Duration, Instant};

use axion_engine::{CookieData, Engine as _};
use axion_tabs::Lifecycle;

use super::Browser;
use crate::cookie_sync::{CookieSync, Outgoing, Sender};
use crate::tabs::Tab;

/// Whether a page at `url` can depend on logins (cookies): web pages, not Axion's own.
pub(super) fn needs_cookies(url: &str) -> bool {
    let lower = url.trim_start().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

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
        self.release_load_hold();
        if !self.config.general.window_cookie_sync || !self.drives_process() {
            return;
        }
        let Some(ws) = self.window_sync.clone() else { return };
        let mut ws = ws.borrow_mut();
        ws.sync.set_interval(interval(self.config.general.window_cookie_sync_ms));
        let arrived =
            self.launches.borrow().as_ref().map(crate::instance::Inbox::drain_sync).unwrap_or_default();
        let mut out = Vec::new();
        for text in arrived {
            let (apply, pass_on) = ws.sync.receive(&text);
            // Batch by batch, in order: a later batch may set what an earlier one removed.
            if !apply.is_empty() {
                // Counts only (never names or values): a removal here logs a user out.
                tracing::info!(
                    set = apply.set.len(),
                    removed = apply.remove.len(),
                    "cookies from another window applied"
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
        drop(ws);
        self.send_window_sync(out);
    }

    /// Opens a tab of an extra window's first pages unloaded: it loads once the window has the
    /// account's cookies (`release_load_hold`), so it does not show the site logged out.
    pub(super) fn open_held_tab(&mut self, url: &str, activate: bool) {
        let mapped = self.mapped_chrome_url(url);
        let url = mapped.as_deref().unwrap_or(url);
        let view = self.engine.create_discarded_view(url, self.view_size(), false);
        let previous = self.tabs.active().map(|t| t.view);
        let mut tab = Tab::new(view, url);
        tab.lifecycle = Lifecycle::Discarded;
        tab.loading = false;
        self.tabs.insert(tab, activate);
        if activate {
            self.on_active_changed(previous);
        }
        self.tabs_changed = true;
    }

    /// Loads the shown page once the cookies are here (or the wait is over).
    fn release_load_hold(&mut self) {
        let Some(deadline) = self.load_hold else { return };
        let settled = self.window_sync.as_ref().is_some_and(|ws| ws.borrow().sync.settled());
        let now = Instant::now();
        if !settled && now < deadline && self.config.general.window_cookie_sync {
            return;
        }
        self.load_hold = None;
        tracing::info!(settled, "extra window: loading its pages");
        let Some(view) = self.tabs.active().map(|t| t.view) else { return };
        self.wake(view);
        self.engine.set_hidden(view, false);
        self.engine.resize(view, self.view_size());
        self.engine.set_focus(view, true);
        self.tabs_changed = true;
    }

    /// The engine read the account's cookies (asked for by `pump_window_sync`).
    pub(super) fn window_sync_read(&mut self, cookies: Vec<CookieData>) {
        let Some(ws) = &self.window_sync else { return };
        let out = ws.borrow_mut().sync.read(cookies);
        self.send_window_sync(out);
    }

    fn send_window_sync(&self, out: Vec<Outgoing>) {
        let Some(ws) = &self.window_sync else { return };
        let ws = ws.borrow();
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

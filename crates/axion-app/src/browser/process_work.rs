//! The process's own work: what runs once per process, not once per window, and who runs it.
//!
//! Until the `App` loop holds the process and its windows (step 4 of
//! docs/macos/multi-window-plan.md), the process's work runs from the loop of one window, the
//! **driver**: the first window opened on the process ([`Process::claim_driver`]). Every piece
//! of it asks [`Browser::drives_process`], so a second window never repeats it; step 4 moves
//! the calls into the `App` loop and drops the question. The work, in the order it runs in a
//! loop iteration (`Browser::pump` / `pump_engine`), with where it is today:
//!
//! - the single-instance inbox: launches of Axion on this profile (`open_forwarded_launches`);
//! - the settings: unsaved process changes are written when due and the file watcher is read
//!   (`reload_config_if_changed` -> [`Browser::process_config_work`]); each window then applies
//!   what changed itself (`apply_config_changes`);
//! - the tab lifecycle planner over the memory budget (`apply_lifecycle`; one planner over all
//!   windows' tabs in step 6);
//! - the session: the late session read and the debounced save (`session_tick`,
//!   `save_session_if_due`), MPRIS commands (`handle_mpris`) and the failed-downloads notice
//!   (`handle_download_notice`) -> [`Browser::process_work`];
//! - the engine: the driver drains it for every window (`WindowEngine::pump`), and hands the
//!   engine the preferences, the sites' choices and the remembered permissions; the network
//!   route's events, the vault's clipboard timer and the cookie sync of window processes.
//!
//! The process's services whose answers belong to what the user does (Settings' import,
//! export, sync, updates, downloads' and extensions' events, passkeys) are polled by one window
//! too, the one the user used last ([`Browser::polls_services`]).
//!
//! Once per process at the start: the old background image's move into the backgrounds (it
//! makes the settings dirty in the hub: `Process::start`), the session restore
//! (`Browser::open`, the driver only). At the quit: `flush_for_exit` writes the session, the
//! settings (the window's and the hub's), the Shields counter and the downloads' quit work
//! (`Downloads::on_quit`); step 6 splits it into a window part and a process part when the
//! last window closes.

use std::time::Duration;

use super::Browser;
use super::process::Process;
use super::shared::WindowId;

impl Process {
    /// Makes `window` the driver of the process's work if there is none yet. Returns whether
    /// it is the driver.
    pub(super) fn claim_driver(&self, window: WindowId) -> bool {
        match self.views.driver() {
            Some(driver) => driver == window,
            None => {
                self.views.set_driver(Some(window));
                true
            }
        }
    }
}

impl Browser {
    /// Whether this window runs the process's work (see the module docs).
    pub(super) fn drives_process(&self) -> bool {
        self.process.views.driver() == Some(self.window_id())
    }

    /// Whether this window polls the process's services whose answers belong to what the user
    /// does: downloads' and extensions' events, the importer, export, folder sync, the
    /// updater, the default-browser check, passkeys. One window polls them in each loop
    /// iteration (two would take each other's answers): the one the user used last, else the
    /// driver. Changes of the settings it makes reach the other windows through the hub.
    pub(super) fn polls_services(&self) -> bool {
        self.process.views.services_window() == Some(self.window_id())
    }

    /// The settings' process work: the hub writes its own unsaved changes when due and reads
    /// the file watcher (a hand edit of `config.toml`, an old `keymap.toml`).
    pub(super) fn process_config_work(&mut self, save_delay: Duration) {
        if !self.drives_process() {
            return;
        }
        let hub = &self.process.config_hub;
        hub.save_if_due(save_delay);
        hub.poll(self.config_dirty_since.is_some());
    }

    /// The process's work at the end of a loop iteration's engine pump (see the module docs).
    pub(super) fn process_work(&mut self) {
        // Every window: its part of the session and what it plays go to the process.
        self.sync_mpris();
        if !self.drives_process() {
            self.publish_session_if_due(false);
            return;
        }
        self.session_tick();
        self.save_session_if_due(false);
        self.handle_download_notice();
    }
}

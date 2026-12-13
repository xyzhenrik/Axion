//! Clearing browsing data and site data (Settings, the History sheet): at once and quietly.

use super::*;

/// Data to clear.
pub(super) enum ClearJob {
    /// "Clear Browsing Data" with the choices and the time of the click.
    Browsing { config: Box<Config>, now: i64 },
    /// Cookies and site data of these listed sites, or (`all`) of every site.
    Sites { hosts: Vec<String>, all: bool },
}

impl Browser {
    /// Clears `job` at once and quietly (no notification: the user just asked for it).
    pub(super) fn clear_data(&mut self, job: ClearJob) {
        self.run_clear(job);
    }

    fn run_clear(&mut self, job: ClearJob) {
        match job {
            ClearJob::Browsing { config, now } => {
                downloads::clear_browsing_data(&config, self.store.as_ref(), &mut self.engine, now);
                if self.settings.is_open() {
                    self.settings_outcome(Outcome::DataPage);
                }
            }
            ClearJob::Sites { hosts, all } => {
                // The list follows at once; the engine's answer (it reads the store after the
                // deletion) replaces it.
                self.settings.forget_site_data(&hosts, all);
                self.engine.clear_data(&axion_engine::ClearData {
                    cache: false,
                    all_site_data: all,
                    sites: hosts,
                });
            }
        }
    }
}

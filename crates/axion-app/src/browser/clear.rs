//! Clearing browsing data and site data (Settings, the History sheet): at once and quietly.

use super::*;

/// Data to clear.
pub(super) enum ClearJob {
    /// "Clear Browsing Data" with the choices and the time of the click.
    Browsing { config: Box<Config>, now: i64 },
    /// Cookies and site data of these sites (none: of all).
    Sites(Vec<String>),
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
            ClearJob::Sites(sites) => {
                let all = sites.is_empty();
                self.engine.clear_data(&axion_engine::ClearData { cache: false, all_site_data: all, sites });
                self.engine.request_site_data();
            }
        }
    }
}

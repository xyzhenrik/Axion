//! The browser's side of "Axion is the default browser": asking the desktop (off the main
//! thread), the Settings row and the first-run offer.

use std::sync::Arc;

use super::*;
use crate::default_browser::{Done, Service, State, SystemRunner};
use crate::desktop_integration::Target;
use crate::settings::DefaultBrowserView;

pub(super) struct DefaultBrowser {
    service: Service,
    state: Option<State>,
    error: Option<String>,
}

impl DefaultBrowser {
    pub(super) fn new() -> Self {
        let target = Target::current();
        Self { service: Service::new(Arc::new(SystemRunner), target), state: None, error: None }
    }
}

impl Browser {
    /// Asks the desktop who the default browser is (the answer arrives through `pump`).
    pub(super) fn start_default_browser_check(&mut self) {
        if cfg!(target_os = "linux") {
            self.default_browser.borrow_mut().service.refresh();
        }
    }

    /// What the General page and the first-run step show.
    pub(super) fn default_browser_view(&self) -> DefaultBrowserView {
        DefaultBrowserView {
            state: self.default_browser.borrow().state.clone(),
            busy: self.default_browser.borrow().service.is_busy(),
            error: self.default_browser.borrow().error.clone(),
        }
    }

    /// Makes Axion the default browser (Settings, the first-run step).
    pub(super) fn make_default_browser(&mut self) {
        let mut default_browser = self.default_browser.borrow_mut();
        default_browser.error = None;
        default_browser.service.make_default();
        drop(default_browser);
        self.sync_default_browser_views();
    }

    /// Takes the answers of finished jobs.
    pub(super) fn poll_default_browser(&mut self) {
        if !self.polls_services() {
            return;
        }
        loop {
            let Some(done) = self.default_browser.borrow_mut().service.poll() else { break };
            let mut default_browser = self.default_browser.borrow_mut();
            match done {
                Done::State(state) => default_browser.state = Some(state),
                Done::Made(Ok(state)) => {
                    default_browser.state = Some(state);
                    default_browser.error = None;
                }
                Done::Made(Err(reason)) => {
                    tracing::warn!(%reason, "could not make Axion the default browser");
                    default_browser.error = Some(reason);
                    // Ask again: the desktop may have changed it after all.
                    default_browser.service.refresh();
                }
            }
            drop(default_browser);
            self.sync_default_browser_views();
        }
    }

    /// Passes the state on to the open Settings page.
    fn sync_default_browser_views(&mut self) {
        let view = self.default_browser_view();
        self.settings.set_default_browser(view);
        if self.settings.is_open() && self.settings.pane() == crate::settings::PaneId::General {
            self.settings.invalidate();
        }
    }
}

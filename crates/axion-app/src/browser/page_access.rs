//! The window's side of page accessibility (`crate::page_access`): which tab's page is
//! computed, the DevTools answers it waits for, and its scroll reads.

use std::time::{Duration, Instant};

use axion_engine::{Engine, ViewId};

use super::Browser;
use crate::page_access::PageAccess;

impl Browser {
    /// The page the window's screen reader reads: the visible tab's, while a reader listens (or
    /// the tree is dumped) and `preferences.accessibility.page_content` is on. Another tab's
    /// page stops computing its tree; with no reader none does.
    pub(super) fn page_access_follow(&mut self) {
        let a11y = &self.config.preferences.accessibility;
        let wanted = a11y.page_content && self.access.as_ref().is_some_and(|a| a.wanted());
        let target = wanted.then(|| self.display_view()).flatten();
        if self.page_access.as_ref().map(|p| p.view) != target {
            if let Some(old) = self.page_access.take()
                && old.enabled
            {
                self.engine.set_page_accessibility(old.view, false);
            }
            let every = Duration::from_millis(u64::from(a11y.page_update_ms));
            self.page_access = target.map(|view| PageAccess::new(view, a11y.page_max_nodes, every));
        }
        let interval = Duration::from_millis(u64::from(a11y.page_scroll_poll_ms));
        let Some(page) = self.page_access.as_mut() else { return };
        let view = page.view;
        if page.enabled && self.engine.is_discarded(view) {
            // A discarded page comes back as a new one: its tree is asked for again then.
            *page = PageAccess::new(
                view,
                a11y.page_max_nodes,
                Duration::from_millis(u64::from(a11y.page_update_ms)),
            );
        }
        if !page.enabled {
            // The page is made after its view: until then this asks again each frame.
            page.enabled = self.engine.set_page_accessibility(view, true);
        }
        let serial = self.engine.frame(view).map(|f| f.serial);
        let engine = &mut self.engine;
        page.poll(&mut |m: &str, p: &str| engine.devtools_call(view, m, p), Instant::now(), interval, serial);
    }

    /// A DevTools answer for the page's accessibility (its actions and scroll reads); returns
    /// whether it was one.
    pub(super) fn page_access_devtools_result(
        &mut self,
        view: ViewId,
        id: u32,
        ok: bool,
        result: &str,
    ) -> bool {
        let Some(page) = self.page_access.as_mut().filter(|p| p.view == view) else { return false };
        let engine = &mut self.engine;
        page.devtools_result(&mut |m: &str, p: &str| engine.devtools_call(view, m, p), id, ok, result)
    }

    /// When the page's scroll position is to be read again without a frame.
    pub(super) fn page_access_wake_at(&self) -> Option<Instant> {
        let interval =
            Duration::from_millis(u64::from(self.config.preferences.accessibility.page_scroll_poll_ms));
        self.page_access.as_ref().and_then(|p| p.wake_at(interval))
    }
}

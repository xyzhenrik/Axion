//! A view's back/forward list as Chromium holds it, and what a view keeps across an unload
//! (see [`crate::nav_history`] for why the list is partly held by Axion).

use std::cell::RefCell;
use std::rc::Rc;

use cef::*;

use crate::nav_history::{FormField, NavEntry, RestoredHistory};

/// Per view, shared with its handlers (main thread only).
#[derive(Default)]
pub(super) struct ViewRestore {
    /// The entries Chromium's list does not hold (empty unless the view was restored).
    pub list: RestoredHistory,
    /// A step of `list` committed: Chromium's list is cut to its current entry at the next pump.
    pub reset_due: bool,
    /// What the restored page gets once it has loaded.
    pub on_load: Option<PageExtras>,
    /// The zoom the restored page gets once it has committed.
    pub zoom_due: Option<f64>,
    /// The page's scroll position when it was last hidden.
    pub scroll: Option<(f64, f64)>,
    /// The page's changed form fields when it was last hidden (memory only).
    pub form: Option<Vec<FormField>>,
}

impl ViewRestore {
    /// A page of the main frame committed (CEF's `OnLoadStart`).
    pub fn committed(&mut self, transition: u32) {
        if self.list.committed(crate::nav_history::commit_kind(transition)) {
            self.reset_due = true;
        }
        // Reports of the page before are not this page's.
        self.scroll = None;
        self.form = None;
    }

    /// Chromium's back/forward flags for the browser: our list's entries count too, and while
    /// a cut is due Chromium's own list is about to hold only its current entry.
    pub fn flags(&self, can_go_back: bool, can_go_forward: bool) -> (bool, bool) {
        let (back, forward) = if self.reset_due { (false, false) } else { (can_go_back, can_go_forward) };
        (back || self.list.has_back(), forward || self.list.has_forward())
    }
}

/// What a restored page gets back once it has loaded.
#[derive(Clone, Debug, Default)]
pub(super) struct PageExtras {
    pub scroll: Option<(f64, f64)>,
    pub form: Option<Vec<FormField>>,
}

struct Visit {
    entries: RefCell<Vec<NavEntry>>,
    current: RefCell<Option<usize>>,
}

wrap_navigation_entry_visitor! {
    struct VisitorBuilder {
        visit: Rc<Visit>,
    }

    impl NavigationEntryVisitor {
        fn visit(
            &self,
            entry: Option<&mut NavigationEntry>,
            current: ::std::os::raw::c_int,
            _index: ::std::os::raw::c_int,
            _total: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            if let Some(entry) = entry.filter(|e| e.is_valid() != 0) {
                let url = CefString::from(&entry.display_url()).to_string();
                let title = CefString::from(&entry.title()).to_string();
                let mut entries = self.visit.entries.borrow_mut();
                if current != 0 {
                    *self.visit.current.borrow_mut() = Some(entries.len());
                }
                entries.push(NavEntry { url, title });
            }
            1
        }
    }
}

/// Chromium's back/forward list of the browser and its current index. CEF visits the list
/// at once when called on its UI thread (ours); `None` when it did not (no page yet).
pub(super) fn read(host: &BrowserHost) -> Option<(Vec<NavEntry>, usize)> {
    let visit = Rc::new(Visit { entries: RefCell::default(), current: RefCell::default() });
    host.navigation_entries(Some(&mut VisitorBuilder::new(visit.clone())), 0);
    let entries = std::mem::take(&mut *visit.entries.borrow_mut());
    let current = (*visit.current.borrow())?;
    (!entries.is_empty()).then_some((entries, current))
}

/// Cuts Chromium's list to its current entry.
pub(super) fn reset(host: &BrowserHost) {
    // Id 0: CEF assigns one; the result isn't needed.
    host.execute_dev_tools_method(0, Some(&"Page.resetNavigationHistory".into()), None);
}

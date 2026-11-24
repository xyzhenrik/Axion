//! A view's back/forward list (for handing a tab to another window).

use std::cell::RefCell;

use cef::*;

use super::client::ViewContext;
use crate::{EngineEvent, NavEntry};

#[derive(Clone)]
struct Job {
    ctx: ViewContext,
    browser_id: i32,
    entries: std::rc::Rc<RefCell<Vec<NavEntry>>>,
    current: std::rc::Rc<std::cell::Cell<usize>>,
}

wrap_navigation_entry_visitor! {
    struct VisitorBuilder {
        job: Job,
    }

    impl NavigationEntryVisitor {
        fn visit(
            &self,
            entry: Option<&mut NavigationEntry>,
            current: ::std::os::raw::c_int,
            index: ::std::os::raw::c_int,
            total: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            let job = &self.job;
            if let Some(entry) = entry.filter(|e| e.is_valid() != 0) {
                let url = CefString::from(&entry.display_url()).to_string();
                let title = CefString::from(&entry.title()).to_string();
                if current != 0 {
                    job.current.set(job.entries.borrow().len());
                }
                job.entries.borrow_mut().push(NavEntry { url, title });
            }
            if index + 1 >= total {
                let event = EngineEvent::NavHistory {
                    view: job.ctx.view,
                    entries: std::mem::take(&mut *job.entries.borrow_mut()),
                    current: job.current.get(),
                };
                job.ctx.shared.events.borrow_mut().push((job.browser_id, event));
            }
            1
        }
    }
}

/// Starts reading the list; the answer arrives as an [`EngineEvent::NavHistory`].
pub(super) fn request(host: &BrowserHost, ctx: ViewContext, browser_id: i32) {
    let job = Job { ctx, browser_id, entries: std::rc::Rc::default(), current: std::rc::Rc::default() };
    host.navigation_entries(Some(&mut VisitorBuilder::new(job)), 0);
}

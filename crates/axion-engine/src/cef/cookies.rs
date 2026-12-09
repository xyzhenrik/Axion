//! Reading a profile's cookies and adding cookies to one (for handing a tab to another window,
//! whose Chromium has a profile of its own).

use std::cell::RefCell;

use cef::sys::cef_cookie_same_site_t;
use cef::*;

use super::client::ViewContext;
use crate::{CookieData, EngineEvent};

/// Microseconds between Chromium's time origin (1601-01-01) and the Unix epoch.
const WINDOWS_TO_UNIX_US: i64 = 11_644_473_600 * 1_000_000;

fn to_unix(base: i64) -> i64 {
    (base - WINDOWS_TO_UNIX_US) / 1_000_000
}

fn from_unix(secs: i64) -> i64 {
    secs.saturating_mul(1_000_000).saturating_add(WINDOWS_TO_UNIX_US)
}

fn same_site_number(value: CookieSameSite) -> i32 {
    match cef_cookie_same_site_t::from(value) {
        cef_cookie_same_site_t::CEF_COOKIE_SAME_SITE_NO_RESTRICTION => 1,
        cef_cookie_same_site_t::CEF_COOKIE_SAME_SITE_LAX_MODE => 2,
        cef_cookie_same_site_t::CEF_COOKIE_SAME_SITE_STRICT_MODE => 3,
        _ => 0,
    }
}

fn same_site_from(number: i32) -> CookieSameSite {
    CookieSameSite::from(match number {
        1 => cef_cookie_same_site_t::CEF_COOKIE_SAME_SITE_NO_RESTRICTION,
        2 => cef_cookie_same_site_t::CEF_COOKIE_SAME_SITE_LAX_MODE,
        3 => cef_cookie_same_site_t::CEF_COOKIE_SAME_SITE_STRICT_MODE,
        _ => cef_cookie_same_site_t::CEF_COOKIE_SAME_SITE_UNSPECIFIED,
    })
}

#[derive(Clone)]
struct Job {
    ctx: ViewContext,
    browser_id: i32,
    list: std::rc::Rc<RefCell<Vec<CookieData>>>,
}

impl Job {
    fn finish(&self) {
        let event = EngineEvent::Cookies {
            view: self.ctx.view,
            cookies: std::mem::take(&mut *self.list.borrow_mut()),
        };
        self.ctx.shared.events.borrow_mut().push((self.browser_id, event));
    }
}

wrap_cookie_visitor! {
    struct VisitorBuilder {
        job: Job,
    }

    impl CookieVisitor {
        fn visit(
            &self,
            cookie: Option<&Cookie>,
            count: ::std::os::raw::c_int,
            total: ::std::os::raw::c_int,
            _delete_cookie: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            if let Some(c) = cookie {
                self.job.list.borrow_mut().push(CookieData {
                    name: c.name.to_string(),
                    value: c.value.to_string(),
                    domain: c.domain.to_string(),
                    path: c.path.to_string(),
                    secure: c.secure != 0,
                    http_only: c.httponly != 0,
                    same_site: same_site_number(c.same_site),
                    expires: (c.has_expires != 0).then(|| to_unix(c.expires.val)),
                });
            }
            if count + 1 >= total {
                self.job.finish();
            }
            1
        }
    }
}

/// Starts reading the cookies; the answer arrives as an [`EngineEvent::Cookies`] (an empty one
/// when the profile has no cookie store; a store without cookies never calls the visitor, so
/// nothing arrives then).
pub(super) fn request(context: Option<&RequestContext>, ctx: ViewContext, browser_id: i32) {
    let job = Job { ctx, browser_id, list: std::rc::Rc::default() };
    let manager = context.and_then(|c| c.cookie_manager(None));
    let Some(manager) = manager else { return job.finish() };
    if manager.visit_all_cookies(Some(&mut VisitorBuilder::new(job.clone()))) == 0 {
        job.finish();
    }
}

/// Adds the cookies to the profile of `context`.
pub(super) fn set(context: &RequestContext, list: &[CookieData]) {
    let Some(manager) = context.cookie_manager(None) else { return };
    for c in list {
        let host = c.domain.trim_start_matches('.');
        if host.is_empty() || c.name.is_empty() {
            continue;
        }
        let cookie = Cookie {
            name: CefString::from(c.name.as_str()),
            value: CefString::from(c.value.as_str()),
            domain: CefString::from(c.domain.as_str()),
            path: CefString::from(if c.path.is_empty() { "/" } else { c.path.as_str() }),
            secure: i32::from(c.secure),
            httponly: i32::from(c.http_only),
            has_expires: i32::from(c.expires.is_some()),
            expires: Basetime { val: c.expires.map_or(0, from_unix) },
            same_site: same_site_from(c.same_site),
            ..Default::default()
        };
        let url = format!("https://{host}/");
        manager.set_cookie(Some(&url.as_str().into()), Some(&cookie), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_convert_both_ways() {
        assert_eq!(to_unix(from_unix(1_700_000_000)), 1_700_000_000);
        assert_eq!(from_unix(0), WINDOWS_TO_UNIX_US);
    }
}

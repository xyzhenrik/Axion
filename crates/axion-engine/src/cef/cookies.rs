//! Reading a profile's cookies and adding cookies to one (for handing a tab to another window,
//! whose Chromium has a profile of its own, and for keeping the cookies of the windows of one
//! account in step, see `Engine::request_profile_cookies`).

use std::cell::RefCell;
use std::rc::Rc;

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

fn data_of(c: &Cookie) -> CookieData {
    CookieData {
        name: c.name.to_string(),
        value: c.value.to_string(),
        domain: c.domain.to_string(),
        path: c.path.to_string(),
        secure: c.secure != 0,
        http_only: c.httponly != 0,
        same_site: same_site_number(c.same_site),
        expires: (c.has_expires != 0).then(|| to_unix(c.expires.val)),
    }
}

/// A read of the cookies for a view. The answer is sent once: when the visitor saw the last
/// cookie, or when Chromium releases the visitor (the visit is over, also for a store without
/// cookies, where the visitor is never called), or at once when the visit could not start.
struct Job {
    ctx: ViewContext,
    browser_id: i32,
    list: RefCell<Vec<CookieData>>,
    sent: std::cell::Cell<bool>,
}

impl Job {
    fn finish(&self) {
        if self.sent.replace(true) {
            return;
        }
        let event = EngineEvent::Cookies {
            view: self.ctx.view,
            cookies: std::mem::take(&mut *self.list.borrow_mut()),
        };
        self.ctx.shared.events.borrow_mut().push((self.browser_id, event));
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.finish();
    }
}

wrap_cookie_visitor! {
    struct VisitorBuilder {
        job: Rc<Job>,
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
                self.job.list.borrow_mut().push(data_of(c));
            }
            if count + 1 >= total {
                self.job.finish();
            }
            1
        }
    }
}

/// Starts reading the cookies; the answer arrives as an [`EngineEvent::Cookies`], an empty one
/// when the profile has no cookie store or no cookies (see [`Job`]).
pub(super) fn request(context: Option<&RequestContext>, ctx: ViewContext, browser_id: i32) {
    let job = Rc::new(Job { ctx, browser_id, list: RefCell::default(), sent: std::cell::Cell::new(false) });
    let Some(manager) = context.and_then(|c| c.cookie_manager(None)) else { return job.finish() };
    if manager.visit_all_cookies(Some(&mut VisitorBuilder::new(job.clone()))) == 0 {
        job.finish();
    }
}

/// Where a profile-wide read delivers its list (see [`request_profile`]).
pub(super) type ProfileSlot = Rc<RefCell<Option<Vec<CookieData>>>>;

/// A profile-wide read in progress. Chromium releases the visitor once the visit is over, also
/// when the store is empty and the visitor was never called: the list is delivered then.
struct ProfileJob {
    list: RefCell<Vec<CookieData>>,
    slot: ProfileSlot,
}

impl Drop for ProfileJob {
    fn drop(&mut self) {
        *self.slot.borrow_mut() = Some(std::mem::take(&mut *self.list.borrow_mut()));
    }
}

wrap_cookie_visitor! {
    struct ProfileVisitorBuilder {
        job: Rc<ProfileJob>,
    }

    impl CookieVisitor {
        fn visit(
            &self,
            cookie: Option<&Cookie>,
            _count: ::std::os::raw::c_int,
            _total: ::std::os::raw::c_int,
            _delete_cookie: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            if let Some(c) = cookie {
                self.job.list.borrow_mut().push(data_of(c));
            }
            1
        }
    }
}

/// Starts reading every cookie of the profile of `context`; the list lands in `slot` once the
/// visit is over (an empty one when there is no cookie store or the visit was refused).
pub(super) fn request_profile(context: Option<&RequestContext>, slot: ProfileSlot) {
    let job = Rc::new(ProfileJob { list: RefCell::default(), slot });
    let Some(manager) = context.and_then(|c| c.cookie_manager(None)) else { return };
    // Refused: the visitor is dropped at once, and with it the job (an empty list).
    manager.visit_all_cookies(Some(&mut ProfileVisitorBuilder::new(job)));
}

/// The cookie's place for `CookieManager::set_cookie`: the URL it is set for, and the domain
/// to pass (empty for a host cookie: a named domain always makes a domain cookie).
fn target(c: &CookieData) -> Option<(String, String)> {
    let host = c.domain.trim_start_matches('.');
    if host.is_empty() || c.name.is_empty() {
        return None;
    }
    let path = if c.path.starts_with('/') { c.path.as_str() } else { "/" };
    let domain = if c.domain.starts_with('.') { c.domain.clone() } else { String::new() };
    // Always the secure scheme: a page of either scheme gets a cookie set this way (unless it
    // is `secure`), and it reaches cookies of both when removing.
    Some((format!("https://{host}{path}"), domain))
}

/// Removes the cookies from the profile of `context`: Chromium deletes by address and name, so
/// this removes every cookie of that name a page at the cookie's domain and path would get.
pub(super) fn remove(context: &RequestContext, list: &[CookieData]) {
    let Some(manager) = context.cookie_manager(None) else { return };
    for c in list {
        let Some((url, _)) = target(c) else { continue };
        manager.delete_cookies(Some(&url.as_str().into()), Some(&c.name.as_str().into()), None);
    }
}

/// Adds the cookies to the profile of `context`.
pub(super) fn set(context: &RequestContext, list: &[CookieData]) {
    let Some(manager) = context.cookie_manager(None) else { return };
    for c in list {
        let Some((url, domain)) = target(c) else { continue };
        let cookie = Cookie {
            name: CefString::from(c.name.as_str()),
            value: CefString::from(c.value.as_str()),
            domain: CefString::from(domain.as_str()),
            path: CefString::from(if c.path.is_empty() { "/" } else { c.path.as_str() }),
            secure: i32::from(c.secure),
            httponly: i32::from(c.http_only),
            has_expires: i32::from(c.expires.is_some()),
            expires: Basetime { val: c.expires.map_or(0, from_unix) },
            same_site: same_site_from(c.same_site),
            ..Default::default()
        };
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

    fn cookie(domain: &str, path: &str) -> CookieData {
        CookieData { name: "sid".into(), domain: domain.into(), path: path.into(), ..Default::default() }
    }

    #[test]
    fn host_cookies_stay_host_cookies() {
        // A named domain would turn the host cookie into a domain cookie (`.a.example`).
        assert_eq!(target(&cookie("a.example", "/")), Some(("https://a.example/".into(), String::new())));
        assert_eq!(
            target(&cookie(".a.example", "/app")),
            Some(("https://a.example/app".into(), ".a.example".into()))
        );
        assert_eq!(target(&cookie("a.example", "")), Some(("https://a.example/".into(), String::new())));
        assert_eq!(target(&cookie("", "/")), None);
    }
}

//! Downloads (CEF's download handler) and browsing data (cache, cookies). Everything here
//! runs on the main thread.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::time::{Duration, Instant};

use cef::*;

use crate::download::{DownloadInfo, DownloadOptions, DownloadState, unique_path};

/// Download state shared by every view's handler and the engine.
#[derive(Default)]
pub(super) struct Downloads {
    pub options: RefCell<Option<DownloadOptions>>,
    /// May a download start? (Safe Browsing's say; see `RequestPolicy::check_download`.)
    pub policy: RefCell<Option<std::sync::Arc<dyn crate::RequestPolicy>>>,
    /// Downloads the policy refused, by id (url, reason): cancelled at their first update.
    pub refused: RefCell<HashMap<u32, (String, String)>>,
    /// Refusals not yet reported (url, reason).
    pub blocked_events: RefCell<Vec<(String, String)>>,
    /// Folders for downloads started with `start_download`, by address: the file goes there
    /// without asking.
    pub targets: RefCell<HashMap<String, std::path::PathBuf>>,
    /// Updates since the last pump.
    pub updates: RefCell<Vec<DownloadInfo>>,
    /// The latest control callback of each running download.
    pub controls: RefCell<HashMap<u32, DownloadItemCallback>>,
    /// Cookie hosts and counts, filled by a cookie visit (see `visit_cookies`).
    pub cookie_sites: RefCell<BTreeMap<String, usize>>,
    /// A cookie visit finished and its result wasn't reported yet.
    pub cookie_visit_done: Cell<bool>,
    /// When the running cookie visit started, and whether the visitor was called yet.
    pub cookie_visit_started: Cell<Option<Instant>>,
    pub cookie_visit_seen: Cell<bool>,
}

/// CEF never calls the visitor when there are no cookies; after this long without a call
/// the visit counts as finished and empty.
const EMPTY_VISIT: Duration = Duration::from_millis(1000);

impl Downloads {
    /// A cookie visit that found nothing (see [`EMPTY_VISIT`]).
    pub fn cookie_visit_was_empty(&self) -> bool {
        !self.cookie_visit_seen.get()
            && self.cookie_visit_started.get().is_some_and(|t| t.elapsed() > EMPTY_VISIT)
    }
}

fn string(s: &CefStringUserfree) -> String {
    CefString::from(s).to_string()
}

fn info(item: &DownloadItem) -> DownloadInfo {
    let state = if item.is_complete() != 0 {
        DownloadState::Complete
    } else if item.is_canceled() != 0 {
        DownloadState::Cancelled
    } else if item.is_interrupted() != 0 {
        DownloadState::Failed
    } else if item.is_paused() != 0 {
        DownloadState::Paused
    } else {
        DownloadState::InProgress
    };
    let path = std::path::PathBuf::from(string(&item.full_path()));
    let mut file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if file_name.is_empty() {
        file_name = string(&item.suggested_file_name());
    }
    DownloadInfo {
        id: item.id(),
        url: string(&item.url()),
        original_url: string(&item.original_url()),
        path,
        file_name,
        mime_type: string(&item.mime_type()),
        received_bytes: item.received_bytes(),
        total_bytes: item.total_bytes(),
        speed: item.current_speed(),
        state,
    }
}

wrap_download_handler! {
    pub(super) struct DownloadHandlerBuilder {
        downloads: Rc<Downloads>,
    }

    impl DownloadHandler {
        fn can_download(
            &self,
            _browser: Option<&mut Browser>,
            _url: Option<&CefString>,
            _request_method: Option<&CefString>,
        ) -> ::std::os::raw::c_int {
            1
        }

        fn on_before_download(
            &self,
            browser: Option<&mut Browser>,
            download_item: Option<&mut DownloadItem>,
            suggested_name: Option<&CefString>,
            callback: Option<&mut BeforeDownloadCallback>,
        ) -> ::std::os::raw::c_int {
            let (Some(item), Some(callback)) = (download_item, callback) else { return 0 };
            let policy = self.downloads.policy.borrow().clone();
            if let Some(policy) = policy {
                // The page the file was linked from, and the address before and after redirects.
                let page = browser
                    .as_deref()
                    .and_then(|b| b.main_frame())
                    .map(|f| string(&f.url()))
                    .unwrap_or_default();
                let (original, current) = (string(&item.original_url()), string(&item.url()));
                let reason = policy.check_download(&original, &page).or_else(|| {
                    if current != original { policy.check_download(&current, &page) } else { None }
                });
                if let Some(reason) = reason {
                    tracing::info!(%current, "download refused by the policy");
                    self.downloads.refused.borrow_mut().insert(item.id(), (current, reason));
                    // Cancelled at its first update; nothing is saved under this name.
                    let options = self.downloads.options.borrow().clone();
                    let dir = options.map_or_else(std::env::temp_dir, |o| o.directory);
                    let path: CefString = dir.join("refused-download").to_string_lossy().as_ref().into();
                    callback.cont(Some(&path), 0);
                    return 1;
                }
            }
            let mut options = self.downloads.options.borrow().clone();
            // Started by the browser for a folder of its own (the Playlist): no dialog.
            let target = {
                let mut targets = self.downloads.targets.borrow_mut();
                targets.remove(&string(&item.original_url())).or_else(|| targets.remove(&string(&item.url())))
            };
            if let Some(directory) = target {
                options = Some(DownloadOptions { directory, ask: false });
            }
            let Some(options) = options else {
                // Not configured: let CEF decide (its default directory).
                callback.cont(None, 0);
                return 1;
            };
            let name = suggested_name.map(|n| n.to_string()).unwrap_or_default();
            if let Err(e) = std::fs::create_dir_all(&options.directory) {
                tracing::warn!(dir = %options.directory.display(), "can't create the download folder: {e}");
            }
            let path = unique_path(&options.directory, &name);
            tracing::info!(path = %path.display(), url = %string(&item.url()), "download starting");
            let path_string: CefString = path.to_string_lossy().as_ref().into();
            callback.cont(Some(&path_string), options.ask as _);
            1
        }

        fn on_download_updated(
            &self,
            _browser: Option<&mut Browser>,
            download_item: Option<&mut DownloadItem>,
            callback: Option<&mut DownloadItemCallback>,
        ) {
            let Some(item) = download_item else { return };
            if item.is_valid() == 0 {
                return;
            }
            if let Some((url, reason)) = self.downloads.refused.borrow_mut().remove(&item.id()) {
                if let Some(callback) = callback {
                    callback.cancel();
                }
                self.downloads.blocked_events.borrow_mut().push((url, reason));
                return;
            }
            let info = info(item);
            tracing::debug!(
                id = info.id,
                state = ?info.state,
                received = info.received_bytes,
                total = info.total_bytes,
                path = %info.path.display(),
                control = callback.is_some(),
                "download updated"
            );
            let mut controls = self.downloads.controls.borrow_mut();
            match callback {
                Some(callback) if !info.state.is_finished() => {
                    controls.insert(info.id, callback.clone());
                }
                _ => {
                    controls.remove(&info.id);
                }
            }
            drop(controls);
            self.downloads.updates.borrow_mut().push(info);
        }
    }
}

pub(super) fn build_download_handler(downloads: &Rc<Downloads>) -> DownloadHandler {
    DownloadHandlerBuilder::new(downloads.clone())
}

wrap_cookie_visitor! {
    pub(super) struct CookieVisitorBuilder {
        downloads: Rc<Downloads>,
    }

    impl CookieVisitor {
        fn visit(
            &self,
            cookie: Option<&Cookie>,
            count: ::std::os::raw::c_int,
            total: ::std::os::raw::c_int,
            _delete_cookie: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            self.downloads.cookie_visit_seen.set(true);
            if let Some(cookie) = cookie {
                let domain = cookie.domain.to_string();
                let host = site_of(&domain);
                if !host.is_empty() {
                    *self.downloads.cookie_sites.borrow_mut().entry(host).or_default() += 1;
                }
            }
            if count + 1 >= total {
                self.downloads.cookie_visit_done.set(true);
            }
            1
        }
    }
}

/// Starts listing the profile's cookies by site; the result arrives through `Downloads`.
pub(super) fn visit_cookies(context: &RequestContext, downloads: &Rc<Downloads>) {
    downloads.cookie_sites.borrow_mut().clear();
    downloads.cookie_visit_done.set(false);
    downloads.cookie_visit_seen.set(false);
    downloads.cookie_visit_started.set(Some(Instant::now()));
    let Some(manager) = context.cookie_manager(None) else {
        downloads.cookie_visit_done.set(true);
        return;
    };
    let mut visitor = CookieVisitorBuilder::new(downloads.clone());
    // No cookie store: nothing to wait for.
    if manager.visit_all_cookies(Some(&mut visitor)) == 0 {
        downloads.cookie_visit_done.set(true);
    }
}

/// The site a cookie of `domain` is listed under in the website data list: no leading dot (a
/// domain cookie), no `www.`, lower case.
pub(crate) fn site_of(domain: &str) -> String {
    let lower = domain.to_ascii_lowercase();
    lower.trim_start_matches('.').trim_start_matches("www.").to_owned()
}

/// Whether a cookie of `domain` belongs to the listed site `host` (the row the user removes).
pub(crate) fn cookie_in_site(domain: &str, host: &str) -> bool {
    let host = site_of(host);
    !host.is_empty() && site_of(domain) == host
}

/// A removal in progress. Chromium releases the visitor once the visit is over, and the
/// deletions it asked for are on their way by then: the list is read again only now, so that
/// the read comes after them (one asked for right away would see the old cookies).
struct RemoveJob {
    hosts: Vec<String>,
    context: RequestContext,
    downloads: Rc<Downloads>,
}

impl Drop for RemoveJob {
    fn drop(&mut self) {
        visit_cookies(&self.context, &self.downloads);
    }
}

wrap_cookie_visitor! {
    struct CookieRemoverBuilder {
        job: Rc<RemoveJob>,
    }

    impl CookieVisitor {
        fn visit(
            &self,
            cookie: Option<&Cookie>,
            _count: ::std::os::raw::c_int,
            _total: ::std::os::raw::c_int,
            delete_cookie: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            if let (Some(cookie), Some(delete)) = (cookie, delete_cookie) {
                let domain = cookie.domain.to_string();
                if self.job.hosts.iter().any(|h| cookie_in_site(&domain, h)) {
                    *delete = 1;
                }
            }
            1
        }
    }
}

/// Deletes the cookies of the listed sites `hosts` (none: all cookies) and then lists the
/// sites again (see `visit_cookies`). Visits the store and deletes by cookie: deleting by
/// address only reaches host cookies, never the domain cookies (`.google.com`, listed under
/// google.com) that the list counts as the site's.
pub(super) fn delete_cookies(context: &RequestContext, hosts: &[String], downloads: &Rc<Downloads>) {
    let Some(manager) = context.cookie_manager(None) else { return };
    if hosts.is_empty() {
        let mut done = CookiesDeletedBuilder::new(context.clone(), downloads.clone());
        manager.delete_cookies(None, None, Some(&mut done));
        return;
    }
    let job =
        Rc::new(RemoveJob { hosts: hosts.to_vec(), context: context.clone(), downloads: downloads.clone() });
    manager.visit_all_cookies(Some(&mut CookieRemoverBuilder::new(job)));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake cookie store: the cookie domains a removal of `hosts` leaves.
    fn remaining<'a>(domains: &[&'a str], hosts: &[&str]) -> Vec<&'a str> {
        domains.iter().copied().filter(|d| !hosts.iter().any(|h| cookie_in_site(d, h))).collect()
    }

    #[test]
    fn domain_cookies_belong_to_the_listed_site() {
        let store =
            [".google.com", "accounts.google.com", ".accounts.google.com", "www.google.com", "a.gemini.com"];
        assert_eq!(
            remaining(&store, &["google.com"]),
            ["accounts.google.com", ".accounts.google.com", "a.gemini.com"]
        );
        assert_eq!(
            remaining(&store, &["accounts.google.com"]),
            [".google.com", "www.google.com", "a.gemini.com"]
        );
        assert_eq!(remaining(&store, &["A.Gemini.com"]).len(), 4);
    }

    #[test]
    fn empty_host_matches_nothing() {
        assert!(!cookie_in_site(".x.com", ""));
        assert_eq!(site_of(".WWW.Example.com"), "example.com");
    }
}

wrap_completion_callback! {
    pub(super) struct CacheClearedBuilder;

    impl CompletionCallback {
        fn on_complete(&self) {
            tracing::info!("HTTP cache cleared");
        }
    }
}

wrap_delete_cookies_callback! {
    pub(super) struct CookiesDeletedBuilder {
        context: RequestContext,
        downloads: Rc<Downloads>,
    }

    impl DeleteCookiesCallback {
        fn on_complete(&self, num_deleted: ::std::os::raw::c_int) {
            tracing::info!(num_deleted, "cookies deleted");
            visit_cookies(&self.context, &self.downloads);
        }
    }
}

/// Clears the HTTP cache. (CEF crashes when the completion callback is left out.)
pub(super) fn clear_cache(context: &RequestContext) {
    context.clear_http_cache(Some(&mut CacheClearedBuilder::new()));
}

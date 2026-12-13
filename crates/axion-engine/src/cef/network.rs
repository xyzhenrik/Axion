//! The request hooks behind [`RequestPolicy`]. Unlike the other handlers these run on
//! Chromium's IO thread (except `on_before_browse`), so they only hold thread-safe state.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use cef::sys::{cef_referrer_policy_t, cef_resource_type_t, cef_return_value_t, cef_transition_type_t};
use cef::*;

use crate::{
    EngineEvent, INTERNAL_SCHEME, InternalPages, MediaViewOptions, NavigationRequest, RequestPolicy,
    RequestVerdict, ResourceKind, ResourceRequest, Substitute, ViewId,
};

/// State shared by every view's network hooks.
#[derive(Default)]
pub(super) struct Network {
    /// Refuse the Chrome Web Store (`extensions.web_store` is off). Its own install dialog crashes in
    /// off-screen mode; when the store is open, Axion's page script takes the install over.
    pub block_web_store: std::sync::atomic::AtomicBool,
    pub policy: RwLock<Option<Arc<dyn RequestPolicy>>>,
    /// Events raised off the main thread, tagged with the CEF browser like [`super::Shared`]'s.
    pub events: Mutex<Vec<(i32, EngineEvent)>>,
    /// What serves the `axion://` pages.
    pub internal: RwLock<Option<Arc<dyn InternalPages>>>,
    /// The view of each live CEF browser (by its identifier).
    pub browsers: Mutex<HashMap<i32, ViewId>>,
    /// The views that only play one captured source (the Playlist's).
    pub media_views: RwLock<HashMap<ViewId, MediaViewOptions>>,
    /// Logins proxies may ask for (see `Engine::set_proxy_logins`).
    pub proxy_logins: RwLock<Vec<crate::ProxyLogin>>,
    /// How often each proxy asked recently (host, port) -> (window start, asks): a login the
    /// proxy keeps refusing is given up on instead of retried forever.
    pub login_asks: Mutex<HashMap<(String, u16), (std::time::Instant, u32)>>,
    /// Requests the policy answers itself (`RequestVerdict::Substitute`), by request id,
    /// between `on_before_resource_load` (which decides) and `resource_handler` (which answers).
    pub substitutes: Mutex<HashMap<u64, Substitute>>,
    /// `axion://` addresses the policy sent a page to itself (`RequestVerdict::Redirect`, e.g.
    /// Safe Browsing's warning page): the one navigation to each is allowed even when the page
    /// that was being loaded had started it.
    pub policy_redirects: Mutex<Vec<String>>,
}

/// Decided substitutes nobody picked up (a request cancelled in between) are dropped beyond this.
const MAX_PENDING_SUBSTITUTES: usize = 256;

/// Wrong logins are retried this many times within [`LOGIN_WINDOW`], then the request fails.
/// (Chromium asks once per new connection until it has cached the login, so a page that
/// opens many connections at once asks several times.)
const LOGIN_RETRIES: u32 = 30;
const LOGIN_WINDOW: std::time::Duration = std::time::Duration::from_secs(10);

impl Network {
    pub fn policy(&self) -> Option<Arc<dyn RequestPolicy>> {
        self.policy.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn internal_pages(&self) -> Option<Arc<dyn InternalPages>> {
        self.internal.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn set_media_view(&self, view: ViewId, options: Option<MediaViewOptions>) {
        let mut views = self.media_views.write().unwrap_or_else(PoisonError::into_inner);
        match options {
            Some(options) => views.insert(view, options),
            None => views.remove(&view),
        };
    }

    pub fn media_view(&self, view: ViewId) -> Option<MediaViewOptions> {
        self.media_views.read().unwrap_or_else(PoisonError::into_inner).get(&view).cloned()
    }

    /// Notes that the policy redirected a request to the internal address `to`.
    fn note_policy_redirect(&self, to: &str) {
        let mut list = self.policy_redirects.lock().unwrap_or_else(PoisonError::into_inner);
        if list.len() >= 32 {
            list.remove(0);
        }
        list.push(to.to_owned());
    }

    /// Whether the policy redirected to `to` (consumed: it holds for one navigation).
    fn take_policy_redirect(&self, to: &str) -> bool {
        let mut list = self.policy_redirects.lock().unwrap_or_else(PoisonError::into_inner);
        match list.iter().position(|u| u == to) {
            Some(i) => {
                list.remove(i);
                true
            }
            None => false,
        }
    }

    pub fn view_of(&self, browser_id: i32) -> Option<ViewId> {
        self.browsers.lock().unwrap_or_else(PoisonError::into_inner).get(&browser_id).copied()
    }

    pub fn set_browser(&self, browser_id: i32, view: Option<ViewId>) {
        let mut browsers = self.browsers.lock().unwrap_or_else(PoisonError::into_inner);
        match view {
            Some(view) => browsers.insert(browser_id, view),
            None => browsers.remove(&browser_id),
        };
    }

    fn emit(&self, browser: Option<&Browser>, event: EngineEvent) {
        self.emit_for(browser.map_or(-1, |b| b.identifier()), event);
    }

    pub fn emit_for(&self, browser_id: i32, event: EngineEvent) {
        self.events.lock().unwrap_or_else(PoisonError::into_inner).push((browser_id, event));
    }

    pub fn take_events(&self) -> Vec<(i32, EngineEvent)> {
        std::mem::take(&mut *self.events.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

fn resource_kind(kind: ResourceType) -> ResourceKind {
    use cef_resource_type_t::*;
    match *kind.as_ref() {
        RT_MAIN_FRAME | RT_NAVIGATION_PRELOAD_MAIN_FRAME => ResourceKind::Document,
        RT_SUB_FRAME | RT_NAVIGATION_PRELOAD_SUB_FRAME => ResourceKind::Subdocument,
        RT_STYLESHEET => ResourceKind::Stylesheet,
        RT_SCRIPT | RT_WORKER | RT_SHARED_WORKER | RT_SERVICE_WORKER => ResourceKind::Script,
        RT_IMAGE | RT_FAVICON => ResourceKind::Image,
        RT_FONT_RESOURCE => ResourceKind::Font,
        RT_MEDIA => ResourceKind::Media,
        RT_OBJECT | RT_PLUGIN_RESOURCE => ResourceKind::Object,
        RT_XHR => ResourceKind::Xhr,
        RT_PING | RT_CSP_REPORT => ResourceKind::Ping,
        _ => ResourceKind::Other,
    }
}

fn main_frame_url(browser: Option<&Browser>) -> String {
    browser.and_then(|b| b.main_frame()).map(|f| CefString::from(&f.url()).to_string()).unwrap_or_default()
}

// Refuses every cookie of the request it is attached to.
wrap_cookie_access_filter! {
    pub(super) struct DenyCookiesBuilder {}

    impl CookieAccessFilter {
        fn can_send_cookie(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _cookie: Option<&Cookie>,
        ) -> ::std::os::raw::c_int {
            0
        }

        fn can_save_cookie(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _response: Option<&mut Response>,
            _cookie: Option<&Cookie>,
        ) -> ::std::os::raw::c_int {
            0
        }
    }
}

fn is_internal_url(url: &str) -> bool {
    url.strip_prefix(INTERNAL_SCHEME).is_some_and(|r| r.starts_with(':'))
}

/// Every header of a request as the engine has it (names as sent).
fn header_pairs(request: &Request) -> Vec<(String, String)> {
    let mut map = CefStringMultimap::new();
    request.header_map(Some(&mut map));
    let mut out = Vec::new();
    for (name, values) in map {
        for value in values {
            out.push((name.clone(), value));
        }
    }
    out
}

/// Sets headers on a request (the Referer through its own call, which the header map ignores).
fn apply_headers(request: &mut Request, headers: &[(String, String)]) {
    for (name, value) in headers {
        if name.eq_ignore_ascii_case("referer") {
            let policy = cef_referrer_policy_t::REFERRER_POLICY_NEVER_CLEAR_REFERRER.into();
            request.set_referrer(Some(&value.as_str().into()), policy);
        } else if name.eq_ignore_ascii_case("origin") {
            // Chromium's network stack refuses a request whose Origin was replaced
            // (ERR_INVALID_ARGUMENT).
        } else {
            request.set_header_by_name(Some(&name.as_str().into()), Some(&value.as_str().into()), 1);
        }
    }
}

wrap_resource_request_handler! {
    pub(super) struct ResourceRequestHandlerBuilder {
        net: Arc<Network>,
        view: ViewId,
        deny_cookies: CookieAccessFilter,
    }

    impl ResourceRequestHandler {
        fn on_protocol_execution(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            allow_os_execution: Option<&mut ::std::os::raw::c_int>,
        ) {
            // Chromium would hand the address to the OS itself (xdg-open), unasked. The browser
            // decides instead (allow-list, see `tabs.external_protocols`).
            if let Some(allow) = allow_os_execution {
                *allow = 0;
            }
            let Some(request) = request else { return };
            let url = CefString::from(&request.url()).to_string();
            tracing::info!(%url, "page navigates to an external protocol");
            self.net.emit(browser.map(|b| &*b), EngineEvent::ExternalProtocol { view: self.view, url });
        }

        fn resource_handler(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
        ) -> Option<ResourceHandler> {
            // A request a `$redirect=` rule replaced is answered with its stand-in.
            if let Some(request) = request.as_deref() {
                let id = request.identifier();
                let substitute = self.net.substitutes.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
                if let Some(substitute) = substitute {
                    let header = |name: &str| {
                        CefString::from(&request.header_by_name(Some(&name.into()))).to_string()
                    };
                    let asked = super::substitute::Asked {
                        origin: header("Origin"),
                        method: CefString::from(&request.method()).to_string(),
                    };
                    return Some(super::substitute::handler(substitute, asked));
                }
            }
            // A media view reads its stream's manifests and segments from hosters whose CORS
            // headers never name `axion://media`: they come through the proxy instead (see
            // `mediaproxy`). Plain files (`<video src>`) come through it too: the view's origin is
            // cross-site to every host, so Chromium would not send the host's cookies itself.
            let options = self.net.media_view(self.view)?;
            let request = request?;
            let url = CefString::from(&request.url()).to_string();
            let web = url.starts_with("http://") || url.starts_with("https://");
            let get = CefString::from(&request.method()).to_string().eq_ignore_ascii_case("GET");
            if !web || !get || !matches!(
                    resource_kind(request.resource_type()),
                    ResourceKind::Xhr | ResourceKind::Other | ResourceKind::Media
                )
            {
                return None;
            }
            let referer = CefString::from(&request.referrer_url()).to_string();
            let range = CefString::from(&request.header_by_name(Some(&"Range".into()))).to_string();
            // The cookies the profile holds for the stream's host, when Shields allow them there.
            let page_url = self.net.media_view(self.view).map(|m| m.page_url).unwrap_or_default();
            let allowed = self.net.policy().is_none_or(|p| p.allow_cookies(&url, &page_url));
            let cookies = browser
                .filter(|_| allowed)
                .and_then(|b| b.host())
                .and_then(|h| h.request_context())
                .and_then(|c| c.cookie_manager(None));
            // What the page's own request for this video carried (its Origin, Accept, custom
            // headers), and what the view's request adds (a player's own headers, the Range).
            let mut extra = options.headers.clone();
            extra.retain(|(k, _)| !k.eq_ignore_ascii_case("referer"));
            let captured = !extra.is_empty();
            let own: Vec<(String, String)> =
                header_pairs(request).into_iter().filter(|(k, _)| !k.eq_ignore_ascii_case("origin")).collect();
            for (name, value) in axion_media::replayable_headers(&own) {
                if !extra.iter().any(|(k, _)| k.eq_ignore_ascii_case(&name)) {
                    extra.push((name, value));
                }
            }
            Some(super::mediaproxy::handler(
                url,
                referer,
                Some(range).filter(|r| !r.is_empty()),
                super::mediaproxy::Context { extra, captured, cookies_allowed: allowed, manager: cookies },
            ))
        }

        fn on_resource_response(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            response: Option<&mut Response>,
        ) -> ::std::os::raw::c_int {
            // Media views play what they were given; everything else is looked at for the
            // Playlist (the real video behind `blob:` players).
            if self.net.media_view(self.view).is_none()
                && let (Some(request), Some(response)) = (request, response)
            {
                // A page that wants a login (see `request::challenge`).
                if response.status() == 401
                    && request.resource_type().as_ref() == &cef_resource_type_t::RT_MAIN_FRAME
                    && let Some(browser) = browser.as_deref()
                {
                    super::request::challenge(&self.net, browser.identifier(), self.view, request, response);
                }
                let url = CefString::from(&request.url()).to_string();
                let mime = CefString::from(&response.mime_type()).to_string();
                if response.status() / 100 == 2 && axion_media::classify_response(&url, &mime).is_some() {
                    let referer = CefString::from(&request.referrer_url()).to_string();
                    // What the page's player sent, to send the same when the video is played or
                    // downloaded outside the page.
                    let headers = axion_media::replayable_headers(&header_pairs(request));
                    tracing::debug!(%url, %referer, ?headers, "media request headers captured");
                    self.net.emit(browser.map(|b| &*b), EngineEvent::MediaSniffed {
                        view: self.view,
                        url,
                        mime,
                        referer,
                        headers,
                    });
                }
            }
            0
        }

        fn on_resource_load_complete(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            response: Option<&mut Response>,
            status: UrlrequestStatus,
            received_content_length: i64,
        ) {
            if self.net.media_view(self.view).is_some()
                && let (Some(request), Some(response)) = (request, response)
            {
                tracing::debug!(
                    url = %CefString::from(&request.url()).to_string(),
                    status = ?status.as_ref(),
                    http = response.status(),
                    error = ?response.error().as_ref(),
                    bytes = received_content_length,
                    "media view response"
                );
            }
        }

        fn cookie_access_filter(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
        ) -> Option<CookieAccessFilter> {
            let (policy, request) = (self.net.policy()?, request?);
            let url = CefString::from(&request.url()).to_string();
            let page_url = match resource_kind(request.resource_type()) {
                ResourceKind::Document => url.clone(),
                _ => match self.net.media_view(self.view) {
                    Some(media) => media.page_url,
                    None => main_frame_url(browser.map(|b| &*b)),
                },
            };
            (!policy.allow_cookies(&url, &page_url)).then(|| self.deny_cookies.clone())
        }

        fn on_before_resource_load(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            let proceed = cef_return_value_t::RV_CONTINUE.into();
            let mut request = request;
            if let Some(request) = request.as_deref_mut() {
                super::request::apply_privacy_headers(request);
            }
            let (Some(policy), Some(request)) = (self.net.policy(), request) else { return proceed };
            let browser = browser.map(|b| &*b);
            let url = CefString::from(&request.url()).to_string();
            let kind = resource_kind(request.resource_type());
            let media_view = self.net.media_view(self.view);
            let page_url = match (&media_view, kind) {
                (_, ResourceKind::Document) => url.clone(),
                (Some(media), _) => media.page_url.clone(),
                (None, _) => main_frame_url(browser),
            };
            // A media view's requests carry what the video's host expects to see.
            if let Some(media) = media_view.as_ref().filter(|_| !is_internal_url(&url)) {
                apply_headers(request, &media.headers);
            }
            let verdict = policy.check_request(&ResourceRequest { url: &url, page_url: &page_url, kind });
            if media_view.is_some() {
                tracing::debug!(%url, %page_url, ?kind, ?verdict, "media view request");
            }
            match verdict {
                RequestVerdict::Allow => proceed,
                RequestVerdict::Redirect(to) => {
                    if is_internal_url(&to) {
                        self.net.note_policy_redirect(&to);
                    }
                    request.set_url(Some(&to.as_str().into()));
                    proceed
                }
                RequestVerdict::Block => {
                    self.net.emit(browser, EngineEvent::RequestBlocked { view: self.view, url });
                    cef_return_value_t::RV_CANCEL.into()
                }
                RequestVerdict::Substitute(substitute) => {
                    // Counted as blocked (the ad server never hears of it); `resource_handler`
                    // answers.
                    self.net.emit(browser, EngineEvent::RequestBlocked { view: self.view, url });
                    let mut pending = self.net.substitutes.lock().unwrap_or_else(PoisonError::into_inner);
                    if pending.len() >= MAX_PENDING_SUBSTITUTES {
                        pending.clear();
                    }
                    pending.insert(request.identifier(), substitute);
                    proceed
                }
            }
        }
    }
}

// Cancels the request it is attached to (a blocked top-level navigation).
wrap_resource_request_handler! {
    pub(super) struct CancelBuilder {}

    impl ResourceRequestHandler {
        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            cef_return_value_t::RV_CANCEL.into()
        }
    }
}

wrap_request_handler! {
    pub(super) struct RequestHandlerBuilder {
        net: Arc<Network>,
        view: ViewId,
        resources: ResourceRequestHandler,
    }

    impl RequestHandler {
        fn on_render_process_terminated(
            &self,
            browser: Option<&mut Browser>,
            status: TerminationStatus,
            error_code: ::std::os::raw::c_int,
            error_string: Option<&CefString>,
        ) {
            let detail = error_string.map(ToString::to_string).unwrap_or_default();
            let reason = format!("{:?}, code {error_code} {detail}", status.as_ref());
            tracing::error!(view = ?self.view, %reason, "the page's renderer process ended");
            self.net.emit(browser.map(|b| &*b), EngineEvent::RendererGone { view: self.view, reason });
        }

        fn on_render_process_unresponsive(
            &self,
            _browser: Option<&mut Browser>,
            _callback: Option<&mut UnresponsiveProcessCallback>,
        ) -> ::std::os::raw::c_int {
            // Chromium waits for it to recover (the tab can be closed meanwhile); we only log.
            tracing::warn!(view = ?self.view, "the page's renderer process does not respond");
            0
        }

        fn auth_credentials(
            &self,
            browser: Option<&mut Browser>,
            origin_url: Option<&CefString>,
            is_proxy: ::std::os::raw::c_int,
            host: Option<&CefString>,
            port: ::std::os::raw::c_int,
            realm: Option<&CefString>,
            scheme: Option<&CefString>,
            callback: Option<&mut AuthCallback>,
        ) -> ::std::os::raw::c_int {
            // Proxies are answered here (from the vault via the connection manager); a web
            // site's login is put to the user (see `request.rs`).
            tracing::info!(is_proxy, port, "authentication asked");
            if is_proxy == 0 {
                let (Some(browser), Some(callback)) = (browser, callback) else { return 0 };
                let text = |s: Option<&CefString>| s.map(ToString::to_string).unwrap_or_default();
                let login = super::request::Login {
                    origin: text(origin_url),
                    host: text(host),
                    port,
                    realm: text(realm),
                    scheme: text(scheme),
                };
                super::request::web_login(&self.net, browser.identifier(), self.view, login, callback);
                return 1;
            }
            let (Some(host), Some(callback)) = (host, callback) else { return 0 };
            let host = host.to_string();
            let Ok(port) = u16::try_from(port) else { return 0 };
            let login = {
                let logins = self.net.proxy_logins.read().unwrap_or_else(PoisonError::into_inner);
                logins.iter().find(|l| l.host.eq_ignore_ascii_case(&host) && l.port == port).cloned()
            };
            let Some(login) = login else {
                tracing::debug!(port, "a proxy asked for a login that is not known");
                return 0;
            };
            {
                let mut asks = self.net.login_asks.lock().unwrap_or_else(PoisonError::into_inner);
                let now = std::time::Instant::now();
                let entry = asks.entry((host, port)).or_insert((now, 0));
                if now.duration_since(entry.0) > LOGIN_WINDOW {
                    *entry = (now, 0);
                }
                entry.1 += 1;
                if entry.1 > LOGIN_RETRIES {
                    tracing::warn!("a proxy keeps refusing its login; giving up");
                    callback.cancel();
                    return 1;
                }
            }
            callback.cont(Some(&login.username.as_str().into()), Some(&login.password.as_str().into()));
            1
        }

        fn on_certificate_error(
            &self,
            browser: Option<&mut Browser>,
            cert_error: Errorcode,
            request_url: Option<&CefString>,
            ssl_info: Option<&mut Sslinfo>,
            callback: Option<&mut Callback>,
        ) -> ::std::os::raw::c_int {
            // Without a callback Chromium cannot continue past the error (a subresource).
            let (Some(browser), Some(callback)) = (browser, callback) else { return 0 };
            let url = request_url.map(ToString::to_string).unwrap_or_default();
            let code = *cert_error.as_ref() as i32;
            tracing::info!(%url, code, "certificate error");
            super::request::certificate_error(&self.net, browser.identifier(), self.view, code, &url, ssl_info, callback);
            1
        }

        fn on_select_client_certificate(
            &self,
            browser: Option<&mut Browser>,
            is_proxy: ::std::os::raw::c_int,
            host: Option<&CefString>,
            port: ::std::os::raw::c_int,
            certificates: Option<&[Option<X509Certificate>]>,
            callback: Option<&mut SelectClientCertificateCallback>,
        ) -> ::std::os::raw::c_int {
            let (Some(browser), Some(certificates), Some(callback)) = (browser, certificates, callback) else {
                return 0;
            };
            if is_proxy != 0 || certificates.is_empty() {
                return 0;
            }
            let host = host.map(ToString::to_string).unwrap_or_default();
            tracing::info!(%host, port, count = certificates.len(), "client certificate asked");
            super::request::client_certificate(
                &self.net,
                browser.identifier(),
                self.view,
                host,
                port,
                certificates,
                callback,
            );
            1
        }

        fn on_render_process_responsive(&self, _browser: Option<&mut Browser>) {
            tracing::info!(view = ?self.view, "the page's renderer process responds again");
        }

        fn on_before_browse(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            user_gesture: ::std::os::raw::c_int,
            is_redirect: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            let (Some(frame), Some(request)) = (frame, request) else { return 0 };
            if refuse_internal_navigation(frame, request)
                && !self.net.take_policy_redirect(&CefString::from(&request.url()).to_string())
            {
                return 1;
            }
            if frame.is_main() == 1
                && let Some(media) = self.net.media_view(self.view)
            {
                let to = CefString::from(&request.url()).to_string();
                if !to.starts_with(&media.allow_prefix) {
                    tracing::info!(%to, "a media view may not navigate");
                    self.net.emit(browser.map(|b| &*b), EngineEvent::NavigationBlocked { view: self.view, url: to });
                    return 1;
                }
            }
            if self.net.block_web_store.load(std::sync::atomic::Ordering::Relaxed) {
                let to = CefString::from(&request.url()).to_string();
                if is_web_store_url(&to) {
                    tracing::info!(%to, "the Chrome Web Store is switched off (extensions.web_store)");
                    if frame.is_main() == 1 {
                        frame.load_url(Some(&EXTENSIONS_NOTICE.into()));
                    }
                    return 1;
                }
            }
            let Some(policy) = self.net.policy() else { return 0 };
            if frame.is_main() == 0 {
                return 0;
            }
            use cef_transition_type_t::*;
            // The transition is a source value plus qualifier bits, so compare raw values.
            let transition = *request.transition_type().as_ref() as u32;
            let source = transition & TT_SOURCE_MASK as u32;
            let browser_initiated = transition & TT_FORWARD_BACK_FLAG as u32 != 0
                || [TT_EXPLICIT, TT_AUTO_BOOKMARK, TT_GENERATED, TT_RELOAD, TT_KEYWORD, TT_KEYWORD_GENERATED]
                    .iter()
                    .any(|t| *t as u32 == source);
            let from = CefString::from(&frame.url()).to_string();
            let to = CefString::from(&request.url()).to_string();
            let navigation = NavigationRequest {
                from: &from,
                to: &to,
                user_gesture: user_gesture != 0,
                server_redirect: is_redirect != 0,
                browser_initiated,
            };
            if policy.allow_navigation(&navigation) {
                return 0;
            }
            tracing::info!(%from, %to, "blocked a redirect");
            self.net.emit(browser.map(|b| &*b), EngineEvent::NavigationBlocked { view: self.view, url: to });
            1
        }

        fn resource_request_handler(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            is_navigation: ::std::os::raw::c_int,
            _is_download: ::std::os::raw::c_int,
            request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut ::std::os::raw::c_int>,
        ) -> Option<ResourceRequestHandler> {
            let top_navigation = is_navigation != 0 && frame.is_some_and(|f| f.is_main() == 1);
            if let (true, Some(policy), Some(request), Some(initiator)) =
                (top_navigation, self.net.policy(), request, request_initiator)
            {
                let browser = browser.map(|b| &*b);
                let initiator = initiator.to_string();
                let url = CefString::from(&request.url()).to_string();
                let page = main_frame_url(browser);
                if !policy.allow_navigation_initiator(&page, &initiator, &url) {
                    tracing::info!(%page, %initiator, %url, "blocked a redirect by a frame of another site");
                    self.net.emit(browser, EngineEvent::NavigationBlocked { view: self.view, url });
                    return Some(CancelBuilder::new());
                }
            }
            Some(self.resources.clone())
        }
    }
}

/// Shown instead of the Chrome Web Store while installing from it is switched off.
const EXTENSIONS_NOTICE: &str = "data:text/html;charset=utf-8,<!doctype html><meta name=color-scheme content='light dark'><title>Extensions</title><body style='font:16px system-ui;max-width:32em;margin:20vh auto;padding:0 1em;line-height:1.5'><h1>The Chrome Web Store is switched off</h1><p>Installing extensions from the Chrome Web Store is off in Axion's settings (extensions.web_store). You can still install an unpacked folder or a .crx file with the extensions button in the toolbar.</p>";

/// The Chrome Web Store (whose pages get `chrome.webstorePrivate`, the install API).
fn is_web_store_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")) else {
        return false;
    };
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.split([':', '?', '#']).next().unwrap_or(host).to_ascii_lowercase();
    host == "chromewebstore.google.com"
        || ((host == "chrome.google.com" || host == "www.chrome.google.com") && path.starts_with("webstore"))
}

/// Axion's own pages open only in a top-level frame, and only by the browser or from another
/// Axion page (the scheme is display-isolated anyway; this is the second lock).
fn refuse_internal_navigation(frame: &Frame, request: &Request) -> bool {
    let internal = |url: &str| url.strip_prefix(INTERNAL_SCHEME).is_some_and(|r| r.starts_with(':'));
    let to = CefString::from(&request.url()).to_string();
    if !internal(&to) {
        return false;
    }
    if frame.is_main() == 0 {
        tracing::warn!(%to, "refused an axion:// page in a frame");
        return true;
    }
    use cef_transition_type_t::*;
    let transition = *request.transition_type().as_ref() as u32;
    let source = transition & TT_SOURCE_MASK as u32;
    let browser_initiated = transition & TT_FORWARD_BACK_FLAG as u32 != 0
        || [
            TT_EXPLICIT,
            TT_AUTO_BOOKMARK,
            TT_GENERATED,
            TT_RELOAD,
            TT_KEYWORD,
            TT_KEYWORD_GENERATED,
            TT_AUTO_TOPLEVEL,
        ]
        .iter()
        .any(|t| *t as u32 == source);
    let from = CefString::from(&frame.url()).to_string();
    !browser_initiated && !internal(&from) && !from.is_empty()
}

pub(super) fn build_request_handler(net: &Arc<Network>, view: ViewId) -> RequestHandler {
    let resources = ResourceRequestHandlerBuilder::new(Arc::clone(net), view, DenyCookiesBuilder::new());
    RequestHandlerBuilder::new(Arc::clone(net), view, resources)
}

#[cfg(test)]
mod tests {
    use super::is_web_store_url;

    #[test]
    fn web_store_urls() {
        assert!(is_web_store_url("https://chromewebstore.google.com/detail/x/abc"));
        assert!(is_web_store_url("https://chrome.google.com/webstore/detail/x/abc"));
        assert!(is_web_store_url("https://CHROMEWEBSTORE.google.com:443/"));
        assert!(!is_web_store_url("https://chrome.google.com/intl/en/chrome/"));
        assert!(!is_web_store_url("https://example.com/chromewebstore.google.com"));
        assert!(!is_web_store_url("https://notchromewebstore.google.com/"));
    }
}

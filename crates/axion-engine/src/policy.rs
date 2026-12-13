//! The hook through which the browser decides what pages may load (Shields).

/// What a request is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceKind {
    /// The top-level page.
    Document,
    /// An iframe.
    Subdocument,
    Stylesheet,
    /// Scripts and workers.
    Script,
    Image,
    Font,
    Media,
    Object,
    Xhr,
    Ping,
    Other,
}

#[derive(Clone, Copy, Debug)]
pub struct ResourceRequest<'a> {
    pub url: &'a str,
    /// The top-level page of the view that made the request.
    pub page_url: &'a str,
    pub kind: ResourceKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RequestVerdict {
    Allow,
    Block,
    /// Load this URL instead.
    Redirect(String),
    /// Do not load it: answer the request with this (a `$redirect=` rule's stand-in for an ad
    /// script or video, so the page waiting for it carries on).
    Substitute(Substitute),
}

/// The body of an answer the browser makes up itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Substitute {
    pub mime: String,
    pub body: std::sync::Arc<[u8]>,
}

/// A top-level navigation.
#[derive(Clone, Copy, Debug)]
pub struct NavigationRequest<'a> {
    /// The page being left (empty in a new view).
    pub from: &'a str,
    pub to: &'a str,
    /// Caused by a click or key press in the page.
    pub user_gesture: bool,
    /// An HTTP redirect of a navigation already under way.
    pub server_redirect: bool,
    /// Typed, bookmark, back/forward or reload, rather than started by the page.
    pub browser_initiated: bool,
}

/// Decides what pages may do. Requests are checked on Chromium's network thread, so the
/// policy must be thread-safe and quick (it runs for every request).
pub trait RequestPolicy: Send + Sync {
    fn check_request(&self, request: &ResourceRequest<'_>) -> RequestVerdict;
    /// Whether a request may send and store cookies (any thread).
    fn allow_cookies(&self, url: &str, page_url: &str) -> bool;
    /// Whether a top-level navigation may happen (main thread).
    fn allow_navigation(&self, navigation: &NavigationRequest<'_>) -> bool;
    /// Whether a frame of origin `initiator` may navigate the whole tab from `page_url` to
    /// `url` (any thread). Iframes of other sites redirecting the tab is the classic ad trick.
    fn allow_navigation_initiator(&self, page_url: &str, initiator: &str, url: &str) -> bool;
    /// JavaScript to run in each document of `url` as it starts loading (main thread). `url`
    /// is the frame's own address (a frame without one, like `about:blank`, passes the address
    /// it inherits); `page_url` is the tab's top-level page.
    fn page_script(&self, url: &str, page_url: &str) -> Option<String>;
    /// Whether a page may open a window at `url` (main thread). `opener_frame` is the URL of
    /// the frame that asked when it is not the page itself. The engine asks before it creates
    /// a real popup (one that keeps `window.opener`); a refused one is reported as
    /// [`EngineEvent::NewViewRequested`](crate::EngineEvent::NewViewRequested) instead.
    fn allow_popup(
        &self,
        opener_url: &str,
        opener_frame: Option<&str>,
        url: &str,
        user_gesture: bool,
    ) -> bool {
        let _ = (opener_url, opener_frame, url, user_gesture);
        true
    }
    /// Whether a download of `url` may start (main thread). `page_url` is the page it was
    /// started from. `Some(reason)` cancels it before a byte is saved
    /// ([`EngineEvent::DownloadBlocked`](crate::EngineEvent::DownloadBlocked) carries the reason,
    /// in the words the Downloads sheet shows).
    fn check_download(&self, url: &str, page_url: &str) -> Option<String> {
        let _ = (url, page_url);
        None
    }
}

/// How a *media view* (a view that only plays one captured video source, Axion's Playlist)
/// differs from a tab: it may not navigate away, its requests carry the headers the source
/// needs (Referer, Origin), and Shields judge them as if made from the original page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MediaViewOptions {
    /// Sent with every request except the view's own page (replacing the view's).
    pub headers: Vec<(String, String)>,
    /// What Shields see as the page of those requests (the video's original page).
    pub page_url: String,
    /// The main frame may only be at addresses starting with this (its own page, or the local
    /// file it plays); anything else is refused.
    pub allow_prefix: String,
}

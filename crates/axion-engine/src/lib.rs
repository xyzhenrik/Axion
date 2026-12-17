//! The web engine behind Axion's tabs.
//!
//! [`Engine`] is what the rest of the browser talks to: it creates off-screen *views* (one
//! per tab), forwards input, and hands back each view's latest frame as a wgpu texture for
//! the compositor. Everything else (title, URL, loading state, popups, cursor) comes back as
//! [`EngineEvent`]s from [`Engine::pump`]. The Chromium backend lives in [`cef`]; another
//! engine (e.g. Servo) can be added behind the same trait.

pub mod cef;
pub mod components;
mod context_menu;
pub mod dialogs;
pub mod download;
pub mod drm;
pub mod fetch;
mod ime;
mod input;
pub mod internal;
mod nav_history;
mod permission;
mod policy;
mod prefs;
pub mod proxy;
mod snapshot;
mod transfer;

pub use context_menu::{ContextCommand, ContextMedia, ContextMenuParams, EditFlags};
pub use dialogs::{
    CertErrorKind, CertSummary, DialogAnswer, DialogId, DialogRequest, FileChooserMode, FileChooserRequest,
    JsDialogKind, MixedContent, SecurityInfo,
};
pub use download::{ClearData, DownloadAction, DownloadInfo, DownloadOptions, DownloadState};
pub use ime::{ImeComposition, ImeSpan, composition as ime_composition};
pub use input::{CursorKind, InputEvent, Modifiers, MouseButton};
pub use internal::{INTERNAL_SCHEME, InternalPages, InternalRequest, InternalResponse};
pub use nav_history::{NavEntry, NavHistory, RestoreOptions};
pub use permission::{PermissionAnswer, PermissionId, PermissionKind};
pub use policy::{
    MediaViewOptions, NavigationRequest, RequestPolicy, RequestVerdict, ResourceKind, ResourceRequest,
    Substitute,
};
pub use prefs::{ContentKind, ContentValue};
pub use proxy::{ProxyLogin, ProxySetting, is_proxy_error};
pub use snapshot::PdfOptions;
pub use transfer::{DropData, FindRequest, PasteData, PastedFile};

use glam::Vec2;

/// Console messages starting with this are [`EngineEvent::PageMessage`]s.
pub const PAGE_MESSAGE_PREFIX: &str = "\u{1}axion:";

/// Who puts what a page copies (`navigator.clipboard.writeText()`, "Copy" buttons) on the
/// desktop clipboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PageCopyMode {
    /// Axion where Chromium cannot reach the clipboard itself (Wayland), else Chromium.
    #[default]
    Auto,
    /// Always Axion.
    Always,
    /// Only Chromium.
    Never,
}

/// Identifies one view (tab) for the lifetime of the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ViewId(pub u32);

/// One cookie of a profile. Name, domain and path identify it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CookieData {
    pub name: String,
    pub value: String,
    /// With a leading `.` it is a domain cookie (visible to subdomains), without a host cookie.
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    /// Chromium's `SameSite` value (0 unspecified, 1 none, 2 lax, 3 strict).
    pub same_site: i32,
    /// Unix time in seconds; `None` is a session cookie.
    pub expires: Option<i64>,
}

/// A view's size in logical pixels, and the scale factor to physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewSize {
    pub logical: Vec2,
    pub scale: f32,
}

impl ViewSize {
    pub fn physical(&self) -> (u32, u32) {
        let p = (self.logical * self.scale).round();
        (p.x.max(1.0) as u32, p.y.max(1.0) as u32)
    }
}

/// What the window that shows a view wants of it, where the engine's own setting (the last
/// [`Engine::set_frame_rate`] / [`Engine::set_color_scheme`]) is not right for it: the windows
/// of one process can be on monitors with different refresh rates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ViewDisplay {
    /// Frames per second at most (its window's monitor); 0: the engine's rate.
    pub frame_rate: u32,
    /// Light or dark for its page; `None`: the engine's scheme.
    pub dark: Option<bool>,
}

impl ViewDisplay {
    /// The view's frame rate, `engine` when it has none of its own.
    pub fn frame_rate_or(self, engine: u32) -> u32 {
        if self.frame_rate > 0 { self.frame_rate } else { engine.max(1) }
    }
}

/// One `<link rel="icon">` (or apple-touch-icon) of a page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IconLink {
    pub url: String,
    /// The link's `media` attribute (empty: all), e.g. `(prefers-color-scheme: dark)`.
    pub media: String,
    /// The link's `sizes` attribute (empty if none).
    pub sizes: String,
    /// The link's `type` attribute, e.g. `image/svg+xml` (empty if none).
    pub mime: String,
}

/// A `<meta name="theme-color">` of a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeColor {
    /// sRGB, 0–255.
    pub rgb: [u8; 3],
    /// The tag's `media` attribute (empty: all).
    pub media: String,
}

/// What a page's `<head>` says about its icons and colour.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageMeta {
    pub icons: Vec<IconLink>,
    pub theme_colors: Vec<ThemeColor>,
    /// The page paints a dark background of its own (it has a dark theme): force dark mode
    /// would invert what is already dark.
    pub own_dark: bool,
}

/// Where a page asked a new view to go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewViewKind {
    ForegroundTab,
    BackgroundTab,
    /// `window.open` with window features, or a new window.
    Popup,
}

/// What the user picked to share.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenPick {
    /// The source in Chromium's desktop media id notation: `screen:<id>:0` or `window:<xid>:0`
    /// (`screen:-1:0` is all screens together).
    pub id: String,
    /// Share the sound of the computer too.
    pub audio: bool,
}

/// The DevTools panel to start on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DevToolsPanel {
    /// Chromium's default (Elements).
    #[default]
    Default,
    Console,
}

/// How [`Engine::open_devtools`] opens the developer tools.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DevToolsOptions {
    pub panel: DevToolsPanel,
    /// Selects the element at this point of the page (logical pixels, page coordinates).
    pub inspect_at: Option<(i32, i32)>,
}

/// Something that happened in a view.
#[derive(Clone, Debug, PartialEq)]
pub enum EngineEvent {
    AddressChanged {
        view: ViewId,
        url: String,
    },
    TitleChanged {
        view: ViewId,
        title: String,
    },
    LoadingStateChanged {
        view: ViewId,
        loading: bool,
        can_go_back: bool,
        can_go_forward: bool,
    },
    /// Back or Forward became possible or impossible without a load (a restored tab's list
    /// changed hands, see [`Engine::set_restore_options`]).
    NavigationStateChanged {
        view: ViewId,
        can_go_back: bool,
        can_go_forward: bool,
    },
    /// 0.0–1.0.
    LoadProgress {
        view: ViewId,
        progress: f64,
    },
    FaviconUrlsChanged {
        view: ViewId,
        urls: Vec<String>,
    },
    /// The page's icon links (with their `media` queries) and theme colours, reported when the
    /// document is parsed and whenever they change (also after a colour scheme switch).
    PageMetaChanged {
        view: ViewId,
        meta: PageMeta,
    },
    /// A message from one of Axion's own pages (`axion://<host>/`) through its privileged
    /// channel (see [`internal`]); never from web content.
    InternalMessage {
        view: ViewId,
        host: String,
        message: String,
    },
    /// A favicon requested with [`Engine::fetch_favicon`] arrived (RGBA, straight alpha).
    /// A favicon requested with [`Engine::fetch_favicon`] couldn't be loaded or decoded.
    FaviconFailed {
        view: ViewId,
        url: String,
    },
    FaviconReady {
        view: ViewId,
        url: String,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    CursorChanged {
        view: ViewId,
        cursor: CursorKind,
    },
    /// A text field (`<input>`, `<textarea>`, an editable element) gained or lost the focus:
    /// only while one has it do input methods (CJK, dead keys, emoji pickers, on-screen
    /// keyboards) belong to the page.
    TextInputChanged {
        view: ViewId,
        editable: bool,
    },
    /// Chromium's bounds of the characters of the composition (`x, y, width, height` in the
    /// view's logical pixels), empty when nothing is composed: where the input method puts its
    /// candidate window.
    ImeBoundsChanged {
        view: ViewId,
        chars: Vec<[f32; 4]>,
    },
    /// The address of the link under the pointer, or keyboard-focused, changed (`None`: no link
    /// any more). Links in iframes, inside text, on buttons and images are reported alike;
    /// `javascript:` links arrive as they are (the browser decides what to show).
    LinkHover {
        view: ViewId,
        url: Option<String>,
    },
    /// Chromium wants a tooltip for the hovered page element (its `title`, a form hint ...):
    /// `Some(text)` to show, `None` to hide it. Off-screen Chromium has no native tooltip
    /// window, so the browser draws it.
    PageTooltip {
        view: ViewId,
        text: Option<String>,
    },
    FullscreenRequested {
        view: ViewId,
        fullscreen: bool,
    },
    /// The page tried to open a new tab or window. The engine never opens one by itself;
    /// the browser decides (that's where popup blocking happens). `user_gesture` is false for
    /// script-initiated opens without a click.
    NewViewRequested {
        opener: ViewId,
        url: String,
        kind: NewViewKind,
        user_gesture: bool,
        /// The URL of the frame that asked, if it isn't the page itself (an iframe).
        opener_frame: Option<String>,
    },
    /// A page opened a window that keeps its opener (`window.opener`, `postMessage`, and
    /// `window.close()` from inside): the engine created `view` for it already, loading `url`.
    /// The browser gives it a tab and closes that tab on [`EngineEvent::Closed`].
    PopupOpened {
        view: ViewId,
        opener: ViewId,
        url: String,
        /// It is the page's Document Picture-in-Picture window (`documentPictureInPicture
        /// .requestWindow()`), not a tab: the size (logical px, zero where unset) it asked for.
        document_pip: Option<Vec2>,
    },
    /// A page copied to the clipboard (`navigator.clipboard.writeText()`, `write()`,
    /// `document.execCommand("copy")`) and Chromium cannot hand it to the desktop itself
    /// (see [`Engine::has_system_clipboard`]): the browser puts it there.
    ClipboardWrite {
        view: ViewId,
        text: Option<String>,
        html: Option<String>,
    },
    /// A page called `navigator.share()` (Chromium on Linux has no share sheet): the browser
    /// puts `text` on the clipboard and says so.
    ShareRequested {
        view: ViewId,
        text: String,
    },
    /// A page read the clipboard (`navigator.clipboard.readText()` / `read()`, allowed by
    /// the permission) where Chromium cannot see it: the browser answers with
    /// [`Engine::clipboard_reply`].
    ClipboardReadRequested {
        view: ViewId,
        id: String,
        /// Chromium did not get to ask the user (the document has no focus on the desktop):
        /// the browser asks, as for [`EngineEvent::PermissionRequest`] with
        /// [`PermissionKind::Clipboard`], before it answers.
        ask: bool,
    },
    /// The cookies of the view's profile (the account's or the private one), answering
    /// [`Engine::request_cookies`].
    Cookies {
        view: ViewId,
        cookies: Vec<CookieData>,
    },
    /// A message from the page script (a console message starting with
    /// [`PAGE_MESSAGE_PREFIX`]; the page's own console output isn't reported).
    PageMessage {
        view: ViewId,
        message: String,
    },
    /// The page navigated to an address no web handler owns (`claude://login/callback`,
    /// `vscode://…`, `slack://…`): an application on the desktop does. The engine never starts
    /// it; the browser decides (an allow-list, then `xdg-open`).
    ExternalProtocol {
        view: ViewId,
        url: String,
    },
    /// The page could not load because the proxy it was routed through failed (`code` is
    /// Chromium's network error, see [`is_proxy_error`]). The browser decides whether this is
    /// the kill switch and shows an explanation.
    ProxyFailed {
        view: ViewId,
        url: String,
        code: i32,
    },
    /// A main-frame navigation committed: the server answered and the view now shows the new
    /// document (`url` is its address). A navigation that never gets here is still waiting for
    /// the network (the browser's navigation timeout watches for that).
    NavigationCommitted {
        view: ViewId,
        url: String,
    },
    /// The view's page could not be loaded (`code` is Chromium's network error, e.g. -102
    /// connection refused; not reported for loads that were aborted or that failed on the
    /// proxy, see [`EngineEvent::ProxyFailed`]).
    LoadFailed {
        view: ViewId,
        url: String,
        code: i32,
    },
    /// The [`RequestPolicy`] blocked a request of the view's page.
    RequestBlocked {
        view: ViewId,
        url: String,
    },
    /// The view's renderer process crashed or was killed (out of memory …): the page is dead
    /// until it is loaded again.
    RendererGone {
        view: ViewId,
        reason: String,
    },
    /// The [`RequestPolicy`] stopped the view's page from navigating (a redirect).
    NavigationBlocked {
        view: ViewId,
        url: String,
    },
    /// A response that looks like a video, audio file or stream manifest passed the view's
    /// network stack (`mime` as the server said it; `referer` is the page or frame that
    /// asked). Pieces of streams are not reported. For capturing the source behind `blob:`
    /// players.
    MediaSniffed {
        view: ViewId,
        url: String,
        mime: String,
        referer: String,
        /// The request's headers worth replaying (see `axion_media::replayable_headers`).
        headers: Vec<(String, String)>,
    },
    /// A download started, progressed or finished.
    DownloadUpdated(DownloadInfo),
    /// The [`RequestPolicy`] cancelled a download before it began (`reason`: what to show).
    DownloadBlocked {
        url: String,
        reason: String,
    },
    /// The sites (hosts) that store cookies, with their counts - the answer to
    /// [`Engine::request_site_data`].
    SiteData(Vec<(String, usize)>),
    /// Find in page (see [`Engine::find`]) counted matches: `active` is the 1-based number of
    /// the selected one (0: none). Arrives several times while a long page is searched;
    /// `final_update` marks the last one for the search.
    FindResult {
        view: ViewId,
        active: u32,
        count: u32,
        final_update: bool,
    },
    /// The page was right-clicked (and didn't handle `contextmenu` itself). Chromium has no
    /// menu of its own off-screen: the browser draws one for these parameters.
    ContextMenu {
        view: ViewId,
        params: ContextMenuParams,
    },
    /// An image requested with [`Engine::fetch_image`] arrived (RGBA, straight alpha).
    ImageReady {
        view: ViewId,
        url: String,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    /// An image requested with [`Engine::fetch_image`] couldn't be loaded or decoded.
    ImageFailed {
        view: ViewId,
        url: String,
    },
    /// The view's page asks for permissions (`origin` is the frame that asks, e.g.
    /// `https://discord.com`). Nothing is granted until [`Engine::answer_permission`]; a request
    /// that is never answered keeps the page waiting.
    PermissionRequest {
        view: ViewId,
        id: PermissionId,
        origin: String,
        kinds: Vec<PermissionKind>,
    },
    /// The page called `getDisplayMedia()` and the engine's own screen picker is on (see
    /// [`Engine::set_screen_picker`]): the browser lets the user choose a source and answers
    /// with [`Engine::answer_screen_pick`]. `audio`: the page also asks for the sound.
    ScreenPickRequested {
        view: ViewId,
        token: u64,
        origin: String,
        audio: bool,
    },
    /// Chromium withdrew a request before it was answered (the page navigated or closed).
    PermissionCancelled {
        view: ViewId,
        id: PermissionId,
    },
    /// The view started or stopped capturing: `audio` (microphone, or a shared screen's
    /// sound) and `video` (camera, or a shared screen or window).
    CaptureChanged {
        view: ViewId,
        audio: bool,
        video: bool,
    },
    /// [`Engine::print_to_pdf`] finished: the file is at `path` (`ok`), or it failed.
    PdfSaved {
        view: ViewId,
        path: std::path::PathBuf,
        ok: bool,
    },
    /// A screenshot requested with [`Engine::capture_screenshot`] (`id` is the caller's):
    /// a PNG file's bytes.
    ScreenshotReady {
        view: ViewId,
        id: u32,
        png: Vec<u8>,
    },
    /// A screenshot could not be taken.
    ScreenshotFailed {
        view: ViewId,
        id: u32,
    },
    /// The answer to [`Engine::devtools_call`] `id`: `result` is the command's JSON result
    /// (`ok`), or the error object. It can hold secrets (WebAuthn private keys): never log it.
    DevToolsResult {
        view: ViewId,
        id: u32,
        ok: bool,
        result: String,
    },
    /// Chromium asks the user something (a JavaScript dialog, a login, a certificate error, a
    /// file chooser ...): answer with [`Engine::answer_dialog`]. The page waits until then.
    Dialog {
        view: ViewId,
        id: DialogId,
        request: DialogRequest,
    },
    /// Chromium withdrew a [`EngineEvent::Dialog`] (the page navigated or closed).
    DialogCancelled {
        view: ViewId,
        id: DialogId,
    },
    /// A change of the page's accessibility tree, while it is on
    /// ([`Engine::set_page_accessibility`]): Chromium's `AXTreeUpdate` bundle or location
    /// changes as JSON (see [`PageAccessibilityKind`]).
    PageAccessibility {
        view: ViewId,
        kind: PageAccessibilityKind,
        data: serde_json::Value,
    },
    /// The view is gone (after [`Engine::close_view`], or the engine had to drop it).
    Closed {
        view: ViewId,
    },
}

impl EngineEvent {
    /// The view the event is about: the opener for a page's new tab or popup (the window
    /// that shows the opener handles it); `None` for the profile's own events (downloads,
    /// cookies of the whole profile, site data).
    pub fn view(&self) -> Option<ViewId> {
        use EngineEvent as E;
        match self {
            E::NewViewRequested { opener, .. } | E::PopupOpened { opener, .. } => Some(*opener),
            E::DownloadUpdated(_) | E::DownloadBlocked { .. } | E::SiteData(_) => None,
            E::AddressChanged { view, .. }
            | E::TitleChanged { view, .. }
            | E::LoadingStateChanged { view, .. }
            | E::NavigationStateChanged { view, .. }
            | E::LoadProgress { view, .. }
            | E::FaviconUrlsChanged { view, .. }
            | E::PageMetaChanged { view, .. }
            | E::InternalMessage { view, .. }
            | E::FaviconFailed { view, .. }
            | E::FaviconReady { view, .. }
            | E::CursorChanged { view, .. }
            | E::TextInputChanged { view, .. }
            | E::ImeBoundsChanged { view, .. }
            | E::LinkHover { view, .. }
            | E::PageTooltip { view, .. }
            | E::FullscreenRequested { view, .. }
            | E::ClipboardWrite { view, .. }
            | E::ShareRequested { view, .. }
            | E::ClipboardReadRequested { view, .. }
            | E::Cookies { view, .. }
            | E::PageMessage { view, .. }
            | E::ExternalProtocol { view, .. }
            | E::ProxyFailed { view, .. }
            | E::LoadFailed { view, .. }
            | E::NavigationCommitted { view, .. }
            | E::RequestBlocked { view, .. }
            | E::RendererGone { view, .. }
            | E::NavigationBlocked { view, .. }
            | E::MediaSniffed { view, .. }
            | E::FindResult { view, .. }
            | E::ContextMenu { view, .. }
            | E::ImageReady { view, .. }
            | E::ImageFailed { view, .. }
            | E::PermissionRequest { view, .. }
            | E::ScreenPickRequested { view, .. }
            | E::PermissionCancelled { view, .. }
            | E::CaptureChanged { view, .. }
            | E::PdfSaved { view, .. }
            | E::ScreenshotReady { view, .. }
            | E::ScreenshotFailed { view, .. }
            | E::DevToolsResult { view, .. }
            | E::Dialog { view, .. }
            | E::DialogCancelled { view, .. }
            | E::PageAccessibility { view, .. }
            | E::Closed { view } => Some(*view),
        }
    }
}

/// What an [`EngineEvent::PageAccessibility`] carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageAccessibilityKind {
    /// Tree changes: `{"ax_tree_id", "updates": [{"root_id", "node_id_to_clear", "tree_data",
    /// "nodes": [..]}], "events": [..]}`.
    Tree,
    /// New bounds of nodes: `[{"ax_tree_id", "id", "new_location": {..}}]`.
    Locations,
}

/// A view's most recent frame.
#[derive(Clone, Debug)]
pub struct Frame {
    pub texture: wgpu::Texture,
    /// Increments whenever a new frame arrives.
    pub serial: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("the engine failed to initialize: {0}")]
    Init(String),
    /// Another browser process holds the profile and did not take this launch over (Chromium's
    /// `CEF_RESULT_CODE_PROFILE_IN_USE`): typically an Axion that hangs or is still shutting down.
    #[error("the profile is in use by another Axion process that does not respond")]
    ProfileInUse,
    /// Another browser process holds the profile and took this launch's command line over
    /// (Chromium's `CEF_RESULT_CODE_NORMAL_EXIT_PROCESS_NOTIFIED`): this process just ends.
    #[error("another Axion process on this profile took the launch over")]
    HandedOver,
    #[error("could not create a view: {0}")]
    CreateView(String),
}

/// An off-screen web engine.
pub trait Engine {
    /// Creates a view. Private views share one in-memory profile: nothing they do (cookies,
    /// cache, storage) touches the disk or the normal profile.
    fn create_view(&mut self, url: &str, size: ViewSize, private: bool) -> Result<ViewId, EngineError>;
    fn close_view(&mut self, view: ViewId);

    fn navigate(&mut self, view: ViewId, url: &str);
    fn go_back(&mut self, view: ViewId);
    fn go_forward(&mut self, view: ViewId);
    fn reload(&mut self, view: ViewId, ignore_cache: bool);
    fn stop(&mut self, view: ViewId);
    /// Chromium zoom level: 0 is 100%, each step is ×1.2.
    fn set_zoom_level(&mut self, view: ViewId, level: f64);
    /// Asks for all cookies of the profile the view belongs to (private views: the private
    /// in-memory profile); they arrive as [`EngineEvent::Cookies`].
    fn request_cookies(&mut self, view: ViewId);
    /// Adds cookies to the account's profile, or to the private one.
    fn set_cookies(&mut self, private: bool, cookies: &[CookieData]);

    fn resize(&mut self, view: ViewId, size: ViewSize);
    /// Hidden views stop rendering and get throttled (background tabs).
    fn set_hidden(&mut self, view: ViewId, hidden: bool);
    /// Asks Chromium to paint the view's page again (after its GPU process was replaced, so
    /// no tab keeps a stale or blank frame).
    fn repaint(&mut self, view: ViewId);
    /// JavaScript run in every frame of every view as it starts loading (`None`: nothing);
    /// not in Axion's own pages. It can talk back with console messages starting with
    /// [`PAGE_MESSAGE_PREFIX`].
    fn set_page_script(&mut self, script: Option<String>);
    /// Installs what serves Axion's own `axion://` pages (see [`internal`]).
    fn set_internal_pages(&mut self, pages: Option<std::sync::Arc<dyn InternalPages>>);
    /// Runs JavaScript in the view's top frame; with `user_gesture` as if the user had just
    /// clicked (needed for fullscreen and unmuted playback).
    fn run_script(&mut self, view: ViewId, script: &str, user_gesture: bool);
    /// Takes the view's page out of HTML fullscreen (as Esc does in a browser): works whatever
    /// the page's scripts do, also on a page that is not shown.
    fn exit_fullscreen(&mut self, view: ViewId);
    /// Light or dark for pages (`prefers-color-scheme`, form controls, scrollbars), applied to
    /// open pages at once.
    fn set_color_scheme(&mut self, dark: bool);
    /// Darkens pages that have no dark theme of their own (Blink's force dark mode) while the
    /// scheme is dark; applies to open pages at once, without a reload.
    fn set_force_dark(&mut self, enabled: bool);
    /// Keeps force dark mode off in this view (the user's exception for its site).
    fn set_force_dark_exempt(&mut self, view: ViewId, exempt: bool);
    /// Sets the proxy of the account's tabs (`private: false`) or of private tabs, and
    /// whether the leak protections (WebRTC, DNS prefetch, secure DNS, ...) are on for them.
    /// Applies to new requests at once; open connections end with their requests.
    fn set_proxy(&mut self, private: bool, setting: ProxySetting, leak_protection: bool);
    /// The logins proxies may ask for (HTTP and HTTPS proxies, and Axion's own loopback
    /// front). Replaces the previous list.
    fn set_proxy_logins(&mut self, logins: Vec<ProxyLogin>);
    /// Where downloads are saved, and whether to ask each time.
    fn set_download_options(&mut self, options: DownloadOptions);
    /// Cancels, pauses or resumes a download. `false`: the engine has no handle on it (it ended
    /// without a report, or never got past the save dialog); the caller ends the entry itself.
    fn download_action(&mut self, id: u32, action: DownloadAction) -> bool;
    /// Downloads `url` through the view's network stack into `directory` (no dialog); the
    /// download reports as [`EngineEvent::DownloadUpdated`] with this `url` as its original.
    fn start_download(&mut self, view: ViewId, url: &str, directory: std::path::PathBuf);
    /// Clears cached files and / or cookies and site storage (normal profile).
    fn clear_data(&mut self, what: &ClearData);
    /// Lists the sites with cookies; answers with [`EngineEvent::SiteData`].
    fn request_site_data(&mut self);
    /// Mutes or unmutes everything the view plays.
    fn set_audio_muted(&mut self, view: ViewId, muted: bool);
    /// Pauses a hidden view completely (no JavaScript, timers or loading) or resumes it.
    fn set_frozen(&mut self, view: ViewId, frozen: bool);
    /// The name the view's renderer process gives its main thread (`/proc/<pid>/comm`), so the
    /// task manager can tell which process shows the page. `None` where the backend has no such
    /// processes.
    fn process_marker(&self, _view: ViewId) -> Option<String> {
        None
    }
    /// Closes the view's page to free its memory, keeping its URL and last frame (still
    /// returned by [`Engine::frame`]). [`Engine::restore`] loads it again.
    fn discard(&mut self, view: ViewId);
    fn restore(&mut self, view: ViewId) -> Result<(), EngineError>;
    fn is_discarded(&self, view: ViewId) -> bool;
    /// Creates a view that starts discarded (e.g. a restored session's background tab): it
    /// costs nothing until [`Engine::restore`].
    fn create_discarded_view(&mut self, url: &str, size: ViewSize, private: bool) -> ViewId;
    /// What [`Engine::discard`] keeps of a page for [`Engine::restore`]: its back/forward
    /// list (Back and Forward of the restored tab walk it), scroll position, zoom and, if
    /// asked for, form contents (memory only).
    fn set_restore_options(&mut self, options: RestoreOptions);
    /// The view's whole back/forward list (for a discarded view the one it keeps); `None`
    /// when it has none yet.
    fn navigation_history(&self, view: ViewId) -> Option<NavHistory>;
    /// Gives a discarded view the back/forward list it gets when it is restored (a tab of a
    /// restored session); its current entry is the address it loads.
    fn set_navigation_history(&mut self, view: ViewId, history: NavHistory);
    fn set_focus(&mut self, view: ViewId, focused: bool);
    /// Turns the page's accessibility tree on or off: while on, Chromium computes it and every
    /// change arrives as [`EngineEvent::PageAccessibility`] (a full tree first). Off by default;
    /// turning it off frees it. Returns whether the view's page exists (it is made later than
    /// its view: try again then).
    fn set_page_accessibility(&mut self, view: ViewId, on: bool) -> bool;

    /// Opens Chromium's own developer tools for `view`, unchanged, in a window of their own
    /// (Chromium creates and manages it; it is not part of Axion's frame and cannot be
    /// captured with it). The window closes with the view. Already open: only switches to
    /// `options.panel` when that is not the default. Does nothing for a discarded view.
    fn open_devtools(&mut self, view: ViewId, options: &DevToolsOptions) -> Result<(), EngineError>;
    /// Closes the developer tools of `view`.
    fn close_devtools(&mut self, view: ViewId);
    /// Whether the developer tools of `view` are open.
    fn devtools_open(&self, view: ViewId) -> bool;
    /// Opens the developer tools with the element at (`x`, `y`) of the page selected (the
    /// context menu's "Inspect"); with the tools open already, selects the element in them.
    fn inspect_element(&mut self, view: ViewId, x: i32, y: i32) -> Result<(), EngineError> {
        self.open_devtools(view, &DevToolsOptions { inspect_at: Some((x, y)), ..DevToolsOptions::default() })
    }
    /// Mouse and keyboard input. While the page drags something of its own (text, a link, an
    /// image) the engine runs the drag itself: mouse moves, leaving and the release drive it.
    fn send_input(&mut self, view: ViewId, event: &InputEvent);

    /// Finds text in the page, highlighting every match and scrolling to the selected one.
    /// Results come as [`EngineEvent::FindResult`]s. A new `text` starts a new search; the
    /// same text with `next` moves to the following (or previous) match.
    fn find(&mut self, view: ViewId, request: &FindRequest);
    /// Ends find in page and removes the highlights; the selected match stays selected.
    fn stop_finding(&mut self, view: ViewId);

    /// Something from outside (files from the file manager) is dragged onto the view at `pos`
    /// (view coordinates, logical px). Follow with [`Engine::drag_over`] while it moves, and
    /// [`Engine::drag_leave`] or [`Engine::drag_drop`].
    fn drag_enter(&mut self, view: ViewId, data: &DropData, pos: Vec2, modifiers: Modifiers);
    fn drag_over(&mut self, view: ViewId, pos: Vec2, modifiers: Modifiers);
    fn drag_leave(&mut self, view: ViewId);
    fn drag_drop(&mut self, view: ViewId, pos: Vec2, modifiers: Modifiers);

    /// Whether pages reach the desktop clipboard by themselves (Ctrl+V and Ctrl+C work
    /// inside the engine). When they don't, the browser reads the clipboard and hands it over
    /// with [`Engine::paste`].
    fn has_system_clipboard(&self) -> bool;
    /// Pastes into the view's focused element as if from the clipboard: the page gets a
    /// `paste` event with the data (text, HTML, image files); if it doesn't handle it, the
    /// text (or an image in rich text) is inserted.
    fn paste(&mut self, view: ViewId, data: &PasteData);
    /// Answers an [`EngineEvent::ClipboardReadRequested`] with the clipboard's content (text
    /// and HTML only), or `None` when the user refused.
    fn clipboard_reply(&mut self, view: ViewId, id: &str, data: Option<&PasteData>);

    /// Downloads and decodes a favicon through the view's network stack (cache, cookies,
    /// blocking rules apply). Arrives as [`EngineEvent::FaviconReady`].
    fn fetch_favicon(&mut self, view: ViewId, url: &str, max_size: u32);

    /// Downloads and decodes an image of the page (for copying it) through the view's network
    /// stack, with the page's cookies; images over `max_px` on a side are scaled down. Arrives
    /// as [`EngineEvent::ImageReady`] or [`EngineEvent::ImageFailed`].
    fn fetch_image(&mut self, view: ViewId, url: &str, max_px: u32);

    /// Prints the view's page to a PDF file; answers with [`EngineEvent::PdfSaved`].
    fn print_to_pdf(&mut self, view: ViewId, path: std::path::PathBuf, options: &PdfOptions);
    /// Takes a screenshot of what the view shows now (at the view's resolution); answers with
    /// [`EngineEvent::ScreenshotReady`] or [`EngineEvent::ScreenshotFailed`] carrying `id`.
    fn capture_screenshot(&mut self, view: ViewId, id: u32);
    /// Sends a DevTools protocol command to the view's page (`params`: a JSON object, `""` for
    /// none). Returns the command's id (0: not sent); the answer arrives as
    /// [`EngineEvent::DevToolsResult`] with that id.
    fn devtools_call(&mut self, view: ViewId, method: &str, params: &str) -> u32 {
        let _ = (view, method, params);
        0
    }

    /// Runs an editing command of the page's context menu in the view's focused frame.
    fn context_command(&mut self, view: ViewId, command: ContextCommand);

    /// Makes `view` a media view (see [`MediaViewOptions`]); `None` turns it back into an
    /// ordinary one. Applies to the view's requests from now on.
    fn set_media_view(&mut self, view: ViewId, options: Option<MediaViewOptions>);

    /// Installs what decides which requests and navigations pages may make (Shields). It
    /// applies to every view, also ones created before.
    fn set_request_policy(&mut self, policy: Option<std::sync::Arc<dyn RequestPolicy>>);

    /// Answers an [`EngineEvent::PermissionRequest`] of `view` (a request that is gone is
    /// ignored).
    fn answer_permission(&mut self, view: ViewId, id: PermissionId, answer: PermissionAnswer);
    /// Remembers a site's decision for `kind` in the engine's own permission store, so its
    /// pages see it at once (`Notification.permission`, `navigator.permissions.query`) and it
    /// isn't asked again (`None`: forgotten, it asks again). `private` applies it to the private
    /// profile (kept in memory only). Screen sharing has no stored decision.
    fn set_site_permission(&mut self, origin: &str, kind: PermissionKind, allow: Option<bool>, private: bool);
    /// Blocks `kind` on every site without asking (`false`: ask). Applies to the normal profile;
    /// the browser answers requests of private views itself.
    fn set_permission_default(&mut self, kind: PermissionKind, blocked: bool);
    /// Sets a content setting (what pages may do) for a site's origin (`https://example.com`),
    /// or for every site (`origin: None`). `private` applies it to the private profile.
    /// Pages already loaded keep what they have until they navigate.
    fn set_content_setting(
        &mut self,
        _origin: Option<&str>,
        _kind: ContentKind,
        _value: ContentValue,
        _private: bool,
    ) {
    }
    /// Sets a Chromium preference of the normal (and the private) profile from JSON
    /// (`intl.accept_languages` = `"de,en"`). Returns whether Chromium accepted it; names this
    /// Chromium does not know are skipped quietly.
    fn set_preference(&mut self, _name: &str, _json: &str) -> bool {
        false
    }
    /// Adds a word to the spell checker's custom dictionary.
    fn add_dictionary_word(&mut self, _word: &str) {}
    /// Replaces the misspelled word under the last right click in `view`'s focused field.
    fn replace_misspelling(&mut self, _view: ViewId, _word: &str) {}
    /// Stops the view's microphone, camera or screen capture (`kinds`), as the page's own
    /// "stop" button would: its tracks end. Tracks the page made in a way the engine didn't
    /// see (copies) keep going; [`EngineEvent::CaptureChanged`] tells, and reloading the page
    /// is the sure way to end them.
    fn stop_capture(&mut self, view: ViewId, kinds: &[PermissionKind]);
    /// Answers an [`EngineEvent::Dialog`] of `view` (an answer of the wrong kind, or to a
    /// question that is gone, is ignored).
    fn answer_dialog(&mut self, view: ViewId, id: DialogId, answer: DialogAnswer);
    /// What the connection of the view's current page looks like (`None`: nothing is loaded).
    fn security_info(&self, view: ViewId) -> Option<SecurityInfo>;
    /// Sends `DNT: 1` and / or `Sec-GPC: 1` with every request from now on.
    fn set_privacy_headers(&mut self, dnt: bool, gpc: bool);
    /// Whether sharing a screen lets the user pick what to share in a dialog of the desktop
    /// (Wayland: the screen cast portal). Without one (X11) the whole screen is shared.
    fn screen_share_has_picker(&self) -> bool;
    /// Turns the engine's own screen picker on or off. On, `getDisplayMedia()` is reported as
    /// [`EngineEvent::ScreenPickRequested`] and the page gets the source the browser picks
    /// ([`Engine::answer_screen_pick`]); off, Chromium decides (the desktop's picker, or the
    /// whole screen). It applies to pages loaded from now on.
    fn set_screen_picker(&mut self, on: bool);
    /// Answers an [`EngineEvent::ScreenPickRequested`]: `Some` shares that source (its
    /// [`ScreenPick::id`] as the browser's source list named it) and counts as the user's
    /// permission for that one share; `None` refuses.
    fn answer_screen_pick(&mut self, view: ViewId, token: u64, pick: Option<ScreenPick>);

    /// Asks the view to produce a frame now (call once per compositor frame for visible views).
    /// Engines that render on their own timer (see [`Engine::set_frame_rate`]) ignore it.
    fn request_frame(&mut self, view: ViewId);
    /// The most frames per second views render (the display's refresh rate, usually); applies
    /// to existing views too.
    fn set_frame_rate(&mut self, fps: u32);
    /// The view's own frame rate and colour scheme (its window's), over the engine-wide ones;
    /// applies at once and stays for the view's later pages.
    fn set_view_display(&mut self, view: ViewId, display: ViewDisplay);
    fn frame(&self, view: ViewId) -> Option<Frame>;

    /// Runs the engine's pending work and returns what happened since the last call.
    fn pump(&mut self) -> Vec<EngineEvent>;

    /// When the engine wants [`Engine::pump`] called next, so the embedder's event loop can
    /// sleep until then (`None`: it must be pumped continuously). An engine that gets work
    /// sooner wakes the event loop itself (e.g. through a waker it was created with).
    fn next_pump(&self) -> Option<std::time::Instant> {
        None
    }
}

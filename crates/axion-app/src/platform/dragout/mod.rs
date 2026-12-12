//! Dragging things out of the window into other apps: a tab (the drop there is its link, a
//! `text/uri-list` for browsers and file managers, plain text for text fields) or downloaded
//! files (a `text/uri-list` of `file://` URIs, which file managers copy; never moved).
//!
//! winit 0.30 cannot be a drag source, so each display server gets its own implementation:
//! Wayland starts a `wl_data_source` drag on winit's own connection ([`wayland`]); X11 (and
//! XWayland) speaks XDND from a small thread of its own ([`x11`]).

mod wayland;
mod x11;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use winit::window::Window;

/// What a drag carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Payload {
    Tab(TabPayload),
    /// Downloaded files. One that is gone by the time of the drop is left out; with none left,
    /// nothing is sent.
    Files(Vec<PathBuf>),
}

/// What a dropped tab carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabPayload {
    pub url: String,
    /// The tab's title (for `text/x-moz-url`; may be empty).
    pub title: String,
    /// Offer the link formats (a text field takes the address). Off: only [`MIME_TAB`], which
    /// no other app accepts, so a drop anywhere but on Axion ends as [`Outcome::NotAccepted`].
    pub links: bool,
    /// The tab's hand-off record (see `crate::handoff`): offered as the only `text/uri-list`
    /// (a `file://` URL), which another Axion window reads as the tab itself. Without `links`
    /// it is still offered: it carries nothing a text field could paste.
    pub handoff: Option<std::path::PathBuf>,
}

/// How a drag out of the window ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing took the drop (dropped on the desktop, on an app that wants none of our formats).
    NotAccepted,
    /// A target received the data.
    Delivered,
}

/// Where a drag's source thread leaves its [`Outcome`] for the window to pick up.
#[derive(Clone, Default)]
pub struct Ended {
    state: Arc<AtomicU8>,
    /// Where the pointer let go, on the screen (physical px), packed by [`pack_point`], when
    /// the display server tells (X11); 0: unknown.
    at: Arc<AtomicU64>,
    /// Wakes the window's event loop: it sleeps while the system owns the pointer, and nothing
    /// else would make it look at the outcome.
    waker: Option<axion_engine::cef::Waker>,
}

impl std::fmt::Debug for Ended {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ended").field("state", &self.state).finish_non_exhaustive()
    }
}

/// How the system ended a drag, as the source side saw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// Wayland `cancelled`, XDND release without an accepting target.
    Cancelled,
    /// Wayland `dnd_finished`, XDND `finished`: a target took the drop.
    Finished,
}

/// What an end means. Only a target that read a *link* format of the payload (offered when
/// `links` is on) took the tab: a drop that finished without one (the desktop or a window
/// "accepting" the private tab type, a compositor that finishes a drop nobody wanted) is not a
/// delivery, so the tab opens in a new window.
pub fn resolve(end: End, links: bool, link_data_sent: bool) -> Outcome {
    match end {
        End::Finished if links && link_data_sent => Outcome::Delivered,
        End::Finished | End::Cancelled => Outcome::NotAccepted,
    }
}

impl Ended {
    pub(crate) fn set(&self, outcome: Outcome) {
        tracing::info!(?outcome, "drag out: the drag ended");
        self.state.store(if outcome == Outcome::Delivered { 2 } else { 1 }, Ordering::SeqCst);
        if let Some(waker) = &self.waker {
            waker.wake();
        }
    }

    /// The outcome of the drag that ended since the last call, if one did.
    pub fn take(&self) -> Option<Outcome> {
        match self.state.swap(0, Ordering::SeqCst) {
            1 => Some(Outcome::NotAccepted),
            2 => Some(Outcome::Delivered),
            _ => None,
        }
    }

    /// Forgets an outcome left from an earlier drag.
    pub(crate) fn clear(&self) {
        self.state.store(0, Ordering::SeqCst);
        self.at.store(0, Ordering::SeqCst);
    }

    /// Notes where the pointer let go (screen, physical px).
    pub(crate) fn set_point(&self, x: i32, y: i32) {
        self.at.store(pack_point(x, y), Ordering::SeqCst);
    }

    /// Where the last drag let go (screen, physical px), if the display server told.
    pub fn point(&self) -> Option<(i32, i32)> {
        unpack_point(self.at.load(Ordering::SeqCst))
    }
}

/// A screen point in one number (the top bit marks it as set).
fn pack_point(x: i32, y: i32) -> u64 {
    (1 << 63) | (u64::from(x as u32 & 0x7FFF_FFFF) << 32) | u64::from(y as u32)
}

fn unpack_point(v: u64) -> Option<(i32, i32)> {
    if v & (1 << 63) == 0 {
        return None;
    }
    // The 31-bit x is sign-extended back.
    let x = (((v >> 32) as u32) << 1) as i32 >> 1;
    Some((x, v as u32 as i32))
}

impl Payload {
    /// Whether `text/uri-list` is offered.
    pub fn offers_uri_list(&self) -> bool {
        match self {
            Self::Tab(tab) => tab.offers_uri_list(),
            Self::Files(_) => true,
        }
    }

    /// The MIME types a drag of this offers, in order of preference.
    pub fn mimes(&self) -> &'static [&'static str] {
        match self {
            Self::Tab(tab) if tab.links => {
                &[MIME_PLAIN_UTF8, MIME_PLAIN, MIME_URI_LIST, MIME_MOZ_URL, MIME_TAB]
            }
            Self::Tab(tab) if tab.handoff.is_some() => &[MIME_URI_LIST, MIME_TAB],
            Self::Tab(_) => &[MIME_TAB],
            Self::Files(_) => &[MIME_URI_LIST, MIME_PLAIN_UTF8],
        }
    }

    /// For the log.
    pub fn describe(&self) -> String {
        match self {
            Self::Tab(tab) => tab.url.clone(),
            Self::Files(files) => format!("{} file(s)", files.len()),
        }
    }
}

impl TabPayload {
    /// Whether `text/uri-list` is offered: for the link, or for the hand-off record.
    pub fn offers_uri_list(&self) -> bool {
        self.links || self.handoff.is_some()
    }

    /// `text/uri-list` (RFC 2483: CRLF-terminated lines): the hand-off record's file URL when
    /// there is one (another Axion window adopts the tab from it), else the link.
    pub fn uri_list(&self) -> Vec<u8> {
        match &self.handoff {
            Some(path) => format!("{}\r\n", crate::instance::file_url(path)).into_bytes(),
            None => format!("{}\r\n", self.url).into_bytes(),
        }
    }

    /// `text/x-moz-url`: UTF-16LE `url\ntitle` (what Firefox and Chromium targets understand).
    pub fn moz_url(&self) -> Vec<u8> {
        let title = if self.title.is_empty() { &self.url } else { &self.title };
        format!("{}\n{}", self.url, title).encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    /// `text/plain`: the link itself.
    pub fn plain(&self) -> Vec<u8> {
        self.url.clone().into_bytes()
    }
}

/// The picture that travels with the pointer during a drag (the system draws it).
#[derive(Clone, Debug)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// Pixels per logical px the picture was painted at (Wayland buffer scale).
    pub scale: i32,
    /// Premultiplied B, G, R, A bytes, row by row (Wayland `ARGB8888`, X11 depth 32).
    pub bgra: Vec<u8>,
    /// Where the pointer sits on the picture, in its pixels from the top-left corner.
    pub hotspot: (i32, i32),
}

/// Private type of a dragged tab: only offered so the drag has something to carry.
pub const MIME_TAB: &str = "application/x-axion-tab";

/// The MIME types a drop offers, in order of preference.
pub const MIME_URI_LIST: &str = "text/uri-list";
pub const MIME_PLAIN_UTF8: &str = "text/plain;charset=utf-8";
pub const MIME_PLAIN: &str = "text/plain";
pub const MIME_MOZ_URL: &str = "text/x-moz-url";

/// The bytes of `mime` for `payload`, if it is one of ours.
pub fn data_for(payload: &Payload, mime: &str) -> Option<Vec<u8>> {
    match payload {
        Payload::Tab(tab) => tab_data(tab, mime),
        Payload::Files(files) => file_data(files, mime),
    }
}

/// The files that still exist, as `text/uri-list` or as their paths (one per line).
fn file_data(files: &[PathBuf], mime: &str) -> Option<Vec<u8>> {
    let there = files.iter().filter(|path| path.exists());
    let text: String = match mime {
        MIME_URI_LIST => there.map(|path| format!("{}\r\n", crate::downloads::file_uri(path))).collect(),
        MIME_PLAIN_UTF8 | MIME_PLAIN | "UTF8_STRING" | "STRING" | "TEXT" => {
            there.map(|path| path.to_string_lossy()).collect::<Vec<_>>().join("\n")
        }
        _ => return None,
    };
    (!text.is_empty()).then(|| text.into_bytes())
}

fn tab_data(payload: &TabPayload, mime: &str) -> Option<Vec<u8>> {
    if mime == MIME_TAB {
        return Some(payload.plain());
    }
    if mime == MIME_URI_LIST && payload.offers_uri_list() {
        return Some(payload.uri_list());
    }
    if !payload.links {
        return None;
    }
    match mime {
        MIME_MOZ_URL => Some(payload.moz_url()),
        MIME_PLAIN_UTF8 | MIME_PLAIN | "UTF8_STRING" | "STRING" | "TEXT" => Some(payload.plain()),
        _ => None,
    }
}

/// The MIME types to offer: `defaults`, or, for experiments with a stubborn drop target, the
/// comma-separated list in `AXION_DRAGOUT_MIMES` (a debugging aid, not a setting).
pub fn offered_mimes(defaults: &[&str]) -> Vec<String> {
    match std::env::var("AXION_DRAGOUT_MIMES") {
        Ok(list) if !list.trim().is_empty() => {
            list.split(',').map(|m| m.trim().to_owned()).filter(|m| !m.is_empty()).collect()
        }
        _ => defaults.iter().map(|m| (*m).to_owned()).collect(),
    }
}

enum Backend {
    Wayland(Box<wayland::Source>),
    X11(x11::Source),
}

/// Starts drags out of the window. One per window, made while it is shown (the Wayland side has
/// to listen to the pointer from the start to know the serial of the press that begins a drag).
pub struct DragOut {
    backend: Backend,
    ended: Ended,
}

impl DragOut {
    /// Connects to the window's display server; `None` if the drag cannot be started there.
    pub fn connect(window: &Window, waker: Option<axion_engine::cef::Waker>) -> Option<Self> {
        let ended = Ended { waker, ..Ended::default() };
        let display = window.display_handle().ok()?.as_raw();
        let backend = match display {
            RawDisplayHandle::Wayland(handle) => {
                let surface = match window.window_handle().ok()?.as_raw() {
                    RawWindowHandle::Wayland(h) => h.surface,
                    _ => return None,
                };
                Backend::Wayland(Box::new(wayland::Source::connect(handle.display, surface, ended.clone())?))
            }
            RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_) => {
                let id = match window.window_handle().ok()?.as_raw() {
                    RawWindowHandle::Xlib(h) => h.window as u32,
                    RawWindowHandle::Xcb(h) => h.window.get(),
                    _ => return None,
                };
                Backend::X11(x11::Source::connect(id, ended.clone())?)
            }
            _ => return None,
        };
        Some(Self { backend, ended })
    }

    /// Reads the events queued for the drag connection (Wayland: the latest press serial).
    pub fn pump(&mut self) {
        if let Backend::Wayland(source) = &mut self.backend {
            source.pump();
        }
    }

    /// How the last drag ended, once it has (the system tells a little after the button goes up).
    pub fn take_outcome(&self) -> Option<Outcome> {
        self.ended.take()
    }

    /// Where the last drag let go on the screen (physical px), where the display server tells
    /// (X11 and XWayland; Wayland keeps it to itself).
    pub fn drop_point(&self) -> Option<(i32, i32)> {
        self.ended.point()
    }

    /// Starts the drag of `payload` from the button press that is held now, with `image` beside
    /// the pointer if there is one. Returns whether the
    /// system took it (then the pointer belongs to the drag until it ends).
    pub fn start(&mut self, payload: Payload, image: Option<Image>) -> bool {
        self.ended.clear();
        match &mut self.backend {
            Backend::Wayland(source) => source.start(payload, image),
            Backend::X11(source) => source.start(payload, image),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_ends_resolve_to_a_new_window_unless_a_link_was_delivered() {
        // Private tab type only (links off): whatever the system reports, nobody took the tab.
        assert_eq!(resolve(End::Cancelled, false, false), Outcome::NotAccepted);
        assert_eq!(resolve(End::Finished, false, false), Outcome::NotAccepted);
        assert_eq!(resolve(End::Finished, false, true), Outcome::NotAccepted);
        // Links on: only a finished drop that read a link format is a delivery.
        assert_eq!(resolve(End::Finished, true, true), Outcome::Delivered);
        assert_eq!(resolve(End::Finished, true, false), Outcome::NotAccepted);
        assert_eq!(resolve(End::Cancelled, true, true), Outcome::NotAccepted);
    }

    #[test]
    fn payload_formats() {
        let tab = TabPayload {
            url: "https://example.com/a?b=1".into(),
            title: "Ex".into(),
            links: true,
            handoff: None,
        };
        let p = Payload::Tab(tab.clone());
        let moz: Vec<u16> = data_for(&p, MIME_MOZ_URL)
            .unwrap_or_default()
            .chunks(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        assert_eq!(String::from_utf16_lossy(&moz), "https://example.com/a?b=1\nEx");
        assert_eq!(data_for(&p, MIME_URI_LIST).as_deref(), Some(&b"https://example.com/a?b=1\r\n"[..]));
        assert_eq!(data_for(&p, MIME_PLAIN).as_deref(), Some(&b"https://example.com/a?b=1"[..]));
        assert_eq!(data_for(&p, "UTF8_STRING"), data_for(&p, MIME_PLAIN_UTF8));
        assert_eq!(data_for(&p, "image/png"), None);
        // Without links only the private type carries anything.
        let bare = Payload::Tab(TabPayload { links: false, ..tab });
        assert_eq!(data_for(&bare, MIME_URI_LIST), None);
        assert!(data_for(&bare, MIME_TAB).is_some());
    }

    #[test]
    fn a_handoff_record_is_the_only_uri_list() {
        let record = std::path::PathBuf::from("/run/user/1000/handoff/tab 1.axiontab");
        let tab = TabPayload {
            url: "https://example.com/".into(),
            title: String::new(),
            links: true,
            handoff: Some(record.clone()),
        };
        let p = Payload::Tab(tab.clone());
        let uri = String::from_utf8(data_for(&p, MIME_URI_LIST).unwrap_or_default()).unwrap_or_default();
        assert_eq!(uri, "file:///run/user/1000/handoff/tab%201.axiontab\r\n");
        // The link still reaches text fields.
        assert_eq!(data_for(&p, MIME_PLAIN).as_deref(), Some(&b"https://example.com/"[..]));
        // Links off: the record is all that is offered (no text a field could take).
        let bare = Payload::Tab(TabPayload { links: false, ..tab });
        assert!(bare.offers_uri_list());
        assert_eq!(data_for(&bare, MIME_URI_LIST).as_deref(), Some(uri.as_bytes()));
        assert_eq!(data_for(&bare, MIME_PLAIN), None);
        assert_eq!(data_for(&bare, MIME_MOZ_URL), None);
        // A delivery now means a target read the record.
        assert_eq!(resolve(End::Finished, bare.offers_uri_list(), true), Outcome::Delivered);
    }

    #[test]
    fn files_go_as_encoded_uris_and_vanished_ones_not_at_all() {
        let dir = std::env::temp_dir().join(format!("axion-dragout-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let (a, gone) = (dir.join("a b ü.txt"), dir.join("gone.txt"));
        std::fs::write(&a, "x").expect("temp file");
        let payload = Payload::Files(vec![a.clone(), gone.clone()]);
        let uris = String::from_utf8(data_for(&payload, MIME_URI_LIST).unwrap_or_default()).expect("utf8");
        assert_eq!(uris, format!("{}\r\n", crate::downloads::file_uri(&a)));
        assert!(uris.starts_with("file:///") && uris.contains("a%20b%20%C3%BC.txt"), "{uris}");
        assert_eq!(data_for(&payload, MIME_PLAIN_UTF8), Some(a.to_string_lossy().into_owned().into_bytes()));
        assert_eq!(data_for(&payload, MIME_MOZ_URL), None);
        assert_eq!(data_for(&payload, MIME_TAB), None);
        assert_eq!(payload.mimes(), [MIME_URI_LIST, MIME_PLAIN_UTF8]);
        std::fs::remove_file(&a).expect("remove");
        assert_eq!(data_for(&payload, MIME_URI_LIST), None, "nothing left to send");
        assert_eq!(data_for(&payload, MIME_PLAIN_UTF8), None);
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[test]
    fn the_outcome_is_taken_once() {
        let ended = Ended::default();
        assert_eq!(ended.point(), None);
        for (x, y) in [(0, 0), (1920, 1080), (-1280, -40), (5000, -1)] {
            ended.set_point(x, y);
            assert_eq!(ended.point(), Some((x, y)));
        }
        ended.clear();
        assert_eq!(ended.point(), None);
        assert_eq!(ended.take(), None);
        ended.set(Outcome::NotAccepted);
        assert_eq!(ended.take(), Some(Outcome::NotAccepted));
        assert_eq!(ended.take(), None);
    }
}

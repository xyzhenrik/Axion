//! Dragging things out of the window into other apps: downloaded files (a `text/uri-list` of
//! `file://` URIs, which file managers copy; never moved).
//!
//! winit 0.30 cannot be a drag source, so each display server gets its own implementation:
//! Wayland starts a `wl_data_source` drag on winit's own connection ([`wayland`]); X11 (and
//! XWayland) speaks XDND from a small thread of its own ([`x11`]).

// The payload helpers below serve the Linux backends; other systems only see the stub.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

#[cfg(target_os = "linux")]
mod wayland;
#[cfg(target_os = "linux")]
mod x11;

use std::path::PathBuf;

#[cfg(target_os = "linux")]
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
#[cfg(target_os = "linux")]
use winit::window::Window;

/// What a drag carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Payload {
    /// Downloaded files. One that is gone by the time of the drop is left out; with none left,
    /// nothing is sent.
    Files(Vec<PathBuf>),
}

/// How a drag out of the window ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing took the drop (dropped on the desktop, on an app that wants none of our formats).
    NotAccepted,
    /// A target received the data.
    Delivered,
}

/// Wakes the window's event loop when a drag ends: it sleeps while the system owns the pointer.
#[derive(Clone, Default)]
pub struct Ended {
    waker: Option<axion_engine::cef::Waker>,
}

impl std::fmt::Debug for Ended {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ended").finish_non_exhaustive()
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
        if let Some(waker) = &self.waker {
            waker.wake();
        }
    }
}

impl Payload {
    /// Whether `text/uri-list` is offered.
    pub fn offers_uri_list(&self) -> bool {
        match self {
            Self::Files(_) => true,
        }
    }

    /// The MIME types a drag of this offers, in order of preference.
    pub fn mimes(&self) -> &'static [&'static str] {
        match self {
            Self::Files(_) => &[MIME_URI_LIST, MIME_PLAIN_UTF8],
        }
    }

    /// For the log.
    pub fn describe(&self) -> String {
        match self {
            Self::Files(files) => format!("{} file(s)", files.len()),
        }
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

/// The MIME types a drop offers, in order of preference.
pub const MIME_URI_LIST: &str = "text/uri-list";
pub const MIME_PLAIN_UTF8: &str = "text/plain;charset=utf-8";
pub const MIME_PLAIN: &str = "text/plain";

/// The bytes of `mime` for `payload`, if it is one of ours.
pub fn data_for(payload: &Payload, mime: &str) -> Option<Vec<u8>> {
    match payload {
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

#[cfg(target_os = "linux")]
enum Backend {
    Wayland(Box<wayland::Source>),
    X11(x11::Source),
}

/// Starts drags out of the window. One per window, made while it is shown (the Wayland side has
/// to listen to the pointer from the start to know the serial of the press that begins a drag).
#[cfg(target_os = "linux")]
pub struct DragOut {
    backend: Backend,
}

#[cfg(target_os = "linux")]
impl DragOut {
    /// Connects to the window's display server; `None` if the drag cannot be started there.
    pub fn connect(window: &Window, waker: Option<axion_engine::cef::Waker>) -> Option<Self> {
        let ended = Ended { waker };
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
        Some(Self { backend })
    }

    /// Reads the events queued for the drag connection (Wayland: the latest press serial).
    pub fn pump(&mut self) {
        if let Backend::Wayland(source) = &mut self.backend {
            source.pump();
        }
    }

    /// Starts the drag of `payload` from the button press that is held now, with `image` beside
    /// the pointer if there is one. Returns whether the
    /// system took it (then the pointer belongs to the drag until it ends).
    pub fn start(&mut self, payload: Payload, image: Option<Image>) -> bool {
        match &mut self.backend {
            Backend::Wayland(source) => source.start(payload, image),
            Backend::X11(source) => source.start(payload, image),
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod stub {
    use super::{Image, Payload};
    use winit::window::Window;

    /// Dragging out of the window is Linux only for now (Windows: OLE `DoDragDrop`, see the
    /// status log in docs/roadmap.md); `connect` finds nothing, so the browser falls back to
    /// opening the dragged tab in a new window.
    pub struct DragOut;

    impl DragOut {
        pub fn connect(_window: &Window, _waker: Option<axion_engine::cef::Waker>) -> Option<Self> {
            None
        }

        pub fn pump(&mut self) {}

        pub fn start(&mut self, _payload: Payload, _image: Option<Image>) -> bool {
            false
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub use stub::DragOut;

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
        assert_eq!(payload.mimes(), [MIME_URI_LIST, MIME_PLAIN_UTF8]);
        std::fs::remove_file(&a).expect("remove");
        assert_eq!(data_for(&payload, MIME_URI_LIST), None, "nothing left to send");
        assert_eq!(data_for(&payload, MIME_PLAIN_UTF8), None);
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }
}

//! Desktop integration that is specific to Linux display servers.

pub mod activation;
pub mod clipboard;
pub mod dragout;
pub mod gestures;
pub mod pointer;
pub mod screens;
pub mod stall;

/// Whether `window` is a native Wayland window (its display server paces its frames with frame
/// callbacks; on X11 nothing does).
pub fn is_wayland_window(window: &winit::window::Window) -> bool {
    use winit::raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
    window.window_handle().is_ok_and(|h| matches!(h.as_raw(), RawWindowHandle::Wayland(_)))
}
